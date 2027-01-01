//! One bounded SSE reader. Never dispatch a partial batch, including on EOF.
use super::{Call, Protocol, Reply, execution};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read},
};

struct Stream<'a> {
    lines: &'a mut dyn Iterator<Item = io::Result<String>>,
    frames: u32,
    emit: &'a mut dyn FnMut(&str),
    secret: &'a str,
    text: String,
    emitted: usize,
}
impl Stream<'_> {
    fn next(&mut self) -> Result<Option<Value>> {
        let mut data = String::new();
        for line in &mut *self.lines {
            ensure!(!execution::interrupted(), "cancelled");
            let line = line.map_err(|_| anyhow::anyhow!("provider stream interrupted"))?;
            if let Some(part) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(part.trim_start());
                continue;
            }
            if !line.is_empty() || data.is_empty() {
                continue;
            }
            self.frames += 1;
            ensure!(self.frames <= 8192, "stream frame limit");
            if data == "[DONE]" {
                return Ok(None);
            }
            let v: Value = serde_json::from_str(&data)
                .map_err(|_| anyhow::anyhow!("invalid provider event"))?;
            ensure!(
                v["error"].is_null() && v["type"] != "error",
                "provider stream error; no retry"
            );
            return Ok(Some(v));
        }
        bail!(
            "provider disconnected or exceeded 2 MiB before completion; no partial calls executed"
        )
    }

    fn text(&mut self, s: &str) -> Result<()> {
        self.text.push_str(s);
        ensure!(self.text.len() <= 32768, "excessive response");
        // Hold back a possible split credential, including across SSE frames.
        let mut end = self.text.len();
        if !self.secret.is_empty() {
            ensure!(
                !self.text[self.emitted..].contains(self.secret),
                "credential reflection"
            );
            end = self
                .text
                .floor_char_boundary(end.saturating_sub(self.secret.len() - 1));
        }
        self.flush(end);
        Ok(())
    }
    fn flush(&mut self, end: usize) {
        if end > self.emitted {
            (self.emit)(&self.text[self.emitted..end]);
            self.emitted = end;
        }
    }
}

pub(super) fn decode(
    protocol: Protocol,
    reader: impl Read,
    emit: &mut dyn FnMut(&str),
    secret: &str,
) -> Result<Reply> {
    let mut lines = BufReader::new(reader.take(2 << 20)).lines();
    let mut stream = Stream {
        lines: &mut lines,
        frames: 0,
        emit,
        secret,
        text: String::new(),
        emitted: 0,
    };
    let (calls, usage) = match protocol {
        Protocol::Chat => chat(&mut stream)?,
        Protocol::Messages => messages(&mut stream)?,
        Protocol::Responses => responses(&mut stream)?,
    };
    ensure!(
        !calls.is_empty() || !stream.text.is_empty(),
        "empty completion"
    );
    ensure!(calls.len() <= 8, "too many calls");
    for c in &calls {
        ensure!(
            (1..=128).contains(&c.id.len())
                && (1..=64).contains(&c.name.len())
                && c.arguments.len() <= 32768,
            "invalid call size"
        );
        let args: Value = serde_json::from_str(&c.arguments)
            .map_err(|_| anyhow::anyhow!("invalid tool arguments"))?;
        ensure!(args.is_object(), "tool arguments must be an object");
        if !secret.is_empty() {
            ensure!(
                ![&c.id, &c.name, &c.arguments, &args.to_string()]
                    .iter()
                    .any(|s| s.contains(secret)),
                "credential reflection"
            );
        }
    }
    stream.flush(stream.text.len());
    Ok(Reply {
        text: stream.text,
        calls,
        usage,
    })
}

type Completion = Result<(Vec<Call>, Option<u64>)>;
fn chat(stream: &mut Stream<'_>) -> Completion {
    let mut calls = BTreeMap::<usize, Call>::new();
    let mut finish = None;
    let mut tokens = None;
    while let Some(v) = stream.next()? {
        if let Some(usage) = v["usage"]["total_tokens"].as_u64() {
            tokens = Some(usage)
        }
        let choices = v["choices"]
            .as_array()
            .context("missing provider choices")?;
        if choices.is_empty() {
            continue;
        }
        ensure!(
            finish.is_none() && choices.len() == 1 && choices[0]["index"] == 0,
            "unexpected choice or late delta"
        );
        let choice = &choices[0];
        let delta = &choice["delta"];
        ensure!(
            delta.is_object()
                && delta["function_call"].is_null()
                && delta["refusal"].is_null()
                && (delta["content"].is_null() || delta["content"].is_string()),
            "unsupported delta"
        );
        if let Some(s) = delta["content"].as_str() {
            stream.text(s)?;
        }
        if !delta["tool_calls"].is_null() {
            for part in delta["tool_calls"]
                .as_array()
                .context("expected tool array")?
            {
                let i = part["index"].as_u64().context("missing call index")?;
                ensure!(i < 8, "too many tool calls");
                ensure!(
                    (part["id"].is_null() || part["id"].is_string())
                        && (part["type"].is_null() || part["type"] == "function")
                        && part["function"].is_object()
                        && ["name", "arguments"]
                            .iter()
                            .all(|k| part["function"][k].is_null()
                                || part["function"][k].is_string()),
                    "invalid call fragment"
                );
                let c = calls.entry(i as usize).or_default();
                if let Some(id) = part["id"].as_str() {
                    ensure!(
                        c.id.is_empty() && part["type"] == "function",
                        "repeated or invalid call header"
                    );
                    c.id = id.into()
                }
                ensure!(!c.id.is_empty(), "arguments before call header");
                if let Some(n) = part["function"]["name"].as_str() {
                    c.name.push_str(n)
                }
                if let Some(a) = part["function"]["arguments"].as_str() {
                    c.arguments.push_str(a)
                }
                ensure!(
                    c.arguments.len() <= 32768 && c.name.len() <= 64 && c.id.len() <= 128,
                    "call size limit"
                )
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            ensure!(
                matches!(reason, "stop" | "tool_calls"),
                "provider stopped before completion"
            );
            finish = Some(reason.to_owned())
        }
    }

    ensure!(
        finish.as_deref()
            == Some(if calls.is_empty() {
                "stop"
            } else {
                "tool_calls"
            }),
        "missing or contradictory completion"
    );
    ensure!(calls.keys().copied().eq(0..calls.len()), "incomplete call");
    Ok((calls.into_values().collect(), tokens))
}

fn field<'a>(v: &'a Value, name: &str) -> Result<&'a str> {
    v[name]
        .as_str()
        .context("missing or malformed stream field")
}
fn index(v: &Value, key: &str) -> Result<usize> {
    let i = v[key].as_u64().context("missing block index")?;
    ensure!(i < 128, "too many output blocks");
    Ok(i as usize)
}
fn call(v: &Value, id: &str) -> Result<Call> {
    Ok(Call {
        id: field(v, id)?.into(),
        name: field(v, "name")?.into(),
        arguments: String::new(),
    })
}

// Messages reports cumulative output tokens; cache reads/writes are separate input counts.
fn messages(stream: &mut Stream<'_>) -> Completion {
    let first = stream.next()?.context("missing message_start")?;
    let message = &first["message"];
    ensure!(
        first["type"] == "message_start"
            && message["role"] == "assistant"
            && message["content"].as_array().is_some_and(Vec::is_empty),
        "invalid message_start"
    );
    let mut usage = message["usage"].clone();
    ensure!(
        usage.is_object() || usage.is_null(),
        "invalid Messages usage"
    );
    let mut blocks = Vec::<Option<Call>>::new();
    let mut closed = Vec::new();
    let mut finished = false;
    while let Some(v) = stream.next()? {
        match field(&v, "type")? {
            "ping" => (),
            "message_stop" if finished => {
                let total = usage["input_tokens"]
                    .as_u64()
                    .zip(usage["output_tokens"].as_u64())
                    .map(|(i, o)| {
                        i.saturating_add(o)
                            .saturating_add(usage["cache_read_input_tokens"].as_u64().unwrap_or(0))
                            .saturating_add(
                                usage["cache_creation_input_tokens"].as_u64().unwrap_or(0),
                            )
                    });
                return Ok((blocks.into_iter().flatten().collect(), total));
            }
            _ if finished => bail!("unexpected event after message_delta"),
            "content_block_start" => {
                ensure!(
                    index(&v, "index")? == blocks.len(),
                    "duplicate or missing content block"
                );
                let b = &v["content_block"];
                blocks.push(match field(b, "type")? {
                    "text" => {
                        stream.text(field(b, "text")?)?;
                        None
                    }
                    "tool_use" => {
                        ensure!(
                            b["input"].as_object().is_some_and(|o| o.is_empty()),
                            "unexpected initial tool input"
                        );
                        Some(call(b, "id")?)
                    }
                    _ => bail!("unsupported Messages content block"),
                });
                closed.push(false);
            }
            "content_block_delta" | "content_block_stop" => {
                let i = index(&v, "index")?;
                ensure!(
                    closed.get(i) == Some(&false),
                    "unknown or closed content block"
                );
                let delta = &v["delta"];
                if v["type"] == "content_block_stop" {
                    closed[i] = true;
                    if let Some(c) = &mut blocks[i]
                        && c.arguments.is_empty()
                    {
                        c.arguments = "{}".into();
                    }
                } else {
                    match (&mut blocks[i], field(delta, "type")?) {
                        (None, "text_delta") => stream.text(field(delta, "text")?)?,
                        (Some(c), "input_json_delta") => {
                            c.arguments.push_str(field(delta, "partial_json")?);
                            ensure!(c.arguments.len() <= 32768, "argument size limit");
                        }
                        _ => bail!("unexpected content delta"),
                    }
                }
            }
            "message_delta" => {
                ensure!(closed.iter().all(|&b| b), "unfinished content block");
                let reason = field(&v["delta"], "stop_reason")?;
                ensure!(
                    reason
                        == if blocks.iter().any(Option::is_some) {
                            "tool_use"
                        } else {
                            "end_turn"
                        },
                    "Messages stopped early or contradicts tool use"
                );
                for key in [
                    "input_tokens",
                    "output_tokens",
                    "cache_read_input_tokens",
                    "cache_creation_input_tokens",
                ] {
                    if v["usage"][key].is_u64() {
                        usage[key] = v["usage"][key].clone()
                    }
                }
                if !v["usage"]["output_tokens"].is_u64() {
                    usage["output_tokens"] = Value::Null
                }
                finished = true;
            }
            _ => bail!("unsupported Messages event"),
        }
    }
    bail!("missing message_stop")
}

struct Item {
    header: Value,
    data: String,
    arguments_done: bool,
    done: Option<Value>,
}

fn responses(stream: &mut Stream<'_>) -> Completion {
    let mut items = Vec::<Item>::new();
    while let Some(v) = stream.next()? {
        let kind = field(&v, "type")?;
        match kind {
            "response.created" | "response.in_progress" if items.is_empty() => (),
            "response.output_item.added" => {
                let item = &v["item"];
                ensure!(
                    index(&v, "output_index")? == items.len()
                        && item["id"].as_str().is_some_and(|id| !id.is_empty())
                        && !items.iter().any(|i| i.header["id"] == item["id"]),
                    "missing or repeated output item"
                );
                match field(item, "type")? {
                    "function_call" => {
                        ensure!(item["arguments"] == "", "unexpected initial arguments")
                    }
                    "message" => ensure!(item["role"] == "assistant", "invalid response role"),
                    "reasoning" => (), // opaque; never persisted
                    _ => bail!("unsupported Responses item"),
                }
                items.push(Item {
                    header: item.clone(),
                    data: String::new(),
                    arguments_done: false,
                    done: None,
                });
            }
            "response.completed" => {
                let r = &v["response"];
                let output = r["output"].as_array().context("missing completed output")?;
                ensure!(
                    r["status"] == "completed"
                        && r["error"].is_null()
                        && output.len() == items.len(),
                    "incomplete response"
                );
                let mut calls = vec![];
                let mut text = String::new();
                for (item, end) in items.iter().zip(output) {
                    ensure!(
                        item.done.as_ref() == Some(end),
                        "final output differs from stream"
                    );
                    match field(end, "type")? {
                        "function_call" => {
                            let mut c = call(end, "call_id")?;
                            c.arguments = item.data.clone();
                            calls.push(c);
                        }
                        "message" => text.push_str(&item.data),
                        _ => (),
                    }
                }
                ensure!(text == stream.text, "inconsistent output text order");
                return Ok((calls, r["usage"]["total_tokens"].as_u64()));
            }
            "response.failed" | "response.incomplete" => {
                bail!("Responses failed or stopped early; no retry")
            }
            _ => {
                let item = items
                    .get_mut(index(&v, "output_index")?)
                    .context("unknown output index")?;
                ensure!(item.done.is_none(), "late output delta");
                let header = &item.header;
                if kind == "response.output_item.done" {
                    let end = &v["item"];
                    ensure!(
                        end["id"] == header["id"] && end["type"] == header["type"],
                        "output item mismatch"
                    );
                    match field(end, "type")? {
                        "function_call" => ensure!(
                            item.arguments_done
                                && end["status"] == "completed"
                                && end["arguments"] == item.data
                                && end["name"] == header["name"]
                                && end["call_id"] == header["call_id"],
                            "incomplete or conflicting tool call"
                        ),
                        "message" => {
                            ensure!(
                                end["status"] == "completed" && end["role"] == "assistant",
                                "incomplete message"
                            );
                            let mut text = String::new();
                            for part in end["content"]
                                .as_array()
                                .context("missing message content")?
                            {
                                ensure!(
                                    part["type"] == "output_text",
                                    "unsupported response content"
                                );
                                text.push_str(field(part, "text")?);
                            }
                            ensure!(text == item.data, "inconsistent message content");
                        }
                        _ => (),
                    }
                    item.done = Some(end.clone());
                    continue;
                }
                ensure!(v["item_id"] == header["id"], "output item ID mismatch");
                match (field(header, "type")?, kind) {
                    ("message", "response.output_text.delta") => {
                        let s = field(&v, "delta")?;
                        stream.text(s)?;
                        item.data.push_str(s);
                    }
                    (
                        "message",
                        "response.content_part.added"
                        | "response.output_text.done"
                        | "response.content_part.done",
                    ) => (),
                    ("function_call", "response.function_call_arguments.delta")
                        if !item.arguments_done =>
                    {
                        item.data.push_str(field(&v, "delta")?);
                        ensure!(item.data.len() <= 32768, "argument size limit");
                    }
                    ("function_call", "response.function_call_arguments.done")
                        if !item.arguments_done =>
                    {
                        ensure!(
                            v["arguments"] == item.data
                                && (v["name"].is_null() || v["name"] == header["name"]),
                            "argument stream mismatch"
                        );
                        item.arguments_done = true;
                    }
                    _ => bail!("unsupported Responses event"),
                }
            }
        }
    }
    bail!("missing response.completed")
}

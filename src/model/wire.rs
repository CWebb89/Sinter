//! Translate the bounded v1 history, not the session on disk.
use super::{Protocol, Request};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

pub(super) fn body(
    protocol: Protocol,
    model: &str,
    r: &Request<'_>,
    text_only: bool,
    limit: u32,
) -> Result<Value> {
    if text_only {
        ensure!(
            r.messages
                .iter()
                .all(|m| m["role"] != "tool" && m["tool_calls"].is_null()),
            "this history contains tool calls; choose a tool profile or start a new text-only session"
        );
    }
    let mut v = json!({"model":model,"stream":true});
    if protocol == Protocol::Responses {
        v["max_output_tokens"] = json!(limit);
        v["store"] = json!(false);
    } else {
        v["max_tokens"] = json!(limit);
    }
    if !text_only {
        let tools: Vec<_>=r.tools.iter().map(|t|{
            let f=&t["function"];
            match protocol {
                Protocol::Chat=>t.clone(),
                Protocol::Responses=>json!({"type":"function","name":f["name"],"description":f["description"],"parameters":f["parameters"],"strict":false}),
                Protocol::Messages=>json!({"name":f["name"],"description":f["description"],"input_schema":f["parameters"]}),
            }
        }).collect();
        v["tools"] = json!(tools);
    }
    if protocol == Protocol::Chat {
        v["messages"] = json!(r.messages);
        return Ok(v);
    }
    let responses = protocol == Protocol::Responses;
    let mut system = vec![];
    let mut items: Vec<Value> = vec![];
    for m in r.messages {
        let role = m["role"].as_str().context("missing role")?;
        let text = m["content"].as_str().context("expected text history")?;
        if role == "system" {
            system.push(text);
            continue;
        }
        let mut blocks = vec![];
        match role {
            "tool" => {
                let id = m["tool_call_id"].as_str().context("missing result ID")?;
                if responses {
                    items.push(json!({"type":"function_call_output","call_id":id,"output":text}));
                } else {
                    let error =
                        serde_json::from_str::<Value>(text).is_ok_and(|v| v["status"] == "error");
                    blocks.push(json!({"type":"tool_result","tool_use_id":id,"content":text,"is_error":error}));
                }
            }
            "user" | "assistant" => {
                if !text.is_empty() {
                    if responses {
                        items.push(json!({"role":role,"content":text}));
                    } else {
                        blocks.push(json!({"type":"text","text":text}));
                    }
                }
                if let Some(calls) = m["tool_calls"].as_array() {
                    for call in calls {
                        let f = &call["function"];
                        if responses {
                            items.push(json!({"type":"function_call","call_id":call["id"],"name":f["name"],"arguments":f["arguments"]}));
                        } else {
                            let args: Value=serde_json::from_str(f["arguments"].as_str().context("missing arguments")?)
                                .map_err(|_|anyhow::anyhow!("cannot translate malformed historical arguments; start a new session"))?;
                            ensure!(args.is_object(), "Messages requires object arguments");
                            blocks.push(json!({"type":"tool_use","id":call["id"],"name":f["name"],"input":args}));
                        }
                    }
                }
            }
            _ => bail!("unsupported message role"),
        }
        if !responses {
            let role = if role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            // One user turn must contain all results immediately after tool_use.
            if let Some(last) = items.last_mut()
                && last["role"] == role
            {
                last["content"]
                    .as_array_mut()
                    .context("invalid content")?
                    .extend(blocks);
            } else {
                items.push(json!({"role":role,"content":blocks}));
            }
        }
    }
    if !system.is_empty() {
        v[if responses { "instructions" } else { "system" }] = json!(system.join("\n\n"));
    }
    v[if responses { "input" } else { "messages" }] = Value::Array(items);
    Ok(v)
}

//! Sinter's transport boundary. Only complete replies may reach the tool broker.
mod stream;
#[cfg(test)]
mod tests;
mod wire;
use crate::{
    Exit, execution,
    profile::{Auth, Client, Protocol},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{env, time::Duration};

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub arguments: String,
}
#[derive(Default, Debug)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    pub usage: Option<u64>,
}
impl Reply {
    pub fn message(&self) -> Value {
        let mut v = json!({"role":"assistant","content":self.text});
        if !self.calls.is_empty() {
            v["tool_calls"]=json!(self.calls.iter().map(|c|json!({"type":"function","id":c.id,"function":{"name":c.name,"arguments":c.arguments}})).collect::<Vec<_>>());
        }
        v
    }
}
pub struct Request<'a> {
    pub messages: &'a [Value],
    pub tools: &'a [Value],
    pub turn: u32,
    pub round: u32,
}
pub trait Provider {
    fn label(&self) -> String;
    fn text_only(&self) -> bool {
        false
    }
    fn check_prompt(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn respond(&self, req: Request<'_>, emit: &mut dyn FnMut(&str)) -> Result<Reply>;
}

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Demo {
    Read,
    Code,
    Cad,
}
impl Provider for Demo {
    fn label(&self) -> String {
        format!("scripted demo / {self:?}")
    }
    fn respond(&self, r: Request<'_>, emit: &mut dyn FnMut(&str)) -> Result<Reply> {
        let prior: Vec<Value> = r
            .messages
            .iter()
            .filter(|v| v["role"] == "tool")
            .filter_map(|v| serde_json::from_str(v["content"].as_str()?).ok())
            .collect();
        let last = prior.last().unwrap_or(&Value::Null);
        let find = |name: &str| {
            prior
                .iter()
                .rev()
                .find(|v| v["capability"] == name)
                .map(|v| &v["result"])
                .unwrap_or(&Value::Null)
        };
        let invoke =
            |name: &str, args: Value| ("invoke", json!({"id":name,"version":1,"args":args}));
        let mut reply = Reply::default();
        let op = match (self, r.round) {
            (Self::Read, 0) if find("file.read").is_null() => Some(invoke(
                "file.read",
                json!({"path":".sinter/CONTEXT.md","end":3}),
            )),
            (Self::Code, 0) => Some(invoke("file.read", json!({"path":"src/answer"}))),
            (Self::Code, 1) => Some(invoke("check.verify", json!({}))),
            (Self::Code, 2) if last["result"]["outcome"] == "failed" => Some(invoke(
                "file.patch",
                json!({"path":"src/answer","sha256":find("file.read")["sha256"],"before":"41","after":"42"}),
            )),
            (Self::Code, 3) if last["status"] == "ok" => Some(invoke("check.verify", json!({}))),
            (Self::Cad, 0) => Some(("search", json!({"query":"plate"}))),
            (Self::Cad, 1) => Some(("describe", json!({"id":"cad.plate"}))),
            (Self::Cad, 2) => Some(invoke("cad.plate", json!({"bore_mm":5.0}))),
            (Self::Cad, 3) if last["result"]["valid"] == false => {
                Some(invoke("cad.plate", json!({"bore_mm":6.0})))
            }
            _ => None,
        };
        if let Some((name, args)) = op {
            reply.calls.push(Call {
                id: format!("demo_{}_{}", r.turn, r.round),
                name: name.into(),
                arguments: args.to_string(),
            });
        } else {
            reply.text = match self {
                _ if last["status"] != "ok" => {
                    format!("Operation not completed: {}", last["error"])
                }
                Self::Read => format!(
                    "{} read from {}: {}",
                    if r.turn == 1 { "Current" } else { "Previous" },
                    find("file.read")["path"].as_str().unwrap_or_default(),
                    find("file.read")["text"].as_str().unwrap_or_default()
                ),
                Self::Code => format!(
                    "Observed check outcome: {}. Inspect the diff before approval.",
                    last["result"]["outcome"].as_str().unwrap_or("unavailable")
                ),
                Self::Cad => format!(
                    "Revision {} · STEP bounds {} mm · {} solid · {} mesh facets · validation {}",
                    last["result"]["id"].as_str().unwrap_or_default(),
                    last["result"]["measured"]["size"],
                    last["result"]["measured"]["solids"],
                    last["result"]["measured"]["facets"],
                    last["result"]["valid"]
                ),
            };
            for chunk in reply.text.split_inclusive(' ') {
                emit(chunk)
            }
        }
        Ok(reply)
    }
}

// A checked profile cannot make requests. Only exact consent constructs this type.
pub struct Connected {
    client: Client,
    key: String,
}

impl Client {
    pub fn grant(&self, send: Option<&str>) -> Result<Connected> {
        if send != Some(self.target.endpoint.as_str()) {
            return Err(anyhow::anyhow!("no transmission: inspect /model or models check, then /connect EXACT_URL or --send-to EXACT_URL")).context(Exit::Unsupported);
        }
        let key = match &self.target.key_env {
            None => String::new(),
            Some(name) => match env::var(name) {
                Ok(key) if !key.is_empty() => key,
                Err(env::VarError::NotPresent) if self.name == "env" => String::new(),
                Ok(_) if self.name == "env" => String::new(),
                _ => bail!("missing or invalid {name}; use a trusted credential launcher"),
            },
        };
        if !key.is_empty() {
            ensure!(
                key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic()),
                "invalid provider credential"
            );
        }
        Ok(Connected {
            client: self.clone(),
            key,
        })
    }
}

impl Provider for Connected {
    fn text_only(&self) -> bool {
        self.client.text_only
    }
    fn check_prompt(&self, prompt: &str) -> Result<()> {
        ensure!(
            self.key.is_empty() || !prompt.contains(&self.key),
            "credential in input; do not enter secrets in chat"
        );
        Ok(())
    }
    fn label(&self) -> String {
        let c = &self.client;
        format!("{} / {} / {}", c.name, c.model, c.target.endpoint)
    }
    fn respond(&self, r: Request<'_>, emit: &mut dyn FnMut(&str)) -> Result<Reply> {
        self.send(r, emit, 2048)
    }
}

pub fn probe(mut client: Connected) -> Result<Value> {
    client.client.text_only = true;
    execution::listen()?;
    let reply = client.send(
        Request {
            messages: &[json!({"role":"user","content":"Reply with OK."})],
            tools: &[],
            turn: 1,
            round: 0,
        },
        &mut |_| {},
        64,
    )?;
    Ok(
        json!({"provider":client.label(),"requests":1,"text_stream_completed":true,"tools_checked":false,"observed_tokens":reply.usage}),
    )
}

impl Connected {
    fn send(&self, r: Request<'_>, emit: &mut dyn FnMut(&str), limit: u32) -> Result<Reply> {
        let c = &self.client;
        let body = wire::body(c.target.protocol, &c.model, &r, c.text_only, limit)?;
        let bytes = serde_json::to_vec(&body)?;
        ensure!(
            bytes.len() <= 96 << 10,
            "model request exceeds 96 KiB; start a shorter task"
        );
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        let mut request = agent
            .post(&c.target.endpoint)
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream");
        if c.target.protocol == Protocol::Messages {
            request = request.header("anthropic-version", "2023-06-01");
        }
        let key = &self.key;
        if !key.is_empty() {
            ensure!(
                !bytes.windows(key.len()).any(|w| w == key.as_bytes()),
                "credential in request body; transmission refused"
            );
            request = match c.target.auth {
                Auth::Bearer => request.header("Authorization", format!("Bearer {key}")),
                Auth::XApiKey => request.header("x-api-key", key.as_str()),
                Auth::None => bail!("invalid keyless configuration"),
            };
        }
        ensure!(!execution::interrupted(), "cancelled");
        let mut response = request
            .send(bytes.as_slice())
            .map_err(|_| anyhow::anyhow!("provider connection, TLS or timeout error; no retry"))?;
        let code = response.status().as_u16();
        let hint = match code {
            200 => "",
            300..=399 => "redirect refused; configure the final endpoint",
            401 | 403 => "check the selected service credential and permissions",
            404 => "check endpoint and model ID",
            429 => "rate or quota limit",
            500..=599 => "service unavailable",
            _ => "check model and protocol support",
        };
        ensure!(code == 200, "provider HTTP {code}: {hint}; no retry");
        let reply = stream::decode(
            c.target.protocol,
            response.body_mut().as_reader(),
            emit,
            key,
        )?;
        ensure!(
            !c.text_only || reply.calls.is_empty(),
            "unexpected tools in text-only mode"
        );
        Ok(reply)
    }
}

#[cfg(test)]
fn decode(reader: impl std::io::Read, emit: &mut dyn FnMut(&str), secret: &str) -> Result<Reply> {
    stream::decode(Protocol::Chat, reader, emit, secret)
}

#[cfg(test)]
mod chat_tests {
    use super::*;
    fn frame(delta: Value, finish: Value) -> String {
        format!(
            "data: {}\n\n",
            json!({"choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
        )
    }
    #[test]
    fn fragmented() {
        let mut stream = frame(
            json!({"tool_calls":[{"index":0,"type":"function","id":"one","function":{"name":"inv","arguments":"{"}}]}),
            Value::Null,
        );
        stream += &frame(
            json!({"tool_calls":[{"index":0,"function":{"name":"oke","arguments":"}"}}]}),
            json!("tool_calls"),
        );
        assert!(decode(stream.as_bytes(), &mut |_| {}, "").is_err());
        stream += "data: [DONE]\n\n";
        let reply = decode(stream.as_bytes(), &mut |_| {}, "").unwrap();
        assert_eq!(reply.calls[0].name, "invoke");
        assert_eq!(
            reply.message()["tool_calls"][0]["function"]["arguments"],
            "{}"
        );
    }
    #[test]
    fn reject_corrupt_and_late_events() {
        let done = frame(json!({"content":"a"}), json!("stop"));
        for data in [
            "data: nonsense\n\n".to_owned(),
            done.clone() + &done,
            frame(
                json!({"tool_calls":[{"index":0,"function":{"arguments":"{}"}}]}),
                json!("tool_calls"),
            ),
            frame(json!({}), json!("length")),
            frame(json!({}), json!("tool_calls")),
            frame(json!({"content":"x".repeat(32769)}), json!("stop")),
        ] {
            assert!(decode((data + "data: [DONE]\n\n").as_bytes(), &mut |_| {}, "").is_err())
        }
        assert!(decode((done + "data: [DONE]\n\n").as_bytes(), &mut |_| {}, "a").is_err());
    }
}

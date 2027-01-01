//! Observation only: never forward Pi tool requests to the broker.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
pub fn translate(input: impl Read) -> Result<Value> {
    let mut events = vec![];
    let mut settled = false;
    let mut total = 0;
    for line in BufReader::new(input.take((1 << 20) + 1)).split(b'\n') {
        let line = line?;
        total += line.len() + 1;
        ensure!(
            total <= 1 << 20 && events.len() < 1024,
            "Pi event budget exceeded"
        );
        let v: Value = serde_json::from_slice(&line).context("invalid JSONL")?;
        let kind = v["type"].as_str().context("missing event type")?;
        if events.is_empty() {
            ensure!(
                kind == "session" && v["version"] == 3,
                "expected Pi JSON session v3"
            )
        }
        let out = match kind {
            "session" => {
                ensure!(events.is_empty(), "duplicate Pi session");
                json!({"kind":"opened"})
            }
            "agent_start" => {
                settled = false;
                json!({"kind":"started"})
            }
            "message_update" if v["assistantMessageEvent"]["type"] == "text_delta" => {
                let text = v["assistantMessageEvent"]["delta"]
                    .as_str()
                    .context("missing text delta")?;
                json!({"kind":"delta","text":crate::execution::scrub(text)})
            }
            "tool_execution_start" | "tool_execution_end" => {
                json!({"kind":"external_tool","phase":kind,"mediated":false})
            }
            "agent_end" => json!({"kind":"ended","will_retry":v["willRetry"].as_bool()}),
            "agent_settled" => {
                settled = true;
                json!({"kind":"settled"})
            }
            _ => continue,
        };
        events.push(out)
    }
    ensure!(!events.is_empty(), "empty Pi stream");
    Ok(json!({"schema_version":1,"origin":"untrusted Pi JSONL","settled":settled,"events":events}))
}
pub fn stdin() -> Result<Value> {
    use std::{io::IsTerminal, sync::mpsc, time::Duration};
    ensure!(
        !std::io::stdin().is_terminal(),
        "pipe a finite Pi JSON event capture"
    );
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(translate(std::io::stdin()));
    });
    rx.recv_timeout(Duration::from_secs(15))
        .context("Pi input timed out")?
}

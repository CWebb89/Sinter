//! Adapters return requests, never authorization, command status or a verification flag.
use crate::{
    Exit,
    contract::{Scope, digest},
    workspace::{LIMIT, checked, read},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub enum Kind {
    Manual,
    Mock,
    Pi,
    Yoagent,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    path: String,
    expected_sha256: Option<String>,
    text: String,
}
pub trait Adapter {
    fn request(&self, packet: &Value) -> Result<Option<Edit>>;
}
impl Adapter for Kind {
    fn request(&self, packet: &Value) -> Result<Option<Edit>> {
        match self {
            Self::Manual => Ok(None),
            Self::Mock => {
                let mut bytes = vec![];
                use std::io::IsTerminal;
                ensure!(
                    !std::io::stdin().is_terminal(),
                    "pipe one JSON request on stdin"
                );
                let (send, recv) = std::sync::mpsc::sync_channel(1);
                std::thread::spawn(move || {
                    let result = std::io::stdin().take(LIMIT + 1).read_to_end(&mut bytes);
                    let _ = send.send(result.map(|_| bytes));
                });
                let bytes = recv
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .context("mock stdin timeout")??;
                ensure!(bytes.len() <= LIMIT as usize, "mock request too large");
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    handoff_sha256: String,
                    edit: Edit,
                }
                let req: Request =
                    serde_json::from_slice(&bytes).context("invalid mock input on stdin")?;
                ensure!(
                    req.handoff_sha256 == packet["handoff_sha256"],
                    "stale handoff"
                );
                Ok(Some(req.edit))
            }
            _ => Err(anyhow::anyhow!(
                "managed provider disabled; use manual handoff, no provider was contacted"
            ))
            .context(Exit::Unsupported),
        }
    }
}
pub fn mediate(tree: &Path, scope: &Scope, edit: Edit) -> Result<Value> {
    ensure!(
        scope.allows(&edit.path),
        "denied edit outside approved scope"
    );
    let dest = checked(tree, &edit.path)?;
    let parent = dest.parent().context("missing edit parent")?;
    let mut new = NamedTempFile::new_in(parent)?;
    new.write_all(edit.text.as_bytes())?;
    if let Some(expected) = edit.expected_sha256 {
        ensure!(digest(read(&dest, 16 << 20)?) == expected, "stale edit");
        new.as_file()
            .set_permissions(dest.metadata()?.permissions())?;
        new.as_file().sync_all()?;
        new.persist(&dest)?;
    } else {
        new.as_file().sync_all()?;
        new.persist_noclobber(&dest)?;
    }
    fs::File::open(parent)?.sync_all()?;
    Ok(json!({"edited":edit.path,"sha256":digest(edit.text)}))
}

use crate::{Exit, contract::digest, workspace::*};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde_json::{Value, json};
use std::{fs, path::Path};

#[derive(Subcommand)]
pub enum Action {
    /// Build an ephemeral manifest with source freshness.
    #[command(alias = "index")]
    List,
    Validate,
    /// Read one workspace-relative Markdown document.
    Show {
        path: String,
    },
    /// Emit only selected Markdown (paths relative to .sinter).
    Export {
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Record an unreviewed local proposal with a source digest.
    Propose {
        id: String,
        #[arg(long)]
        source: String,
        #[arg(long)]
        text: String,
    },
    /// Inspect an unreviewed proposal and its promotion token.
    Proposal {
        id: String,
    },
    /// Publish a reviewed proposal as a new context note.
    Accept {
        id: String,
        #[arg(long)]
        approve: String,
    },
}
#[derive(Subcommand)]
pub enum Objective {
    New {
        id: String,
        #[arg(long)]
        text: String,
    },
    List,
}
fn source(root: &Path, path: &str) -> Result<String> {
    relative(path)?;
    ensure!(
        !Path::new(path).starts_with(".sinter"),
        "cite a project source file"
    );
    Ok(digest(read(&checked(root, path)?, 16 << 20)?))
}
fn refs(root: &Path, body: &str) -> Result<Vec<Value>> {
    ensure!(
        body.lines().filter(|l| l.starts_with("Source: ")).count() <= 32,
        "limit source citations to 32 per document"
    );
    Ok(body
        .lines()
        .filter_map(|l| l.strip_prefix("Source: "))
        .map(|line| {
            let (path, expected) = line.rsplit_once(" sha256:").unwrap_or((line, ""));
            let state = match source(root, path) {
                Err(_) => "unresolved",
                Ok(_) if expected.is_empty() => "unversioned",
                Ok(actual) if expected == actual => "matches",
                Ok(_) => "changed",
            };
            json!({"path":path,"state":state})
        })
        .collect())
}
fn stale(v: &Value) -> bool {
    matches!(v["state"].as_str(), Some("changed" | "unresolved"))
}
fn document(root: &Path, path: &str) -> Result<String> {
    relative(path)?;
    ensure!(
        path == "CONTEXT.md"
            || (path.ends_with(".md")
                && matches!(
                    path.split('/').next(),
                    Some(
                        "context"
                            | "decisions"
                            | "objectives"
                            | "contracts"
                            | "verification"
                            | "checkpoints"
                    )
                )),
        "not portable Markdown"
    );
    string(&checked(root, &format!(".sinter/{path}"))?)
}
pub fn index(root: &Path) -> Result<Vec<Value>> {
    let base = checked(root, ".sinter")?;
    let mut stack = vec![base.clone()];
    let mut docs = vec![];
    let mut bytes = 0;
    let mut count = 0;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let p = entry.path();
            let path = p
                .strip_prefix(&base)?
                .to_str()
                .context("non-UTF8 context path")?;
            if path == "runtime" {
                continue;
            }
            count += 1;
            ensure!(count <= 1024, "too many context entries");
            relative(path)?;
            if entry.file_type()?.is_dir() {
                stack.push(p);
                continue;
            }
            if !path.ends_with(".md") {
                continue;
            }
            let body = document(root, path)?;
            bytes += body.len();
            ensure!(bytes <= 4 << 20, "context exceeds 4 MiB");
            let sources = refs(root, &body)?;
            let provenance = if body.starts_with("<!-- sinter: reviewed proposal -->") {
                "reviewed label"
            } else {
                "workspace (authorship unknown)"
            };
            docs.push(json!({"path":path,"description":body.lines().next().unwrap_or("").chars().take(120).collect::<String>(),
                "sha256":digest(&body),"bytes":body.len(),"provenance":provenance,"sources":sources,"stale":sources.iter().any(stale)}));
        }
    }
    docs.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(docs)
}
pub fn objective(root: &Path, action: Objective) -> Result<Value> {
    match action {
        Objective::New { id: name, text } => {
            id(&name)?;
            ensure!(
                name != "CONTEXT" && !text.trim().is_empty() && text.len() < LIMIT as usize,
                "invalid objective"
            );
            let path = format!(".sinter/objectives/{name}.md");
            create(&checked(root, &path)?, text)?;
            Ok(json!({"created":path}))
        }
        Objective::List => Ok(json!(
            index(root)?
                .into_iter()
                .filter(|d| d["path"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("objectives/") && s != "objectives/CONTEXT.md"))
                .collect::<Vec<_>>()
        )),
    }
}
pub fn dispatch(root: &Path, action: Action) -> Result<(Value, u8)> {
    let mut code = 0;
    let data = match action {
        Action::List | Action::Validate => {
            let docs = index(root)?;
            if matches!(action, Action::Validate) && docs.iter().any(|v| v["stale"] == true) {
                code = Exit::Failed as u8
            }
            json!({"schema_version":1,"documents":docs})
        }
        Action::Show { path } => json!({"path":path,"text":document(root,&path)?}),
        Action::Export { paths } => {
            let mut docs = vec![];
            let mut bytes = 0;
            for path in paths {
                let body = document(root, &path)?;
                bytes += body.len();
                ensure!(
                    bytes <= LIMIT as usize && docs.len() < 64,
                    "selection exceeds 64 documents or 256 KiB"
                );
                docs.push(json!({"path":path,"sha256":digest(&body),"text":body}))
            }
            json!({"schema_version":1,"documents":docs,"bytes":bytes})
        }
        Action::Propose {
            id: name,
            source: path,
            text,
        } => {
            id(&name)?;
            let body = format!("{text}\n\nSource: {path} sha256:{}\n", source(root, &path)?);
            ensure!(body.len() < 65536, "proposal too large");
            create(
                &checked(root, &format!("{RUNTIME}/proposal-{name}.md"))?,
                &body,
            )?;
            json!({"unreviewed":name,"sha256":digest(body)})
        }
        Action::Proposal { id: ref name } | Action::Accept { id: ref name, .. } => {
            id(name)?;
            let body = string(&checked(root, &format!("{RUNTIME}/proposal-{name}.md"))?)?;
            let sources = refs(root, &body)?;
            let token = digest(&body);
            if let Action::Accept { ref approve, .. } = action {
                ensure!(
                    *approve == token
                        && !sources.is_empty()
                        && sources.iter().all(|s| s["state"] == "matches"),
                    "approval mismatch or stale sources"
                );
                create(
                    &checked(root, &format!(".sinter/context/{name}.md"))?,
                    format!("<!-- sinter: reviewed proposal -->\n{body}"),
                )?;
                json!({"accepted":name})
            } else {
                json!({"proposal":body,"sources":sources,"approve":token})
            }
        }
    };
    Ok((data, code))
}

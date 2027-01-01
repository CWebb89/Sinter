//! Three model-visible functions; versioned, narrow operations behind them.
use crate::{
    contract::digest,
    model::Call,
    workspace::{LIMIT, checked, read, relative},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{os::unix::fs::MetadataExt, path::Path};

#[derive(clap::Subcommand)]
pub enum Tools {
    List,
    Schema,
    Search { query: String },
    Describe { id: String },
}
pub fn gateway() -> Vec<Value> {
    [("search","Search operations by intent or domain",json!({"query":{"type":"string"}})),
     ("describe","Get exact schema before invoking",json!({"id":{"type":"string"}})),
     ("invoke","Perform a described operation; args must match its schema",json!({"id":{"type":"string"},"version":{"type":"integer","enum":[1]},"args":{"type":"object"}}))]
        .into_iter().map(|(name,desc,fields)|json!({"type":"function","function":{"name":name,"description":desc,"parameters":object(fields,&[])}})).collect()
}
fn object(fields: Value, optional: &[&str]) -> Value {
    let required: Vec<_> = fields
        .as_object()
        .into_iter()
        .flat_map(|o| o.keys())
        .filter(|k| !optional.contains(&k.as_str()))
        .collect();
    json!({"type":"object","properties":fields,"required":required,"additionalProperties":false})
}
fn validate(value: &Value, schema: &Value) -> Result<()> {
    if let Some(allowed) = schema["enum"].as_array() {
        ensure!(allowed.contains(value), "unsupported version or value")
    }
    match schema["type"].as_str() {
        Some("string") => ensure!(
            value.as_str().is_some_and(|s| s.len() <= 32768),
            "expected bounded string"
        ),
        Some("integer") => ensure!(
            value.as_u64().is_some_and(|n| n <= 1_000_000),
            "expected nonnegative bounded integer"
        ),
        Some("number") => ensure!(
            value.as_f64().is_some_and(f64::is_finite),
            "expected finite number"
        ),
        Some("object") => {
            let map = value.as_object().context("expected argument object")?;
            if let Some(fields) = schema["properties"].as_object() {
                for name in schema["required"].as_array().context("schema")? {
                    ensure!(
                        map.contains_key(name.as_str().context("field")?),
                        "missing {name}"
                    )
                }
                for (name, v) in map {
                    validate(v, fields.get(name).context("unknown field")?)
                        .with_context(|| format!("field {name}"))?
                }
            }
        }
        _ => bail!("invalid schema"),
    }
    Ok(())
}

pub struct Broker<'a> {
    pub root: &'a Path,
    pub grant: Option<&'a crate::run::Grant>,
    pub session: Option<&'a Path>,
    pub plate: Option<&'a crate::artifact::Plate>,
}
impl<'a> Broker<'a> {
    pub fn inspect(root: &'a Path) -> Self {
        Self {
            root,
            grant: None,
            session: None,
            plate: None,
        }
    }
    fn tree(&self) -> &Path {
        self.grant.map(|g| g.tree.as_path()).unwrap_or(self.root)
    }
    fn registry(&self) -> Vec<Value> {
        let string = json!({"type":"string"});
        let int = json!({"type":"integer"});
        let op = |id: &str,
                  description: &str,
                  effect: &str,
                  fields: Value,
                  optional: &[&str],
                  example: Value| {
            json!({"id":id,"version":1,"description":description,"effect":effect,"input":object(fields,optional),
            "result":"bounded JSON object","availability":if id=="cad.plate"&&!crate::artifact::installed(){"FreeCAD unavailable"}else if id=="cad.plate"&&self.plate.is_none(){"requires --plate"}else if self.grant.is_none()&&matches!(effect,"edit"|"check"|"diff"){"needs transaction"}else{"available"},"producer":"sinter/v1","network":false,
            "scope":"selected project or staged source; no host shell","requires":match effect{"check"=>"approved frozen contract + bubblewrap","edit"=>"scoped transaction","artifact"=>"FreeCAD 26 + bubblewrap + requirements",_=>"authorized workspace"},
            "limits":{"result_bytes":12288,"turn_calls":24},"idempotent":matches!(effect,"read"|"diff"),
            "execution":"serial, no automatic retry","example":example})
        };
        vec![
            op(
                "cad.plate",
                "Generate editable spacer plate STEP STL SVG, validate bore against operator requirements",
                "artifact",
                json!({"bore_mm":{"type":"number"}}),
                &[],
                json!({"bore_mm":6.0}),
            ),
            op(
                "artifact.list",
                "List session artifact revisions",
                "read",
                json!({}),
                &[],
                json!({}),
            ),
            op(
                "artifact.inspect",
                "Rehash and inspect a session artifact by ID",
                "read",
                json!({"id":string}),
                &[],
                json!({"id":"a-001"}),
            ),
            op(
                "file.register",
                "Capture an immutable text artifact from a staged source file",
                "edit",
                json!({"path":string}),
                &[],
                json!({"path":"src/lib.rs"}),
            ),
            op(
                "check.run",
                "Run a single approved isolated check by ID for diagnosis; not verification",
                "check",
                json!({"id":string}),
                &[],
                json!({"id":"regression"}),
            ),
            op(
                "artifact.compare",
                "Compare measured dimensions and bore of two immutable plate revisions",
                "read",
                json!({"base":string,"candidate":string}),
                &[],
                json!({"base":"a-001","candidate":"a-002"}),
            ),
            op(
                "project.info",
                "Inspect public source metadata, bytes and sha256",
                "read",
                json!({"path":string}),
                &[],
                json!({"path":"Cargo.toml"}),
            ),
            op(
                "git.status",
                "Read primary Git tracked and unstaged status or staged run changes",
                "read",
                json!({}),
                &[],
                json!({}),
            ),
            op(
                "context.propose",
                "Propose local knowledge citing a source path; promotion requires operator review",
                "edit",
                json!({"id":string,"path":string,"text":string}),
                &[],
                json!({"id":"note","path":"src/lib.rs","text":"Proposed relationship"}),
            ),
            op(
                "file.list",
                "List approved source paths by prefix",
                "read",
                json!({"prefix":string}),
                &["prefix"],
                json!({}),
            ),
            op(
                "file.search",
                "Literal text search with line numbers (not semantic)",
                "read",
                json!({"query":string,"prefix":string}),
                &["prefix"],
                json!({"query":"fn main"}),
            ),
            op(
                "file.write",
                "Create file or replace with expected_sha256",
                "edit",
                json!({"path":string,"text":string,"expected_sha256":string}),
                &["expected_sha256"],
                json!({"path":"src/new.rs","text":"// new"}),
            ),
            op(
                "file.patch",
                "Replace one unique literal span with digest precondition",
                "edit",
                json!({"path":string,"sha256":string,"before":string,"after":string}),
                &[],
                json!({"path":"src/lib.rs","sha256":"...","before":"old","after":"new"}),
            ),
            op(
                "check.verify",
                "Run approved frozen build or test gates, inspect real evidence",
                "check",
                json!({}),
                &[],
                json!({}),
            ),
            op(
                "git.diff",
                "View changed files and bounded staging patch",
                "diff",
                json!({}),
                &[],
                json!({}),
            ),
            op(
                "task.status",
                "Inspect effective scope and available operations",
                "read",
                json!({}),
                &[],
                json!({}),
            ),
            op(
                "file.read",
                "Read UTF-8 source lines or portable context, SHA256 of entire file",
                "read",
                json!({"path":string,"start":int,"end":int}),
                &["start", "end"],
                json!({"path":".sinter/CONTEXT.md"}),
            ),
        ]
    }
    pub fn tools(&self, action: Tools) -> Result<Value> {
        let query = match action {
            Tools::Schema => return Ok(json!({"gateway":gateway(),"operations":self.registry()})),
            Tools::Describe { id } => {
                return self
                    .registry()
                    .into_iter()
                    .find(|v| v["id"] == id)
                    .context("unknown capability; use search");
            }
            Tools::Search { query } => query.to_lowercase(),
            Tools::List => String::new(),
        };
        let mut results = vec![];
        for v in self.registry() {
            let s = format!("{} {} {}", v["id"], v["description"], v["effect"]).to_lowercase();
            if query.is_empty() || query.split_whitespace().any(|q| s.contains(q)) {
                results.push(json!({"id":v["id"],"description":v["description"],"effect":v["effect"],"availability":v["availability"],"version":1}))
            }
        }
        if !query.is_empty() {
            results.sort_by_key(|v| {
                let id = v["id"].as_str().unwrap_or_default();
                if id == query {
                    0
                } else if id.split('.').any(|part| part == query) {
                    1
                } else {
                    2
                }
            })
        }
        Ok(json!({"matches":results}))
    }
    pub fn invoke(&self, c: &Call) -> Result<Value> {
        ensure!(c.arguments.len() <= 32768, "oversize arguments");
        ensure!(
            self.tree().symlink_metadata()?.is_dir(),
            "invalid source root"
        );
        let gate = gateway()
            .into_iter()
            .find(|v| v["function"]["name"] == c.name)
            .context("unknown tool; use search, describe or invoke")?;
        let v: Value = serde_json::from_str(&c.arguments).context("invalid argument JSON")?;
        validate(&v, &gate["function"]["parameters"])?;
        let name = v["id"].as_str().unwrap_or_default();
        if c.name == "search" {
            return self.tools(Tools::Search {
                query: v["query"].as_str().unwrap_or_default().to_string(),
            });
        }
        let desc = self.tools(Tools::Describe { id: name.into() })?;
        if c.name == "describe" {
            return Ok(desc);
        }
        let a = &v["args"];
        validate(a, &desc["input"])?;
        ensure!(
            desc["availability"] == "available",
            "{}; inspect task.status or ask the operator",
            desc["availability"]
        );
        let path = a["path"].as_str().unwrap_or_default();
        match name {
            "cad.plate" => crate::artifact::generate(
                self.session.context("no session")?,
                &c.id,
                self.plate.context("missing requirements")?,
                a["bore_mm"].as_f64().context("missing bore")?,
            ),
            "artifact.inspect" => crate::artifact::inspect(
                self.session.context("no session")?,
                a["id"].as_str().context("missing artifact")?,
            ),
            "artifact.list" => {
                Ok(json!({"ids":crate::artifact::list(self.session.context("no session")?)?}))
            }
            "file.register" => crate::artifact::register(
                self.session.context("no session")?,
                &c.id,
                path,
                &self.text(path)?,
            ),
            "task.status" => Ok(
                json!({"run":self.grant.map(|g|&g.id),"scope":self.grant.map(|g|&g.scope),"checks":self.grant.map(|g|&g.checks),"tools":self.tools(Tools::List)?}),
            ),
            "artifact.compare" => {
                let inspect = |k: &str| {
                    crate::artifact::inspect(
                        self.session.context("no session")?,
                        a[k].as_str().context("artifact ID")?,
                    )
                };
                let base = inspect("base")?;
                let new = inspect("candidate")?;
                let bore = |v: &Value| v["measured"]["bore"].as_f64().context("not a plate");
                Ok(
                    json!({"base":base["measured"],"candidate":new["measured"],"bore_change_mm":bore(&new)?-bore(&base)?,"valid":new["valid"]}),
                )
            }
            "check.run" => crate::run::diagnose(
                self.root,
                self.grant.context("no transaction")?,
                a["id"].as_str().context("check ID")?,
            ),
            "project.info" => {
                let text = self.text(path)?;
                Ok(
                    json!({"path":path,"bytes":text.len(),"lines":text.lines().count(),"sha256":digest(text)}),
                )
            }
            "git.status" => {
                if let Some(g) = self.grant {
                    let (v, _) = crate::run::dispatch(
                        self.root,
                        crate::run::Action::Diff { id: g.id.clone() },
                    )?;
                    return Ok(json!({"changed":v["changed"],"patch_sha256":v["patch_sha256"]}));
                }
                ensure!(
                    self.root.join(".git").symlink_metadata()?.is_dir(),
                    "Git primary required"
                );
                crate::source::validate_admin(self.root)?;
                let bytes = crate::source::git(
                    self.root,
                    &[
                        "status",
                        "--porcelain=v1",
                        "--untracked-files=no",
                        "--ignore-submodules=all",
                    ],
                    &[],
                    false,
                )?;
                Ok(
                    json!({"tracked_status":String::from_utf8(bytes)?.chars().take(4096).collect::<String>()}),
                )
            }
            "context.propose" => {
                let name = a["id"].as_str().context("proposal ID")?;
                crate::workspace::id(name)?;
                let body = format!(
                    "{}\n\nRun: {}\nSource: {} sha256:{}\n",
                    a["text"].as_str().context("text")?,
                    self.grant.context("transaction")?.id,
                    path,
                    digest(self.text(path)?)
                );
                crate::workspace::create(
                    &checked(self.root, &format!(".sinter/runtime/proposal-{name}.md"))?,
                    &body,
                )?;
                Ok(json!({"unreviewed":name}))
            }
            "file.list" | "file.search" => {
                let prefix = a["prefix"].as_str().unwrap_or("");
                let query = a["query"].as_str().unwrap_or("");
                let mut hits = vec![];
                let mut bytes = 0;
                let names = self.files()?;
                for p in names.iter().filter(|p| p.starts_with(prefix)) {
                    if name == "file.list" {
                        hits.push(json!(p))
                    } else if let Ok(text) = self.read_text(p) {
                        bytes += text.len();
                        for (n, line) in text
                            .lines()
                            .enumerate()
                            .filter(|(_, s)| s.contains(query))
                            .take(5)
                        {
                            hits.push(json!({"path":p,"line":n+1,"text":crate::execution::scrub(line).chars().take(120).collect::<String>()}))
                        }
                    }
                    if hits.len() >= 32 || bytes >= 8 << 20 {
                        break;
                    }
                }
                Ok(json!({"hits":hits,"bounded":hits.len()>=32||bytes>=8<<20}))
            }
            "file.write" | "file.patch" => {
                self.allowed(path, true)?;
                let edit = if name == "file.patch" {
                    let text = self.text(path)?;
                    let before = a["before"].as_str().unwrap_or_default();
                    ensure!(
                        !before.is_empty() && text.matches(before).count() == 1,
                        "patch context not unique"
                    );
                    json!({"path":path,"expected_sha256":a["sha256"],"text":text.replacen(before,a["after"].as_str().unwrap_or_default(),1)})
                } else {
                    a.clone()
                };
                crate::run::native_edit(
                    self.root,
                    self.grant.context("no transaction")?,
                    serde_json::from_value(edit)?,
                )
            }
            "check.verify" => {
                let e = crate::run::native_check(self.root, self.grant.context("no transaction")?)?;
                Ok(
                    json!({"outcome":e["outcome"],"records":e["records"],"attempt":e["attempt"],"changed":e["changed"],"violations":e["violations"]}),
                )
            }
            "git.diff" => {
                let (v, _) = crate::run::dispatch(
                    self.root,
                    crate::run::Action::Diff {
                        id: self.grant.context("no transaction")?.id.clone(),
                    },
                )?;
                Ok(
                    json!({"changed":v["changed"],"patch":v["patch"].as_str().unwrap_or_default().chars().take(6000).collect::<String>()}),
                )
            }
            "file.read" => {
                let text = self.text(path)?;
                let first = a["start"].as_u64().unwrap_or(1) as usize;
                let last = a["end"].as_u64().unwrap_or(first as u64 + 79) as usize;
                ensure!(
                    first > 0 && last >= first && last - first < 200,
                    "choose 1–200 lines"
                );
                let lines = text
                    .lines()
                    .skip(first - 1)
                    .take(last - first + 1)
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(
                    json!({"path":path,"sha256":digest(&text),"start":first,"end":last,"text":crate::execution::scrub(&lines).chars().take(6000).collect::<String>(),"truncated":lines.chars().count()>6000}),
                )
            }
            _ => bail!("unknown operation"),
        }
    }
    fn files(&self) -> Result<Vec<String>> {
        if self.grant.is_none() && self.root.join(".git").symlink_metadata().is_ok() {
            ensure!(
                self.root.join(".git").symlink_metadata()?.is_dir(),
                "primary Git root required"
            );
            let list = crate::source::git(self.root, &["ls-files", "-z"], &[], false)?;
            return Ok(String::from_utf8(list)?
                .split_terminator('\0')
                .filter(|p| self.allowed(p, false).is_ok())
                .map(str::to_string)
                .collect());
        }
        let mut todo = vec![self.tree().to_owned()];
        let mut files = vec![];
        let mut entries = 0;
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(dir)? {
                entries += 1;
                ensure!(entries <= 30000, "project entry limit");
                let entry = entry?;
                let p = entry.path();
                let name = p
                    .strip_prefix(self.tree())?
                    .to_str()
                    .context("non UTF-8 path")?;
                if self.allowed(name, false).is_err() {
                    continue;
                }
                if entry.file_type()?.is_dir() {
                    todo.push(p)
                } else if entry.file_type()?.is_file() {
                    files.push(name.to_owned())
                }
            }
        }
        files.sort();
        Ok(files)
    }
    fn allowed(&self, path: &str, write: bool) -> Result<()> {
        relative(path)?;
        let portable = path.strip_prefix(".sinter/").is_some_and(|p| {
            p == "CONTEXT.md"
                || p.ends_with(".md")
                    && matches!(
                        p.split('/').next(),
                        Some(
                            "objectives"
                                | "context"
                                | "verification"
                                | "checkpoints"
                                | "decisions"
                                | "contracts"
                        )
                    )
                    && p.split('/').all(|s| !s.starts_with('.'))
        });
        ensure!(
            portable
                || path.split('/').all(|p| !p.starts_with('.')
                    && !matches!(
                        p,
                        "target"
                            | "node_modules"
                            | "vendor"
                            | "credentials.toml"
                            | "id_rsa"
                            | "id_ed25519"
                    )),
            "private or excluded path"
        );
        ensure!(
            !path.ends_with(".pem")
                && !path.ends_with(".key")
                && !path.ends_with(".p12")
                && !path.ends_with(".env")
                && !path.contains("credentials")
                && !path.ends_with("secrets.toml"),
            "private file"
        );
        if write {
            ensure!(!portable, "protected metadata")
        }
        Ok(())
    }
    fn text(&self, path: &str) -> Result<String> {
        self.allowed(path, false)?;
        if self.grant.is_none()
            && !path.starts_with(".sinter/")
            && self.root.join(".git").symlink_metadata().is_ok()
        {
            ensure!(
                self.files()?.iter().any(|p| p == path),
                "not an approved tracked path"
            )
        }
        self.read_text(path)
    }
    fn read_text(&self, path: &str) -> Result<String> {
        let p = checked(self.tree(), path)?;
        ensure!(p.symlink_metadata()?.nlink() == 1, "hard link denied");
        Ok(String::from_utf8(read(&p, LIMIT)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_boundaries_and_schemas() {
        let d = tempfile::tempdir().unwrap();
        crate::workspace::init(d.path()).unwrap();
        let b = Broker::inspect(d.path());
        std::fs::write(d.path().join("code.rs"), "one\ntwo\n").unwrap();
        std::os::unix::fs::symlink("code.rs", d.path().join("link")).unwrap();
        let invoke = |name: &str, version: u32, args: Value| {
            b.invoke(&Call {
                id: "a".into(),
                name: "invoke".into(),
                arguments: json!({"id":name,"version":version,"args":args}).to_string(),
            })
        };
        for path in [
            "../code.rs",
            "link",
            ".sinter/runtime/schema.json",
            ".env",
            ".git/config",
            "/etc/passwd",
        ] {
            assert!(invoke("file.read", 1, json!({"path":path})).is_err())
        }
        for (name, v, a) in [
            ("unknown", 1, json!({})),
            ("check.verify", 1, json!({})),
            ("file.read", 2, json!({"path":"code.rs"})),
            ("file.read", 1, json!({"path":"code.rs","execute":true})),
            ("file.write", 1, json!({"path":"code.rs","text":"bad"})),
            ("file.read", 1, json!({"path":"code.rs","start":0})),
        ] {
            assert!(invoke(name, v, a).is_err())
        }
        assert_eq!(
            invoke("file.read", 1, json!({"path":"code.rs","start":2})).unwrap()["text"],
            "two"
        );
        assert_eq!(
            invoke("file.search", 1, json!({"query":"two"})).unwrap()["hits"][0]["line"],
            2
        );
        assert_eq!(
            invoke("project.info", 1, json!({"path":"code.rs"})).unwrap()["bytes"],
            8
        );
        for d in b.registry() {
            validate(&d["example"], &d["input"]).unwrap()
        }
    }
}

#[cfg(test)]
mod transaction_tests {
    use super::*;
    #[test]
    fn compare_and_swap() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        crate::workspace::init(p).unwrap();
        std::fs::create_dir(p.join("src")).unwrap();
        std::fs::write(p.join("src/lib.rs"), "old").unwrap();
        for args in [&["init", "--template=", "-q"][..], &["add", "--", "src"]] {
            crate::source::git(p, args, &[], false).unwrap();
        }
        let g = crate::run::native(p, "fix", None, "cargo", None, true).unwrap();
        let b = Broker {
            root: p,
            grant: Some(&g),
            session: Some(t.path()),
            plate: None,
        };
        let call = |id: &str, args: Value| {
            b.invoke(&Call {
                id: "test".into(),
                name: "invoke".into(),
                arguments: json!({"id":id,"version":1,"args":args}).to_string(),
            })
        };
        let patch =
            json!({"path":"src/lib.rs","sha256":digest("old"),"before":"old","after":"new"});
        call("file.patch", patch.clone()).unwrap();
        assert!(call("file.patch", patch).is_err());
        assert!(call("file.write", json!({"path":"src/lib.rs","text":"bad"})).is_err());
        assert!(call("file.write", json!({"path":"tests/check","text":"bad"})).is_err());
        assert_eq!(
            call("git.status", json!({})).unwrap()["changed"][0],
            "src/lib.rs"
        );
        assert!(call("check.run", json!({"id":"fake"})).is_err());
        assert_eq!(
            std::fs::read_to_string(p.join("src/lib.rs")).unwrap(),
            "old"
        );
    }
}

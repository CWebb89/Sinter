use crate::workspace::{checked, id, relative, string};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path};

pub fn digest(b: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(b.as_ref()))
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    schema_version: u32,
    pub id: String,
    pub objective_id: String,
    pub scope: Scope,
    pub checks: Vec<Check>,
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    allowed_paths: Vec<String>,
    protected_paths: Vec<String>,
    allow_dependency_changes: bool,
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
    pub required: bool,
    pub timeout_secs: u64,
}

impl Scope {
    pub fn allows(&self, name: &str) -> bool {
        let p = Path::new(name);
        let dependency = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            matches!(
                n,
                "Cargo.toml"
                    | "package.json"
                    | "requirements.txt"
                    | "pyproject.toml"
                    | "package-lock.json"
                    | "go.mod"
                    | "go.sum"
            ) || n.ends_with(".lock")
        });
        relative(name).is_ok()
            && !p.starts_with(".sinter")
            && !p.components().any(|c| c.as_os_str() == ".gitmodules")
            && (self.allow_dependency_changes || !dependency)
            && self.allowed_paths.iter().any(|a| p.starts_with(a))
            && !self.protected_paths.iter().any(|a| p.starts_with(a))
    }
}

impl Contract {
    pub fn parse(raw: &str) -> Result<Self> {
        let c: Self = toml::from_str(raw)
            .map_err(|e| anyhow::anyhow!("contract at bytes {:?}: {}", e.span(), e.message()))?;
        ensure!(c.schema_version == 1, "unsupported contract schema");
        id(&c.id)?;
        id(&c.objective_id)?;
        ensure!(!c.scope.allowed_paths.is_empty(), "empty scope");
        for p in c.scope.allowed_paths.iter().chain(&c.scope.protected_paths) {
            relative(p)?
        }
        ensure!(
            c.checks.len() <= 32 && c.checks.iter().any(|v| v.required),
            "need 1–32 checks including at least one required check"
        );
        let mut ids = HashSet::new();
        for ch in &c.checks {
            id(&ch.id)?;
            ensure!(ids.insert(&ch.id), "duplicate check id {}", ch.id);
            ensure!(
                (1..=600).contains(&ch.timeout_secs),
                "timeout_secs must be 1..600"
            );
            ensure!(
                ch.program.starts_with(|b: char| b.is_ascii_alphanumeric())
                    && ch
                        .program
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b)),
                "program must be a bare system tool name"
            );
            ensure!(
                ch.args.len() <= 256
                    && ch.args.iter().all(|a| a.len() <= 8192 && !a.contains('\0')),
                "invalid command arguments"
            );
        }
        ensure!(
            c.checks.iter().map(|v| v.timeout_secs).sum::<u64>() <= 1800,
            "total timeout exceeds 1800 seconds"
        );
        Ok(c)
    }
    pub fn load(root: &Path, name: &str) -> Result<(Self, String, String)> {
        id(name)?;
        let raw = string(&checked(root, &format!(".sinter/contracts/{name}.toml"))?)?;
        let c = Self::parse(&raw).context("invalid contract")?;
        ensure!(c.id == name, "contract id mismatch");
        let objective = string(&checked(
            root,
            &format!(".sinter/objectives/{}.md", c.objective_id),
        )?)?;
        ensure!(!objective.trim().is_empty(), "empty objective");
        Ok((c, raw, objective))
    }
}
pub fn approval(raw: &str, objective: &str) -> String {
    digest(format!("sinter-v1:{}:{}", digest(raw), digest(objective)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_and_binding() {
        let s = Scope {
            allowed_paths: vec!["src".into()],
            protected_paths: vec!["src/gate".into()],
            allow_dependency_changes: false,
        };
        assert!(s.allows("src/model.rs"));
        for path in [
            "src2/file",
            "src/../a",
            "src//a",
            "src/.git/config",
            "src/gate/x",
            "src/Cargo.toml",
            "/src/a",
        ] {
            assert!(!s.allows(path))
        }
        assert_ne!(approval("x", "yz"), approval("xy", "z"));
    }
}

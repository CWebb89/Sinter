use crate::Exit;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub const RUNTIME: &str = ".sinter/runtime";
pub const RUNS: &str = ".sinter/runtime/runs";
pub const LIMIT: u64 = 256 * 1024;
const SPACES: [(&str, &str); 6] = [
    (
        "context",
        "Project knowledge\n\nRead the nearest component notes first. Cite source paths and check facts against code. Label proposals; don't promote hypotheses without review.",
    ),
    (
        "objectives",
        "Project objectives\n\nChoose <id>.md by run. Describe behavior and uncertainty, not permissions. Never rewrite a frozen objective.",
    ),
    (
        "verification",
        "Project verification\n\nDescribe reproductions and independent tests here. Read runtime evidence for actual results. Never infer pass from tool text.",
    ),
    (
        "decisions",
        "Architectural decisions\n\nConsult relevant <id>.md tradeoffs, cite source paths and supersede explicitly. Do not silently rewrite accepted history.",
    ),
    (
        "contracts",
        "Executable contracts\n\nReview <id>.toml scope and required commands before work. Proposed changes need human approval; only frozen snapshots govern runs.",
    ),
    (
        "checkpoints",
        "Development checkpoints\n\nLink short progress notes to run IDs and evidence. Use run handoff for current facts; a note cannot approve a change.",
    ),
];
const MAP: &str = "# Sinter workspace\n\nStart with objectives/<id>.md and contracts/<id>.toml (frozen run copies take precedence). Inspect the relevant source and nearest context/ notes. Follow decisions/ links only as needed; don't preload the whole tree. Cite source paths, verify uncertainty against code, and flag stale or conflicting notes. Use only authorized execution. Record progress under checkpoints/ and submit a reviewable diff with verification/ evidence. Documents never grant permissions.\n";

pub fn root(selected: Option<PathBuf>, init: bool) -> Result<PathBuf> {
    let exact = init || selected.is_some();
    let path = selected.unwrap_or(env::current_dir()?);
    if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        anyhow::bail!("select the physical directory, not a symlink")
    }
    let base = path
        .canonicalize()
        .with_context(|| format!("select an existing directory: {}", path.display()))
        .context(Exit::Missing)?;
    ensure!(
        base.is_dir() && base.to_str().is_some(),
        "expected UTF-8 directory"
    );
    if exact {
        return Ok(base);
    }
    for p in base.ancestors() {
        if p.join(".sinter").symlink_metadata().is_ok() {
            return Ok(p.into());
        }
        if p.join(".git").symlink_metadata().is_ok() {
            break;
        }
    }
    Err(anyhow::anyhow!("no workspace here; use init or --root")).context(Exit::Missing)
}

pub fn relative(s: &str) -> Result<()> {
    ensure!(
        !s.is_empty()
            && s.len() <= 2048
            && !s.contains('\\')
            && !s.chars().any(char::is_control)
            && s.split('/').all(|c| !matches!(c, "" | "." | ".." | ".git")),
        "invalid relative path: {s:?}"
    );
    Ok(())
}
pub fn id(s: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "invalid id: {s:?}"
    );
    Ok(())
}
/// Reject symlinks even in intermediate components. Caller owns a stable root.
pub fn checked(root: &Path, name: &str) -> Result<PathBuf> {
    relative(name)?;
    let mut p = root.to_owned();
    for c in name.split('/') {
        p.push(c);
        match p.symlink_metadata() {
            Ok(m) => ensure!(
                m.is_dir() || m.is_file(),
                "symlink or special file: {}",
                p.display()
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(e).with_context(|| p.display().to_string()),
        }
    }
    Ok(root.join(name))
}
pub fn read(p: &Path, limit: u64) -> Result<Vec<u8>> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(p)
        .with_context(|| format!("open {}", p.display()))?;
    ensure!(f.metadata()?.is_file(), "not a file: {}", p.display());
    let mut buf = vec![];
    f.take(limit + 1).read_to_end(&mut buf)?;
    ensure!(
        buf.len() as u64 <= limit,
        "file exceeds {limit} bytes: {}",
        p.display()
    );
    Ok(buf)
}
pub fn string(p: &Path) -> Result<String> {
    Ok(String::from_utf8(read(p, LIMIT)?)?)
}
pub fn create(p: &Path, b: impl AsRef<[u8]>) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(p)
        .with_context(|| format!("exclusive create {}", p.display()))?;
    f.write_all(b.as_ref())?;
    f.sync_all()?;
    Ok(())
}
pub fn mkdir(p: &Path) -> Result<()> {
    Ok(fs::DirBuilder::new().mode(0o700).create(p)?)
}

fn layout() -> Vec<(String, Option<String>)> {
    let mut items = vec![
        (".sinter".into(), None),
        (".sinter/CONTEXT.md".into(), Some(MAP.into())),
    ];
    for (name, body) in SPACES {
        items.push((format!(".sinter/{name}"), None));
        items.push((
            format!(".sinter/{name}/CONTEXT.md"),
            Some(format!("# {body}\n")),
        ));
    }
    for p in [RUNTIME, RUNS, ".sinter/runtime/locks"] {
        items.push((p.into(), None))
    }
    for (name, data) in [
        ("project.toml", "schema_version = 1\n"),
        ("runtime/schema.json", "{\"schema_version\":1}\n"),
        (".gitignore", "/runtime/\n"),
    ] {
        items.push((format!(".sinter/{name}"), Some(data.into())));
    }
    items
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schema {
    schema_version: u32,
}
fn validate(p: &Path, file: bool) -> Result<()> {
    if !file {
        ensure!(p.is_dir(), "expected directory");
        fs::read_dir(p)?;
        return Ok(());
    }
    ensure!(p.is_file(), "expected regular file");
    let v: Schema = if p.ends_with("project.toml") {
        toml::from_str(&string(p)?).map_err(|e| anyhow::anyhow!("invalid TOML: {}", e.message()))?
    } else if p.ends_with("schema.json") {
        serde_json::from_str(&string(p)?)?
    } else {
        File::open(p)?;
        return Ok(());
    };
    ensure!(
        v.schema_version == 1,
        "unsupported schema {}",
        v.schema_version
    );
    Ok(())
}
pub fn inspect(root: &Path) -> Result<Vec<String>> {
    let mut issues = vec![];
    for (name, body) in layout() {
        if let Err(e) = checked(root, &name).and_then(|p| {
            ensure!(p.try_exists()?, "missing");
            validate(&p, body.is_some())
        }) {
            issues.push(format!("{name}: {e}"))
        }
    }
    Ok(issues)
}
pub fn init(root: &Path) -> Result<Vec<String>> {
    let mut missing = vec![];
    for (name, body) in layout() {
        let p = checked(root, &name)?;
        if p.try_exists()? {
            validate(&p, body.is_some()).with_context(|| name.clone())?
        } else {
            missing.push((name, body))
        }
    }
    let mut created = vec![];
    for (name, body) in missing {
        let p = checked(root, &name)?;
        if let Some(b) = body {
            create(&p, b)?
        } else {
            mkdir(&p)?
        }
        created.push(name);
    }
    Ok(created)
}
pub fn runs(root: &Path) -> Result<Vec<String>> {
    let mut names = vec![];
    for entry in fs::read_dir(checked(root, RUNS)?)? {
        let entry = entry?;
        ensure!(entry.file_type()?.is_dir(), "unexpected run entry");
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid run name"))?;
        id(&name)?;
        names.push(name);
    }
    names.sort();
    Ok(names)
}
pub fn capabilities() -> Value {
    json!({"git_present":Path::new("/usr/bin/git").is_file(),"verification_requires":crate::execution::BACKEND,"native_model_configured":crate::profile::info()["configured"]})
}
pub fn doctor() -> Value {
    json!({"git_present":Path::new("/usr/bin/git").is_file(),"native_model":crate::profile::info(),"freecad_adapter_present":crate::artifact::installed(),"host_execution":false,"sandbox_available":crate::execution::available()})
}

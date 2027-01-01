//! A run is a pair of ordinary file trees, never a linked repository or symlink farm.
use crate::{
    contract::digest,
    workspace::{RUNTIME, checked, create, read, relative},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::{Command, Stdio},
};

const MAX_FILE: u64 = 16 << 20;
const MAX_SOURCE: u64 = 256 << 20;
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct Revision {
    pub head: String,
    pub branch: String,
}
#[derive(Serialize, PartialEq, Eq)]
pub struct Entry {
    sha256: String,
    executable: bool,
}
pub type Files = BTreeMap<String, Entry>;
pub fn identity(files: &Files) -> Result<String> {
    Ok(digest(serde_json::to_vec(files)?))
}

pub(crate) fn git(root: &Path, args: &[&str], input: &[u8], diff: bool) -> Result<Vec<u8>> {
    let mut child = Command::new("/usr/bin/git")
        .current_dir(root)
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("GIT_CEILING_DIRECTORIES", root.parent().unwrap_or(root))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "--no-replace-objects",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            "-c",
            "core.quotePath=true",
            "-c",
            "color.ui=false",
        ])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("start git")?;
    let mut stdin = child.stdin.take().context("git input")?;
    let stdout = child.stdout.take().context("git output")?;
    let (result, written, bytes) = std::thread::scope(|s| -> Result<_> {
        let writer = s.spawn(move || stdin.write_all(input));
        let reader = s.spawn(move || {
            use std::io::Read;
            let mut buf = vec![];
            stdout
                .take((32 << 20) + 1)
                .read_to_end(&mut buf)
                .map(|_| buf)
        });
        let start = std::time::Instant::now();
        let result = loop {
            if let Some(r) = child.try_wait()? {
                break r;
            }
            if start.elapsed().as_secs() >= 30 {
                let _ = child.kill();
                child.wait()?;
                anyhow::bail!("git timeout");
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        Ok((result, writer.join(), reader.join()))
    })?;
    let bytes = bytes.map_err(|_| anyhow::anyhow!("git output failed"))??;
    ensure!(bytes.len() <= 32 << 20, "git output exceeds 32 MiB");
    ensure!(
        result.success() || (diff && result.code() == Some(1)),
        "git {} failed; check repository state or conflicts",
        args[0]
    );
    written.map_err(|_| anyhow::anyhow!("git input failed"))??;
    Ok(bytes)
}
fn query(root: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(git(root, args, &[], false)?)?)
}

fn record(root: &Path, name: &str, target: Option<&Path>, total: &mut u64) -> Result<Entry> {
    let path = checked(root, name)?;
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "missing, hardlinked or unexpected file type: {name}"
    );
    ensure!(
        !name.split('/').any(|part| matches!(
            part,
            ".env" | ".ssh" | ".aws" | ".netrc" | "credentials.toml" | "id_rsa" | "id_ed25519"
        ) || part.starts_with(".env.") && part != ".env.example"),
        "exclude private input before snapshot: {name}"
    );
    let b = read(&path, MAX_FILE)?;
    *total += b.len() as u64;
    ensure!(*total <= MAX_SOURCE, "source exceeds 256 MiB");
    let executable = meta.permissions().mode() & 0o100 != 0;
    if let Some(dir) = target {
        let dest = checked(dir, name)?;
        fs::create_dir_all(dest.parent().context("missing parent")?)?;
        create(&dest, &b)?;
        if executable {
            fs::set_permissions(dest, fs::Permissions::from_mode(0o700))?
        }
    }
    Ok(Entry {
        sha256: digest(b),
        executable,
    })
}

pub(crate) fn validate_admin(root: &Path) -> Result<()> {
    // Repository administrators are trusted, but never opt into clean/smudge programs.
    let config = query(
        root,
        &["config", "--local", "--name-only", "--list", "--includes"],
    )?;
    ensure!(
        !config
            .lines()
            .any(|k| k.starts_with("filter.")
                || matches!(k, "core.worktree" | "core.attributesfile")),
        "unsupported Git worktree redirection or filters"
    );
    ensure!(
        query(root, &["rev-parse", "--show-toplevel"])?.trim_end_matches('\n')
            == root.to_str().context("invalid root")?,
        "unexpected Git root"
    );
    Ok(())
}

/// Verify index and exact, unfiltered bytes against HEAD (also catches assume-unchanged).
pub fn clean(
    root: &Path,
    target: Option<&Path>,
    initial_index: bool,
    portable: bool,
) -> Result<(Revision, Files)> {
    ensure!(
        root.join(".git")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir()),
        "need a primary Git root with a committed clean base"
    );
    validate_admin(root)?;
    let (head, branch) = if initial_index {
        let branch = query(root, &["symbolic-ref", "HEAD"])?;
        ensure!(
            query(root, &["for-each-ref", "--count=1"])?.is_empty()
                && query(root, &["rev-parse", "--verify", "HEAD"]).is_err(),
            "--initial-index requires an unborn repository without refs"
        );
        ("unborn".into(), branch.trim().to_string())
    } else {
        let head = query(root, &["rev-parse", "--verify", "HEAD"]).context(
            "no HEAD; require a commit or explicit --initial-index for a new repository",
        )?;
        let branch = query(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
        query(
            root,
            &[
                "diff-index",
                "--cached",
                "--quiet",
                "--no-ext-diff",
                "--no-textconv",
                "HEAD",
                "--",
            ],
        )
        .context("dirty index; preserve and resolve before continuing")?;
        (head.trim().to_string(), branch.trim().to_string())
    };
    ensure!(
        query(root, &["ls-files", "--others", "--exclude-standard", "-z"])?
            .split_terminator('\0')
            .all(|p| portable && p.starts_with(".sinter/") && !p.starts_with(".sinter/runtime/")),
        "untracked files; preserve and resolve before continuing"
    );
    let listing = query(root, &["ls-files", "--stage", "-z"])?;
    ensure!(!listing.is_empty(), "empty source index");
    let mut files = Files::new();
    let mut paths = String::new();
    let mut expected = String::new();
    let mut total = 0;
    for item in listing.split_terminator('\0') {
        let (meta, name) = item.split_once('\t').context("invalid Git entry")?;
        relative(name)?;
        ensure!(
            !Path::new(name).starts_with(RUNTIME) && !name.starts_with('"') && files.len() < 20000,
            "unsupported Git path or source count"
        );
        let (mode, oid) = meta
            .strip_suffix(" 0")
            .context("unmerged entries")?
            .split_once(' ')
            .context("invalid index")?;
        let entry = record(root, name, target, &mut total)?;
        ensure!(
            mode == if entry.executable { "100755" } else { "100644" },
            "unsupported or changed file mode: {name}"
        );
        paths.push_str(name);
        paths.push('\n');
        expected.push_str(oid);
        expected.push('\n');
        files.insert(name.into(), entry);
    }
    ensure!(
        git(
            root,
            &["hash-object", "--no-filters", "--stdin-paths"],
            paths.as_bytes(),
            false
        )? == expected.as_bytes(),
        "dirty source; exact HEAD bytes required"
    );
    Ok((Revision { head, branch }, files))
}

pub fn scan(root: &Path, target: Option<&Path>, local: bool) -> Result<Files> {
    ensure!(root.symlink_metadata()?.is_dir(), "invalid source root");
    let mut stack = vec![root.to_owned()];
    let mut files = Files::new();
    let mut total = 0;
    let mut count = 0;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let p = entry.path();
            let name = p.strip_prefix(root)?.to_str().context("non-UTF8 path")?;
            if local && matches!(name, ".git" | RUNTIME | "target") {
                continue;
            }
            relative(name)?;
            count += 1;
            ensure!(count <= 30000, "too many source entries");
            if entry.file_type()?.is_dir() {
                stack.push(p)
            } else {
                files.insert(name.to_owned(), record(root, name, target, &mut total)?);
            }
        }
    }
    Ok(files)
}

pub fn changes(base: &Files, current: &Files) -> Vec<String> {
    let mut names: Vec<_> = base
        .keys()
        .chain(current.keys())
        .filter(|k| base.get(*k) != current.get(*k))
        .cloned()
        .collect();
    names.sort();
    names.dedup();
    names
}

pub fn patch(root: &Path, id: &str) -> Result<Vec<u8>> {
    let prefix = format!("{RUNTIME}/runs/{id}");
    let data = git(
        root,
        &[
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--no-color",
            "--binary",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--",
            &format!("{prefix}/base"),
            &format!("{prefix}/tree"),
        ],
        &[],
        true,
    )?;
    ensure!(data.len() <= 32 << 20, "patch exceeds 32 MiB");
    Ok(data)
}
pub fn integrate(root: &Path, data: &[u8], write: bool) -> Result<()> {
    ensure!(!data.is_empty(), "empty patch");
    // Strip a/.sinter/runtime/runs/<id>/base/ (or b/.../tree/).
    let mut args = vec!["apply", "--whitespace=nowarn", "-p6"];
    if !write {
        args.push("--check")
    }
    args.push("-");
    git(root, &args, data, false).context("patch conflict; no automatic repair")?;
    Ok(())
}

/// Prove patch path stripping and contents on a fresh copy before touching primary.
pub fn replay(dir: &Path, patch: &[u8], expected: &Files) -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("preview-")
        .tempdir_in(dir)?;
    scan(&dir.join("base"), Some(temp.path()), false)?;
    integrate(temp.path(), patch, true)?;
    ensure!(
        &scan(temp.path(), None, false)? == expected,
        "patch replay differs from verified tree"
    );
    Ok(())
}

pub fn confirm(root: &Path, changed: &[String], expected: &Files) -> Result<()> {
    let mut bytes = 0;
    for path in changed {
        if let Some(e) = expected.get(path) {
            ensure!(
                &record(root, path, None, &mut bytes)? == e,
                "inspect applied file: {path}"
            );
        } else {
            ensure!(
                !checked(root, path)?.try_exists()?,
                "inspect expected deletion: {path}"
            );
        }
    }
    Ok(())
}

use crate::{
    Exit,
    contract::{Check, digest},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn interrupt(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed)
}
pub fn interrupted() -> bool {
    STOP.load(Ordering::Relaxed)
}
pub fn reset_interrupt() {
    STOP.store(false, Ordering::Relaxed)
}
pub fn listen() -> Result<()> {
    // The signal handler touches only a lock-free atomic. No I/O in signal context.
    for sig in [libc::SIGINT, libc::SIGTERM] {
        let prev = unsafe { libc::signal(sig, interrupt as *const () as libc::sighandler_t) };
        ensure!(prev != libc::SIG_ERR, "cannot register cancellation");
    }
    Ok(())
}
pub fn cancelled(marker: &Path) -> bool {
    STOP.load(Ordering::Relaxed) || marker.symlink_metadata().is_ok()
}

// Only an explicit operator-selected toolchain is mounted, never Cargo or Rustup home.
fn rust_root() -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(std::env::var_os("SINTER_RUST_SYSROOT")?);
    (p.is_absolute() && p.join("bin/rustc").is_file() && p.join("lib/rustlib").is_dir())
        .then_some(p)
}
pub fn environment() -> String {
    let rust = rust_root().map(|p| digest(p.as_os_str().as_encoded_bytes()));
    format!(
        "/work ro; /usr ro; private tmp, pid, net; HOME=/tmp; cargo offline; rust root path sha256: {rust:?}"
    )
}
pub const BACKEND: &str = "linux-bwrap-v1";
fn isolated(tree: Option<&Path>) -> Command {
    let mut cmd = Command::new("/usr/bin/prlimit");
    cmd.env_clear().stdin(Stdio::null()).args([
        "--as=2147483648",
        "--fsize=67108864",
        "--nofile=256",
        "--nproc=1024",
        "--core=0",
        "--",
        "/usr/bin/bwrap",
        "--unshare-all",
        "--unshare-user",
        "--disable-userns",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--ro-bind",
        "/usr",
        "/usr",
        "--symlink",
        "usr/bin",
        "/bin",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib",
        "/lib64",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--size",
        "134217728",
        "--tmpfs",
        "/tmp",
        "--setenv",
        "HOME",
        "/tmp",
        "--setenv",
        "PATH",
        "/usr/bin",
        "--setenv",
        "CARGO_NET_OFFLINE",
        "true",
        "--setenv",
        "CARGO_TARGET_DIR",
        "/tmp/target",
        "--setenv",
        "LANG",
        "C",
    ]);
    if let Some(p) = rust_root() {
        cmd.arg("--ro-bind").arg(p).args([
            "/opt/rust",
            "--setenv",
            "PATH",
            "/opt/rust/bin:/usr/bin",
        ]);
    }
    if let Some(p) = tree {
        cmd.arg("--ro-bind")
            .arg(p)
            .args(["/work", "--chdir", "/work"]);
    }
    cmd
}
fn sandbox(tree: Option<&Path>) -> Command {
    let mut cmd = isolated(tree);
    cmd.arg("--");
    cmd
}

/// Only the embedded FreeCAD adapter gets a fresh writable output directory.
/// No project mount, stdin code, user scripts, host credentials or home.
pub fn geometry(source: Option<&Path>, output: &Path, params: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::MetadataExt;
    let meta = output.metadata()?;
    let mut passwd = tempfile::tempfile()?;
    writeln!(
        passwd,
        "sandbox:x:{}:{}:Sinter:/tmp:/bin/false",
        meta.uid(),
        meta.gid()
    )?;
    std::io::Seek::rewind(&mut passwd)?;
    let mut cmd = isolated(None);
    cmd.args(["--ro-bind-data", "0", "/etc/passwd", "--bind"])
        .arg(output)
        .arg("/out")
        .args([
            "--setenv",
            "OPENBLAS_NUM_THREADS",
            "1",
            "--setenv",
            "OMP_NUM_THREADS",
            "1",
            "--chdir",
            "/tmp",
        ]);
    if let Some(p) = source {
        cmd.arg("--ro-bind").arg(p).arg("/part");
    }
    let mut child = cmd
        .args([
            "--",
            "/usr/bin/python3",
            "-I",
            "-c",
            include_str!("plate.py"),
            params,
        ])
        .stdin(passwd)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("FreeCAD sandbox")?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "FreeCAD operation failed ({status}); check system Python and FreeCAD libraries"
            );
            return Ok(());
        }
        if interrupted() || start.elapsed().as_secs() >= 45 {
            let _ = child.kill();
            child.wait()?;
            anyhow::bail!("geometry cancelled or timeout");
        }
        thread::sleep(Duration::from_millis(25));
    }
}
pub fn available() -> bool {
    if std::env::var_os("SINTER_RUST_SYSROOT").is_some() && rust_root().is_none() {
        return false;
    }
    sandbox(None)
        .arg("/usr/bin/true")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
pub fn authorize(expected: &str, provided: &str) -> Result<()> {
    if expected != provided {
        return Err(anyhow::anyhow!(
            "review contract show and pass its exact --approve digest"
        ))
        .context(Exit::Unsupported);
    }
    if !available() {
        return Err(anyhow::anyhow!(
            "sandbox probe failed; refusing host execution"
        ))
        .context(Exit::Unsupported);
    }
    Ok(())
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Passed,
    Failed,
    Unavailable,
    TimedOut,
    Cancelled,
    Skipped,
    Invalidated,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: String,
    pub required: bool,
    pub outcome: Outcome,
    pub exit_code: Option<i32>,
    pub elapsed_ms: u64,
    stdout: Option<Summary>,
    stderr: Option<Summary>,
}
#[derive(Debug, Serialize, Deserialize)]
struct Summary {
    bytes: u64,
    truncated: bool,
    prefix_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    excerpt: Option<String>,
}
pub fn scrub(text: &str) -> String {
    text.lines()
        .map(|line| {
            let lower = line.to_ascii_lowercase();
            if [
                "secret",
                "token",
                "password",
                "api_key",
                "apikey",
                "authorization:",
                "bearer ",
                "private key",
                "sk-",
            ]
            .iter()
            .any(|s| lower.contains(s))
            {
                "[redacted]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn drain(mut stream: impl Read, capture: bool) -> std::io::Result<Summary> {
    const MAX: usize = 65536;
    let mut prefix = Vec::new();
    let mut bytes = 0;
    let mut buf = [0; 8192];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        prefix.extend_from_slice(&buf[..n.min(MAX - prefix.len())]);
        bytes += n as u64;
    }
    Ok(Summary {
        bytes,
        truncated: bytes > MAX as u64,
        excerpt: capture.then(|| {
            scrub(&String::from_utf8_lossy(&prefix))
                .chars()
                .take(1500)
                .collect()
        }),
        prefix_sha256: digest(prefix),
    })
}
pub fn check(tree: &Path, ch: &Check, cancel: &Path, capture: bool) -> Result<Record> {
    let start = Instant::now();
    let mut rec = Record {
        id: ch.id.clone(),
        required: ch.required,
        outcome: Outcome::Unavailable,
        exit_code: None,
        elapsed_ms: 0,
        stdout: None,
        stderr: None,
    };
    if cancelled(cancel) {
        rec.outcome = Outcome::Skipped;
        return Ok(rec);
    }
    let rust = rust_root()
        .map(|root| root.join("bin").join(&ch.program))
        .filter(|p| p.is_file());
    let tool = rust
        .as_ref()
        .cloned()
        .unwrap_or_else(|| Path::new("/usr/bin").join(&ch.program));
    if !tool.is_file() {
        return Ok(rec);
    }
    let program = if rust.is_some() {
        Path::new("/opt/rust/bin").join(&ch.program)
    } else {
        tool
    };
    let mut child = sandbox(Some(tree))
        .arg(program)
        .args(&ch.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("sandbox spawn")?;
    let stdout = child.stdout.take().context("no stdout")?;
    let stderr = child.stderr.take().context("no stderr")?;
    let out = thread::spawn(move || drain(stdout, capture));
    let err = thread::spawn(move || drain(stderr, capture));
    loop {
        if let Some(status) = child.try_wait()? {
            rec.exit_code = status.code();
            rec.outcome = if status.success() {
                Outcome::Passed
            } else {
                Outcome::Failed
            };
            break;
        }
        if cancelled(cancel) || start.elapsed() >= Duration::from_secs(ch.timeout_secs) {
            rec.outcome = if cancelled(cancel) {
                Outcome::Cancelled
            } else {
                Outcome::TimedOut
            };
            let _ = child.kill();
            child.wait()?;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    rec.stdout = Some(
        out.join()
            .map_err(|_| anyhow::anyhow!("stdout capture failed"))??,
    );
    rec.stderr = Some(
        err.join()
            .map_err(|_| anyhow::anyhow!("stderr capture failed"))??,
    );
    rec.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(rec)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redaction() {
        let r = drain(&b"confidential"[..], false).unwrap();
        assert_eq!(r.bytes, 12);
        assert!(!serde_json::to_string(&r).unwrap().contains("confidential"));
        assert!(authorize("known", "fake").is_err());
    }
    #[test]
    fn sandbox_checks() {
        if !available() {
            eprintln!("bubblewrap unavailable: isolation checks not run");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        for (prog, args, outcome) in [
            ("true", vec![], Outcome::Passed),
            ("false", vec![], Outcome::Failed),
            ("not-an-installed-tool", vec![], Outcome::Unavailable),
            ("sleep", vec!["5"], Outcome::TimedOut),
            (
                "python3",
                vec!["-c", "print('PASS');raise SystemExit(1)"],
                Outcome::Failed,
            ),
            ("python3", vec!["-c", "print('x'*100000)"], Outcome::Passed),
            ("touch", vec!["no"], Outcome::Failed),
        ] {
            let c = Check {
                id: "x".into(),
                program: prog.into(),
                args: args.iter().map(|s| s.to_string()).collect(),
                required: true,
                timeout_secs: 1,
            };
            let r = check(t.path(), &c, &t.path().join("stop"), false).unwrap();
            assert_eq!(r.outcome, outcome, "{r:?}");
            if args.contains(&"print('x'*100000)") {
                assert!(r.stdout.unwrap().truncated)
            }
        }
    }
}

use serde_json::Value;
use std::{fs, os::unix::fs::symlink, path::Path, process::Command};
use tempfile::tempdir;
fn cli(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sinter"));
    c.current_dir(root).arg("--json");
    c
}
fn call(p: &Path, args: &[&str], code: i32) -> Value {
    let out = cli(p).args(args).output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{args:?}: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(if out.stdout.is_empty() {
        &out.stderr
    } else {
        &out.stdout
    })
    .unwrap()
}
#[test]
fn inspect_and_migrate() {
    let t = tempdir().unwrap();
    let p = t.path();
    for args in [&[][..], &["version"], &["doctor"]] {
        call(p, args, 0);
    }
    assert!(cli(p).arg("help").output().unwrap().status.success());
    call(p, &["status"], 3);
    assert_eq!(fs::read_dir(p).unwrap().count(), 0);
    fs::create_dir_all(p.join(".sinter/context")).unwrap();
    let note = p.join(".sinter/context/CONTEXT.md");
    fs::write(&note, "# Project Knowledge\n").unwrap();
    fs::create_dir_all(p.join(".siter/objectives")).unwrap();
    fs::create_dir_all(p.join("sinter/verification")).unwrap();
    assert!(
        !call(p, &["status"], 4)["issues"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(!p.join(".sinter/project.toml").exists());
    call(p, &["init"], 0);
    assert_eq!(fs::read_to_string(&note).unwrap(), "# Project Knowledge\n");
    fs::write(&note, b"edited\r\n").unwrap();
    assert_eq!(call(p, &["init"], 0)["created"], serde_json::json!([]));
    assert_eq!(fs::read(&note).unwrap(), b"edited\r\n");
    call(&p.join("sinter"), &["status"], 0);
    call(&p.join("sinter"), &["status", "--root", ".."], 0);
    fs::write(p.join(".sinter/project.toml"), "schema_version = 9").unwrap();
    call(p, &["init"], 4);
    fs::write(p.join(".sinter/project.toml"), "[").unwrap();
    call(p, &["status"], 4);
}
#[test]
fn unsafe_layout() {
    for link in [true, false] {
        let t = tempdir().unwrap();
        let p = t.path();
        if link {
            symlink(".", p.join(".sinter")).unwrap()
        } else {
            fs::write(p.join(".sinter"), "x").unwrap()
        }
        call(p, &["init"], 4);
        call(p, &["status"], 4);
        assert_eq!(fs::read_dir(p).unwrap().count(), 1);
    }
}

const SPEC: &str = r#"schema_version=1
id="fix"
objective_id="bug"
[scope]
allowed_paths=["src"]
protected_paths=["src/gate"]
allow_dependency_changes=false
[[checks]]
id="test"
program="grep"
args=["-qx","fixed","src/a"]
timeout_secs=2
required=true
[[checks]]
id="optional"
program="missing-tool-987"
args=[]
timeout_secs=1
required=false
"#;
fn setup(p: &Path, spec: &str) -> String {
    call(p, &["init"], 0);
    fs::create_dir(p.join("src")).unwrap();
    fs::write(p.join("src/a"), "old\n").unwrap();
    fs::write(p.join(".sinter/objectives/bug.md"), "fix a").unwrap();
    fs::write(p.join(".sinter/contracts/fix.toml"), spec).unwrap();
    call(p, &["contract", "show", "fix"], 0)["approve"]
        .as_str()
        .unwrap()
        .into()
}
fn git(p: &Path, args: &[&str]) {
    let out = Command::new("/usr/bin/git")
        .current_dir(p)
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}
const CREATE: &[&str] = &[
    "run",
    "create",
    "--contract",
    "fix",
    "--objective",
    "bug",
    "--initial-index",
];
fn stage(p: &Path) {
    git(p, &["init", "-q"]);
    git(p, &["check-ignore", "-v", ".sinter/runtime/schema.json"]);
    git(p, &["add", "--", ".sinter", "src"]);
}
fn ready(p: &Path) -> bool {
    call(p, &["doctor"], 0)["sandbox_available"] == true
}
#[test]
fn policy() {
    let t = tempdir().unwrap();
    let p = t.path();
    setup(p, SPEC);
    call(p, &["verify", "--contract", "fix", "--approve", "wrong"], 6);
    for bad in [
        SPEC.replace("optional", "test"),
        SPEC.replace("timeout_secs=2", "timeout_secs=0"),
        SPEC.replace("required=true", "required=false"),
        SPEC.replace("\"src\"", "\"../evil\""),
        SPEC.replace("grep", "/bin/sh"),
        SPEC.replace("required=true", "pass=true"),
    ] {
        fs::write(p.join(".sinter/contracts/fix.toml"), bad).unwrap();
        call(p, &["contract", "validate", "fix"], 4);
    }
}
#[test]
fn local_check() {
    let t = tempdir().unwrap();
    let p = t.path();
    let token = setup(p, SPEC);
    if !ready(p) {
        call(p, &["verify", "--contract", "fix", "--approve", &token], 6);
        return;
    }
    let args = ["verify", "--contract", "fix", "--approve", &token];
    let v = call(p, &args, 5);
    assert_eq!(v["evidence"]["records"][0]["outcome"], "failed");
    fs::write(p.join("src/a"), "fixed\n").unwrap();
    let v = call(p, &args, 0);
    assert_eq!(v["evidence"]["records"][1]["outcome"], "unavailable");
}
#[test]
fn transaction() {
    let t = tempdir().unwrap();
    let p = t.path();
    let token = setup(p, SPEC);
    stage(p);
    call(p, &CREATE[..6], 4);
    let run = call(p, CREATE, 0);
    let id = run["id"].as_str().unwrap();
    let tree = Path::new(run["tree"].as_str().unwrap());
    let verify = ["run", "verify", id, "--approve", &token];
    call(p, &["run", "apply", id], 4);
    if !ready(p) {
        return;
    }
    call(p, &verify, 5);
    call(p, &["run", "resume", id], 0);
    fs::write(tree.join("src/a"), "fixed\n").unwrap();
    fs::write(tree.join("src/new"), "hello\n").unwrap();
    fs::write(tree.join("src/gate"), "no").unwrap();
    assert_eq!(call(p, &verify, 5)["evidence"]["violations"][0], "src/gate");
    fs::rename(tree.join("src/gate"), tree.join("src/other")).unwrap();
    call(p, &["run", "resume", id], 0);
    call(p, &verify, 0);
    assert_eq!(
        call(p, &["evidence", "show", id], 0)["attempts"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let d = call(p, &["run", "diff", id], 0);
    let review = d["review_token"].as_str().unwrap();
    call(p, &["run", "review", id, "--approve", review], 0);
    assert_eq!(call(p, &["run", "apply", id], 0)["dry_run"], true);
    let apply = ["run", "apply", id, "--approve", review];
    fs::write(tree.join("src/a"), "drift").unwrap();
    call(p, &apply, 4);
    fs::write(tree.join("src/a"), "fixed\n").unwrap();
    fs::write(p.join("src/a"), "mine").unwrap();
    call(p, &apply, 4);
    assert_eq!(fs::read_to_string(p.join("src/a")).unwrap(), "mine");
    fs::write(p.join("src/a"), "old\n").unwrap();
    assert!(!p.join("src/new").exists());
    assert_eq!(call(p, &apply, 0)["state"], "applied");
    assert_eq!(fs::read_to_string(p.join("src/a")).unwrap(), "fixed\n");
    assert_eq!(fs::read_to_string(p.join("src/new")).unwrap(), "hello\n");
    call(p, &apply, 4);
}
#[test]
fn snapshot_and_escape() {
    let t = tempdir().unwrap();
    let p = t.path();
    setup(p, SPEC);
    stage(p);
    let r = call(p, CREATE, 0);
    let id = r["id"].as_str().unwrap();
    let tree = Path::new(r["tree"].as_str().unwrap());
    symlink(p, tree.join("src/link")).unwrap();
    call(p, &["run", "diff", id], 4);
    fs::write(tree.parent().unwrap().join("contract.snapshot.toml"), "x").unwrap();
    call(p, &["run", "show", id], 4);
    call(p, &["run", "show", ".."], 4);
    fs::write(p.join("src/a"), "dirty").unwrap();
    call(p, CREATE, 4);
}

fn wait_for_launch(p: &Path, id: &str) {
    for _ in 0..100 {
        let manifest =
            fs::read_to_string(p.join(format!(".sinter/runtime/runs/{id}/manifest.json"))).unwrap();
        if manifest.contains("\"launch\"") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("verification never started");
}
#[test]
fn interrupt_recover_and_cancel() {
    let t = tempdir().unwrap();
    let p = t.path();
    let token = setup(
        p,
        &SPEC
            .replace("grep", "sleep")
            .replace("\"-qx\",\"fixed\",\"src/a\"", "\"10\"")
            .replace("secs=2", "secs=12"),
    );
    if !ready(p) {
        return;
    }
    stage(p);
    let r = call(p, CREATE, 0);
    let id = r["id"].as_str().unwrap();
    let args = ["run", "verify", id, "--approve", &token];
    let mut child = cli(p)
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    wait_for_launch(p, id);
    call(p, &["run", "resume", id], 4);
    child.kill().unwrap();
    child.wait().unwrap();
    call(p, &["run", "resume", id], 0);
    let child = cli(p)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if call(p, &["run", "show", id], 0)["manifest"]["attempt"] == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    call(p, &["run", "cancel", id], 0);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(5));
    let evidence = call(p, &["evidence", "show", id], 0);
    assert_eq!(evidence["attempts"][0]["outcome"], "interrupted");
    assert_eq!(evidence["attempts"][1]["outcome"], "cancelled");
    fs::write(
        Path::new(r["tree"].as_str().unwrap())
            .parent()
            .unwrap()
            .join("evidence/2.json"),
        "{}",
    )
    .unwrap();
    call(p, &["evidence", "show", id], 4);
}

#[test]
fn knowledge_review() {
    let t = tempdir().unwrap();
    let p = t.path();
    setup(p, SPEC);
    call(p, &["objective", "new", "bug", "--text", "overwrite"], 7);
    call(p, &["context", "show", "../src/a"], 4);
    call(
        p,
        &["context", "export", "CONTEXT.md", "objectives/bug.md"],
        0,
    );
    let v = call(
        p,
        &[
            "context",
            "propose",
            "note",
            "--text",
            "Should cite",
            "--source",
            "src/a",
        ],
        0,
    );
    assert!(!p.join(".sinter/context/note.md").exists());
    call(p, &["context", "accept", "note", "--approve", "wrong"], 4);
    call(
        p,
        &[
            "context",
            "accept",
            "note",
            "--approve",
            v["sha256"].as_str().unwrap(),
        ],
        0,
    );
    call(p, &["context", "validate"], 0);
    fs::write(p.join("src/a"), "new").unwrap();
    call(p, &["context", "validate"], 5);
}
#[test]
fn adapter_switch() {
    use std::io::Write;
    use std::process::Stdio;
    let t = tempdir().unwrap();
    let p = t.path();
    let token = setup(p, SPEC);
    stage(p);
    let r = call(p, CREATE, 0);
    let id = r["id"].as_str().unwrap();
    let tree = Path::new(r["tree"].as_str().unwrap());
    call(p, &["run", "execute", id, "--adapter", "pi"], 6);
    call(p, &["run", "execute", id, "--adapter", "manual"], 0);
    fs::write(tree.join("src/session"), "one").unwrap();
    for (path, expected) in [(".sinter/contracts/fix.toml", 4), ("src/new", 0)] {
        let packet = call(p, &["run", "handoff", id, "--save"], 0);
        assert_eq!(packet["changed"][0], "src/session");
        let request = serde_json::json!({"handoff_sha256":packet["handoff_sha256"],"edit":{"path":path,"text":"mock"}});
        let mut child = cli(p)
            .args(["run", "execute", id, "--adapter", "mock"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(expected), "{out:?}");
    }
    assert_eq!(fs::read_to_string(tree.join("src/new")).unwrap(), "mock");
    assert_eq!(
        fs::read_to_string(tree.join(".sinter/contracts/fix.toml")).unwrap(),
        SPEC
    );
    if ready(p) {
        call(p, &["run", "verify", id, "--approve", &token], 5);
    }
}

#[test]
fn git_barrier_and_private_inputs() {
    let t = tempdir().unwrap();
    let p = t.path();
    let token = setup(p, SPEC);
    stage(p);
    let r = call(p, CREATE, 0);
    let tree = Path::new(r["tree"].as_str().unwrap());
    assert!(
        !Command::new("git")
            .env_clear()
            .current_dir(tree)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .unwrap()
            .status
            .success()
    );
    fs::write(p.join(".env"), "synthetic fixture").unwrap();
    call(p, &["verify", "--contract", "fix", "--approve", &token], 4);
    assert_eq!(call(p, &["run", "list"], 0).as_array().unwrap().len(), 1);
}
#[test]
fn environment_and_descendants() {
    let t = tempdir().unwrap();
    let p = t.path();
    if !ready(p) {
        return;
    }
    let spec=SPEC.replace("grep","python3").replace("\"-qx\",\"fixed\",\"src/a\"",
        "\"-c\",\"import os,sys; assert 'DUMMY_PRIVATE' not in os.environ; assert not os.path.exists('/work/.sinter/runtime'); assert not os.path.exists('/home');print('sensitive-output-fixture');sys.exit(0)\"");
    let token = setup(p, &spec);
    let out = cli(p)
        .env("DUMMY_PRIVATE", "fixture")
        .args(["verify", "--contract", "fix", "--approve", &token])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        !String::from_utf8(out.stdout)
            .unwrap()
            .contains("sensitive-output-fixture")
    );
    let spec = SPEC
        .replace("grep", "python3")
        .replace(
            "\"-qx\",\"fixed\",\"src/a\"",
            "\"-c\",\"import subprocess; subprocess.run(['sleep','15'])\"",
        )
        .replace("secs=2", "secs=1");
    fs::write(p.join(".sinter/contracts/fix.toml"), spec).unwrap();
    let v = call(p, &["contract", "show", "fix"], 0);
    let v = call(
        p,
        &[
            "verify",
            "--contract",
            "fix",
            "--approve",
            v["approve"].as_str().unwrap(),
        ],
        5,
    );
    assert_eq!(v["evidence"]["records"][0]["outcome"], "timed_out");
}

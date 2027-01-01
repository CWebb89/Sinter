use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use tempfile::tempdir;
fn cli(path: &Path, args: &[&str], input: &str, exit: i32) -> String {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sinter"))
        .current_dir(path)
        .env_clear()
        .env("PATH", "/usr/bin")
        .env("TMPDIR", path)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = c.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}
fn json(path: &Path, args: &[&str]) -> Value {
    serde_json::from_str(&cli(path, args, "", 0)).unwrap()
}
#[test]
fn terminal_and_headless() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    cli(root, &["chat"], "/exit\n", 0);
    assert!(!root.join(".sinter").exists());
    cli(
        root,
        &["chat", "--scripted"],
        "/init\nread the map\n/exit\n",
        0,
    );
    let v = cli(root, &["resume", "--scripted"], "repeat that\n/exit\n", 0);
    assert!(v.contains("Previous read") && v.contains("Sinter workspace"));
    let list = json(root, &["sessions", "list", "--json"]);
    assert_eq!(list[0]["turns"], 2);
    cli(root, &["ask", "test", "--json"], "", 6);
    let output = cli(root, &["ask", "read", "--scripted", "--events"], "", 0);
    let events: Vec<Value> = output
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert!(events.iter().any(|e| e["kind"] == "delta"));
    assert!(
        events
            .iter()
            .any(|e| e["kind"] == "result" && e["data"]["capability"] == "file.read")
    );
    cli(root, &["ask", "read", "--scripted", "--rounds", "1"], "", 4);
}
#[test]
fn session_corruption() {
    let t = tempdir().unwrap();
    let p = t.path();
    cli(p, &["init"], "", 0);
    let value = json(p, &["ask", "read", "--scripted", "--json"]);
    let id = value["session"].as_str().unwrap();
    let record = p.join(format!(".sinter/runtime/sessions/{id}/state.json"));
    fs::write(record, "{}").unwrap();
    cli(p, &["resume", id], "", 4);
}
#[test]
fn native_repair() {
    let t = tempdir().unwrap();
    let path = t.path();
    if json(path, &["doctor", "--json"])["sandbox_available"] != true {
        return;
    }
    let r = json(path, &["demo", "code", "--json"]);
    assert_eq!(r["verification"]["outcome"], "passed");
    assert_eq!(r["verification"]["attempt"], 2);
    let root = Path::new(r["workspace"].as_str().unwrap());
    let id = r["run"].as_str().unwrap();
    assert_eq!(fs::read_to_string(root.join("src/answer")).unwrap(), "41\n");
    let e = json(root, &["evidence", "show", id, "--json"]);
    assert_eq!(e["attempts"][0]["outcome"], "failed");
    let diff = json(root, &["run", "diff", id, "--json"]);
    let approval = diff["review_token"].as_str().unwrap();
    cli(
        root,
        &["resume"],
        &format!("/diff\n/review {approval}\n/apply\n/apply {approval}\n/exit\n"),
        0,
    );
    assert_eq!(fs::read_to_string(root.join("src/answer")).unwrap(), "42\n");
}
#[test]
fn cad_roundtrip() {
    let tmp = tempdir().unwrap();
    let path = tmp.path();
    let d = json(path, &["doctor", "--json"]);
    if d["freecad_adapter_present"] != true || d["sandbox_available"] != true {
        return;
    }
    let v = json(path, &["demo", "cad", "--json"]);
    let dir = Path::new(v["artifact_dir"].as_str().unwrap());
    let meta = |id: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(dir.join(id).join("manifest.json")).unwrap())
            .unwrap()
    };
    let a = meta("a-001");
    let b = meta("a-002");
    assert_eq!(a["valid"], false);
    assert_eq!(a["measured"]["bore"], 5.);
    assert_eq!(b["valid"], true);
    assert_eq!(b["measured"]["bore"], 6.);
    assert_eq!(b["previous"], "a-001");
    assert_eq!(b["measured"]["mesh_closed"], true);
    assert!(
        fs::read(dir.join("a-002/plate.step"))
            .unwrap()
            .starts_with(b"ISO-10303-21")
    );
    assert!(
        fs::read(dir.join("a-002/plate.FCStd"))
            .unwrap()
            .starts_with(b"PK")
    );
    assert!(
        fs::read_to_string(dir.join("a-002/preview.svg"))
            .unwrap()
            .contains("polyline")
    );
}
#[test]
fn pi_capture_only() {
    let t = tempdir().unwrap();
    let stream = "{\"type\":\"session\",\"version\":3}\n{\"type\":\"agent_start\"}\n{\"type\":\"message_update\",\"assistantMessageEvent\":{\"type\":\"text_delta\",\"delta\":\"Hello\"}}\n{\"type\":\"agent_settled\"}\n";
    let v: Value =
        serde_json::from_str(&cli(t.path(), &["pi-events", "--json"], stream, 0)).unwrap();
    assert_eq!(v["events"][2]["text"], "Hello");
    assert_eq!(v["settled"], true);
    cli(t.path(), &["pi-events"], "{}\n", 4);
}

#[test]
fn offline_operator() {
    let tmp = tempdir().unwrap();
    let path = tmp.path();
    cli(path, &["init"], "", 0);
    fs::write(path.join("sample.rs"), "pub fn demo() {}\n").unwrap();
    let view = cli(
        path,
        &["chat"],
        "/list\n/read sample.rs\n/search demo\n/exit\n",
        0,
    );
    assert!(view.contains("sample.rs") && view.contains("pub fn demo()"));
    assert!(!path.join(".sinter/runtime/sessions").exists());
    let d = json(path, &["doctor", "--json"]);
    if d["freecad_adapter_present"] != true || d["sandbox_available"] != true {
        return;
    }
    fs::write(
        path.join("plate.json"),
        include_str!("../examples/spacer.json"),
    )
    .unwrap();
    let result = json(path, &["plate", "plate.json", "--json"]);
    assert_eq!(result["artifact"]["valid"], true);
    let view = cli(path, &["resume"], "/artifacts\n/exit\n", 0);
    assert!(view.contains("valid true"));
}

#[test]
fn tty_entry_has_a_real_turn_budget() {
    let tmp = tempdir().unwrap();
    let script = r#"
import os, pty, subprocess, sys
master,slave=pty.openpty()
p=subprocess.Popen([sys.argv[1]],stdin=slave,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
os.write(master,b'/init\n/demo\nshow map\n/exit\n')
out,err=p.communicate(timeout=5)
assert p.returncode==0 and b'SINTER' in err and b'file.read' in out and b'Current read' in out,(out,err)
"#;
    let result = Command::new("/usr/bin/python3")
        .current_dir(tmp.path())
        .env_clear()
        .env("PATH", "/usr/bin")
        .args(["-I", "-c", script, env!("CARGO_BIN_EXE_sinter")])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

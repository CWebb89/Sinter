//! Offline CLI checks: no listener, no inherited credentials.
use serde_json::Value;
use std::{fs, os::unix::fs::symlink, path::Path, process::Command};
fn cli(home: &Path, args: &[&str], success: bool) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_sinter"))
        .current_dir(home)
        .env_clear()
        .env("HOME", home)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), success, "{out:?}");
    String::from_utf8(if success { out.stdout } else { out.stderr }).unwrap()
}
fn config(home: &Path) -> std::path::PathBuf {
    let dir = home.join(".config/sinter");
    fs::create_dir_all(&dir).unwrap();
    dir.join("providers.toml")
}

#[test]
fn example_and_selection_are_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let example = cli(h, &["models", "example"], true);
    assert!(!h.join(".config").exists());
    fs::write(config(h), example).unwrap();
    let get = |args: &[&str]| serde_json::from_str::<Value>(&cli(h, args, true)).unwrap();
    let profiles = get(&["models", "list", "--json"]);
    assert_eq!(profiles["profiles"].as_array().unwrap().len(), 3);
    for (name, protocol, auth) in [
        ("openai", "responses", "bearer"),
        ("claude", "messages", "x-api-key"),
        ("local", "chat", "none"),
    ] {
        let c = get(&["models", "check", name, "--model", "override", "--json"]);
        assert_eq!(c["protocol"], protocol);
        assert_eq!(c["model"], "override");
        assert_eq!(c["auth"], auth);
        assert_eq!(c["live_checked"], false);
        assert_eq!(c["credential_checked"], false);
    }
    assert_eq!(get(&["models", "check"])["profile"], "openai");
    let local = "http://127.0.0.1:11434/v1/chat/completions";
    let out = Command::new(env!("CARGO_BIN_EXE_sinter"))
        .env_clear()
        .env("HOME", h)
        .env("SINTER_ENDPOINT", local)
        .args(["models", "check", "claude"])
        .output()
        .unwrap();
    assert!(
        !out.status.success()
            && String::from_utf8(out.stderr)
                .unwrap()
                .contains("no endpoint overrides")
    );
    assert!(cli(h, &["models", "check", "unknown"], false).contains("unknown profile"));
    assert!(
        cli(
            h,
            &[
                "models",
                "probe",
                "claude",
                "--send-to",
                "https://invalid.example/v1/messages"
            ],
            false
        )
        .contains("no transmission")
    );
}

#[test]
fn reject_untrusted_or_ambiguous_configuration_without_echoing_it() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let path = config(h);
    let example = include_str!("../src/providers.toml");
    let local = "http://127.0.0.1:11434/v1/chat/completions";
    for bad in [
        example.replace("api.openai.com", "other.example"),
        example.replace("api.anthropic.com", "other.example"),
        example.replace("SINTER_KEY_OPENAI", "HOME"),
        example.replace("SINTER_KEY_OPENAI", "synthetic-private-marker"),
        example.replace("SINTER_KEY_ANTHROPIC", "SINTER_KEY_OPENAI"),
        example.replace("auth = \"none\"", "auth = \"bearer\""),
        example.replace("key_env", "api_key"),
        example.replace(local, "http://127.0.0.1.example/v1/chat/completions"),
        example.replace(local, "http://127.0.0.1:88888/v1/chat/completions"),
        example.replace(
            local,
            "https://key:synthetic-private-marker@other.example/v1/chat/completions",
        ),
        example.replace(
            local,
            "https://other.example/v1/chat/completions?synthetic-private-marker",
        ),
        example.replace(local, "https://other.example/v1/messages"),
        format!("{example}\napi_key = \"synthetic-private-marker\""),
    ] {
        fs::write(&path, bad).unwrap();
        assert!(!cli(h, &["models", "check"], false).contains("synthetic-private-marker"));
    }
    let real = h.join("real.toml");
    fs::rename(&path, &real).unwrap();
    fs::write(&real, example).unwrap();
    symlink(&real, &path).unwrap();
    assert!(cli(h, &["models", "check"], false).contains("symlink"));
    let repo = h.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(config(&repo), example).unwrap();
    assert!(cli(&repo, &["models", "check"], false).contains("outside repositories"));
}

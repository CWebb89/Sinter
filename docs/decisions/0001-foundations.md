# Local v1 decisions
* One Rust crate; clap for typed help, serde with TOML for portable intent and
  JSON for local records. Unknown fields fail rather than changing policy silently.
* Keep all six namespaces. Local runtime is excluded via a nested ignore file.
  Plain Markdown is canonical; no private index service.
* Prefer exclusive files, atomic replacement, kernel locks and content digests
  to a database. Not protection from a malicious local account.
* Prefer a bounded detached file snapshot over linked Git administrative data:
  a nested Git worktree can expose primary refs. Only explicit apply integrates.
* Require a successful Linux namespace backend for checks. No host fallback.
  An authorized manual editor is outside containment, not a managed process.
* Keep adapter requests data-only. Manual and offline scripted paths first;
  provider-specific streaming and billing stay outside the state machine.

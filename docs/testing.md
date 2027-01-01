# Local gate

**Current acceptance:** [native tests, release gates, transport and
benchmarks](evolution/results.md). 35 tests passed including the 15 below.
New dependency ureq 3.5.2 with rustls, see Cargo.lock. CAD tests require
system Python FreeCAD modules; they return early on missing dependencies.
Default tests offline. Separate loopback-only tests require explicit scope.

## Original deterministic baseline

Arch Linux x86_64. Toolchain and baseline in implementation-plan.md.
Cargo.lock pins clap 4.6.10, serde 1.0.230, serde_json 1.0.157, toml
1.2.3+spec-1.1.0, sha2 0.10.9, tempfile 3.27.0, anyhow 1.0.105 and
libc 0.2.192. Use a populated offline cache. No install, provider keys,
network listener, external CI runner or real project required. No library
doctest target or optional features. Tests use Git, grep, Python 3 and
standard /usr/bin tools. Run sequentially from the project root (Fish):

```fish
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- sh -ec 'cargo fmt --all -- --check && cargo check --workspace --offline --locked && cargo test --workspace --offline --locked && cargo clippy --workspace --all-targets --offline --locked -- -D warnings && cargo build --release --offline --locked'
target/release/sinter doctor --json
```

Original local results: fmt passed, check passed, tests 4 unit + 11 integration
passed, 0 failed/ignored, clippy passed with warnings denied, release built.
Sandbox probe true. On unsupported hosts some tests exercise denial or
return early: a green count alone does not certify isolation. Require
doctor plus the complete [benchmark](benchmarks.md). The README Fish block
ran from this checkout under the same cap with user/system Git configs disabled;
observed verified → reviewed → dry run → applied, primary 41 → 42,
unstaged change. No credentials or Pi session used.

Coverage: discovery and additive migration, wrong kinds, symlink and traversal
denial, configuration failures, minimal environment and hidden runtime,
private-name refusal, true/false/fake PASS, output limits, required/optional,
absent tool, read-only source, timeout with descendant, busy lock, SIGKILL
and cancellation, attempt history, tampered snapshots/evidence, scope,
stale source and dirty destination, apply, handoff, proposal freshness,
denied provider and mock requests. Disposable Git tests use the explicit
initial index, not a real commit. No shell scripts installed or cloud CI
configured on this unborn, remote-free project.

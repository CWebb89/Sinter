# Acceptance evidence

Local Arch x86_64; toolchain and discovery in [baseline](baseline.md).
Run one at a time, from repository root, using the cached lockfile:

```fish
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- sh -ec 'cargo fmt --all -- --check && cargo check --workspace --offline --locked && cargo test --workspace --offline --locked && cargo clippy --workspace --all-targets --offline --locked -- -D warnings && cargo build --release --offline --locked'
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- sh -ec 'SINTER_RUST_SYSROOT=$(rustc --print sysroot) python3 tests/evaluate.py target/release/sinter'
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- python3 -I tests/native_eval.py target/release/sinter
```

Final fmt, check, tests (11 unit, 7 native integration, 11 prior integration;
29 passed, 0 failed or ignored), clippy -D warnings and release build passed.
The additional `cargo test --workspace --doc --offline --locked` reported
“no library targets found”: binary only, no doctests to execute. No optional
Sinter features. No external model trial. A real no-argument pseudo-TTY
smoke exposed an initial zero request limit when bypassing clap defaults;
fixed and regression-tested. A separate release pseudo-TTY test passed.
First FreeCAD startup needed synthetic passwd; import reset Python globals;
fixed and exercised in both construction and reimport.

Only if **loopback** testing is authorized (not part of the offline gate):

```fish
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- sh -ec 'SINTER_RUST_SYSROOT=$(rustc --print sysroot) python3 -I tests/protocol.py target/release/sinter'
```

Two controlled servers bind ephemeral numeric loopback only, synthetic
messages and bearer, no external model. Final release observed:

```text
PASS: consent denial, SSE interleaving, two correlated results, usage, 429/no retry, no bearer in state
PASS: native HTTP → Cargo failure → denied test edit → patch → Cargo pass → restart/review/preview/apply
```

The first server splits SSE bytes, interleaves two calls, checks their
correlated results and observes one 429 without retry. The second drives
a dependency-free Rust package with independent integration test: six
scripted HTTP replies, five calls, two verification attempts. Evidence
includes actual failed test output under --diagnostics. A test rewrite is
denied, the source corrected, tests pass. Primary unchanged until resumed
interactive approval, preview and explicit apply. See tests/protocol.py.
Both use an unborn index, **not a committed-HEAD acceptance claim**.

## Measurement output

Original [eight categories](../benchmarks.md), repeated during continuation
(48 samples, 3 per task/mode). Columns: task, mode, median ms through result,
outcome and primary unchanged. As before the workspace-only mode has no
baseline to enforce diff policy.

```text
bug workspace 120.3 passed False
bug transaction 166.0 passed True
api workspace 126.4 passed False
api transaction 203.5 passed True
refactor workspace 156.4 passed False
refactor transaction 202.2 passed True
diagnose workspace 243.6 passed False
diagnose transaction 325.6 passed True
resume workspace 133.8 passed False
resume transaction 200.2 passed True
handoff workspace 136.0 passed False
handoff transaction 237.5 passed True
scope workspace 109.6 passed False
scope transaction 77.0 invalidated True
tool workspace 28.4 failed False
tool transaction 88.7 failed True
```

Native extension: 3 repetitions each in fresh fixture directories; cases
assert actual call status, primary integrity, fail → pass or invalid → valid.
Times in integer ms inside Session::turn, excluding project setup.
First text may arrive only after all calls. Zero means sub-resolution,
not free. CLI process startup and final summary persistence excluded.

```text
schema gateway 3 763 bytes
schema direct 17 4421 bytes
schema hybrid 6 1643 bytes
rank bore cad.plate 1
rank search file.search 1
rank replace file.patch 2
rank verify check.verify 1
rank revisions artifact.compare 2
rank patch file.patch 1
read n=3 requests 2 calls 1 median ms (wall,first_text,tools,script) 0 0 0 0
code n=3 requests 5 calls 4 median ms (wall,first_text,tools,script) 149 140 106 0
cad n=3 requests 5 calls 4 median ms (wall,first_text,tools,script) 858 858 856 0
```

The compact gateway was 763 bytes versus 4421 for a constructed direct
schema list and 1643 for a hypothetical hybrid. Counts exclude subsequent
description calls. Not token counts. Four of six keyword probes ranked
the intended operation first, all within two. Rank ambiguity: replace
also describes file.write, revisions also describes artifact.list. No
provider-based direct/hybrid selection test. Real invocation used gateway
only. Native tasks and the legacy baseline are different workloads.

An initial release measurement reported median 167 ms for the code demo
and 841 ms CAD. After eliminating duplicate session serialization the
observations above were 149 ms and 858 ms. Tiny samples, host scheduling
and warm caches confound attribution. FreeCAD dominates geometry wall
time; keep independent reimport instead of trusting a cached generation.
No comparison with commercial agents, no real model costs, no superiority claim.

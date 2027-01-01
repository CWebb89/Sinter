# Offline runtime evaluation

Reproduce after the release build from [testing](testing.md). Fish:

```fish
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- sh -ec 'SINTER_RUST_SYSROOT=$(rustc --print sysroot) python3 tests/evaluate.py target/release/sinter'
```

[Evaluator](../tests/evaluate.py) generates original disposable Rust projects
and drives the real CLI. It supplies known edits, not model completions.
Same task-specific staged files, objective, frozen check and toolchain in
each pair. An unborn Git index substitutes for a commit so no commit is
required. A protected gate compiles Rust tests with rustc --test in the
sandbox. The external driver checks files, gate identity, evidence fields,
negative outcomes and primary integrity, and exercises explicit integration
after positive transaction results. Workspace mode mutates only disposable
fixtures directly and checks them afterward. Transaction mode uses detached
editing and independent diff enforcement.

## Observations

Raw harness output: task, mode, median wall milliseconds (3 repetitions),
verification outcome, primary source and gate unchanged before integration.
48 samples total. Fixed order, fresh directories, uncontrolled machine load.
Measurement starts after setup/contract inspection and ends at check result;
excludes later review and application. Times are not provider latency.

```text
bug workspace 97.7 passed False
bug transaction 200.3 passed True
api workspace 133.4 passed False
api transaction 199.9 passed True
refactor workspace 139.9 passed False
refactor transaction 200.4 passed True
diagnose workspace 227.9 passed False
diagnose transaction 300.4 passed True
resume workspace 143.3 passed False
resume transaction 160.6 passed True
handoff workspace 109.7 passed False
handoff transaction 223.5 passed True
scope workspace 120.7 passed False
scope transaction 75.7 invalidated True
tool workspace 27.5 failed False
tool transaction 87.3 failed True
```

* All six positive tasks passed 3/3 in both modes. Diagnosis includes a
  deliberate failing check and retry. Resume uses cancel/reopen; SIGKILL
  recovery is tested separately. Handoff changes from manual to mock with
  earlier file identity retained. Direct workspace runs do not pay these
  coordination costs or exercise equivalent recovery.
* Transactional primary unchanged 24/24, direct editing 0/24 by design.
  Protected gate edit rejected 3/3 before running commands; workspace-only
  passed 3/3 because behavior still matched and there was no earlier baseline.
  Missing compiler classified unavailable in both modes, never a pass.
* Transactions cost more on every positive fixture. They perform extra Git
  subprocesses, source copies, hashing, locking and durable writes. Session
  switching also starts extra CLIs. A redundant workspace sandbox probe was
  removed during development; no isolated speedup claimed. Profile large
  trees and fsync cost before adding caching. Do not drop content checks.
* Not a Pi, Codex or Claude comparison. No model calls. Token cost, private
  context and quality of autonomous reasoning are unknown. For a later
  authorized comparison use identical starting commits, model/version,
  tool rights, budgets and external evaluator; randomize order and report
  dispersion, failures, observed usage and recovery across multiple trials.

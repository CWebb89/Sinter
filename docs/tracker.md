# Delivery ledger — local preview

**Current:** [native continuation tracker](evolution/tracker.md), including
the HTTP coding fixture, 35 tests, FreeCAD reimport and remaining live
acceptance. The ledger below records the earlier baseline.

## Original runtime increment

No Git revisions before or after: unborn main, no remotes. Original inputs
retained (see [inventory](implementation-plan.md)); local changes unstaged.
No install, commit, push, release publication or model traffic. This is a
tested offline increment, **not** full production acceptance.

| Milestone | State | Evidence / boundary |
|---|---|---|
| 0 audit | Complete with evidence | Starter panic reproduced, zero tests, versions and original digest in inventory; [reference availability](research/references.md). |
| 1 workspace | Complete with evidence | First 2 binary tests: additive legacy migration, read-only discovery, symlinks and invalid schemas. Initial unused code warnings resolved. |
| 2 checks | Complete with evidence for local v1 | Actual bwrap checks including intentional failure, fake PASS, timeout, bounded streams, unavailable tools, approval and required/optional tests. [Limitations](security.md). |
| 3 transactions | Partial | Explicit initial-index Git path: isolation, replay/apply, attempt retention, scope, drift, lock, SIGKILL recovery, cancellation and tampered evidence tested. Default committed HEAD path implemented but not exercised. No automated run removal. |
| 4 context and adapters | Partial | Proposal freshness, manual → mock handoff, refusal of protected edit and managed Pi covered. Pi manual instructions only. Managed providers blocked. |
| 5 delivery | Complete with evidence for offline subset | [Gate](testing.md): 15 tests, lint, format, check, release, Fish smoke. [Evaluation](benchmarks.md): 48 samples. No external comparison. |

## Next work, in order

1. Runtime maintainer: after explicit fixture-commit approval or provision
   of a trusted disposable repository, test committed HEAD, changed branch,
   conflicting destination and multi-worktree refusal. Add power-loss
   fault injection at evidence publication/application boundaries.
2. Security maintainer: review Git config and race assumptions, move
   writable path operations to directory handles, enforce aggregate cgroup
   and disk limits, test additional distributions. Design opt-in archival
   with exact ownership, evidence retention and confirmation. No auto-clean.
3. Runtime maintainer: profile larger committed trees and vendored Cargo
   projects; evaluate safe diagnostic excerpts without leaking raw logs.
   Add CI only with a known target runner and namespace support.
4. Integration maintainer and owner: authorize upstream research separately,
   validate YoAgent licensing/API and Pi event handling, sandbox a broker
   with test doubles. Only then separately authorize providers, budgets
   and a fair matched comparison. Owner chooses licensing before publishing.

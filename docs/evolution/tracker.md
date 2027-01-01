# Release status — native local preview

Existing repository, unborn main, no staged content, commits or remote
publication. All files remain local. Previous baseline and test fixtures
preserved. [Evidence and exact checks](results.md).

| Increment | State | Evidence / remaining acceptance |
|---|---|---|
| A native slice | Implemented, protocol-tested | Actual TTY startup, read tool feedback, second turn, session reopen, SSE interleaving, malformed/disconnected stream and duplicate ID tests. |
| B engineering loop | Partial | 17 operation registry; real edit/test/diagnose path, scoped staging, independent failure and pass, preview/application. Disposable staged index only. Committed HEAD and changed branch acceptance outstanding. |
| C daily harness | Partial | Named profiles, endpoint grants, bounded requests, checkpoints, compaction, diagnostics, resume, headless events. No live LLM, vision, hard currency accounting or managed Pi. |
| Native providers | Implemented, protocol-tested | Chat, Responses and Messages; synthetic HTTP, correlated v1 history across three providers, credential isolation, disconnects, redirects, quota and duplicate rejection. No live model validation. [Guide](native-agent.md). |
| D engineering | Implemented, locally tested | FreeCAD 26.3.0 actual editable spacer and STEP/STL roundtrip, invalid→valid revisions and SVG. Not general CAD. |
| E hardening | Partial | 35 tests and independent protocol script; legacy and native benchmark observations. Serial only, no broad plugin loader, no competitive model trial. |
| F handoff | Local evidence delivered | README, guides, command traces, limitations. Production readiness not established. |

## Continue here

1. Owner decision: provide a trusted disposable committed fixture or explicitly
   approve two **fixture-only** commits (base and drift) in a new temporary
   repository. Runtime maintainer: exercise default HEAD, branch changes,
   conflicts, cancellation during integration, recovery and evidence replay.
   No commits to the Sinter checkout requested.
2. Owner decision: optional live acceptance after selecting an endpoint,
   model and budget. Use synthetic input only, up to two requests, measured
   usage where available, no paid retry. Never grant a provider access
   to real projects by default. No credentials in chat.
3. Engineering: race-resistant directory handles, aggregate resource/storage
   caps, confidential-data review, tighter session crash reconciliation,
   larger vendored Cargo fixtures, longer cross-provider sessions and real
   routing evaluation. Test adapters on additional Linux distributions.
4. Optional integrations: verify YoAgent upstream under separate research
   permission. Managed Pi needs a trusted isolated broker; no current
   dependency on it. No app automation, manufacturing or telemetry.

# How a request travels

For the new top layer see [the native loop](evolution/how-sinter-works.md).
main dispatches chat, ask, task, demo and resume to agent.rs; model.rs
implements provider I/O; fabric.rs routes typed requests; artifact.rs and
plate.py handle geometry. The lower layers remain independently usable:

    main.rs — clap, exit codes, JSON or display
      workspace.rs — discovery, layout, checked I/O
      context.rs — selective export, freshness, proposals
      contract.rs — frozen intent, scope, SHA-256 identity
      run.rs — transaction, transitions, checkpoints, approval
        source.rs — Git base, detached copies, patch replay
        adapter.rs — bounded input → optional edit request
        execution.rs — authorization, isolated checks, results

Example: run verify loads and validates a manifest under a directory lock.
The approval digest must match the exact frozen TOML and Markdown. The
runtime compares maps of path → (SHA-256, executable bit), then freezes a
fresh copy separate from the editor. A scope violation suppresses execution.
Otherwise each check gets a new sandbox. Actual process outcomes go into
the event history. The runtime rechecks source and patch identity, writes
a new evidence file and atomically replaces the manifest. Review and apply
read that evidence independently of adapter messages. No model loop is needed.

Flat storage favors inspection over large-scale queries. The manifest embeds
ordered events, so state and history change together instead of coordinating
two append/replace protocols. This rewrites history on disk, not a signed or
append-only audit service. Files and their directory are synced on manifest
replacement. Other exclusive creations are not a multi-file atomic transaction.
See [recovery](runs.md) and [decisions](decisions/0001-foundations.md).

Single binary, synchronous use cases, threads only for blocking streams.
Direct dependencies: clap (parser), serde/serde_json/toml (schemas),
anyhow (context chains plus typed exit classes), sha2 (content identity),
tempfile (exclusive scratch and atomic persistence), libc (signals and open
flags). Cached direct package manifests declare MIT OR Apache-2.0. Exact
versions in Cargo.lock. Native HTTP adds ureq and rustls. No upstream agent source or service SDK embedded.

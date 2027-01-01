# Security boundary and operator responsibilities

**Use on a trusted single-user Linux host.** The operator, installed tools,
kernel, Git administration, local runtime storage and chosen physical root
are trusted. Source, contract text, tool output, knowledge and adapter
requests are not grants of authority. Never give an untrusted agent a host
shell, direct runtime access or control of Sinter's CLI. Digests are public
confirmation tokens, not credentials or signatures. A user or manual agent
with the same OS access can forge the entire history. Treat a supplied
runtime directory as untrusted; start with portable files only.

| Operation | Enforcement |
|---|---|
| Inspect | No build or agent execution. doctor separately probes bwrap with true. |
| Mock | One scoped UTF-8 file request, matching handoff and expected old digest or exclusive new file. No shell, provider or approval tools. |
| Manual | Human-managed editing only. Scope is checked on diff, not OS containment of an editor. |
| Check | Explicit frozen digest, working namespace backend, read-only fresh snapshot, bounded command. No host fallback. |
| Integrate | Current passing evidence, exact review, clean base, patch replay, dry run, explicit token; no commit, branch write or push. |

## Check backend

Linux merged /usr only. /usr/bin/prlimit launches /usr/bin/bwrap with
unshared namespaces including PID and network, no nested user namespace,
dropped capabilities, private session, die-with-parent, private /proc and
/dev, /usr and /work read-only, 128 MiB tmpfs /tmp. No host home, auth
configuration, inherited environment, service endpoint or writable source.
PATH=/usr/bin, HOME=/tmp, LANG=C, Cargo offline and target under /tmp.
Network namespace isolates external connectivity; this is not syscall
filtering or a ban on intra-sandbox loopback. No live network tests.
Only if explicitly set by a trusted operator, SINTER_RUST_SYSROOT exposes
that entire installed toolchain read-only under /opt/rust and prepends its
bin. Use only a dedicated public toolchain, never a home or credentials
directory. The environment record hashes the path, not compiler contents.

Sequential checks. prlimit bounds address space (2 GiB per process), file
size (64 MiB), descriptors (256), user process count (1024), no core dumps.
Timeout, SIGINT/SIGTERM and cancel requests stop the owned launcher; PID
namespace teardown and parent death settings handle descendants. Streams
are drained concurrently. Only byte counts, truncation and SHA-256 of the
first 64 KiB per stream are stored. No raw check logs. Native --diagnostics explicitly opts into filtered excerpts of at most 1500 characters per stream; do not enable on confidential builds. These limits are
not aggregate cgroup CPU/memory guarantees; use a supervising resource cap.
No seccomp profile or protection from kernel exploits, side channels,
hostile installed tools, disk exhaustion across runs or all denial of service.
Do not execute genuinely hostile code. A failed probe disables verification.

## Native model and artifact boundary

A real model requires trusted user configuration and an exact full URL
grant. Only ~/.config/sinter/providers.toml under a trusted absolute HOME,
not a project config. Config and directories through HOME must be
owner-controlled and not group/world writable. No links or repositories
in this path. Keep these directories stable. Profiles are public metadata,
not a secret store. Never embed secrets in URLs, model IDs or names.
A trusted launcher supplies dedicated SINTER_KEY_ variables; only the
selected reference is resolved after consent. Named profiles cannot use
SINTER_API_KEY or arbitrary environment names. The two starter cloud
names are pinned to official destinations. Other keys depend on the trusted
operator binding them to the right URL in the service definition. Legacy
SINTER_API_KEY is optional and scoped by operator-set SINTER_ENDPOINT;
never leave it set when changing destinations. A compatible API does not
make a credential transferable.

No key lookup for list/check. Probe is a separate, chargeable one-request
opt-in without workspace data. /use and model changes revoke prior transfer
consent, not previous task permissions; use /readonly as well. No host
execution from tool JSON. Git and sandbox launcher environments are cleared.
Avoid persistent shell exports: the trusted process environment, memory and
same-user processes are not a vault. Literal reflection guards are not
protection against a malicious provider encoding or disclosing its own key.
HTTPS except numeric loopback; no redirects or automatic retries. The project must be
safe to share **before granting**: prompts, selected text, past tool outputs,
edits and optional diagnostic excerpts are retained locally and can reach
that endpoint, including after switching providers. Marker-based scrubbing
is best effort, not a secret scanner. The model and endpoint can lie.
No automatic currency enforcement. Consult [limits](evolution/native-agent.md).

The separate geometry backend runs a fixed embedded adapter with numeric
parameters. It alone gets fresh writable artifact scratch, no project
mount, read-only generated files for reinspection, and synthetic identity.
45 seconds per process. No arbitrary CAD macro or foreign document API.
The optional Pi event bridge reads stdin and grants no actions.

## Storage and Git

The runtime stores private **source copies**, snapshots, arguments and
objective text. Supply sanitized inputs only. Common private names (.env,
.ssh, .aws, credentials.toml etc.) and hardlinked source files are rejected;
this is not secret scanning. A digest can leak low-entropy data. Do not
put secrets in arguments, context, contracts, repositories or shared reports.
Control access, retention and backups. No automatic deletion of run history.

Git metadata operations are host-side, not check commands. Use an ordinary
locally administered primary checkout, not a received .git directory. Minimal
environment, global/system config disabled, hooks/fsmonitor off, no lazy fetch,
protocols disabled, no external diffs/textconv, local filters rejected.
Not a sandbox for malicious repository administration. Only regular UTF-8
paths. Symlink checks, no-follow reads, exclusive creation and advisory
locks protect normal use, not races with other writers, hardlink attacks
by the same user or arbitrary mount replacement. Keep the root stable,
stop editing for review/application and don't run concurrent Git operations.
Inspect binary patches and test changes separately. Hash equality checks
content, not transient edits restored byte-for-byte or correctness.

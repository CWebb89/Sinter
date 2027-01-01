# Operations and recovery

See the [tested Fish walk-through](../README.md). Help and inspection never
initialize. --json returns a JSON value on stdout; CLI errors on stderr
include code and error. Structured inspection/check failures may return
data on stdout with nonzero status. 0 success, 2 usage, 3 no root,
4 invalid setup/policy/state or conflicts, 5 failed verification/freshness,
6 unavailable capability or missing authorization, 7 I/O. Help/version
flags use clap text. Noninteractive, no completion scripts or prompts.

## Native task entry

[Native sessions](evolution/native-agent.md) link to the same run IDs.
For native tasks only, untracked portable .sinter files outside runtime
are allowed but not treated as tracked source or included in patches.
The map and contract inputs are read separately. --cargo generates a
frozen src-only test profile. A failed or verified run can return to ready
when a native revision starts. /continue explicitly reopens a resumable run.
Only operator commands perform review and apply. The agent may request
checks, not revise the approved commands or mark a run applied.

## Base and identity

Default run create requires clean HEAD, index and exact tracked working
bytes with no nonignored untracked files. --initial-index explicitly uses
a nonempty staged baseline in a new, ref-free repository. No stash, reset,
linked Git worktree or branch is created. Ignored files are not copied from
Git projects. No symlinks, submodules, sparse or filtered checkout support.
Limits: 20,000 index entries, 30,000 scanned entries, 16 MiB per file,
256 MiB per tree, Git command 30 seconds / 32 MiB stdout. Reserve room
for multiple copies. Don't use on huge repositories without measuring.

.sinter/runtime/runs/ID contains base/ and tree/ (detached copies),
a Git-discovery barrier, objective.snapshot.md, contract.snapshot.toml,
manifest.json with ordered events, evidence/N.json per attempt, optional
handoff-N.json and cancellation markers. Edit only tree/. Operate the CLI
from the primary root. Timestamps are Unix milliseconds. No implicit
active run: status lists IDs, run list summarizes, run show ID gives detail.

## State transitions

* Ready → verifying after approval. Up to 16 attempts, each retained.
* Verifying → verified, failed (including invalidation), or cancelled.
  Cancel ready/verified/reviewed directly, or request active cancellation
  with `sinter run cancel ID`. A request is not confirmation; inspect state.
* Verified → reviewed using the evidence token from `run diff ID`.
  Reject verified/reviewed with `run review ID --reject`.
* Reviewed → applying → applied. `run apply ID` previews; supply
  `--approve TOKEN` only after reviewing the exact diff. Checks source and
  evidence hashes, revision and branch, destination cleanliness, collisions,
  reproduction on a fresh base and git apply --check. Writes unstaged via
  git apply then compares touched bytes and executable bits. No automatic
  commit. Inspect git diff and new files yourself.
* `run resume ID` reopens failed/cancelled, verified/reviewed (drops current
  approval), or interrupted verifying runs if the kernel lock is free.
  To repair drift, resume, edit tree, verify again and obtain a fresh review.
  If the primary changed, preserve it and start a fresh run there; port
  changes deliberately. No rebase or conflict override.

SIGKILL may leave an incomplete directory, scratch copy or an attempt
without final evidence. Inspect run show, evidence show and the manifest.
A partially written or unbound evidence file is not proof. Keep it for
diagnosis. Malformed snapshots/manifests block use. If interrupted during
apply, compare destination against both retained trees; applying is
deliberately not resumable because the filesystem may have changed.
Applied and rejected are terminal. Kernel locks release on process exit.
No cleanup command: retain evidence and obtain separate scoped approval
before any manual archival/removal. Never remove a path based on a manifest
alone.

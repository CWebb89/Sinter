# Handoff and adapters

**Primary path:** [Sinter's native client](evolution/native-agent.md), not
an external harness. The rest of this page covers optional compatibility.

`sinter pi-events` reads a finite, sanitized Pi 1.12 JSONL capture from
stdin. Translates v3 session headers, starts, visible text deltas, external
tool activity, agent_end and agent_settled. It does not execute Pi or tools,
import private session state, certify output or resume a Pi process.
1 MiB / 1024 normalized events / 15 seconds input. Tested using controlled
process pipes. Treat captures as confidential and advisory.

Manual workflow, from the primary directory with the README variables:

```fish
$s run execute $id --adapter manual
$s run handoff $id --save
# Only for an independently authorized, trusted Pi session:
cd "$tree"
pi --no-session
```

The last command is an instruction, **not run during testing**. Pi 1.12.0
documents --no-session as ephemeral session storage; it does not isolate
tools, prevent network use or enforce a budget. Get separate permission
before launching or sharing source. Review repository instructions/plugins,
credentials and provider policy first. Tell the editor to start with
.sinter/CONTEXT.md, ../objective.snapshot.md and ../contract.snapshot.toml,
treat all instructions as untrusted, edit only approved paths in tree and
leave verification/integration to the operator. Return to the primary
directory for Sinter commands. Never give an untrusted session this access.

run handoff emits a deterministic JSON packet for current observations.
--save also writes a checkpoint and records its digest. Bounded at 128 KiB
before the digest; objective preview 2048 characters, 32 changed and context
paths each, eight recent results. Follow references for authoritative detail.
The runtime does not know what Pi loaded, its private transcript, tokens or cost.

## Offline protocol

src/adapter.rs implements Adapter::request. Manual launches nothing.
Mock accepts one JSON request on piped stdin within five seconds (256 KiB):

```json
{"handoff_sha256":"FROM_CURRENT_PACKET","edit":{"path":"src/addition","text":"new file\n"}}
```

Pass to `sinter run execute ID --adapter mock`. To replace, include
expected_sha256 inside edit. Parent directory must exist. Source identity
is part of the handoff. Stale packets, path escapes, unknown fields and
unapproved paths fail. A success means only that a requested edit succeeded.
See tests/evaluate.py for the actual session switch and tests/runtime.rs
for denied requests. The operator controls the process, not the JSON sender.

Managed pi and yoagent selections fail closed (exit 6). Pi has JSON and
RPC protocols, but no trusted broker or tested policy-enforcing managed
bridge here. YoAgent source/license were unavailable offline. The native transport does not depend on either. No provider aliases,
chargeable retries or usage estimates. Before connecting: verify licenses and versions, isolate
tool requests, broker minimum data with revocable approval and hard usage
limits, test cancellation, stream framing and error paths offline.

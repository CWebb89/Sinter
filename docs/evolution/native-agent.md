# Native sessions and transport

## First connection (Fish)

1. Build as in [README](../../README.md); keep `set s "$PWD/target/release/sinter"`
   from the Sinter checkout. Start with `$s models example`. This prints the
   [complete starter file](../../src/providers.toml); no setup command
   edits your home, installs a server or downloads a model.
2. On first use, create the file yourself. Use a physical, owner-controlled
   home outside Git and Sinter workspaces; no symlinks or shared writes.
   Fish `>?` refuses to replace an existing file.

```fish
mkdir -p -m 700 "$HOME/.config/sinter"
$s models example >? "$HOME/.config/sinter/providers.toml"
nvim "$HOME/.config/sinter/providers.toml"
$s models list
$s models check local
$s models check openai
$s models check claude
```

3. Set the top-level `default` to a **profile name**. A service defines
   where requests and one credential may go. A profile selects a service,
   its exact model ID and optional `text_only = true`. Replace example IDs
   using the service's own documentation. Model availability, prices and
   context sizes are not inferred. Multiple profiles may use one service.
   Append, for example, replacing both placeholders:

```toml
[services.gateway]
protocol = "chat"
endpoint = "https://provider.example/v1/chat/completions"
auth = "bearer"
key_env = "SINTER_KEY_GATEWAY"

[profiles.work]
service = "gateway"
model = "REPLACE_WITH_PROVIDER_MODEL_ID"
```

4. Use a **different** credential issued by each service. Let an existing
   trusted password manager or launcher inject only the needed variables
   into the Sinter process. Never type keys in Sinter, command arguments,
   history, files or prompts. For example, **only if** you already use
   Secret Service with an entry tagged `service sinter-openai`, the
   following Fish function launches Sinter with a process-scoped variable
   (illustrative; no real keychain was used in testing):

```fish
function openai_sinter
    set -lx SINTER_KEY_OPENAI (secret-tool lookup service sinter-openai); or return 1
    test -n "$SINTER_KEY_OPENAI"; or return 1
    $s $argv
end
```

   Use `openai_sinter` instead of `$s` below for that setup. For switching
   within a single process have the launcher supply both approved services'
   variables; otherwise exit and resume with the other launcher. The
   example `local` service has `auth = "none"`, no key_env, and assumes an
   existing server at numeric loopback. It ignores all credential variables.
   A local address does not guarantee the server itself works offline.

5. **Optional live probe, potentially billable.** First inspect
   `$s models check openai`. Check validates only local structure, URL,
   declared features and credential **reference**. It never reads the
   key, validates the account or discovers models. Only if you approve:

```fish
$s models probe openai --send-to https://api.openai.com/v1/responses
```

   One streaming request, fixed “Reply with OK.”, 64 requested output
   tokens, no tools, workspace, session or retry. Success means a completed
   text response, not exact wording, reasoning or tool support. A provider
   can exceed limits or charge for failed requests. Set account limits.
   Use the same command with `claude` and its Messages URL or `local` and
   its configured Chat URL. No traffic just from selecting a profile.

6. From a sanitized project, initialize with `$s init` only if needed.
   `$s chat --profile openai --rounds 4` starts disconnected. Review /model,
   then /connect EXACT_URL. Ask a question. /models lists choices.
   /use claude or /use local MODEL_ID changes profile; /model MODEL_ID
   overrides only the selected model. Even a failed switch disconnects.
   /disconnect revokes transmission. Use /readonly to revoke task tools
   separately. Each fresh grant includes **existing bounded history**,
   project navigation, descriptors, selected files, edits, check summaries
   and enabled diagnostics. To withhold history, start a new chat, not resume.
   For an individual task use --profile NAME and optionally --model ID:

```fish
set url https://api.openai.com/v1/responses
$s ask 'Read the project map and explain it' --profile openai --send-to "$url" --rounds 3
$s task 'Repair the failing regression' --profile openai --send-to "$url" --cargo --rounds 6
$s sessions list
$s resume SESSION_ID --profile claude
```

   /status and /diff work disconnected. Review the evidence before /review
   DIGEST; /apply previews only. See recovery below. No automatic replay.

## Compatibility and troubleshooting

* `protocol` is chat, responses or messages. Provide an exact HTTPS URL
  ending respectively in /chat/completions, /responses or /messages;
  HTTP only on 127.0.0.1 or [::1]. No embedded credentials, query, fragment,
  redirects or configured proxy. Compatible servers must implement the
  streaming subset below. `auth` selects none, bearer or x-api-key explicitly;
  credentials are not inferred from the protocol. Use unique uppercase
  SINTER_KEY_ names. The two starter cloud references are restricted to
  official destinations. Third-party references are bound by trusted service
  configuration: never repoint one while retaining an old key.
* Legacy Chat still works: SINTER_ENDPOINT selects reserved profile env,
  SINTER_MODEL supplies the ID, SINTER_API_KEY is an optional bearer specific
  to that URL, SINTER_TEXT_ONLY=1 disables tools. Unset SINTER_ENDPOINT
  before choosing named profiles; it cannot override their URLs. Unset the
  old credential before changing legacy destinations. No implicit fallback.
* 401/403: check service, key injection and account permissions. 404: check
  exact path and model. 429: check quota before a new request. On interruption
  inspect session and run state first. Text-only mode omits tools, rejects
  tool histories and won't perform tasks. No attachments, vision, private
  reasoning replay, HTTP retry, pricing lookup or Pi authentication.

## Loop and wire formats

[profile.rs](../../src/profile.rs) parses configuration. Only an exact
grant creates [Connected](../../src/model.rs), which implements Provider
alongside Demo. Session::turn supplies v1 Chat-shaped messages, the gateway
schemas and turn/round IDs. [wire.rs](../../src/model/wire.rs) translates
on send without rewriting disk history. [stream.rs](../../src/model/stream.rs)
emits visible text and releases calls only on clean completion. A response
event records normalized stop/tool_calls and observed tokens (null if
unreported). Errors omit server bodies and are never treated as results.

| Protocol | Request and completion |
|---|---|
| Chat | messages, max_tokens, nested functions, tool_call_id. Indexed deltas, stop/tool_calls plus [DONE]; optional total_tokens. |
| Responses | instructions, input, store=false, max_output_tokens, non-strict flat functions. Match streamed arguments, completed items and response.completed snapshot. Return function_call_output by call_id, not item ID. Optional total_tokens. |
| Messages | anthropic-version 2023-06-01, system, messages, max_tokens, input_schema. Indexed text/tool_use blocks, partial JSON, end_turn/tool_use then message_stop. Group correlated tool_result blocks in one user turn. Sum input, cache creation/read and final cumulative output when reported. |

New service speaking one of these protocols? Add a service and profile,
not Rust. A different protocol requires a reviewed codec: add a Protocol
variant, endpoint validation, request mapping and bounded terminal-event
decoder (or implement Provider for a different transport). Preserve call
IDs, tool schemas and exact grants. Never run a tool from a decoder.
Add offline fault cases and a synthetic transport fixture before live use.

Use --events on a headless ask/task for JSONL input/request, text delta,
call, result, verification, completion and summary records. --json instead
returns the final result. Diagnostics/errors use stderr. Failure of a required
gate or requested plate validation exits 5; missing provider approval 6;
transport or protocol errors normally 4. Use sessions show ID to see
observable messages and tool results; text chunks are ephemeral. Summaries
are historical, not current review tokens.

Bounds per turn: 8 KiB prompt, first 2048 map characters, 72 KiB recent
whole-turn history, 96 KiB encoded HTTP request, 2 MiB SSE, 8192 frames,
8 calls per reply, 24 per turn including up to 6 process/geometry requests,
1–10 requests (--rounds), 60 seconds per HTTP request, 20 seconds per
blocking read, 64,000 observed total tokens checked after each response.
Five-minute admission window, not a hard deadline on an already-running
check; frozen checks have their own timeouts. No guaranteed currency cap
or provider tokenizer. A compact carry-forward preserves first objective
and recent transaction/verification references; omitted constraints must be
reconfirmed. It does not summarize all prior conversations.

## Recovery

runtime/sessions/ID/state.json v1 contains bounded role history, event
records, root, turn, pending marker and linked run. Maximum 100 turns and
10 MiB serialized session. Input, request intent and calls are checkpointed
before dispatch, results afterward. Duplicate call IDs are refused within
the session. Resume alone never reissues a request. Ctrl-C is cooperative;
a blocking network read can take until timeout. Inspect /status, /diff,
 /artifacts and evidence show RUN_ID after interruption. /ack acknowledges
an ambiguous batch; preserves its events but replaces incomplete wire
history with the original prompt and interruption notice. Do not repeat a
consequential task until reconciled. /continue reopens a resumable run,
not an applying/applied run. /cancel requests a run transition; during a
check use Ctrl-C or a separate run cancel ID process. /readonly revokes
transaction and plate access. Resume without --cargo/--contract reads the
primary checkout, not an implicit write grant. Re-authorize the same
profile to continue editing. A different provider can see saved history
only with a fresh explicit transfer grant.

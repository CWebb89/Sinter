# Sinter — native engineering harness

Start a terminal session, give a configured model a task, watch it call
project tools and review the resulting change. Sinter owns the model loop,
session history and tool permissions. Checks run separately from the model.
**No Pi required.** The HTTP client is protocol-tested, not live-model
validated. Sinter does not include an LLM or borrow an account.

## First five minutes — no key, no installation

From this repository in Fish, with Cargo dependencies cached locally:

```fish
systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=2G -- cargo build --release --locked --offline
set s "$PWD/target/release/sinter"
$s doctor
$s demo code
```

**This is a scripted model on real tools.** It reads a file, observes a
failed check, replaces 41 with 42 in a detached tree and verifies again.
The demo keeps a disposable project under the temporary directory. Copy
the printed **Reopen** command. At the prompt:

1. Type `/status`, then `/diff`. The original still contains 41.
2. If the diff is right, copy the displayed `/review DIGEST` command.
3. Type `/apply` for preview only. Then `/apply DIGEST` writes the reviewed
   change in this disposable project, without committing it. Alternatively
   use `/reject` on a verified or reviewed run.
4. `/exit` closes. Reopen again to inspect state. No service is running.

Try `$s demo read` or `$s demo cad` too. The latter makes two revisions
of a spacer in **real FreeCAD**, reopens STEP/STL and reports which met the
dimensions. Open the printed artifact directory, then a-002/preview.svg.
For your own numeric inputs without a model, use the
[plate guide](docs/evolution/cad-and-geometry.md).

## Use your own project

```fish
# Keep $s from above. Change into your chosen project first.
$s
```

In a terminal this opens chat. Type /init only if you intend to add the
workspace. Offline, try /list, /read src/main.rs, /search TODO, /context
or /demo and a prompt. These operator reads use the primary checkout.
`$s chat` also accepts piped lines. Use `$s sessions list`, `$s resume`
or `$s resume SESSION_ID`. Launch and exit alone do not write.

## Bring your own model

Choose a **profile** (service + model), not a backend process. Sinter speaks
OpenAI Responses, Anthropic Messages and streaming Chat Completions
(including compatible third-party and local servers). All three passed
synthetic HTTP fixtures; no live model or example model ID has been validated.

One-time Fish setup, outside any repository. Skip creation if you already
have a file. `>?` refuses to overwrite it. Sinter never writes this file.

```fish
mkdir -p -m 700 "$HOME/.config/sinter"
$s models example >? "$HOME/.config/sinter/providers.toml"
nvim "$HOME/.config/sinter/providers.toml"
$s models list
$s models check openai
```

Set `default` and edit the example model IDs to match your account or
running server. **No keys in TOML.** Have a trusted secret launcher set
`SINTER_KEY_OPENAI` and/or `SINTER_KEY_ANTHROPIC` only for Sinter. The
`local` example needs no key. Neither list nor check reads a key or
contacts a server. If upgrading, unset SINTER_ENDPOINT to use profiles.
See [setup, third-party keys and live probe](docs/evolution/native-agent.md).

In a **sanitized** initialized workspace, start with `$s chat --profile openai --rounds 4`.
Type `/model` to inspect your choice. Only if you approve sending prompts,
history, workspace map and selected tool results, type the exact connect
command shown. Requests can cost money; set limits at your provider first.

```text
/connect https://api.openai.com/v1/responses
Locate the entry point; cite paths.
/models
/use claude
/connect https://api.anthropic.com/v1/messages
Explain what the previous model found.
/exit
```

Switches disconnect first. Use `/model MODEL_ID` to change just the model.
Start a **new chat** to avoid sharing prior turns. `$s sessions list` and
`$s resume SESSION_ID` reopen offline. Use /status, /diff and the displayed
/review DIGEST for a verified change. /apply alone is a preview.

For one request or task, use --profile and optionally --model MODEL_ID.
The following uses the sample local service; it must already be running:

```fish
set url 'http://127.0.0.1:11434/v1/chat/completions'
$s ask 'Locate the entry point; cite paths.' --profile local --send-to "$url" --rounds 4
```

Start read-only. On a clean small Rust project with vendored or no dependencies,
select /cargo before a repair request; /readonly revokes writes. For rustup
make just the installed toolchain available, not the Cargo cache:

```fish
set -gx SINTER_RUST_SYSROOT (rustc --print sysroot)
$s task 'Repair the failing regression without changing tests' --cargo --diagnostics --profile local --send-to "$url" --events
```

--cargo freezes an src-only scope with cargo test --offline --locked.
--diagnostics allows filtered output excerpts in records and model input.
Use --contract ID --approve DIGEST instead for other languages. There is
no unrestricted shell. Review and apply are **your** actions. Primary
checkout with clean committed HEAD is the default; local tests used
--initial-index in disposable, ref-free repositories. Committed-base
acceptance remains outstanding. Review [security boundaries](docs/security.md).

[How it works](docs/evolution/how-sinter-works.md) ·
[Model configuration and recovery](docs/evolution/native-agent.md) ·
[17 operations](docs/evolution/capability-fabric.md) ·
[Learning path](docs/evolution/learning-path.md) ·
[Acceptance ledger](docs/evolution/tracker.md) ·
[Measurements](docs/evolution/results.md).

Tested on Arch Linux x86_64, Rust/Cargo 1.101.0, Git 2.98.0, bubblewrap
0.13.1, merged /usr, prlimit and user namespaces. FreeCAD adapter requires
system Python and the tested FreeCAD layout. No automatic install.

## Advanced manual workflow (Fish, Git, jq, grep)

From this repository with locked dependencies already cached. No installation.
Use a memory cap for builds on constrained hosts (example in docs/testing.md).

```fish
cargo build --release --locked --offline
set s "$PWD/target/release/sinter"
set example "$PWD/examples/fix.toml"
$s doctor
set demo (mktemp -d); or exit 1
cd "$demo"; or exit 1
git init -q
$s init
$s objective new answer --text 'Make src/answer contain the single line 42.'
cp "$example" .sinter/contracts/fix.toml
mkdir src
echo 41 > src/answer
git check-ignore -v .sinter/runtime/schema.json
git add -- src .sinter
$s status
$s contract show fix
set r ($s run create --objective answer --contract fix --initial-index --json)
set id (echo $r | jq -r .id)
set tree (echo $r | jq -r .tree)
test -d "$tree/src"; or exit 1
echo 42 > "$tree/src/answer"
$s run handoff $id --save
set approval (echo $r | jq -r .approve)
$s run verify $id --approve $approval
$s evidence show $id
$s run diff $id
cat src/answer
set review ($s run diff $id --json | jq -r .review_token)
$s run review $id --approve $review
$s run apply $id
$s run apply $id --approve $review
cat src/answer
git diff -- src/answer
```

Expected: 41 until explicit apply, then 42 as an unstaged edit. No commit,
push or automatic cleanup. This example automates decisions **only for this
known fixture**. In real work read the exact commands, objective, patch and
evidence before supplying the corresponding digest. Do not pipe untrusted
approvals. For an existing clean, committed project omit --initial-index;
that path needs additional committed-fixture acceptance testing.

## Entry points

* `sinter help`, `sinter run --help`, `sinter status --json`; use the built
  binary by path. No shell aliases, registration or global changes.
* [Workspace & context](docs/workspace-format.md) · [Contracts](docs/contracts.md) ·
  [Run operations and recovery](docs/runs.md) · [Pi/manual/mock](docs/integrations.md).
* [Architecture](docs/architecture.md) · [Decisions](docs/decisions/0001-foundations.md) ·
  [Learning map](docs/learning-map.md) · [Reference audit](docs/research/references.md).
* [Delivery ledger](docs/tracker.md) · [Testing](docs/testing.md) ·
  [Measurements and tradeoffs](docs/benchmarks.md). No competitor results claimed.

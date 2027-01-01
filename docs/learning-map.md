# Reading the Rust implementation

Start with status, not the verifier. Use disposable fixtures, not your
separate learning project. Examples are small expressions to look for;
exercises are suggestions, not required edits.

| Concept | Where and example | Safe exercise |
|---|---|---|
| Functions, arguments, return values | src/workspace.rs inspect: `fn inspect(root: &Path) -> Result<Vec<String>>` reports issues | Predict the list for an empty folder, then try status --root there. |
| Borrowed Path, owned PathBuf, I/O | checked builds `root.join(name)`; read uses a bounded file handle | Trace a missing directory and a symlink in unsafe_layout. |
| Arrays, tuples, loops, booleans | SPACES and layout: `for (name, body) in SPACES`; inspect uses `body.is_some()` | Count required map files before init. |
| Variables, mutability, constants, vectors | execution.rs drain: `let mut bytes = 0;`, MAX, prefix.extend_from_slice | Predict truncated at exactly 65536 bytes and one more. |
| String ownership vs &str borrowing | contract.rs digest consumes a byte-like value; `digest(&raw)` borrows a String; id takes &str | Find where raw is still used after hashing. |
| Result, Option, propagation | workspace.rs root takes Option<PathBuf>; `env::current_dir()?` propagates I/O errors | Compare implicit and explicit roots in a nested folder. |
| Structs and config | contract.rs Contract::parse: `toml::from_str(raw)`; serde denies unknown fields | Add a typo in a fixture and run contract validate. |
| Enums, match, state | run.rs State::permits and Run::change; `Ready → Verifying` is legal | Predict why failed cannot go straight to applied; run the transitions test. |
| Modules and traits | main.rs declares mod adapter; adapter.rs `impl Adapter for Kind` separates requests from mediation | Trace a rejected protected path through adapter_switch. |
| Processes and concurrency | execution.rs check starts Command with separate arguments; two threads drain pipes | Follow the timeout test. Why read both streams concurrently? |
| Tests and future async | tests/runtime.rs call invokes the real binary and compares exit codes | Run cargo test --offline --locked transaction. Sketch how async streaming would need cancellation and backpressure; no async runtime is required today. |

Then trace source.rs clean → run.rs verify → current → review. Compare
a changed path, a source hash and an evidence hash: each answers a different
question. Read security.md before experimenting with any executable check.

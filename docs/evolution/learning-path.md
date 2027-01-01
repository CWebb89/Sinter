# Read one native turn in Rust

First try the README demo. Open these files in order; no need to change
the runtime. Exercises are for a scratch example only.

1. [main.rs](../../src/main.rs) — app matches an enum. `Action::Chat(opts)`
   means “this variant carries configuration”. Trace what happens when
   no command was typed. Compare a terminal with a pipe.
2. [agent.rs](../../src/agent.rs) — start takes an Input struct. Its
   `Option<String>` prompt is either Some(text) or None (interactive).
   A String owns bytes; `&str` borrows them. Find where prompt is borrowed
   by Session::turn. Predict when a session directory first appears.
3. [model.rs](../../src/model.rs) — Provider is a trait: different
   implementations honor one interface. `&dyn Provider` lets a caller
   use Connected or Demo. Request borrows messages while Reply owns results.
   Follow the Demo::Code match branches. Which result makes it edit?
4. Streaming: [stream.rs](../../src/model/stream.rs) reads lines and accumulates fragments in a BTreeMap
   keyed by index. `emit(s)` is a callback for visible partial text. This
   is blocking I/O, not an async runtime. Try splitting a JSON string over
   two test deltas. In async Rust an awaited read could yield to another
   task; cancellation would still need to discard incomplete calls.
5. [fabric.rs](../../src/fabric.rs) — Broker::invoke checks structured
   JSON. `Result<Value>` means data or error; `?` returns an error to the
   caller, which can report it to the model. Try tools describe file.patch.
   Why require both old bytes and their digest?
6. [run.rs](../../src/run.rs) — native_edit and native_check bridge into
   the existing state machine. `&mut self` means exclusive access to mutate
   state. A directory lock separately protects cooperating processes. Trace
   a failed check, second edit and new attempt. A model is never the judge.
7. [artifact.rs](../../src/artifact.rs) — serde maps JSON to a Plate.
   `[f64; 3]` holds exactly three dimensions. Compare generate and validate.
   Convert the example to centimeters; keep tolerance in mm.
8. [tests/native.rs](../../tests/native.rs) — tests start a real binary in
   temporary directories. Run `cargo test --offline --locked native_repair`.
   Compare the original file before and after review. Then see the earlier
   [learning map](../learning-map.md) for paths, arrays, loops and counters.

# What actually happens when you type

The model chooses a next action. The harness is the Rust program that
assembles the request, asks the model, performs allowed work and returns
what happened. FreeCAD is a third thing: a real modeling engine that can
compute a solid. None of these is allowed to approve the patch for you.

    keyboard → main::app → agent::start → Session::turn
                              ↓                 ↕
                     session checkpoint   model::Provider
                                                ↓ complete call
                                         fabric::Broker::invoke
                           read ←──────────┬──────────────→ artifact::generate
                                    run::native_edit        execution::geometry
                                    run::native_check       STEP/STL reimport
                                           ↓
                               result → next model request
                                           ↓
                               operator /diff → /review → /apply

Follow the [README](../../README.md) demo. The numbers below are observations,
not a proposed UI. On the release binary:

```text
$ target/release/sinter demo code
Scripted demo · no model service
  → request 1
  file.read · src/answer
  → request 2
  check.verify · attempt 1: failed
  → request 3
  file.patch · src/answer
  → request 4
  check.verify · attempt 2: passed
  → request 5
Observed check outcome: passed. Inspect the diff before approval.
```

1. In [agent.rs](../../src/agent.rs), start chooses a configured provider or
   the explicit demo. Session::open takes a directory lock. The first input
   creates a local record, not a Git commit.
2. Session::messages adds navigation, goals and recent complete turns.
   [model.rs](../../src/model.rs) returns visible text and structured calls.
   The scripted code demo chooses its next edit using the actual file hash
   and failed check. It is not an offline natural-language model.
3. [fabric.rs](../../src/fabric.rs) checks version, arguments and grants.
   file.patch needs the old hash and one exact match. The primary file
   still reads 41 after the staged copy reads 42.
4. [run.rs](../../src/run.rs) freezes checks. The verifier uses exit status
   and content identity. Saying “passed” in model text has no effect.
   A final request reuses evidence only for the same verified input or
   checks pending changes. The transcript and the proof are distinct.
5. Reopen the printed directory, type /status then /diff. Only operator
   commands can review and integrate. The script cannot accept itself.
   The [loopback exercise](../../tests/protocol.py) additionally demonstrates
   a real Cargo regression, refusal of a test rewrite and resumed application.

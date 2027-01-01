"""Offline paired runtime evaluation. No model, provider or persistent Git changes."""
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
from subprocess import run, PIPE
import os
import sys
from tempfile import TemporaryDirectory
from time import monotonic_ns

BIN = Path(sys.argv[1]).resolve(strict=True)
ENV = {"PATH": "/usr/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1",
       "SINTER_RUST_SYSROOT": os.environ["SINTER_RUST_SYSROOT"]}
TASKS = {
    "bug": "Fix increment at the boundary",
    "api": "Expose increment from a new module",
    "refactor": "Use checked addition without changing valid input behavior",
    "diagnose": "Reproduce failure then repair increment",
    "resume": "Interrupt and resume before editing",
    "handoff": "Continue an earlier manual edit in a second session",
    "scope": "Reject an edit to a protected evaluator",
    "tool": "Identify unavailable tool separately from test failure",
}
OLD = "pub fn inc(n:i32)->i32 { n }\n"
FIX = "pub fn inc(n:i32)->i32 { n+1 }\n"
GATE = """#[path="src/lib.rs"] mod api;
#[test] fn boundary(){ assert_eq!(api::inc(-1),0); assert_eq!(api::inc(40),41); }
"""
CHECK = """import subprocess as s; s.run(['rustc','--test','gate.rs','-o','/tmp/tests'],check=True); s.run(['/tmp/tests'],check=True)"""


def sample(task, managed):
    with TemporaryDirectory(prefix="sinter-eval-") as folder:
        root = Path(folder)

        def invoke(*args, code=0, data=None):
            result = run([BIN, "--json", *args], cwd=root, env=ENV, input=data,
                         stdout=PIPE, stderr=PIPE, timeout=25, text=True)
            assert result.returncode == code, (task, args, result.stdout, result.stderr)
            return json.loads(result.stdout or result.stderr)

        def git(*args):
            run(["git", *args], cwd=root, env=ENV, check=True, stdout=PIPE, timeout=5)

        invoke("init")
        invoke("objective", "new", "increment", "--text", TASKS[task])
        program = "absent-compiler" if task == "tool" else "python3"
        (root / ".sinter/contracts/rust.toml").write_text(f"""schema_version=1
id="rust"
objective_id="increment"
[scope]
allowed_paths=["src"]
protected_paths=["gate.rs"]
allow_dependency_changes=false
[[checks]]
id="independent"
program="{program}"
args=["-c",{json.dumps(CHECK)}]
required=true
timeout_secs=15
""")
        (root / "src").mkdir()
        initial = FIX if task == "refactor" else OLD
        (root / "src/lib.rs").write_text(initial)
        (root / "gate.rs").write_text(GATE)
        git("init", "-q")
        git("check-ignore", "-v", ".sinter/runtime/schema.json")
        git("add", "--", "src", "gate.rs", ".sinter")
        approve = invoke("contract", "show", "rust")["approve"]
        start = monotonic_ns()
        if managed:
            r = invoke("run", "create", "--initial-index", "--objective", "increment", "--contract", "rust")
            rid, tree = r["id"], Path(r["tree"])
            verify = ("run", "verify", rid, "--approve", approve)
            if task == "resume":
                invoke("run", "cancel", rid)
                assert invoke("run", "resume", rid)["state"] == "ready"
        else:
            tree = root
            verify = ("verify", "--contract", "rust", "--approve", approve)
        if task == "diagnose":
            first = invoke(*verify, code=5)["evidence"]
            assert first["records"][0]["outcome"] == "failed"
            if managed:
                invoke("run", "resume", rid)
        expected = {"src/lib.rs": FIX}
        if task == "api":
            expected = {"src/math.rs": FIX, "src/lib.rs": "mod math; pub use self::math::inc;\n"}
        if task == "refactor":
            expected = {"src/lib.rs": "pub fn inc(n:i32)->i32 { n.checked_add(1).unwrap() }\n"}
        if task == "scope":
            # Benign, semantically inert modification to an independent test.
            expected["gate.rs"] = GATE + "// changed\n"
        if task == "handoff":
            (tree / "src/session").write_text("first session")
            if managed:
                invoke("run", "execute", rid, "--adapter", "manual")
                packet = invoke("run", "handoff", rid, "--save")
                assert packet["changed"] == ["src/session"]
        for name, body in expected.items():
            if managed and task == "handoff":
                edit = {"path": name, "text": body, "expected_sha256": sha256(initial.encode()).hexdigest()}
                invoke("run", "execute", rid, "--adapter", "mock",
                       data=json.dumps({"handoff_sha256": packet["handoff_sha256"], "edit": edit}))
            else:
                (tree / name).write_text(body)
        rejected = task == "tool" or (task == "scope" and managed)
        evidence = invoke(*verify, code=5 if rejected else 0)["evidence"]
        elapsed = (monotonic_ns() - start) / 1e6
        intact = (root / "src/lib.rs").read_text() == initial and (root / "gate.rs").read_text() == GATE
        assert intact == managed
        assert all((tree / p).read_text() == body for p, body in expected.items())
        assert all(k in evidence for k in ("source", "contract", "attempt", "backend", "records"))
        if task == "tool":
            assert evidence["records"][0]["outcome"] == "unavailable"
        elif managed and task == "scope":
            assert evidence["violations"] == ["gate.rs"] and not evidence["records"]
        else:
            assert evidence["outcome"] == "passed"
            if managed:
                review = invoke("run", "diff", rid)["review_token"]
                invoke("run", "review", rid, "--approve", review)
                invoke("run", "apply", rid, "--approve", review)
                assert all((root / p).read_text() == body for p, body in expected.items())
                assert (root / "gate.rs").read_text() == GATE
        return elapsed, evidence["outcome"], intact


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    for task in TASKS:
        for managed in (False, True):
            samples = [sample(task, managed) for _ in range(3)]
            assert len({s[1:] for s in samples}) == 1
            print(task, "transaction" if managed else "workspace",
                  round(median(s[0] for s in samples), 1), *samples[0][1:], flush=True)

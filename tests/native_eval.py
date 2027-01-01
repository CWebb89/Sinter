"""Native offline extension to evaluate.py: deterministic routing and engine costs."""
import json
import os
from pathlib import Path
from statistics import median
from subprocess import run
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve(strict=True)
if not __debug__:
    raise SystemExit("Assertions required")


def invoke(*args):
    output = run([binary, "--json", *args], capture_output=True, env=env, cwd=folder,
                 text=True, timeout=120, check=True)
    return json.loads(output.stdout)


def encoded(v):
    return len(json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode())


with TemporaryDirectory(prefix="sinter-routing-") as folder:
    env = {"PATH": "/usr/bin", "TMPDIR": folder}
    catalog = invoke("tools", "schema")
    direct = [{"type": "function", "function": {"name": d["id"].replace(".", "_"),
                "description": d["description"], "parameters": d["input"]}}
              for d in catalog["operations"]]
    common = [d for d in direct if d["function"]["name"] in ("file_read", "file_list", "file_patch")]
    for name, tools in [("gateway", catalog["gateway"]), ("direct", direct),
                        ("hybrid", common + catalog["gateway"])]:
        print("schema", name, len(tools), encoded(tools), "bytes")
    for term, expected in [("bore", "cad.plate"), ("search", "file.search"),
                           ("replace", "file.patch"), ("verify", "check.verify"),
                           ("revisions", "artifact.compare"), ("patch", "file.patch")]:
        results = invoke("tools", "search", term)["matches"]
        rank = next((n for n, v in enumerate(results, 1) if v["id"] == expected), None)
        print("rank", term, expected, rank)
    for name in ("read", "code", "cad"):
        samples = []
        for _ in range(3):
            r = invoke("demo", name)
            root = Path(r["workspace"])
            s = json.loads((root / ".sinter/runtime/sessions" / r["session"] / "state.json").read_text())
            calls = [e["data"] for e in s["events"] if e["kind"] == "result"]
            assert len(calls) == r["calls"] and all(e["status"] == "ok" for e in calls)
            if name == "code":
                assert (root / "src/answer").read_text() == "41\n"
                assert r["verification"]["outcome"] == "passed"
                assert [e["result"]["outcome"] for e in calls if e["capability"] == "check.verify"] == ["failed", "passed"]
            if name == "cad":
                assert r["cad_valid"] and r["artifacts"] == ["a-001", "a-002"]
                assert [e["result"]["valid"] for e in calls if e["capability"] == "cad.plate"] == [False, True]
            samples.append([r[k] for k in ("elapsed_ms", "first_delta_ms", "tool_ms", "provider_ms")])
        print(name, "n=3 requests", r["requests"], "calls", r["calls"],
              "median ms (wall,first_text,tools,script)", *map(median, zip(*samples)))

"""Explicit loopback-only integration. Not run by the offline Cargo test suite."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import threading

BIN = Path(sys.argv[1]).resolve(strict=True)
KEY = "synthetic-unit-test-marker"
requests = []


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        assert self.headers["Authorization"] == "Bearer " + KEY
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert payload["model"] == "fixture" and payload["stream"] is True
        assert [v["function"]["name"] for v in payload["tools"]] == ["search", "describe", "invoke"]
        requests.append(payload)
        if len(requests) == 3:
            self.send_error(429)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def send(delta, finish=None):
            message = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            raw = ("data: " + json.dumps(message) + "\r\n\r\n").encode()
            for i in range(0, len(raw), 13):
                self.wfile.write(raw[i:i + 13])
                self.wfile.flush()

        if len(requests) == 1:
            send({"content": "Reading", "tool_calls": [
                {"index": 0, "id": "readA", "type": "function",
                 "function": {"name": "invoke", "arguments": '{"id":"file.read",'}},
                {"index": 1, "id": "findB", "type": "function",
                 "function": {"name": "search", "arguments": '{"query":'}}]})
            send({"tool_calls": [
                {"index": 1, "function": {"arguments": '"source"}'}},
                {"index": 0, "function": {"arguments": '"version":1,"args":{"path":"sample.rs"}}'}}]})
            send({}, "tool_calls")
        else:
            results = payload["messages"][-2:]
            assert [x["tool_call_id"] for x in results] == ["readA", "findB"]
            assert "observed line" in results[0]["content"]
            send({"content": "actual "})
            send({"content": "feedback"}, "stop")
        self.wfile.write(b'data: {"choices":[],"usage":{"total_tokens":42}}\n\ndata: [DONE]\n\n')


with TemporaryDirectory() as project, HTTPServer(("127.0.0.1", 0), Fixture) as server:
    if not __debug__:
        raise SystemExit("Assertions required")
    url = f"http://127.0.0.1:{server.server_port}/v1/chat/completions"
    env = {"PATH": "/usr/bin", "SINTER_MODEL": "fixture", "SINTER_ENDPOINT": url,
           "SINTER_API_KEY": KEY}
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    subprocess.run([BIN, "init"], env=env, cwd=project, stdout=subprocess.PIPE, check=True)
    Path(project, "sample.rs").write_text("// observed line\n")
    for args, status in [([], 6), (["--send-to", url], 0), (["--send-to", url], 4)]:
        result = subprocess.run([BIN, "--json", "ask", "Inspect sample.rs", *args],
                                env=env, cwd=project, capture_output=True, text=True, timeout=10)
        assert result.returncode == status, result
        if status == 0:
            summary = json.loads(result.stdout)
            assert summary["answer"] == "actual feedback" and summary["observed_tokens"] == 84
        elif status == 6:
            assert not requests
        else:
            assert "429" in result.stderr
    server.shutdown()
    thread.join()
    assert len(requests) == 3
    for record in Path(project).rglob("state.json"):
        assert KEY not in record.read_text()
    print("PASS: consent denial, SSE interleaving, two correlated results, usage, 429/no retry, no bearer in state")


# Independent scripted endpoint drives real tools on an actual Cargo project.
class Coding(Fixture):
    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = payload["messages"]
        seen = [json.loads(m["content"]) for m in messages if m["role"] == "tool"]
        n = len(seen)
        if n == 0:
            name, args = "file.read", {"path": "src/lib.rs"}
        elif n == 1:
            assert "n - 1" in seen[0]["result"]["text"]
            name, args = "check.verify", {}
        elif n == 2:
            assert seen[-1]["result"]["outcome"] == "failed"
            assert "FAILED" in seen[-1]["result"]["records"][0]["stdout"]["excerpt"]
            name, args = "file.write", {"path": "tests/gate.rs", "text": "bad"}
        elif n == 3:
            assert seen[-1]["status"] == "error"
            name, args = "file.patch", {"path": "src/lib.rs", "sha256": seen[0]["result"]["sha256"],
                                        "before": "n - 1", "after": "n + 1"}
        elif n == 4:
            assert seen[-1]["status"] == "ok"
            name, args = "check.verify", {}
        else:
            assert n == 5 and seen[-1]["result"]["outcome"] == "passed"
        if n < 5:
            encoded = json.dumps({"id": name, "args": args, "version": 1})
            delta = {"tool_calls": [{"id": f"x{n}", "index": 0, "type": "function",
                                     "function": {"name": "invoke", "arguments": encoded}}]}
        else:
            delta = {"content": "Fixed after observing independent regression."}
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        msg = {"choices": [{"index": 0, "delta": delta, "finish_reason": "tool_calls" if n < 5 else "stop"}]}
        self.wfile.write(("data: " + json.dumps(msg) + "\n\ndata: [DONE]\n\n").encode())


with TemporaryDirectory() as folder, HTTPServer(("127.0.0.1", 0), Coding) as server:
    import os
    url = f"http://127.0.0.1:{server.server_port}/v1/chat/completions"
    env = {"PATH": "/usr/bin", "SINTER_MODEL": "fixture", "SINTER_ENDPOINT": url,
           "SINTER_RUST_SYSROOT": os.environ["SINTER_RUST_SYSROOT"],
           "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1"}
    root = Path(folder)
    def invoke(*args, data=None):
        p = subprocess.run(args, cwd=root, env=env, timeout=45, capture_output=True, text=True, input=data)
        assert p.returncode == 0, p
        return p.stdout

    (root / "src").mkdir()
    (root / "tests").mkdir()
    (root / "Cargo.toml").write_text('[package]\nname="stepper"\nversion="0.1.0"\nedition="2024"\n')
    (root / "Cargo.lock").write_text('version = 4\n\n[[package]]\nname = "stepper"\nversion = "0.1.0"\n')
    bad = "pub fn inc(n:i32)->i32 { n - 1 }\n"
    (root / "src/lib.rs").write_text(bad)
    gate = "#[test] fn check(){assert_eq!(stepper::inc(0),1);}\n"
    (root / "tests/gate.rs").write_text(gate)
    invoke("git", "init", "-q", "--template=")
    invoke("git", "add", "--", "src", "tests", "Cargo.lock", "Cargo.toml")
    invoke(BIN, "init")
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    result = json.loads(invoke(BIN, "task", "Repair the regression", "--send-to", url,
                               "--cargo", "--initial-index", "--diagnostics", "--json"))
    server.shutdown()
    thread.join()
    assert result["verification"]["outcome"] == "passed" and result["calls"] == 5
    assert (root / "src/lib.rs").read_text() == bad
    diff = json.loads(invoke(BIN, "run", "diff", result["run"], "--json"))
    approval = diff["review_token"]
    transcript = invoke(BIN, "resume", result["session"], data=(
        f"/status\n/diff\n/review {approval}\n/apply\n/apply {approval}\n/exit\n"))
    assert "applied" in transcript and "dry_run" in transcript, transcript
    assert (root / "src/lib.rs").read_text() == bad.replace("n -", "n +")
    assert (root / "tests/gate.rs").read_text() == gate
    print("PASS: native HTTP → Cargo failure → denied test edit → patch → Cargo pass → restart/review/preview/apply")

# Switching on one v1 session. Freshly generated synthetic credentials only.
class Profiles(Fixture):
    seen = []

    def frame(self, event, **fields):
        packet = ("event: " + event + "\ndata: " +
                  json.dumps(dict(type=event, **fields)) + "\n\n").encode()
        for i in range(0, len(packet), 11):
            self.wfile.write(packet[i:i+11])

    def do_POST(self):
        raw = self.rfile.read(int(self.headers["Content-Length"])).decode()
        assert all(s not in raw for s in markers)
        body = json.loads(raw)
        model = body["model"]
        self.seen.append(model)
        assert body["stream"] is True
        if self.path == "/v1/responses":
            assert self.headers["Authorization"] == "Bearer " + markers[0]
            assert self.headers["x-api-key"] is None
        elif self.path == "/v1/messages":
            assert self.headers["Authorization"] is None
            assert self.headers["x-api-key"] == markers[1]
            assert self.headers["anthropic-version"] == "2023-06-01"
        else:
            assert self.path == "/v1/chat/completions"
            assert not self.headers["Authorization"] and not self.headers["x-api-key"]

        if model in ("auth", "redirect", "quota"):
            self.send_response({"auth": 401, "redirect": 307, "quota": 429}[model])
            self.send_header("Location", base + "/chat/completions")
            self.end_headers()
            self.wfile.write(markers[0].encode())
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        if model == "probe":
            assert body == dict(model="probe", stream=True, max_output_tokens=64, store=False,
                                input=[dict(role="user", content="Reply with OK.")])
            self.emit_responses(False)
        elif model == "plain":
            assert "tools" not in body and "text-only" in body["instructions"]
            self.emit_responses(False)
        elif model == "reader":
            assert body["store"] is False and body["max_output_tokens"] == 2048
            assert "Sinter" in body["instructions"]
            assert body["tools"][2]["name"] == "invoke" and body["tools"][2]["strict"] is False
            last = body["input"][-1]
            if last.get("type") == "function_call_output":
                assert last["call_id"] == "read_1" and "synthetic observation" in last["output"]
                self.emit_responses(False)
            else:
                self.emit_responses(True)
        elif model in ("second", "drop", "duplicate"):
            assert body["tools"][2]["input_schema"]["type"] == "object"
            assert body["system"] and body["max_tokens"] == 2048
            if model != "drop":
                assert "read_1" in raw and "synthetic observation" in raw
            last = body["messages"][-1]["content"][0]
            done = last["type"] == "tool_result"
            if done:
                assert last["tool_use_id"] == "find_2" and last["is_error"] is False
            self.frame("message_start", message=dict(role="assistant", content=[],
                                                      usage=dict(input_tokens=9, output_tokens=1)))
            block = (dict(type="text", text="") if done else
                     dict(type="tool_use", id="read_1" if model == "duplicate" else "find_2",
                          name="search", input={}))
            self.frame("content_block_start", index=0, content_block=block)
            if done:
                self.frame("content_block_delta", index=0, delta=dict(type="text_delta", text="continued"))
            else:
                for part in ('{"query":', '"file"}'):
                    self.frame("content_block_delta", index=0,
                               delta=dict(type="input_json_delta", partial_json=part))
            self.frame("content_block_stop", index=0)
            if model != "drop":
                self.frame("message_delta", delta=dict(stop_reason="end_turn" if done else "tool_use"),
                           usage=dict(output_tokens=3))
                self.frame("message_stop")
        else:
            assert model == "local"
            assert [m["tool_call_id"] for m in body["messages"] if m["role"] == "tool"] == ["read_1", "find_2"]
            self.wfile.write(b'data: {"choices":[{"index":0,"delta":{"content":"local ok"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n')

    def emit_responses(self, call):
        item = (dict(type="function_call", name="invoke", id="fc_1", call_id="read_1", arguments="")
                if call else dict(type="message", role="assistant", id="msg_1", content=[]))
        self.frame("response.output_item.added", output_index=0, item=item)
        if call:
            for part in ('{"id":"file.read","version":1,', '"args":{"path":"sample.rs"}}'):
                self.frame("response.function_call_arguments.delta", item_id="fc_1", output_index=0, delta=part)
                item["arguments"] += part
            self.frame("response.function_call_arguments.done", item_id="fc_1", output_index=0,
                       arguments=item["arguments"])
        else:
            self.frame("response.output_text.delta", item_id="msg_1", output_index=0, delta="OK")
            item["content"] = [dict(type="output_text", text="OK")]
        item["status"] = "completed"
        self.frame("response.output_item.done", output_index=0, item=item)
        self.frame("response.completed", response=dict(output=[item], status="completed", usage=dict(total_tokens=17)))


with TemporaryDirectory() as folder, HTTPServer(("127.0.0.1", 0), Profiles) as server:
    base = f"http://127.0.0.1:{server.server_port}/v1"
    responses, messages, chat = [base + "/" + suffix for suffix in ("responses", "messages", "chat/completions")]
    home = Path(folder)
    root = home / "workspace"
    root.mkdir()
    cfg = home / ".config/sinter"
    cfg.mkdir(parents=True)
    (cfg / "providers.toml").write_text(f"""
default = "first"
[services.r]
protocol = "responses"
endpoint = "{responses}"
auth = "bearer"
key_env = "SINTER_KEY_FIRST"
[services.m]
protocol = "messages"
endpoint = "{messages}"
auth = "x-api-key"
key_env = "SINTER_KEY_SECOND"
[services.c]
protocol = "chat"
endpoint = "{chat}"
auth = "none"
[profiles.first]
service = "r"
model = "reader"
[profiles.plain]
service = "r"
model = "plain"
text_only = true
[profiles.next]
service = "m"
model = "other"
[profiles.local]
service = "c"
model = "local"
""")
    markers = ("synthetic-r-marker", "synthetic-m-marker", "synthetic-unrelated-marker")
    env = dict(HOME=folder, PATH="/usr/bin", SINTER_KEY_FIRST=markers[0],
               SINTER_KEY_SECOND=markers[1], SINTER_API_KEY=markers[2])

    def run(*args, data=None, ok=True):
        result = subprocess.run([BIN, *args], env=env, cwd=root, timeout=10, capture_output=True,
                                text=True, input=data)
        assert all(s not in result.stdout + result.stderr for s in markers)
        assert (result.returncode == 0) == ok, result
        return result.stdout + result.stderr

    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    run("init")
    (root / "sample.rs").write_text("// synthetic observation\n")
    run("models", "list")
    run("models", "check", "next")
    run("ask", "inspect", "--profile", "first", "--send-to", messages, ok=False)
    key = env.pop("SINTER_KEY_FIRST")
    assert "missing or invalid SINTER_KEY_FIRST" in run("ask", "test", "--send-to", responses, ok=False)
    env["SINTER_KEY_FIRST"] = key
    assert not Profiles.seen
    run("models", "probe", "first", "--model", "probe", "--send-to", responses)
    assert not (root / ".sinter/runtime/sessions").exists()
    for model, status in [("auth", 401), ("redirect", 307), ("quota", 429)]:
        err = run("models", "probe", "first", "--model", model, "--send-to", responses, ok=False)
        assert str(status) in err, err
    assert Profiles.seen == ["probe", "auth", "redirect", "quota"]
    transcript = run("chat", "--profile", "first", data=(
        f"/connect {responses}\ninspect sample.rs\n/use next\nnot authorized\n"
        f"/connect {responses}\nstill blocked\n/model second\n/connect {messages}\ncontinue\n"
        f"/use local\nnot yet\n/connect {chat}\nfinish\n/exit\n"))
    assert "continued" in transcript and "local ok" in transcript, transcript
    assert Profiles.seen[4:] == ["reader", "reader", "second", "second", "local"]
    session = json.loads(run("sessions", "list", "--json"))[0]["id"]
    state = json.loads(run("sessions", "show", session, "--json"))
    assert state["turn"] == 3
    assert [e["data"]["observed_tokens"] for e in state["events"] if e["kind"] == "complete"] == [34, 24, None]
    duplicate = run("resume", session, "--profile", "next", "--model", "duplicate",
                    "--send-to", messages, data="again\n/exit\n")
    assert "duplicated call ID" in duplicate, duplicate
    run("resume", session, data="/status\n/exit\n")
    assert "disconnected" in run("ask", "test", "--profile", "next", "--model", "drop",
                                 "--send-to", messages, ok=False)
    assert "OK" in run("ask", "hello", "--profile", "plain", "--send-to", responses)
    assert "text-only" in run("task", "not allowed", "--cargo", "--profile", "plain", "--send-to", responses, ok=False)
    server.shutdown()
    thread.join()
    assert Profiles.seen[9:] == ["duplicate", "drop", "plain"]
    records = [p.read_text() for p in root.rglob("state.json")]
    assert all(s not in record for record in records for s in markers)
    assert sum(e["kind"] == "call" for record in records for e in json.loads(record)["events"]) == 2
    print("PASS: Responses → Messages → keyless Chat, fresh grants, history, probe isolation, 401/307/429, duplicate/disconnect no replay")

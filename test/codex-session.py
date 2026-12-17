"""Fake Codex client driving the real ticket tool over stdio."""
import json
from pathlib import Path
import subprocess
import sys
import time

home = Path.home()
mode = (home / "mode").read_text().strip()
config = next(a for a in sys.argv if a.startswith("mcp_servers.blockodile.args="))
args = json.loads(config.split("=", 1)[1])
server = subprocess.Popen(["python3", *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)


def rpc(method, **params):
    print(json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)), file=server.stdin, flush=True)
    return json.loads(server.stdout.readline())["result"]


def call(**data):
    return rpc("tools/call", name="ticket", arguments=data)["content"][0]["text"]


rpc("initialize", protocolVersion="2025-06-18")
assert rpc("tools/list")["tools"][0]["name"] == "ticket"
prompt = sys.stdin.read()
if mode == "no-submit":
    sys.exit(0)
if mode == "timeout":
    time.sleep(12)
if mode == "error":
    sys.exit(7)
if mode == "limits":
    assert "Source turn 1 of 36." in prompt and '"viewBytes": 250000' in prompt and '"sourceMode": "full"' in prompt
    with (home / "limit-reads").open("a") as out:
        print("read", file=out)
    call(read=["window1.rs"])
elif mode == "window":
    outline = call(read=["search.ts", "window1.rs", "window2.rs"])
    assert "fn window2()" in outline and "const search = false;" in outline
    excerpt = call(focus={"window2.rs": ["fn window2"]})
    assert "let answer = 2;" in excerpt and "search.ts" not in excerpt
    call(edits=[dict(path="window2.rs", old="let answer = 2;", new="let answer = 3;"),
                dict(path="search.ts", old="false", new="true")])
elif mode == "blocked":
    call(blocked="Missing project requirement")
elif mode == "empty":
    call(edits=[])
elif mode == "outside":
    call(read=["../bad"])
else:
    if "Fix the review findings" not in prompt and "compilerDiagnostics" not in prompt:
        prompt = call(read=["search.ts"])
        assert json.loads(prompt.splitlines()[0]) == {"sources": {"search.ts": "const search = false;\n"}}
        assert "search.ts" not in call(read=[".blockodile/config.json"])
        if mode == "ok":
            assert json.loads(call(read=["search.ts"], lines=[1, 1]).splitlines()[0])["sources"]["search.ts"] == "const search = false;\n"
        if mode in ("oversized", "exhausted"):
            for _ in range(1 if mode == "oversized" else 3):
                prompt = call(read=["large-a.ts", "large-b.ts"])
                assert "Prior sources are intact" in prompt and "xxxxxxxxxxxxxxxx" not in prompt
        prompt = call(edits=[dict(path="search.ts", old="false", new="true")])
    if "Fix the review findings" in prompt:
        assert "const search = true;" in prompt
        prompt = call(edits=[dict(path="search.ts", old="true", new="1")])
    for n in (1, 2):
        if "compilerDiagnostics" not in prompt:
            break
        assert "[REDACTED]" in prompt and "private-value" not in prompt and "unrelated output" not in prompt
        assert f"const search = {n};" in prompt
        with (home / "repairs").open("a") as out:
            print("repair", file=out)
        prompt = call(edits=[dict(path="search.ts", old=str(n), new=str(n + 1))])

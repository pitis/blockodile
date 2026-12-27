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
assert Path(".git").is_file() and Path("search.ts").is_file()
assert "--sandbox" not in sys.argv and "shell_tool" not in sys.argv
assert 'default_permissions="blockodile"' in sys.argv
assert "permissions.blockodile.network.enabled=false" in sys.argv
assert "project_root_markers=[]" in sys.argv
assert "source request" not in prompt and "Source turn" not in prompt
assert call(read=["search.ts"]).startswith("Send ready=true")
source = Path("search.ts")
if mode == "blocked":
    call(blocked="Missing project requirement")
elif mode == "empty":
    call(ready=True)
elif mode == "outside":
    Path("escape.ts").symlink_to(home / "mode")
    call(ready=True)
elif mode == "denied":
    Path("forbidden.ts").write_text("no\n")
    call(ready=True)
elif mode in ("ignored", "nested"):
    source.write_text("const search = true;\\n")
    Path("hidden.cjs" if mode == "ignored" else "apps/web/package.json").write_text("changed")
    call(ready=True)
elif mode == "content":
    source.write_text("policy-rejected-content\n")
    call(ready=True)
elif mode == "sensitive":
    Path(".env").write_text("fixture\n")
    call(ready=True)
else:
    if "Fix the review findings" not in prompt and "compilerDiagnostics" not in prompt and "failedChecks" not in prompt:
        assert source.read_text() == "const search = false;\n"
        source.write_text("const search = true;\n")
        if mode == "native":
            assert any('"apps/web/package.json"="read"' in a for a in sys.argv)
            Path("pages/users/[id].vue").write_text("updated")
            assert len(Path("large-a.ts").read_text()) > 400000
            Path("new.test.ts").write_text("export const tested = true;\n")
        prompt = call(ready=True)
    if "Fix the review findings" in prompt:
        assert "const search = true;" in source.read_text()
        if mode != "unchanged":
            source.write_text("const search = 1;\n")
        prompt = call(ready=True)
    # A failed test reaches the worker with its output, which it can correct.
    while "failedChecks" in prompt:
        assert "expected 1 to be 5" in prompt and "ok   a passing check" not in prompt
        assert "[REDACTED]" in prompt and "private-value" not in prompt
        assert "key-line" not in prompt and "long-line" not in prompt
        with (home / "repairs").open("a") as out:
            print("repair", file=out)
        if mode != "stubborn":
            source.write_text("const search = 5;\n")
        prompt = call(ready=True)
    for n in (1, 2):
        if "compilerDiagnostics" not in prompt:
            break
        assert "[REDACTED]" in prompt and "private-value" not in prompt and "unrelated output" not in prompt
        assert f"const search = {n};" in source.read_text()
        with (home / "repairs").open("a") as out:
            print("repair", file=out)
        source.write_text(f"const search = {n + 1};\n")
        prompt = call(ready=True)

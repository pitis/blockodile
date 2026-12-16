"""Broker tracked text for a tool-free worker. Only the host constructs a patch."""
import difflib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

action, tree, tmp, cli, base = sys.argv[1:]
tmp = Path(tmp)


def git(*args):
    return subprocess.check_output(["git", "-C", tree, *args])


def require(ok):
    if not ok:
        raise ValueError("Invalid or out-of-scope ticket request")


def guard(path, text):
    payload = dict(cwd=tree, tool_name="apply_patch", tool_input={
        "command": "*** Begin Patch\n*** Update File: " + path + "\n" + text + "\n*** End Patch"
    })
    decision = subprocess.check_output(
        [cli, "hook", "codex", "PreToolUse"], input=json.dumps(payload).encode(),
        env={k: os.environ[k] for k in ("PATH", "HOME", "BLOCKODILE_RUN")}, timeout=15)
    if decision.strip():
        raise PermissionError("Blocked by local policy")


files = {}
for row in git("ls-tree", "-rlz", base).split(b"\0"):
    if not row:
        continue
    info, raw = row.split(b"\t", 1)
    mode, kind, oid, size = info.split()
    if mode not in (b"100644", b"100755") or int(size) > 400000:
        continue
    path = raw.decode("utf8", "replace")
    if not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_./-]*|\.blockodile/[\w./-]+", path):
        continue
    if any(part.startswith(".") and part != ".blockodile" for part in path.split("/")):
        continue
    if not re.search(r"\.(ts|tsx|js|mjs|rs|sh|py|md|vue|css|html|json|go|toml)$", path):
        continue
    if re.search(r"(secret|credential|token|keychain|auth\.json)", path, re.I):
        continue
    files[path] = oid.decode()

state = tmp / "context"
context = json.loads(state.read_text()) if state.exists() else {}
if action == "revise":
    names = git("diff", "--name-only", "-z", base, "--").split(b"\0")[:-1]
    require(names)
    for raw in names:
        path = raw.decode()
        require(path in files)
        guard(path, "")
        source = Path(tree) / path
        require(source.is_file() and not source.is_symlink() and source.resolve().is_relative_to(Path(tree).resolve()))
        context[path] = source.read_text()
elif action == "next":
    result = tmp / "output"
    require(0 < result.stat().st_size <= 500000)
    raw = result.read_text().strip()
    if raw.startswith("```json") and raw.endswith("```"):
        raw = raw[7:-3]
    reply = json.loads(raw)
    if "blocked" in reply:
        reason = reply["blocked"]
        require(isinstance(reason, str) and reason.strip())
        (tmp / "blocked").write_text(reason)
        sys.exit(1)
    if "read" in reply:
        paths = reply["read"]
        require(isinstance(paths, list) and 0 < len(paths) <= 40)
        require(any(path in files and path not in context for path in paths))
        for path in paths:
            if path not in files or path in context:
                continue
            guard(path, "")
            content = git("cat-file", "blob", files[path]).decode()
            require("\0" not in content)
            context[path] = content
    else:
        edits = reply["edits"]
        require(isinstance(edits, list) and 0 < len(edits) <= 100)
        changed = {}
        for edit in edits:
            path, old, new = (edit[k] for k in ("path", "old", "new"))
            require(path in context and path in files and old and isinstance(new, str) and "\0" not in new)
            text = changed.get(path, context[path])
            require(text.count(old) == 1 and context[path].count(old) == 1)
            changed[path] = text.replace(old, new, 1)
        patch = ""
        for path, text in changed.items():
            require(text.endswith("\n") and context[path].endswith("\n"))
            diff = "".join(difflib.unified_diff(context[path].splitlines(True), text.splitlines(True),
                                                "a/" + path, "b/" + path))
            require(diff)
            guard(path, diff)
            patch += diff
        require(len(patch.encode()) <= 500000)
        (tmp / "patch").write_text(patch)
        sys.exit(0)

require(len(files) <= 20000)
payload = json.dumps({"tracked": list(files), "sources": context}, ensure_ascii=False)
if len(payload.encode()) > 650000:
    # Reject the entire request before replacing the last usable context.
    sys.exit("SOURCE_LIMIT: tracked list and sources exceed 650000 bytes")
state.write_text(json.dumps(context))
(tmp / "input").write_text((tmp / "task").read_text() + "\n" + payload)

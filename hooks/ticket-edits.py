"""Broker tracked text for Codex. Only the host constructs a patch."""
import difflib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

action, tree, tmp, cli, base, *limits = sys.argv[1:]
view, cache, handling, turns = limits or ("650", "8", "window", "24")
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

# Limit each model input, not the combined size of all files a ticket touches.
require(view in ("250", "400", "650", "900") and cache in ("2", "4", "8", "16"))
require(handling in ("window", "full") and turns in ("14", "24", "36"))
WINDOW = int(view) * 1000


def window(sources, focus):
    def encode(data):
        return json.dumps(data, ensure_ascii=False)

    data = {"sources": sources}
    if action != "session":
        data.update(tracked=list(files), sourceMode=handling, viewBytes=WINDOW)
    full = encode(data)
    if len(full.encode()) <= WINDOW and not focus:
        return full
    # Each changed file may have arrived in a separate read. On a fix,
    # keep updated originals in the broker and let the worker re-read them.
    if action == "revise":
        return encode({"changed": list(sources), "read": "Request CURRENT sources separately with the ticket tool."})
    if handling == "full":
        return full
    # Keep complete originals locally for exact, unique edits and policy checks.
    # Large files get a symbol outline or literal matches with surrounding lines.
    shown = {}
    sections = {}
    data.update(sources=shown, excerpts=sections)
    room = WINDOW - len(encode(data).encode()) - 1024
    symbol = re.compile(r"^\s*(?:(?:pub(?:\(crate\))?|async|export|default|unsafe)\s+)*(?:fn |impl |struct |enum |trait |class |def |function |interface |[\w-]+\(\)\s*\{)")
    for n, path in enumerate(sorted(sources, key=lambda k: (k in focus, len(sources[k])))):
        text = sources[path]
        terms = focus.get(path, [])
        budget = room // (len(sources) - n)
        cost = len(encode({path: text}).encode()) + 2
        if not terms and cost <= budget:
            shown[path] = text
            room -= cost
            continue
        lines = text.splitlines(keepends=True)
        if not terms and len(lines) < 2:
            sys.exit("SOURCE_LIMIT: oversized single line")
        selected = {}
        # Focused reads take priority over outlines on the next turn.
        left = min(budget, 180000 if terms else 24000) - len(path) - 128
        hits = [i for i, line in enumerate(lines)
                if (any(t in line for t in terms) if terms else symbol.match(line))]
        if not hits and not terms:
            hits = range(min(80, len(lines)))
        for i in hits:
            if left < 40:
                break
            radius = 30 if terms else 0
            for j in range(max(0, i - radius), min(len(lines), i + radius + 1)):
                if j in selected:
                    continue
                size = len(encode(lines[j]).encode()) + 16
                if size <= left:
                    selected[j] = lines[j]
                    left -= size
        sections[path] = {"lines": len(lines), "matches": len(hits),
                          "byLine": {j + 1: selected[j] for j in sorted(selected)}}
        room -= len(encode({path: sections[path]}).encode()) + 2
    return encode(data)


state = tmp / "context"
focus = {}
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
elif action in ("next", "session"):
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
    if "read" in reply or "focus" in reply:
        focus = reply.get("focus", {})
        require(isinstance(focus, dict) and len(focus) <= 20)
        for path, terms in focus.items():
            require(path in files and isinstance(terms, list) and 0 < len(terms) <= 12)
            require(all(isinstance(t, str) and 0 < len(t) <= 120 for t in terms))
        paths = reply.get("read", [])
        require(isinstance(paths, list) and len(paths) <= 40 and all(isinstance(p, str) for p in paths))
        if action == "session":
            require((focus or paths) and all(path in files for path in paths))
        else:
            require(focus or any(path in files and path not in context for path in paths))
        paths = paths + list(focus)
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
if sum(len(text.encode()) for text in context.values()) > int(cache) * 1000000:
    sys.exit("SOURCE_LIMIT: local source cache full")
# The session already has the tracked list and all prior replies. Apply the
# project's source window to just the paths requested in this exchange.
sources = context
if action == "session":
    sources = {path: context[path] for path in paths}
    if "lines" in reply:
        span = reply["lines"]
        require(len(paths) == 1 and isinstance(span, list) and len(span) == 2)
        require(all(type(n) is int for n in span) and 1 <= span[0] <= span[1])
        path = paths[0]
        sources[path] = "".join(context[path].splitlines(keepends=True)[span[0]-1:span[1]])
payload = window(sources, focus)
if len(payload.encode()) > WINDOW:
    # Reject the entire request before replacing the last usable context.
    sys.exit("SOURCE_LIMIT: tracked list and sources exceed the source view")
state.write_text(json.dumps(context))
prefix = "" if action == "session" else (tmp / "task").read_text() + "\n"
(tmp / "input").write_text(prefix + payload)

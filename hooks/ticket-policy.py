"""Host-side policy for the native ticket worktree. No model-supplied paths or commands."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

action, tree, cli, base, manifest = sys.argv[1:]
root = Path(tree).resolve()


def git(*args):
    return subprocess.check_output(["git", "--literal-pathspecs", "-C", tree, *args])


def paths(*args):
    return [p.decode() for p in git(*args).split(b"\0") if p]


def allowed(names, diff=""):
    patch = "*** Begin Patch\n" + "".join(f"*** Update File: {p}\n" for p in names) + diff + "\n*** End Patch"
    payload = dict(cwd=tree, tool_name="apply_patch", tool_input={"command": patch})
    answer = subprocess.check_output(
        [cli, "hook", "codex", "PreToolUse"], input=json.dumps(payload).encode(),
        env={k: os.environ[k] for k in ("PATH", "HOME", "BLOCKODILE_RUN")}, timeout=15)
    return not answer.strip()


def denied(names):
    # Check names in batches, splitting only when policy objects to a path.
    if not names or allowed(names):
        return
    if len(names) == 1:
        yield names[0]
    else:
        mid = len(names) // 2
        yield from denied(names[:mid])
        yield from denied(names[mid:])


def sensitive(name):
    return (any(part.startswith(".") and part != ".blockodile" for part in Path(name).parts)
            or re.search(r"secret|credential|token|keychain|auth\.json|\.env($|\.)|\.(key|pem)$", name, re.I))


def safe_name(name):
    return name == name.strip() and not re.search(r'[\x00-\x1f\x7f*?\\]', name)


# The worker does not need dependency trees, Git metadata or writable build entry points.
readonly = {"Makefile", "GNUmakefile", "package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml",
            ".blockodile/config.json"}


def protected(path):
    return Path(path).name.casefold() in build_names or path.casefold().endswith(".blockodile/config.json")


def restrict(path, access):
    # Codex interprets brackets as globs. Never turn a policy denial into a pattern.
    parts = []
    for part in Path(path).parts:
        if re.search(r"[][?*{}]", part):
            access = "deny"
            break
        parts.append(part)
    if not parts:
        sys.exit("Cannot isolate denied root path")
    name = "/".join(parts)
    if rules.get(name) != "deny":
        rules[name] = access


def blocked_link(path):
    # Codex applies a link's rule to its target. A link to an ordinary tracked file
    # (AGENTS.md -> CLAUDE.md) needs no rule of its own: the target's rule holds.
    target = Path(os.path.realpath(root / path))
    if not os.path.isfile(target) or not target.is_relative_to(root):
        return True
    name = str(target.relative_to(root))
    return name not in tracked or bool(sensitive(name))


def ignored():
    # ctime also catches in-place changes with a restored size and mtime.
    digest = hashlib.sha256()
    for path in paths("ls-files", "--others", "--ignored", "--exclude-standard", "-z"):
        stat = (root / path).lstat()
        digest.update(repr((path, stat.st_ino, stat.st_ctime_ns, stat.st_size)).encode())
    return digest.hexdigest()


build_names = {Path(p).name.casefold() for p in readonly if "/" not in p}
if action == "baseline":
    Path(manifest).write_text(ignored())
elif action == "profile":
    rules = {".": "write", **{p: "read" for p in sorted(readonly)}}
    for path in (".git", ".codex", ".agents", ".claude", "**/.git", "**/.env*", "**/*.env",
                 "**/*.pem", "**/*.key", "**/.npmrc", "**/.gitignore", "**/.gitattributes", "**/.gitmodules",
                 "**/.husky", "**/.codex", "**/.agents", "**/node_modules", "**/node_modules/**"):
        rules[path] = "deny"
    check = []
    tracked = set(paths("ls-files", "-z"))
    for path in sorted(tracked):
        if not safe_name(path):
            sys.exit("Cannot represent a tracked path in the ticket sandbox")
        if blocked_link(path) if (root / path).is_symlink() else sensitive(path):
            restrict(path, "deny")
        else:
            if protected(path):
                restrict(path, "read")
            check.append(path)
    for i in range(0, len(check), 256):
        for path in denied(check[i:i + 256]):
            restrict(path, "deny")
    # This is a Codex TOML override, not shell text.
    print('{":minimal"="read",":workspace_roots"={' + ",".join(
        json.dumps(k, ensure_ascii=False) + '="' + v + '"' for k, v in rules.items()) + '}}')
elif action == "validate":
    if ignored() != Path(manifest).read_text():
        sys.exit("Ignored files changed during ticket work")
    # Include new files in the exact diff used for review, checks, recovery and commit.
    extra = paths("ls-files", "--others", "--exclude-standard", "-z")
    changed = paths("diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--name-only", "-z", base, "--")
    names = changed + extra
    if not names or any(line[:1].islower() or line.startswith(b"S ")
                        for line in git("ls-files", "-v", "-z").split(b"\0")):
        sys.exit("Empty or hidden changes")
    for path in names:
        f = root / path
        if (not safe_name(path) or sensitive(path) or protected(path) or f.is_symlink()
                or f.resolve() != f or (f.exists() and (not f.is_file() or f.stat().st_nlink != 1))):
            sys.exit("Unsafe ticket path")
    for i in range(0, len(extra), 256):
        git("add", "--intent-to-add", "--", *extra[i:i + 256])
    diff = ("diff", "--no-ext-diff", "--no-textconv", "--no-renames")
    for row in git(*diff, "--raw", "-z", base, "--").split(b"\0")[::2]:
        if not row:
            continue
        before, after = row[1:].split()[:2]
        if {before, after} - {b"100644", b"100755", b"000000"} or (before != after and b"100755" in (before, after)):
            sys.exit("Unsafe file type or mode change")
    if any(row.startswith(b"-\t") for row in git(*diff, "--numstat", base, "--").splitlines()):
        sys.exit("Binary ticket changes are unsupported")
    # Recheck the contents as well as paths, including files created by the model.
    for path in names:
        patch = git(*diff, base, "--", path).decode()
        if not allowed([path], patch):
            sys.exit("Blocked by local policy")
else:
    sys.exit("Unknown ticket policy operation")

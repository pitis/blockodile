"""One checked command tool, with no unsandboxed fallback."""
import fnmatch
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

saved = Path(sys.argv[1])
run = json.loads(saved.read_text())
workspace = Path(run["workspace"]).resolve(strict=True)
guard = Path(__file__).with_name("protect-autopilot.sh")
env = dict(HOME=str(Path.home()), PATH=os.environ["PATH"], BLOCKODILE_RUN=run["id"],
           AUTOPILOT_CONFIG=run["config"], AUTOPILOT_STATE=run["state"], BLOCKODILE_SETTINGS=run["settings"])


def command(args):
    cmd = args.get("command")
    if not isinstance(cmd, str) or not cmd.strip() or len(cmd) > 60000:
        return "Invalid command"
    # Accept a single literal argv. Do not hand compound commands, shell
    # expansion or redirects to another interpreter after checking a prefix.
    lexer = shlex.shlex(cmd, posix=True, punctuation_chars=True)
    lexer.whitespace = " \t"
    lexer.whitespace_split = True
    lexer.commenters = ""
    words = list(lexer)
    if not words or "\n" in cmd or any(w and all(c in lexer.punctuation_chars for c in w) for w in words):
        return "Denied by run policy"
    for pattern in run["denied"]:
        if pattern.startswith("Bash(") and fnmatch.fnmatchcase(" ".join(words), pattern[5:-1]):
            return "Denied by run policy"
    payload = json.dumps(dict(tool_name="Bash", tool_input=dict(command=shlex.join(words)), cwd=str(workspace))).encode()
    for check in ([str(guard)], [run["policy"], "hook", "codex", "PreToolUse"]):
        decision = subprocess.run(check, input=payload, env=env, capture_output=True, timeout=15)
        if decision.returncode or decision.stdout.strip():
            return "Denied by run policy"

    # Resolve permissions outside the checkout. Never give the sandbox agent
    # credentials, access to the run folder, or another project's checkout.
    clone = Path(run["workspace"])
    if clone.is_symlink() or not clone.is_dir() or clone.resolve() != workspace:
        return "Project checkout unavailable"
    mode = run["mode"]
    rules = {":minimal": "read", str(workspace): "read"}
    common = workspace / ".git"
    if common.is_symlink():
        return "Unsafe Git directory"
    if common.is_file():
        # A linked checkout keeps its index and HEAD separately from shared objects.
        result = subprocess.run(
            ["git", "-C", str(workspace), "rev-parse", "--path-format=absolute",
             "--git-common-dir", "--absolute-git-dir"],
            env=env, capture_output=True, text=True, timeout=15)
        paths = result.stdout.splitlines()
        if result.returncode or len(paths) != 2:
            return "Project checkout unavailable"
        common, linked = (Path(p).resolve(strict=True) for p in paths)
        if (common.name != ".git" or linked.parent != common / "worktrees" or
                Path((linked / "gitdir").read_text().rstrip("\n")).resolve() != workspace / ".git"):
            return "Unsafe Git directory"
        rules[str(common)] = "read"
    for path in ("/opt/homebrew/bin", "/opt/homebrew/Cellar", "/opt/homebrew/opt",
                 "/usr/local/bin", "/Library/Developer", "/Applications/Xcode.app", "/System/Library"):
        if Path(path).exists():
            rules[path] = "read"
    if mode == "write" and run["root"]:
        root = Path(run["root"])
        if not root.is_absolute() or root.is_symlink() or not root.is_dir():
            return "Worktree directory unavailable"
        if root.parent.is_symlink() or root.name != "worktrees" or root.parent.name != ".blockodile":
            return "Unsafe worktree directory"
        rules[str(root.resolve())] = mode
        for name in ("objects", "refs", "logs", "worktrees", "FETCH_HEAD"):
            path = common / name
            if path.is_symlink() or path.parent.is_symlink():
                return "Unsafe Git directory"
            rules[str(path)] = mode
        if run.get("memory"):
            memory = Path(run["memory"])
            if memory.is_symlink() or memory.parent.is_symlink() or not memory.is_dir():
                return "Unsafe memory directory"
            rules[str(memory.resolve())] = mode
    if any(any(c in path for c in "[]?*{}") for path in rules):
        return "Unsupported workspace path"
    with tempfile.TemporaryDirectory() as home:
        rules[str(Path(home).resolve())] = "write"
        profile = "{" + ",".join(json.dumps(k) + "=" + json.dumps(v) for k, v in rules.items()) + "}"
        argv = [run["bin"], "sandbox", "-P", "operation", "-c", "permissions.operation.filesystem=" + profile,
                "-c", "permissions.operation.network.enabled=" + ("true" if mode == "write" else "false"),
                "--", "/bin/sh", "-ec", 'cd "$1"; shift; exec "$@"', "operation", str(workspace), *words]
        with tempfile.TemporaryFile() as output:
            result = subprocess.run(argv, cwd=home, stdout=output, stderr=subprocess.STDOUT,
                                    stdin=subprocess.DEVNULL, env=dict(HOME=home, PATH=env["PATH"],
                                    BLOCKODILE_RUN=run["id"], GIT_TERMINAL_PROMPT="0"))
            output.seek(0)
            return "Exit %d\n" % result.returncode + output.read(60000).decode(errors="replace")


tool = dict(name="command", description="Run a policy-checked project shell command",
            inputSchema=dict(type="object", properties=dict(command=dict(type="string")),
                             required=["command"], additionalProperties=False))
for line in sys.stdin:
    msg = json.loads(line)
    if "id" not in msg:
        continue
    params = msg.get("params", {})
    method = msg["method"]
    response = dict(jsonrpc="2.0", id=msg["id"])
    if method == "initialize":
        response["result"] = dict(protocolVersion=params["protocolVersion"], capabilities={"tools": {}},
                                  serverInfo=dict(name="blockodile", version="1"))
    elif method == "tools/list":
        response["result"] = dict(tools=[tool])
    elif method == "tools/call" and params.get("name") == "command":
        try:
            text = command(params.get("arguments", {}))
        except (OSError, ValueError, subprocess.SubprocessError):
            text = "Command unavailable"
        response["result"] = dict(content=[dict(type="text", text=text)])
    elif method == "ping":
        response["result"] = {}
    else:
        response["error"] = dict(code=-32601, message="Method not found")
    print(json.dumps(response), flush=True)

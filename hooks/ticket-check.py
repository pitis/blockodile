"""Launch project code with a fresh home, offline tools and only ticket-local writes."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading

tree = Path(sys.argv[1]).resolve(strict=True)
home = Path.home()
codex = shutil.which("codex") or "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex"
with tempfile.TemporaryDirectory() as tmp:
    private = Path(tmp).resolve()
    work = private / "home"
    work.mkdir()
    # Beside home, not in it: Cargo reads the .cargo of every folder above the one it builds.
    temp = private / "tmp"
    temp.mkdir()
    # Resolve the profile away from project config. The launcher and the
    # sandboxed process get no inherited tokens, agent sockets or shell startup.
    rules = {":minimal": "read", str(tree): "write", str(work): "write", str(temp): "write"}
    paths = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"]
    roots = [Path("/System/Library"), Path("/Library/Developer"), Path("/Applications/Xcode.app"), Path("/opt/homebrew/Cellar"), Path("/opt/homebrew/opt"), Path("/opt/homebrew/bin"),
             Path("/usr/local/bin"), home / ".cargo/bin", home / ".rustup"]
    for developer in ("/Applications/Xcode.app/Contents/Developer", "/Library/Developer/CommandLineTools"):
        if (Path(developer) / "usr/bin/git").is_file():
            paths.insert(2, developer + "/usr/bin")
            break
    node = shutil.which("node")
    if node and Path(node).parent.parent.parent == home / ".nvm/versions/node":
        roots.append(Path(node).parent.parent)
        paths.insert(0, str(Path(node).parent))
    paths.append(str(home / ".cargo/bin"))
    # macOS mktemp ignores TMPDIR and uses the shared temporary folder, which the sandbox blocks.
    shims = private / "bin"
    shims.mkdir()
    (shims / "mktemp").write_text("""#!/bin/sh
case " $*" in *" -t "*) ;; *XXX*) exec /usr/bin/mktemp "$@" ;; esac
exec /usr/bin/mktemp -p "$TMPDIR" "$@"
""")
    (shims / "mktemp").chmod(0o755)
    rules[str(shims)] = "read"
    paths.insert(0, str(shims))
    corepack = home / ".cache/node/corepack"
    roots.append(corepack / "v1")
    env = dict(HOME=str(work), TMPDIR=str(temp) + "/", PATH=os.pathsep.join(paths),
               LANG="en_US.UTF-8", RUST_TEST_THREADS="1", RUSTUP_HOME=str(home / ".rustup"),
               CARGO_NET_OFFLINE="true", COREPACK_HOME=str(corepack), COREPACK_ENABLE_NETWORK="0",
               TURBO_TELEMETRY_DISABLED="1", GIT_TERMINAL_PROMPT="0",
               # Browserslist looks for settings in every parent folder and fails on one it can't read.
               BROWSERSLIST_ROOT_PATH=str(tree))
    # With Xcode selected, /usr/bin/git and its like start xcodebuild on every call here, as they can't write their
    # cache: over 1.6 s each. The Command Line Tools need no such lookup, but can't build a project for Xcode.
    xcode = subprocess.run(["git", "-C", str(tree), "ls-files", "*.xcodeproj/*", "*.xcworkspace/*", "*Package.swift"],
                           capture_output=True).stdout
    if not xcode and Path("/Library/Developer/CommandLineTools/usr/bin/git").is_file():
        env["DEVELOPER_DIR"] = "/Library/Developer/CommandLineTools"
    # Cargo needs writable indices and a private lock, never credentials.toml.
    if sys.argv[2] == "make":
        registry = Path(".cargo/registry")
        for kind in ("index", "cache", "src"):
            for source in (home / registry / kind).glob("index.crates.io-*"):
                dest = work / registry / kind
                dest.mkdir(parents=True, exist_ok=True)
                subprocess.run(["/bin/cp", "-cR", source, dest], check=True)
    for root in roots:
        if root.is_dir():
            rules[str(root)] = "read"
    for path in (".git", ".husky", ".codex", ".agents"):
        rules[str(tree / path)] = "read"
    profile = "{" + ",".join(json.dumps(k) + "=" + json.dumps(v) for k, v in rules.items()) + "}"
    command = [codex, "sandbox", "-P", "checks", "-c", "permissions.checks.filesystem=" + profile,
               "-c", "permissions.checks.network.enabled=false", "--", "/bin/sh", "-ec",
               'cd "$1"; shift; exec "$@"', "check", str(tree), *sys.argv[2:]]
    # Node aborts at startup when its output is a file the sandbox can't see, such as the ticket's log.
    child = subprocess.Popen(command, cwd=work, env=env, bufsize=0, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

    def copy():
        # Closing the pipe when a write fails makes the check fail too, not wait on a full pipe.
        with child.stdout:
            shutil.copyfileobj(child.stdout, open(1, "wb", 0, closefd=False))

    output = threading.Thread(target=copy, daemon=True)
    output.start()
    code = child.wait()
    # A process the check left running keeps the pipe open. Don't wait for it.
    output.join(5)
    sys.exit(code)

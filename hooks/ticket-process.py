"""Stop a ticket subprocess and its children together on timeout, pause or cancel."""
import os
import re
import signal
import subprocess
import sys
import threading


def cancel(*_):
    raise SystemExit(143)


def read_banner(stream):
    # Codex stderr includes the prompt and command output. Keep only the startup model.
    model = None
    header = True
    for line in stream:
        if not header:
            continue
        if line.startswith(b"model:"):
            model = line[6:].strip()
        if line.startswith(b"reasoning effort:") and model:
            if re.fullmatch(rb"[A-Za-z0-9][A-Za-z0-9._:-]{0,99}", model):
                effort = line.split(b":", 1)[1].strip()
                if model != b"gpt-6.3-astra" or effort == b"medium":
                    print(model.decode(), flush=True)
            model = None
        if line.strip() == b"user":
            header = False


signal.signal(signal.SIGTERM, cancel)
seconds = int(sys.argv[1])
argv = sys.argv[2:]
codex = argv[1] == "exec"
cwd = argv[argv.index("-C") + 1] if codex else None
with subprocess.Popen(argv, cwd=cwd, start_new_session=True,
                      stdout=subprocess.DEVNULL if codex else None,
                      stderr=subprocess.PIPE if codex else None) as child:
    try:
        if codex:
            reader = threading.Thread(target=read_banner, args=(child.stderr,), daemon=True)
            reader.start()
        code = child.wait(timeout=seconds or None)
        if codex:
            reader.join(1)
        sys.exit(code)
    except subprocess.TimeoutExpired:
        sys.exit(124)
    finally:
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass

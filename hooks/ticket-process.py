"""Stop a ticket subprocess and its children together on timeout, pause or cancel."""
import os
import re
import signal
import subprocess
import sys
import threading
from collections import deque


def cancel(*_):
    raise SystemExit(143)


def read_banner(stream):
    # Codex stderr includes the prompt and command output. Keep only the startup model.
    # Codex says why it stopped at the end: an earlier error can be a command's.
    model = None
    header = True
    for line in stream:
        last.append(line.rstrip()[:1000] + b"\n")
        if not header:
            continue
        if line.startswith(b"model:"):
            model = line[6:].strip()
        if line.startswith(b"reasoning effort:") and model:
            if re.fullmatch(rb"[A-Za-z0-9][A-Za-z0-9._:-]{0,99}", model):
                effort = line.split(b":", 1)[1].strip()
                if effort == {b"gpt-6.3-astra": b"medium", b"gpt-6-luna": b"low"}.get(model, effort):
                    print(model.decode(), flush=True)
            model = None
        if line.strip() == b"user":
            header = False


def diagnostics(path):
    # Rust errors have a code or a source location. Clippy also emits plain
    # error headings with a lint name. Ignore generic make and test failures.
    heading = re.compile(r"^error(?:\[E\d{4}\])?: (.+)")
    typescript = re.compile(r"^.*?\.(?:tsx?|jsx?|vue)(?:\(\d+,\d+\)|:\d+:\d+):?\s*error TS\d+:")
    location = re.compile(r"^\s*-->\s+.+\.rs:\d+:\d+")
    # A heading alone can be a fixture printed by a failing test. Require
    # Cargo's failure summary or a failed TypeScript compiler phase.
    cargo_failure = re.compile(r'^error: could not compile `[^`]+`.* due to \d+ previous errors?')
    ts_command = re.compile(r'^\s*(?:>\s*)?(?:(?:pnpm|npm|npx|yarn)\s+(?:exec\s+)?)?(?:vue-)?tsc(?:\s|$)')
    ts_failure = re.compile(r'(?:ELIFECYCLE.*(?:failed|exit code)|make(?:\[\d+\])?: \*\*\* \[[^]]*(?:typecheck|type-check|tsc)[^]]*\] Error \d+)', re.I)
    pending = None
    kept = []
    ts_errors = []
    ts_active = cargo_failed = ts_failed = False
    with open(path, 'rb') as stream:
        for raw in stream:
            line = re.sub(r'\x1b\[[0-9;]*m', '', raw.decode('utf8', 'replace')).strip('\r\n')
            line = re.sub(r'[\x00-\x1f\x7f]', ' ', line)
            if re.search(r'^\s*(?:test result: FAILED|failures:|error: test failed|FAIL\s|not ok\b|Bail out!|AssertionError\b)', line):
                return 1
            if ts_command.match(line):
                ts_active = True
                ts_errors.clear()
                ts_failed = False
                continue
            if re.match(r'^\s*(?:Running (?:unittests|tests/)|running \d+ tests?\b|(?:>\s*)?(?:pnpm|npm|yarn|cargo)\s+(?:run\s+)?test\b)', line):
                ts_active = cargo_failed = ts_failed = False
                kept.clear()
                ts_errors.clear()
                pending = None
                continue
            if cargo_failure.match(line):
                cargo_failed = True
                continue
            if ts_active and ts_errors and ts_failure.search(line):
                ts_failed = True
            if len(line) > 2000:
                continue
            if typescript.match(line):
                if ts_active and len(ts_errors) < 40:
                    ts_errors.append(line)
                continue
            if len(kept) >= 40:
                continue
            if heading.match(line):
                pending = line
                if re.match(r'^error\[E\d{4}\]:', line) or 'clippy::' in line:
                    kept.append(line)
                    pending = None
            elif location.match(line):
                if pending:
                    kept.append(pending)
                    pending = None
                if kept:
                    kept.append(line.strip())
            elif kept and re.match(r'^\s*= (?:help|note): .*clippy::', line):
                kept.append(line.strip())
    if ts_failed:
        kept = ts_errors
    elif not cargo_failed or not kept:
        return 1
    # Drop whole lines at the boundary so a secret is never split before redaction.
    size = 0
    for line in kept:
        line = re.sub(r'(?i)(?:bearer\s+|[\w-]*(?:token|password|secret|api_key)\s*[:=]\s*).*', '[REDACTED]', line)
        size += len(line.encode()) + 1
        if size > 12000:
            break
        print(line)
    return 0


def failures(path):
    # What a failed test says, with a few lines around it. The full log can be thousands of lines from parallel jobs.
    failed = re.compile(r'\bFAIL(?:ED|URE)?\b|^\s*(?:not ok\b|failures:)|AssertionError|\bpanicked at\b'
                        r'|(?:^|\s)error(?:\[\w+\])?:|^make(?:\[\d+\])?: \*\*\*|ELIFECYCLE')
    noise = re.compile(r"^\s*ok\b|couldn't create cache file|sysmon request failed|DVTFilePathFSEvents")
    lines = []
    key = 0  # Lines left of a private key: hidden here, as a window could start inside it, past the header redaction knows.
    with open(path, 'rb') as stream:
        for raw in stream:
            line = re.sub(r'\x1b\[[0-9;]*m', '', raw.decode('utf8', 'replace')).rstrip('\r\n')
            line = re.sub(r'[\x00-\x08\x0b-\x1f\x7f]', ' ', line)
            if re.search(r'-----BEGIN [A-Z0-9 ]*PRIVATE KEY', line):
                key = 100
                lines.append('[REDACTED]')
            if key:
                key = 0 if re.search(r'-----END [A-Z0-9 ]*PRIVATE KEY', line) else key - 1
            # A long line goes whole: a cut could split a secret before it is redacted.
            elif len(line) <= 2000 and not noise.search(line):
                lines.append(line)
    keep = set()
    for i, line in enumerate(lines):
        if failed.search(line) and not re.search(r'[✓✔]', line):
            keep.update(range(max(0, i - 12), min(len(lines), i + 13)))
    size = 0
    for i in sorted(keep):
        line = re.sub(r'(?i)(?:bearer\s+|[\w-]*(?:token|password|secret|api_key)\s*[:=]\s*).*', '[REDACTED]', lines[i])
        size += len(line.encode()) + 1
        if size > 16000:
            break
        print(line)
    return 0 if keep else 1


if sys.argv[1] == 'failures':
    sys.exit(failures(sys.argv[2]))
if sys.argv[1] == 'diagnostics':
    sys.exit(diagnostics(sys.argv[2]))

last = deque(maxlen=5)
error_file = os.environ.pop("BLOCKODILE_ERROR_FILE", None)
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
            if code and error_file:
                with open(error_file, "wb") as out:
                    out.writelines(list(last))
        sys.exit(code)
    except subprocess.TimeoutExpired:
        sys.exit(124)
    finally:
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            # macOS gives PermissionError when all that's left has ended but isn't cleaned up yet.
            pass

"""Offline driver contracts. No Herdr, model or GitHub process."""
from pathlib import Path
import json
import runpy
import tempfile
from unittest.mock import Mock, patch

qa = runpy.run_path(str(Path(__file__).resolve().parents[1] / "hooks/screen-qa.py"))
points = qa["criteria"]("# Ticket\n## Done when\n- [ ] Done has cards\n- [ ] Scroll\n## Notes\n- unrelated")
assert points == ["Done has cards", "Scroll"]
assert qa["criteria"]("Acceptance criteria:\n1. Launch\n2. Exit") == ["Launch", "Exit"]
assert qa["config_only"]([".blockodile/qa.json", "pnpm-workspace.yaml"])
assert not qa["config_only"]([".blockodile/qa.json", "code.js"])
for path in ("locales/en.json", "content/home.yaml", "tickets.json", "content/data.toml"):
    assert not qa["config_only"]([path])
first = dict(id=1, state="passed", observed="43 cards")
second = dict(id=2, state="passed", observed="Scrolled to the last row")
for answers in ([], [first], [first, first, second], [first, dict(second, observed="")],
                [first, dict(second, state="unavailable")]):
    result = qa["verdict"](points, answers)
    assert result["state"] == "unavailable"
    assert len(result["points"]) == 2
assert qa["verdict"](points, [second, first])["state"] == "passed"
assert qa["verdict"](points, [dict(first, state="failed")])["state"] == "failed"

calls = []


def github(*args, **kwargs):
    calls.append((args, kwargs))
    if args[1] == "pr":
        return '{"state":"OPEN","headRefOid":"abc","isDraft":false}'
    if args[2] == "user":
        return '{"id":7}'
    if "--paginate" in args:
        return json.dumps([[dict(user=dict(id=7), id=31, body=qa["MARK"])],
                           [dict(user=dict(id=7), id=32, body="Later comment")]])
    if "matching-refs" in args[2]:
        return "[]"
    return '{"sha":"imagecommit"}'


with tempfile.TemporaryDirectory() as tmp:
    tree = Path(tmp).resolve()
    image = tree / "Board.png"
    image.write_bytes(b"example")
    with patch.dict(qa["publish"].__globals__, run=github):
        qa["publish"]("org/repo", "2", "abc", dict(points=[]), [image])
    args, kwargs = calls[-1]
    assert args[2:5] == ("repos/org/repo/issues/comments/31", "--method", "PATCH")
    assert "https://github.com/org/repo/blob/imagecommit/Board.png?raw=true" in json.loads(kwargs["input"])["body"]
    assert any("git/blobs" in cmd[2] for cmd, _ in calls)
    source = tree / qa["MOD"]
    source.mkdir(parents=True)
    (source / "main.js").write_text("import {run} from 'herdr'; this.page = 'Queue';")
    name = qa["stage_view"](tree, "Board", tree, "herdr-app", image)
    panel = (tree / ".config/herdr-app/mods" / name / "panel.js").read_text()
    assert "./fixtures.js" in panel and 'this.page = "Board"' in panel
    host = Mock()
    host.poll.return_value = None
    with patch("subprocess.Popen", return_value=host) as launch, patch("time.sleep"), \
            patch.dict(qa["capture"].__globals__, run=Mock()):
        try:
            qa["capture"](tree, "Queue", image)
            raise AssertionError("Missing capture accepted")
        except ValueError as error:
            assert "timed out" in str(error)
        assert launch.call_args.args[0][0] == "/usr/bin/sandbox-exec"
        assert launch.call_args.kwargs["env"]["HOME"] != str(Path.home())
        host.terminate.assert_called_once()
        host.wait.assert_called_once()

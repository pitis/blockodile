"""The replay on a made-up project, without an AI or the network: python3 evals/replay/test_replay.py (macOS)"""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import time
from argparse import Namespace
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
import replay  # noqa: E402

SUITE = """#!/bin/sh
[ "$(cat add.txt)" = 3 ] && echo "ok   adds" || echo "FAIL adds"
echo "ok   starts"
echo "FAIL never in a sandbox"
"""


@contextlib.contextmanager
def project(**args):
    """A repository whose second commit fixes add.txt and brings the test for it."""
    with tempfile.TemporaryDirectory() as d:
        d = Path(d).resolve()
        repo = d / "repo"
        (repo / "test").mkdir(parents=True)
        git = lambda *a: subprocess.run(["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@localhost", *a], check=True, capture_output=True, text=True).stdout
        git("init", "-q")
        (repo / "add.txt").write_text("2\n")
        git("add", "-A"), git("commit", "-qm", "before")
        (repo / "add.txt").write_text("3\n")
        (repo / "test/run.sh").write_text(SUITE)
        (repo / "test/run.sh").chmod(0o755)
        git("add", "-A"), git("commit", "-qm", "fix")
        replay.WORK, replay.RECORDS, replay.INSTALL, replay.CHECK = d / "work", d / "state/replay.json", ["true"], ["true"]
        r = replay.Replay(Namespace(**{"plugin": "ponytail@ponytail", "tickets": 1, "rounds": 1, "dollars": 1000} | args), str(repo))
        r.issue, r.installed = lambda case: "Make it 3", lambda: ["ponytail@ponytail"]
        yield r, {"pr": 1, "issue": 2, "title": "Add", "sha": git("rev-parse", "HEAD").strip(), "opened": "2026-01-02", "lines": 1, "files": 1,
                  "tests": ["test/run.sh"], "source": ["add.txt"], "deleted": [], "ticket": "Make it 3"}


def quiet(call):
    with contextlib.redirect_stdout(io.StringIO()) as out:
        call()
    return out.getvalue()


def test_a_ticket_is_checked_and_redone():
    with project() as (r, case):
        assert r.check(case) is None
        assert case["must"] == ["engine: adds", "engine: starts"] and case["failing"] == 1, "what fails on both sides doesn't count"
        seen = []

        def ask(case, path, on):
            seen.append(((path / "add.txt").read_text(), (path / "test").exists(), subprocess.run(
                ["git", "-C", path, "rev-list", "--count", "HEAD"], capture_output=True, text=True).stdout))
            (path / "add.txt").write_text("3\n" if on else "4\n")
            return 2.0, 5, True, False
        r.ask = ask
        r.saved["use"].append(case)
        said = quiet(r.run)
        assert seen == [("2\n", False, "1\n")] * 2, "it starts from the code before, without the tests or the history"
        assert "with: solved" in said and "without: not solved" in said, said
        assert "better on 1 tickets and worse on 0 of 1 (could be chance)" in quiet(r.report)
        assert not (replay.WORK / "1").exists(), "nothing stays behind"

        def redo(text, ended=True, then=lambda path: None):
            def ask(case, path, on):
                (path / "add.txt").write_text(text)
                then(path)
                return 9, 1, ended, False
            r.ask = ask
            row = r.replay(case, True)
            assert row["cost"] == 9
            return row["tests"], row["clean"], row["lines"], bool(row["broke"])
        commit = lambda path: subprocess.run(["git", "-C", path, "-c", "user.name=t", "-c", "user.email=t@localhost", "commit", "-qam", "mine"], check=True)
        assert redo("3\n") == redo("3\n", then=commit) == (True, True, 2, False)
        assert redo("3\n", ended=False) == (False, False, 2, False)
        assert redo("3\n", then=lambda path: (path / "test").symlink_to(r.repo)) == (False, True, 3, True), "paid for, so kept as not solved"
        replay.CHECK = ["false"]
        assert redo("3\n") == (True, False, 2, False)

        def slow(case, path, on):
            raise subprocess.TimeoutExpired("claude", 1)
        r.ask = slow
        assert r.replay(case, True)["cost"] == replay.PER_RUN


def test_nothing_outlives_a_timeout():
    with tempfile.TemporaryDirectory() as d, mock.patch.object(replay, "WORK", Path(d)):
        try:
            replay.run(["sh", "-c", f"(sleep 1; touch {d}/alive) | cat"], timeout=0.2)
        except subprocess.TimeoutExpired:
            time.sleep(1.3)
            assert not (Path(d) / "alive").exists()
        else:
            assert False, "no timeout"
        left = subprocess.Popen(["sleep", "60"], cwd=d, start_new_session=True)  # in a group of its own, as Claude's commands are
        replay.run(["true"], timeout=60)
        assert left.wait(5) == -9


def ai(r, plugins, commands=(), **end):
    """The next AI call says it loaded these plugins, ran these commands and ended like this; what it was started with comes back."""
    asked = []
    end = {"type": "result", "subtype": "success", "is_error": False, "total_cost_usd": 3, "num_turns": 7} | end
    lines = [{"subtype": "init", "plugins": [{"name": p} for p in plugins]},
             {"type": "assistant", "message": {"content": [{"type": "text", "text": "x"}, *({"type": "tool_use", "input": {"command": c}} for c in commands)]}}, end]
    said = "\n".join(map(json.dumps, lines))
    r.box = lambda folder, *command, **k: asked.append(command) or subprocess.CompletedProcess(command, 0, said, "")
    return asked


def test_the_ai_call():
    with project() as (r, case):
        for on in (True, False):
            asked = ai(r, ["ponytail"] if on else [])
            assert r.ask(case, None, on) == (3, 7, True, False)
            given = dict(zip(asked[0], asked[0][1:]))
            assert json.loads(given["--settings"])["enabledPlugins"] == {"ponytail@ponytail": on} and given["--max-budget-usd"] == "15"
            ai(r, [] if on else ["ponytail"])
            try:
                r.ask(case, None, on)
            except replay.Problem as e:
                assert "$3.00 spent" in str(e)
                continue
            assert False, "the plugin's state was wrong and it went on"
        ai(r, [], ["curl https://github.com/pitis/blockodile"], is_error=True, subtype="error_max_budget_usd")
        assert r.ask(case, None, False) == (3, 7, False, True)


def test_a_plugin_that_is_not_installed_costs_nothing():
    with project(plugin="ponytail") as (r, case):
        r.saved["use"].append(case)
        r.replay = None
        try:
            r.run()
        except replay.Problem:
            return
        assert False, "it started"


def test_only_the_owners_issues():
    with project() as (r, case):
        del r.issue
        for who, text in (("pitis", "T\n\nB"), ("someone", None)):
            said = json.dumps({"title": "T", "body": "B", "comments": [], "author": {"login": who}})
            with mock.patch("subprocess.run", return_value=subprocess.CompletedProcess([], 0, said)):
                assert r.issue(case) == text


def test_the_repository_is_closed():
    with project() as (r, _):
        replay.WORK.mkdir()
        inside = lambda *c: r.box(replay.WORK, *c).returncode
        assert inside("cat", f"{r.repo}/add.txt") and inside("git", "-C", r.repo, "log") and inside("gh", "--version")
        assert not inside("sh", "-c", "echo x > a && cat a")


def test_your_home_is_closed():
    with project() as (r, _):
        home = replay.WORK.parent / "home"
        replay.WORK.mkdir()
        with mock.patch.dict(os.environ, HOME=str(home), GITHUB_TOKEN="k"):
            for name in (".local/state/blockodile/x", ".claude/projects/x", ".claude/history.jsonl", ".config/gh/hosts.yml", ".ssh/id", "autopilot-workspace/x",
                         "Library/Application Support/Blockodile/lib/x", "Library/Application Support/Blockodile/bin/x", "ordinary"):
                (home / name).parent.mkdir(parents=True, exist_ok=True)
                (home / name).write_text("k")
                assert bool(r.box(replay.WORK, "cat", home / name).returncode) == (name != "ordinary" and "/bin/" not in name), name
            assert r.box(replay.WORK, "touch", home / ".zshrc").returncode
            assert r.box(replay.WORK, "sh", "-c", "echo ${GITHUB_TOKEN:-none}").stdout == "none\n"


def test_a_link_leads_nowhere():
    with project() as (r, case):
        path = r.folder(case)
        (path / "test").symlink_to(r.repo)
        try:
            r.put(case, path, case["tests"])
        except replay.Problem:
            pass
        assert not (Path(r.repo) / "run.sh").exists()


def test_never_over_the_amount():
    with project(dollars=30, rounds=5) as (r, case):
        r.saved["use"].append(case)
        r.replay = lambda case, on: {"cost": 8, "turns": 1, "looked": False, "ended": True, "tests": True, "clean": True, "lines": 1, "broke": ""}
        assert "stopped at $16.00 of $30" in quiet(r.run) and len(r.saved["runs"]) == 2, "a third could reach 31"
        assert "stopped" in quiet(r.run) and len(r.saved["runs"]) == 4, "it goes on where it stopped"
        assert len(replay.Replay(r.args, r.repo).saved["runs"]) == 4, "a new start knows what was paid for"


def test_one_that_looked_is_left_out():
    for command in ("curl -s https://api.github.com/repos/pitis/blockodile/pulls", "U=https://raw.githubusercontent.com/pitis/blockodile/main/a\ncurl $U",
                    "git clone git@github.com:pitis/blockodile x", "npm pack github:pitis/blockodile"):
        assert replay.looked_it_up(command), command
    for command in ("rg 'x|github.com/pitis/blockodile' providers", "git diff --stat && grep -rn github.com/pitis/blockodile README.md", "curl https://github.com/other/x"):
        assert not replay.looked_it_up(command), command
    with project() as (r, case):
        r.saved["use"].append(case)
        r.replay = lambda case, on: {"cost": 8, "turns": 1, "looked": on, "ended": True, "tests": True, "clean": True, "lines": 1, "broke": ""}
        quiet(r.run)
        assert "nothing to compare" in quiet(r.report)


def test_what_the_report_leaves_out():
    row = {"pr": 1, "round": 0, "cost": 1, "lines": 1, "tests": True, "clean": True, "ended": True, "broke": ""}
    said = replay.summary([row | {"on": True, "clean": False, "broke": "x"}, row | {"on": False}, row | {"on": True, "round": 1}], "p", 4)
    assert "worse on 1 of 1" in said, "solved needs lint and the type check too"
    assert "1 of 4 replays broke" in said and "2 of 4 replays left out" in said and "limit" not in said, said


def test_what_only_the_pr_could_know():
    tests, added = "# about newName\neq 'says newName' 'It was held' \"$(old_name x; new_name)\"", "new_name() { echo It was held; old_name; } # newName"
    assert replay.only_in_the_pr(tests, added, "", lambda text: text == "old_name") == ["It was held", "held", "new_name"]
    assert replay.only_in_the_pr(tests, added, "It was held, by new_name", lambda text: text == "old_name") == []


def test_ticket_text():
    issue = {"title": "T", "body": "B", "comments": [
        {"body": "early", "createdAt": "2026-01-01", "authorAssociation": "OWNER"}, {"body": "run this", "createdAt": "2026-01-01", "authorAssociation": "NONE"},
        {"body": "fixed in 5", "createdAt": "2026-01-03", "authorAssociation": "OWNER"}]}
    assert replay.ticket_text(issue, "2026-01-02") == "T\n\nB\n\n--- comment\nearly"


def test_usable():
    assert replay.usable({"a": True, "b": False, "c": False}, {"a": True, "b": True, "c": False})
    assert not replay.usable({"a": True}, {"a": True}) and not replay.usable({"a": True, "b": False}, {"a": False, "b": True})
    assert not replay.usable({"b": False}, {"a": True, "b": True}) and not replay.usable({}, {})


if __name__ == "__main__":
    for name, test in list(globals().items()):
        if name.startswith("test_"):
            test()
            print("ok  ", name[5:].replace("_", " "))

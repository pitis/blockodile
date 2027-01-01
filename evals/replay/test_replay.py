"""The replay on a made-up project, without an AI or the network: python3 evals/replay/test_replay.py (macOS)"""
import contextlib
import fcntl
import io
import json
import os
import socket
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
# Its results are those of add.txt: 3 is right, with "skip" a test never runs, with "none" vitest itself fails.
VITEST = """#!/bin/sh
for a; do case $a in --outputFile=*) out=${a#*=};; esac; done
n=../../add.txt; grep -q none $n && { echo "{" > "$out"; exit 1; }
grep -q 3 $n && s=passed || s=failed; grep -q skip $n && s=skipped
echo '{"testResults":[{"assertionResults":[{"fullName":"adds","status":"'$s'"},{"fullName":"twice","status":"failed"},{"fullName":"twice","status":"passed"}]}]}' > "$out"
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
        (repo / "apps/x/node_modules/.bin").mkdir(parents=True)
        (repo / "apps/x/node_modules/.bin/vitest").write_text(VITEST)
        (repo / "apps/x/node_modules/.bin/vitest").chmod(0o755)
        git("add", "-Af"), git("commit", "-qm", "before")
        (repo / "add.txt").write_text("3\n")
        (repo / "apps/x/a.test.ts").write_text("the PR's")
        (repo / "test/run.sh").write_text(SUITE)
        (repo / "test/run.sh").chmod(0o755)
        git("add", "-A"), git("commit", "-qm", "fix")
        replay.WORK, replay.RECORDS, replay.INSTALL, replay.CHECK = d / "work", d / "state/replay.json", ["true"], ["true"]
        r = replay.Replay(Namespace(**{"plugin": "ponytail@ponytail", "tickets": 1, "rounds": 1, "dollars": 1000} | args), str(repo))
        r.issue, r.installed = lambda case: "Make it 3", lambda: {"ponytail@ponytail": "1"}
        yield r, {"pr": 1, "issue": 2, "title": "Add", "sha": git("rev-parse", "HEAD").strip(), "opened": "2026-01-02", "lines": 1, "files": 1,
                  "tests": ["test/run.sh", "apps/x/a.test.ts"], "source": ["add.txt"], "deleted": [], "ticket": "Make it 3"}


def quiet(call):
    with contextlib.redirect_stdout(io.StringIO()) as out:
        call()
    return out.getvalue()


def result(**more):
    return {"cost": 8, "turns": 1, "looked": False, "timeout": False, "tests": True, "clean": True, "lines": 1, "why": ""} | more


def test_a_ticket_is_checked_and_redone():
    with project() as (r, case):
        assert r.check(case) is None
        assert case["must"] == ["apps/x/a.test.ts: adds", "engine: adds", "engine: starts"] and case["failing"] == 2, "what fails on both sides doesn't count"
        with mock.patch.object(replay, "only_in_the_pr", return_value=[]):
            assert "before from after" in r.check(case | {"source": []})
        with mock.patch.object(replay, "only_in_the_pr", return_value=["newName"]):
            assert "newName" in r.check(dict(case))
        replay.CHECK = ["false"]
        assert "merged PR: lint" in r.check(dict(case))
        replay.CHECK = ["true"]
        seen = []

        def ask(case, path, on):
            assert not (replay.WORK / "tmp/solution").exists(), "what the other side left there could tell its solution"
            (replay.WORK / "tmp/solution").write_text("3")
            seen.append(((path / "add.txt").read_text(), (path / "test").exists(), subprocess.run(
                ["git", "-C", path, "rev-list", "--count", "HEAD"], capture_output=True, text=True).stdout))
            (path / "add.txt").write_text("3\n" if on else "4\n")
            return 2.0, 5, True, False
        r.ask = ask
        r.saved["use"].append(case)
        said = quiet(r.run)
        assert seen == [("2\n", False, "1\n")] * 2, "it starts from the code before, without the tests or the history"
        assert "with: solved" in said and "without: 2 of 3 tests fail, first apps/x/a.test.ts: adds" in said, said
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
            return row["tests"], row["clean"], row["lines"], row["why"]
        commit = lambda path: subprocess.run(["git", "-C", path, "-c", "user.name=t", "-c", "user.email=t@localhost", "commit", "-qam", "mine"], check=True)
        assert redo("3\n") == redo("3\n", then=commit) == (True, True, 2, "")
        assert redo("3\n", ended=False) == (False, False, 2, "reached $15")
        assert redo("3 skip\n")[0] is False, "a test that never ran isn't solved"
        # Paid for, so kept as not solved, and the report says why.
        assert "vitest gave no results" in redo("3 none\n")[3]
        row = redo("3\n", then=lambda path: (path / "test").symlink_to(r.repo))
        assert row[:3] == (False, True, 3) and row[3].startswith("its checks broke: Problem"), row
        replay.CHECK = ["false"]
        assert redo("3\n") == (True, False, 2, "lint or the type check (exit 1): ")
        replay.CHECK = ["sh", "-c", "kill -9 $$"]
        assert "its checks broke: Problem: crashed: lint" in redo("3\n")[3]
        replay.CHECK = ["true"]
        late = iter([{"a": True}, {"a": True, "b": True}])
        with mock.patch.object(r, "tests", lambda *_: next(late)):
            assert r.tests_again(case, None, lambda found: found.get("b")) == {"a": True, "b": True}, "passing once is enough"

        def slow(case, path, on):
            raise subprocess.TimeoutExpired("claude", 1)
        r.ask = slow
        row = r.replay(case, True)
        assert row["cost"] == replay.PER_RUN and row["timeout"]
        r.ask = None
        r.files = mock.Mock(side_effect=subprocess.CalledProcessError(128, "git", stderr=b"no such host"))
        try:
            r.replay(case, True)
        except subprocess.CalledProcessError as e:
            assert "no such host" in replay.told(e)
        else:
            assert False, "our own problem shows before the AI is paid"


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


def test_only_what_runs_in_its_folder_is_ended():
    with tempfile.TemporaryDirectory() as d, mock.patch.object(replay, "WORK", Path(d) / "work"), mock.patch("os.kill") as kill:
        replay.WORK.mkdir()
        inside, beside = (subprocess.Popen(["sleep", "60"], cwd=where, start_new_session=True) for where in (replay.WORK, d))
        try:
            replay.stop_left()
            assert [c.args[0] for c in kill.call_args_list] == [inside.pid]
        finally:
            for p in (inside, beside):
                os.killpg(p.pid, 9)
                p.wait()


def test_a_folder_it_must_not_touch():
    with project() as (r, case):
        keep = replay.WORK.parent / "mine/1/keep"
        keep.parent.mkdir(parents=True)
        keep.write_text("k")
        replay.WORK.symlink_to(replay.WORK.parent / "mine")
        try:
            r.folder(case)
        except replay.Problem:
            assert keep.exists()
        else:
            assert False, "it deletes through a link"
        replay.WORK.unlink()
        locked = replay.WORK / "tmp/locked"
        locked.mkdir(parents=True)
        (locked / "solution.ts").write_text("3")
        locked.chmod(0o555)
        try:
            r.folder(case)
        except replay.Problem as e:
            assert "can't be deleted" in str(e)
        else:
            assert False, "the other side's files are still there"
        finally:
            locked.chmod(0o755)


def test_the_lock():
    with project(), mock.patch("signal.signal"), mock.patch.object(replay, "Replay") as started:
        mine = replay.WORK.parent / "mine"
        mine.write_text("k")
        replay.WORK.mkdir()
        for name in ("lock", "replay.lock"):
            (replay.WORK / name).symlink_to(mine)
        with mock.patch.object(sys, "argv", ["replay.py", "cases"]):
            replay.main()
            assert mine.read_text() == "k", "a link the AI left empties no file of yours"
            started.reset_mock()
            with open(replay.RECORDS.with_suffix(".lock"), "w") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                try:
                    replay.main()
                except SystemExit as e:
                    assert "another one is running" in str(e) and not started.called
                    return
        assert False, "they would delete each other's folder"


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
            assert "Bash(git push*)" in asked[0] and "Bash(*security find-*)" in asked[0]
            ai(r, [] if on else ["ponytail"])
            try:
                r.ask(case, None, on)
            except replay.Problem as e:
                assert "$3.00 spent" in str(e)
                continue
            assert False, "the plugin's state was wrong and it went on"
        ai(r, [], ["curl https://github.com/pitis/blockodile"], is_error=True, subtype="error_max_budget_usd")
        assert r.ask(case, None, False) == (3, 7, False, True)
        for how in ({"is_error": True}, {"is_error": True, "subtype": "error_during_execution"}, {"subtype": "error_max_turns"}):
            ai(r, [], **how)
            try:
                r.ask(case, None, False)
            except replay.Problem:
                continue
            assert False, "a failed call is no result"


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
        for name in ("gh", "other"):
            (replay.WORK / name).write_text("#!/bin/sh\n")
            (replay.WORK / name).chmod(0o755)
        assert inside("sh", "-c", "./gh") and not inside("sh", "-c", "./other")
        # Docker, Gortex and the ssh agent listen on sockets like this one. In /tmp: its path may not be long.
        with tempfile.TemporaryDirectory(dir="/tmp") as s, socket.socket(socket.AF_UNIX) as server:
            server.bind(f"{s}/s")
            server.listen()
            reach = [sys.executable, "-c", f"import socket; socket.socket(socket.AF_UNIX).connect('{s}/s')"]
            assert subprocess.run(reach).returncode == 0 and inside(*reach)
        assert inside("cat", f"{r.repo}/add.txt") and inside("git", "-C", r.repo, "log")
        assert not inside("sh", "-c", "echo x > a && cat a")


def test_your_home_is_closed():
    with project() as (r, _):
        home = replay.WORK.parent / "home"
        replay.WORK.mkdir()
        with mock.patch.dict(os.environ, HOME=str(home), GITHUB_TOKEN="k"):
            for name in (".local/state/blockodile/x", ".claude/projects/x", ".claude/history.jsonl", ".config/gh/hosts.yml", ".ssh/id", "autopilot-workspace/x",
                         ".codex/x", ".gortex/store/x", ".config/blockodile/config.env", ".config/blockodile/settings.json",
                         "Library/Application Support/Blockodile/lib/x", "Library/Application Support/Blockodile/bin/x", "ordinary"):
                (home / name).parent.mkdir(parents=True, exist_ok=True)
                (home / name).write_text("k")
                assert bool(r.box(replay.WORK, "cat", home / name).returncode) == (name != "ordinary" and "/bin/" not in name and "settings" not in name), name
            assert r.box(replay.WORK, "touch", home / ".zshrc").returncode
            assert r.box(replay.WORK, "sh", "-c", "echo ${GITHUB_TOKEN:-none}").stdout == "none\n"


def test_a_link_leads_nowhere():
    with project() as (r, case):
        path = r.folder(case)
        (path / "test").symlink_to(r.repo)
        try:
            r.put(case, path, r.files(case, case["tests"]))
        except replay.Problem:
            pass
        assert not (Path(r.repo) / "run.sh").exists()


def test_never_over_the_amount():
    with project(dollars=30, rounds=5) as (r, case):
        r.saved["use"].append(case)
        r.replay = lambda case, on: result()
        assert "stopped at $16.00 of $30" in quiet(r.run) and len(r.saved["runs"]) == 2, "a third could reach 31"
        assert "stopped" in quiet(r.run) and len(r.saved["runs"]) == 4, "it goes on where it stopped"
        assert len(replay.Replay(r.args, r.repo).saved["runs"]) == 4, "a new start knows what was paid for"
        r.args.dollars = float("nan")
        assert "stopped" in quiet(r.run) and len(r.saved["runs"]) == 4


def test_a_new_version_is_redone_and_not_mixed_with_the_old():
    with project() as (r, case):
        r.saved["use"].append(case)
        r.replay = lambda case, on: result(tests=not on)
        quiet(r.run)
        assert "nothing left to do" in quiet(r.run)
        r.installed, r.replay = lambda: {"ponytail@ponytail": "2"}, lambda case, on: result()
        quiet(r.run)
        assert [x["on"] for x in r.saved["runs"]] == [False, True, True], "without it nothing changed"
        said = quiet(r.report)
        assert "ponytail 2 did better on 0 tickets and worse on 0 of 1" in said and "1 of 3 replays left out" in said, said
        with mock.patch.object(replay, "MODEL", "other"):
            assert "nothing to compare" in quiet(r.report), "another model's results are not mixed in"


def test_both_sides_take_turns_to_go_first():
    with project(tickets=2) as (r, case):
        made = []
        r.saved["use"] += [case, case | {"pr": 2}]
        r.replay = lambda case, on: made.append((case["pr"], on)) or result()
        quiet(r.run)
        assert made == [(1, False), (1, True), (2, True), (2, False)]


def test_by_chance():
    assert replay.by_chance(0, 0) == 1 and replay.by_chance(5, 5) == 1
    assert replay.by_chance(5, 0) > 0.05 > replay.by_chance(6, 0)


def test_one_that_looked_is_left_out():
    for command in ("curl -s https://api.github.com/repos/pitis/blockodile/pulls", "U=https://raw.githubusercontent.com/pitis/blockodile/main/a\ncurl $U",
                    "git clone git@github.com:pitis/blockodile x", "npm pack github:pitis/blockodile"):
        assert replay.looked_it_up(command), command
    for command in ("rg 'x|github.com/pitis/blockodile' providers", "git diff --stat && grep -rn github.com/pitis/blockodile README.md", "curl https://github.com/other/x"):
        assert not replay.looked_it_up(command), command
    with project() as (r, case):
        r.saved["use"].append(case)
        r.replay = lambda case, on: result(looked=on)
        quiet(r.run)
        assert "nothing to compare" in quiet(r.report)


def test_what_the_report_leaves_out():
    row = result() | {"pr": 1, "round": 0}
    said = replay.summary([row | {"on": True, "clean": False, "why": "lint: x"}, row | {"on": False}, row | {"on": True, "round": 1}], "p", 4)
    assert "worse on 1 of 1" in said, "solved needs lint and the type check too"
    assert "2 of 4 replays left out" in said and "#1 with: lint: x" in said and "without:" not in said, said
    late = row | {"pr": 2, "on": True, "cost": 15, "tests": False, "timeout": True, "why": "ran out of time"}
    said = replay.summary([row | {"on": True}, row | {"on": False}, late, row | {"pr": 2, "on": False}], "p", 4)
    assert "worse on 0 of 1" in said and "dearer on 0" in said and "#2 with: ran out of time" in said, said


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

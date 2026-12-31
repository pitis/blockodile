"""The replay on a made-up project, without an AI or the network: python3 evals/replay/test_replay.py (macOS)"""
import contextlib
import io
import subprocess
import sys
import tempfile
from argparse import Namespace
from pathlib import Path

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
        r.issue = lambda case: "Make it 3"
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


def test_the_repository_is_closed():
    with project() as (r, _):
        replay.WORK.mkdir()
        inside = lambda *c: r.box(replay.WORK, *c).returncode
        assert inside("cat", f"{r.repo}/add.txt") and inside("git", "-C", r.repo, "log") and inside("gh", "--version")
        assert not inside("sh", "-c", "echo x > a && cat a")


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
        r.replay = lambda case, on: {"cost": 8, "turns": 1, "looked": False, "tests": True, "clean": True, "lines": 1}
        assert "stopped at $16.00 of $30" in quiet(r.run) and len(r.saved["runs"]) == 2, "a third could reach 31"
        assert "stopped" in quiet(r.run) and len(r.saved["runs"]) == 4, "it goes on where it stopped"


def test_one_that_looked_is_left_out():
    assert replay.looked_it_up("curl -s https://api.github.com/x") and not replay.looked_it_up("rg github.com providers")
    with project() as (r, case):
        r.saved["use"].append(case)
        r.replay = lambda case, on: {"cost": 8, "turns": 1, "looked": on, "tests": True, "clean": True, "lines": 1}
        quiet(r.run)
        assert "nothing to compare" in quiet(r.report)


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

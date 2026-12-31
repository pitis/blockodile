#!/usr/bin/env python3
"""Does a Claude Code plugin help with Blockodile's tickets? Redoes merged tickets with it and without it, and compares.

A ticket can be used when its PR brought tests that fail on the code before it and pass after it, and that need no name or
text only the PR could know. Claude gets that older
code in a folder without history, and the issue as it was before the PR. Then the PR's own tests, lint and the type check
say whether its work holds. Nothing here starts by itself: `run` needs an amount,
and stops before the next replay could go over it.

Usage: replay.py cases [--tickets N]                                    finds usable tickets and lists them; no AI, but it runs their tests
       replay.py run DOLLARS [--plugin P] [--tickets N] [--rounds N]    each ticket N times with and N times without the plugin
       replay.py report [--plugin P]
"""
import argparse
import fcntl
import hashlib
import io
import json
import math
import re
import shutil
import statistics
import subprocess
import sys
import tarfile
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
GITHUB = "pitis/blockodile"
MODEL = "claude-opus-5-5"
WORK = Path.home() / ".cache/blockodile-replay"
RECORDS = Path.home() / ".local/state/blockodile/replay.json"
PER_RUN = 15  # dollars for one replay, checked between its turns; reaching it counts as not solved
MAX_LINES, MAX_FILES = 600, 12
TESTS = re.compile(r"\.test\.ts$|(^|/)test/")
INSTALL = ["env", "HUSKY=0", "pnpm", "install", "--frozen-lockfile", "--prefer-offline"]
CHECK = ["pnpm", "exec", "turbo", "run", "lint", "typecheck"]
DENIED = ["Bash(sudo *)", "Bash(rm -rf *)", "Bash(git push*)", "Bash(git reset --hard*)", "Bash(curl * | sh*)", "Bash(curl * | bash*)"]
PROMPT = """This folder is a copy of the Blockodile repository, with its packages installed and without its git history. Do the ticket below \
in it: change the code, and write or change the tests it needs. Run the tests, lint and type check of what you changed. Nobody can answer \
questions: decide yourself. Don't commit, push or open a pull request, and don't look for the ticket or its solution anywhere else, GitHub \
included. Stop when the work is done.

The ticket, which says what to build and nothing about how you work:
"""


class Problem(Exception):
    pass


def ticket_text(issue, before):
    """Without the comments from the PR's opening on, which can tell the solution, and without other people's: anyone can comment here."""
    said = [c["body"] for c in issue["comments"] if c["createdAt"] < before and c["authorAssociation"] == "OWNER"]
    return "\n\n".join([issue["title"], issue["body"], *(f"--- comment\n{c}" for c in said)])


def usable(before, after):
    """The same tests on both sides, none that the fix breaks, and some that only the fix passes."""
    return before.keys() == after.keys() and all(after[t] for t in before if before[t]) and any(after[t] and not before[t] for t in before)


def only_in_the_pr(tests, added, ticket, known):
    """Names and texts the tests share with the PR's new code that neither the ticket nor the code before (known(text)) has."""
    tests = re.sub(r"(?m)^\s*(//|#|/?\*).*$", "", tests)  # comments and titles ask for nothing
    tests = re.sub(r"""\b((it|test|describe)(\.\w+)*\(\s*|(eq|has|hasnt|ok|bad|fails_ok) )(['"`]).*?\5""", "", tests)
    texts = set(re.findall(r"[\w$-]{4,}", tests)) | {t for _, t in re.findall(r"""(['"`])((?:(?!\1).){1,200})\1""", tests) if " " in t.strip()}
    has = lambda text, where: re.search(rf"(?<![\w$-]){re.escape(text)}(?![\w$-])", where)
    return sorted(t for t in texts if has(t, added) and not has(t, ticket) and not known(t))


def suite_lines(said, name):
    """What test/run.sh prints: `ok   <test>` or `FAIL <test>`. A name used twice passes only if both do."""
    found = {}
    for how, test in re.findall(r"^(ok  |FAIL) (.+)$", said, re.M):
        found[f"{name}: {test}"] = how != "FAIL" and found.get(f"{name}: {test}", True)
    return found


def looked_it_up(command):
    return bool(re.search(r"\b(curl|wget|fetch|urlopen|git)\b.*github(usercontent)?\.com", command, re.S))


def by_chance(a, b):
    """How often a split of a against b, or a more uneven one, comes up when both are as good (sign test, two-sided)."""
    n = a + b
    return min(1.0, 2 * sum(math.comb(n, k) for k in range(min(a, b) + 1)) / 2 ** n)


class Replay:
    def __init__(self, args, repo):
        self.args, self.repo = args, repo
        self.saved = json.loads(RECORDS.read_text()) if RECORDS.exists() else {"use": [], "not": {}, "runs": []}

    def save(self):
        RECORDS.parent.mkdir(parents=True, exist_ok=True)
        new = RECORDS.with_suffix(".new")
        new.write_text(json.dumps(self.saved, indent=1))
        new.replace(RECORDS)

    def git(self, *a, **k):
        """In the repository, starting no program its settings may name: a run can write there."""
        return subprocess.run(["git", "-C", self.repo, "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", *a],
                              check=True, stdin=subprocess.DEVNULL, capture_output=True, **k).stdout

    def box(self, folder, *command, timeout=1800, **k):
        """In the sandbox: a merged PR's code is ours, but what the AI wrote runs here too."""
        return subprocess.run(["sandbox-exec", "-D", f"HOME={Path.home()}", "-D", f"REPO={self.repo}", "-D", f"WORK={WORK.resolve()}",
                               "-f", str(HERE / "replay.sb"), *command],
                              cwd=folder, capture_output=True, timeout=timeout, **(k or {"text": True, "stdin": subprocess.DEVNULL}))

    def boxed(self, case, folder, *command, **k):
        """box(), for what has to work."""
        done = self.box(folder, *command, **k)
        if done.returncode:
            raise Problem(f"#{case['pr']}: {' '.join(command[:4])} failed: {(done.stdout + done.stderr)[-300:]}")
        return done.stdout

    def folder(self, case):
        """The code from before the ticket, as a repository with one commit."""
        if WORK.is_symlink():
            raise Problem(f"{WORK} is a link")
        path = WORK / str(case["pr"])
        shutil.rmtree(path, ignore_errors=True)
        path.mkdir(parents=True)
        with tarfile.open(fileobj=io.BytesIO(self.git("archive", f"{case['sha']}^"))) as code:
            code.extractall(path, filter="data")
        for command in (["git", "init", "-q"], ["git", "add", "-A"],
                        ["git", "-c", "user.name=replay", "-c", "user.email=replay@localhost", "commit", "-qm", "Before the ticket"], INSTALL):
            self.boxed(case, path, *command)
        return path

    def put(self, case, path, files):
        """These files as the PR left them. Written in the sandbox: the AI may have put a link in their way."""
        for name in files:
            mode = "755" if self.git("ls-tree", case["sha"], "--", name).startswith(b"100755") else "644"
            self.boxed(case, path, "sh", "-c", 'mkdir -p "$(dirname "$1")" && rm -f "$1" && cat > "$1" && chmod "$2" "$1"', "put", name, mode,
                       input=self.git("show", "--no-textconv", f"{case['sha']}:{name}"))

    def tests(self, case, path):
        """{test: passed} of the test files the PR touched."""
        found = {}
        if (path / "apps/cli/rust").exists() and self.box(path, "make", "build-cli").returncode:
            return found
        for name in case["tests"]:
            if name.endswith(".test.ts"):
                package = "/".join(name.split("/")[:2])
                out = path / ".replay-tests.json"
                out.unlink(missing_ok=True)
                self.box(path / package, "node_modules/.bin/vitest", "run", "--testTimeout=30000", "--reporter=json", f"--outputFile={out}",
                         name[len(package) + 1:])
                if out.exists():
                    found |= {f"{Path(name).name}: {t['fullName']}": t["status"] == "passed" for s in json.loads(out.read_text())["testResults"]
                              for t in s["assertionResults"] if t["status"] in ("passed", "failed")}
                    out.unlink()
            elif re.fullmatch(r"test/[^/]+\.mjs", name):
                found[name] = self.box(path, "node", name).returncode == 0
        if any(re.fullmatch(r"test/[^/]+\.(sh|py)", name) for name in case["tests"]):
            found |= suite_lines(self.box(path, "test/run.sh").stdout, "engine")
        return found

    def candidates(self):
        """Small merged PRs that closed one issue and touched tests, newest first."""
        prs = json.loads(subprocess.run(["gh", "pr", "list", "--repo", GITHUB, "--state", "merged", "--limit", "300", "--json",
                                         "number,title,mergeCommit,additions,deletions,createdAt,closingIssuesReferences"],
                                        check=True, stdout=subprocess.PIPE, text=True).stdout)
        self.git("fetch", "-q", "origin", "main")
        for pr in prs:
            if len(pr["closingIssuesReferences"]) != 1 or pr["additions"] + pr["deletions"] > MAX_LINES:
                continue
            sha = pr["mergeCommit"]["oid"]
            changed = [line.split("\t") for line in self.git("diff", "--no-ext-diff", "--name-status", "--no-renames", f"{sha}^", sha, text=True).splitlines()]
            tests = [name for how, name in changed if TESTS.search(name) and how != "D"]
            source = [name for _, name in changed if not TESTS.search(name) and not name.endswith(".md")]
            if tests and 0 < len(source) <= MAX_FILES:
                yield {"pr": pr["number"], "issue": pr["closingIssuesReferences"][0]["number"], "title": pr["title"], "sha": sha,
                       "opened": pr["createdAt"], "lines": pr["additions"] + pr["deletions"], "files": len(source), "tests": tests,
                       "source": [n for h, n in changed if h != "D" and n not in tests], "deleted": [n for h, n in changed if h == "D"]}

    def before(self, case, text):
        """Whether the code before the ticket has it."""
        try:
            return bool(self.git("grep", "-lF", "-e", text, f"{case['sha']}^"))
        except subprocess.CalledProcessError as e:
            if e.returncode == 1:
                return False
            raise

    def added(self, case, files):
        diff = self.git("diff", "--no-ext-diff", "--no-textconv", "--unified=0", f"{case['sha']}^", case["sha"], "--", *files, text=True)
        return "\n".join(line[1:] for line in diff.splitlines() if line.startswith("+") and not line.startswith("+++"))

    def issue(self, case):
        """Its text, or None when somebody else wrote it."""
        issue = json.loads(subprocess.run(["gh", "issue", "view", str(case["issue"]), "--repo", GITHUB, "--json", "title,body,author,comments"],
                                          check=True, stdout=subprocess.PIPE, text=True).stdout)
        return ticket_text(issue, case["opened"]) if issue["author"]["login"] == GITHUB.split("/")[0] else None

    def check(self, case):
        """Why a ticket can't be used, or None."""
        case["ticket"] = self.issue(case)
        if case["ticket"] is None:
            return "its issue is somebody else's text"
        # Of the tests only the new lines: the engine's suite is one large file.
        secret = only_in_the_pr(self.added(case, case["tests"]), self.added(case, [f for f in case["source"] if not f.endswith(".md")]), case["ticket"],
                                lambda text: self.before(case, text))
        if secret:
            return "its tests need what only the PR could know: " + ", ".join(secret[:4])
        path = self.folder(case)
        try:
            self.put(case, path, case["tests"])
            before = self.tests(case, path)
            self.put(case, path, case["source"])
            for name in case["deleted"]:
                (path / name).unlink(missing_ok=True)
            after = self.tests(case, path)
            if not usable(before, after):
                return "its tests don't tell before from after"
            if self.box(path, *CHECK).returncode:
                return "lint or the type check fails on the merged PR"
            # Some of the engine's tests can't pass inside a sandbox: they fail on both sides and don't count.
            case["must"] = sorted(t for t in after if after[t])
            case["failing"] = sum(after[t] and not before[t] for t in before)
        finally:
            shutil.rmtree(path, ignore_errors=True)

    def cases(self):
        use, no = self.saved["use"], self.saved["not"]
        for case in self.candidates():
            if len(use) >= self.args.tickets:
                break
            if str(case["pr"]) in no or case["pr"] in [c["pr"] for c in use]:
                continue
            try:
                why = self.check(case)
            except (Problem, subprocess.SubprocessError) as e:
                print(f"#{case['pr']} skipped for now: {e}", file=sys.stderr, flush=True)
                continue
            if why:
                no[str(case["pr"])] = why
            else:
                use.append(case)
            self.save()
            print(f"#{case['pr']} {why or 'usable'}", file=sys.stderr, flush=True)
        for c in use[:self.args.tickets]:
            print(f"#{c['pr']}  {c['lines']:3} lines, {c['files']} files, {c['failing']} failing tests  {c['title']}")
        print(f"{len(use[:self.args.tickets])} usable, {len(no)} not")

    def ask(self, case, path, on):
        """The AI's turn: (dollars, turns, whether it ended by itself, whether it looked on GitHub)."""
        settings = json.dumps({"enabledPlugins": {self.args.plugin: on}})
        done = self.box(path, "caffeinate", "-is", "claude", "-p", PROMPT + case["ticket"], "--model", MODEL, "--effort", "high",
                        "--permission-mode", "auto", "--settings", settings, "--strict-mcp-config", "--tools", "Read,Edit,Write,Glob,Grep,Bash,Skill",
                        "--no-session-persistence", "--max-budget-usd", str(PER_RUN), "--output-format", "stream-json", "--verbose",
                        "--disallowedTools", *DENIED, timeout=3 * 3600)
        said = []
        for line in done.stdout.splitlines():
            try:
                said.append(json.loads(line))
            except ValueError:
                pass
        start = next((x for x in said if x.get("subtype") == "init"), None)
        end = next((x for x in reversed(said) if x.get("type") == "result"), None)
        if not start or not end or end["is_error"] and end["subtype"] != "error_max_budget_usd":
            raise Problem(f"the AI call failed: {(end or {}).get('result') or done.stderr[-300:]}")
        # The whole comparison hangs on this, so Claude's own list decides, not our settings.
        if (self.args.plugin.split("@")[0] in [p["name"] for p in start["plugins"]]) != on:
            raise Problem(f"{self.args.plugin} should be {'on' if on else 'off'} and isn't: is it installed?")
        commands = [c["input"].get("command", "") for x in said if x.get("type") == "assistant"
                    for c in x["message"]["content"] if c.get("type") == "tool_use"]
        return end["total_cost_usd"], end["num_turns"], not end["is_error"], any(map(looked_it_up, commands))

    def replay(self, case, on):
        path = self.folder(case)
        try:
            cost, turns, ended, looked = self.ask(case, path, on)
            self.boxed(case, path, "git", "add", "-A")
            changed = [line.split("\t") for line in self.boxed(case, path, "git", "diff", "--cached", "--numstat", "--no-renames").splitlines()]
            clean = ended and self.box(path, *CHECK).returncode == 0
            self.put(case, path, case["tests"])
            result = self.tests(case, path) if ended else {}
            return {"cost": cost, "turns": turns, "looked": looked, "tests": all(result.get(t) for t in case["must"]), "clean": clean,
                    "lines": sum(int(a) + int(d) for a, d, name in changed if a != "-" and not TESTS.search(name))}
        finally:
            shutil.rmtree(path, ignore_errors=True)

    def snapshot(self, case):
        """What must be the same for two results to be comparable."""
        return hashlib.sha256(json.dumps([case["sha"], case["ticket"], PROMPT, MODEL, PER_RUN]).encode()).hexdigest()[:12]

    def run(self):
        cases = self.saved["use"][:self.args.tickets]
        if len(cases) < self.args.tickets:
            raise Problem(f"{len(cases)} usable tickets, {self.args.tickets} asked for: run `cases` first")
        rows, spent = self.saved["runs"], 0.0
        for n in range(self.args.rounds):
            for i, case in enumerate(cases):
                for on in (True, False) if (i + n) % 2 else (False, True):
                    key = {"plugin": self.args.plugin, "on": on, "pr": case["pr"], "round": n, "snapshot": self.snapshot(case)}
                    if any(key.items() <= r.items() for r in rows):
                        continue
                    if spent + PER_RUN > self.args.dollars:
                        print(f"stopped at ${spent:.2f} of ${self.args.dollars:g}: the next replay could go over. `run` again goes on from here.")
                        return
                    row = key | self.replay(case, on) | {"at": datetime.now(timezone.utc).isoformat(timespec="seconds")}
                    rows.append(row)
                    self.save()
                    spent += row["cost"]
                    print(f"#{case['pr']} {'with' if on else 'without'}: {'solved' if row['tests'] and row['clean'] else 'not solved'}, ${row['cost']:.2f}"
                          + (", but it looked on GitHub: left out of the report" if row["looked"] else ""), flush=True)

    def report(self):
        use = {c["pr"]: self.snapshot(c) for c in self.saved["use"]}
        print(summary([r for r in self.saved["runs"] if r["plugin"] == self.args.plugin and not r["looked"] and use.get(r["pr"]) == r["snapshot"]],
                      self.args.plugin.split("@")[0]))


def summary(rows, name):
    """Per ticket, both sides, over the rounds that have both."""
    sides = {(r["pr"], r["round"], r["on"]): r for r in rows}
    both = sorted((pr, n) for pr, n, on in sides if on and (pr, n, False) in sides)
    if not both:
        return "nothing to compare yet"
    tickets = {}
    for pr, n in both:
        tickets.setdefault(pr, []).append((sides[pr, n, True], sides[pr, n, False]))
    out = [f"{'PR':>6}  {'solved with/without':20} {'cost with/without':20} lines with/without"]
    better, worse, cheaper, dearer, ratios = 0, 0, 0, 0, []
    for pr, pairs in tickets.items():
        yes, no = (sum(p[i]["tests"] and p[i]["clean"] for p in pairs) for i in (0, 1))
        cost, plain = (statistics.mean(p[i]["cost"] for p in pairs) for i in (0, 1))
        lines = [statistics.mean(p[i]["lines"] for p in pairs) for i in (0, 1)]
        better, worse, cheaper, dearer = better + (yes > no), worse + (yes < no), cheaper + (cost < plain), dearer + (cost > plain)
        ratios.append(cost / plain)
        out.append(f"{'#' + str(pr):>6}  {f'{yes}/{len(pairs)}  {no}/{len(pairs)}':20} {f'${cost:.2f}  ${plain:.2f}':20} {lines[0]:.0f}  {lines[1]:.0f}")
    verdict = lambda a, b: "more than chance" if by_chance(a, b) < 0.05 else "could be chance"
    out += ["", f"Solved: {name} did better on {better} tickets and worse on {worse} of {len(tickets)} ({verdict(better, worse)}).",
            f"Cost: {name} was cheaper on {cheaper} and dearer on {dearer} ({verdict(cheaper, dearer)}); the middle ticket cost {statistics.median(ratios) - 1:+.0%}."]
    return "\n".join(out)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="command", required=True)
    for name in ("cases", "run", "report"):
        s = sub.add_parser(name)
        if name == "run":
            s.add_argument("dollars", type=float)
            s.add_argument("--rounds", type=int, default=1)
        if name != "report":
            s.add_argument("--tickets", type=int, default=10)
        if name != "cases":
            s.add_argument("--plugin", default="ponytail@ponytail")
    args = p.parse_args()
    # The main checkout, from a worktree too: the sandbox closes all of it.
    common = subprocess.run(["git", "-C", str(HERE), "rev-parse", "--path-format=absolute", "--git-common-dir"],
                            check=True, capture_output=True, text=True).stdout
    WORK.mkdir(parents=True, exist_ok=True)
    try:
        with open(WORK / "lock", "w") as lock:
            if args.command != "report":
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)  # two at once would share a folder and overwrite each other's records
            getattr(Replay(args, str(Path(common.strip()).parent.resolve())), args.command)()
    except BlockingIOError:
        raise SystemExit("replay: another one is running")
    except (Problem, subprocess.SubprocessError) as e:
        raise SystemExit(f"replay: {e}")


if __name__ == "__main__":
    main()

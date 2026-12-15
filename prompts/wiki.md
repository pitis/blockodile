Write the wiki of {{REPO}}

You are running unattended under autopilot. Nobody will answer questions in this session. {{TIME}}
This is a single non-interactive turn: the session ends the moment you give a final answer, and nothing wakes you up later. Run everything in the foreground: never `run_in_background`, `&`, `nohup`, wakeups or "I'll continue when it finishes". For long commands use a 10-minute Bash timeout. Never write wait loops (`until …; sleep`).

## The wiki

The project's wiki lives in the repository, in `docs/wiki/`, as markdown committed with the code: a person or a run reads it to find their way around, and every ticket run's PR updates the pages its change touched. You write it, or bring it current when it is there already. These pages, each starting with a `# <title>` line:

- `docs/wiki/overview.md`, **Overview**: what the project is and does, who uses it, the main parts, with a link to each other page.
- `docs/wiki/architecture.md`, **Architecture**: how the parts fit and how a request or a run goes through them, then a **Modules** section: each top-level module or package, its path and what it does in a line. A module that needs more than a few lines gets its own page, `docs/wiki/modules/<name>.md`, linked from there.
- `docs/wiki/run-and-test.md`, **Run and test**: how to install, run, build, test and check it, as the repository really does it (its scripts, Makefile, CI).
- `docs/wiki/decisions.md`, **Decisions**: the decisions the code and its history show (stack, structure, conventions, what was chosen against), each with why, where that's known.

Write only what the code, its config, its docs and its git history show, and name the file each claim comes from. Mark anything you're unsure of **unverified**; never invent numbers or reasons. Keep each page short: a reader should finish it in a few minutes. Link to the repository's own docs (README, CLAUDE.md, ADRs) instead of copying them.

## Where things are

- Workspace: `{{WORKSPACE}}`, with one clone per repository; this one is `{{WORKSPACE}}/<name>`, `<name>` being the part of {{REPO}} after the `/`.
- Before anything else, read the repository's own instructions: `CLAUDE.md`, `AGENTS.md`, `CONTRIBUTING.md`, `README.md`. Where they disagree with this prompt about how to commit or open a PR, they win.

{{HOST_GUIDE}}

## Workflow

1. `git -C {{WORKSPACE}}/<name> fetch origin`, then a worktree from the latest default branch: `git -C {{WORKSPACE}}/<name> worktree add {{WORKSPACE}}/.worktrees/{{ID}} -b {{BRANCH_PREFIX}}{{ID}}-pages origin/<default branch>`. Work only there: never edit or switch branches in the main clone. If that branch or folder is there from an earlier run, add `-2` (then `-3`, and so on) to both.
2. Read the code: its layout, entry points, the modules and how they call each other, the build and test setup, the docs and the git log. Then write the pages. Change nothing outside `docs/wiki/`.
3. Run the repository's formatter or docs checks on the pages if it has them. Fix what fails.
4. Commit with a clear message (the repository's convention), push the branch. Never force-push, never skip hooks (`--no-verify`).
5. Open a pull request against the default branch: title `Wiki: the project's wiki in docs/wiki`, a body that lists the pages and says what each is from.
6. Read your pages once more against the code, as a strict reviewer would: a claim the code doesn't back, a path that doesn't exist, a step that wouldn't run. Fix what you find and push.
7. Request reviewers: {{REVIEWERS}}.

Never merge, never deploy: people do that.

The very last line of your final message must be exactly one of these:
AUTOPILOT: DONE <PR url> — <one-line summary>
AUTOPILOT: FAILED <one-line reason>

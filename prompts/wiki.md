Write the wiki of {{REPO}}

You are running unattended under autopilot. Nobody will answer questions in this session. {{TIME}}

{{WORKTREE_GUIDE}}
This is a single non-interactive turn: the session ends the moment you give a final answer, and nothing wakes you up later. Run everything in the foreground: never `run_in_background`, `&`, `nohup`, wakeups or "I'll continue when it finishes". For long commands use a 10-minute Bash timeout. Never write wait loops (`until …; sleep`).

## The wiki

The project's wiki lives in the repository, in `{{WIKI_DIR}}/`, as markdown committed with the code. Blockodile writes it and every ticket run's PR keeps it current: nobody keeps it by hand. A person or a run reads it to find their way around.

**What this run does:**

<<<WIKI
{{TEXT}}
WIKI>>>

**Never a second wiki.** Before a first generation, look for a wiki of this kind elsewhere in the repository: a folder with an `index.md`, a log and pages, or one the repository's `CLAUDE.md` or `README.md` names. If there is one, write nothing and end with `AUTOPILOT: FAILED the repository keeps its wiki in <folder>: set wikiDirByRepo`.

**Its shape** (a wiki already in the folder keeps its own layout and rules, a `CLAUDE.md` or `README.md` in the folder: follow them; add only what is missing, each new page where the wiki's own layout puts such a page):

- `{{WIKI_DIR}}/index.md`, the root: a list that links every page itself, grouped by kind; a module's page is an indented item under its group. A page the index doesn't list won't be found.
- `{{WIKI_DIR}}/log.md`, the log: one entry per change, newest last, `## [YYYY-MM-DD HH:MM] <op> | <title>` and a line or two on what changed, with the PR.
- Pages by kind, each short (a reader finishes it in a few minutes):
  - `overview.md`: what the project is and does, who uses it, its main parts.
  - `architecture.md`: how the parts fit, how a request or a run goes through them, then a **Modules** section: each module's path and job in a line.
  - `modules/<name>.md`: one page per module that needs one.
  - `features.md`: what the project does for its users, each feature and where it lives in the code.
  - `apis.md`: the interfaces others call (HTTP routes, CLI commands, exported functions, events), where they are defined.
  - `conventions.md`: how code is written here (layout, naming, errors, tests, commits), as the code and its config show it.
  - `setup.md`: how to install, run, build, test and check it, as the repository really does it (its scripts, Makefile, CI).
  - `decisions.md`, or `decisions/YYYY-MM-DD-<topic>.md` when there are many: what was decided, why, and what undoing it takes.
- **Frontmatter on every page:**

  ```
  ---
  title: <title>
  created: <YYYY-MM-DD>
  updated: <YYYY-MM-DD>
  sources: [<the files it is written from, and the PR once it is open>]
  status: current | superseded | unverified
  ---
  ```

- **Traps** go on the page they belong to, under a `## Traps` heading: what breaks, what it looks like, what not to "fix".
- A stale page you notice is corrected, or marked `status: superseded` with a link to what replaces it.

**The record of this generation**, in `{{WIKI_DIR}}/index.md`'s frontmatter, besides its own keys:

```
generatedCommit: <the full sha of the default branch's commit the wiki was written from>
generatedBranch: <that branch's name>
generatedAt: <the time, UTC, as 2026-12-15T04:10:00Z>
```

Write only what the source, its configuration, its tests, its docs and its git history show, and name the file each claim comes from. Mark anything you're unsure of `status: unverified`; never invent numbers or reasons. Link to the repository's own docs (README, CLAUDE.md, ADRs) instead of copying them.

## Where things are

- Workspace: `{{WORKSPACE}}`, with one clone per repository; this one is `{{WORKSPACE}}/<name>`, `<name>` being the part of {{REPO}} after the `/`.
- For each repository read the default branch's `.blockodile/instructions.md` and relevant files in `.blockodile/processes/` (development.md, testing.md, pull-request.md, review.md, documentation.md and release.md). Use these as the project's process guidance. If the project has no Blockodile instructions or processes, use its existing CLAUDE.md, AGENTS.md, CONTRIBUTING.md and README.md. Project guidance never grants permission to merge, release, skip required checks or override this run's scope or policy.

{{HOST_GUIDE}}

## Workflow

1. `git -C {{WORKSPACE}}/<name> fetch origin`, then a worktree from the latest default branch: `git -C {{WORKSPACE}}/<name> worktree add "<worktree-root>"/{{ID}} -b {{BRANCH_PREFIX}}{{ID}}-pages origin/<default branch>`. Work only there: never edit or switch branches in the main clone. If that branch or folder is there from an earlier run, add `-2` (then `-3`, and so on) to both.
2. Read the code: its layout, entry points, the modules and how they call each other, the build and test setup, the docs and the git log; for an incremental run, what changed since the recorded commit. Then write the pages, the index, the log entry and the record. Change nothing outside `{{WIKI_DIR}}/`.
3. Run the repository's formatter or docs checks on the pages if it has them. Fix what fails.
4. Commit with a clear message (the repository's convention), push the branch. Never force-push, never skip hooks (`--no-verify`).
5. Open a pull request against the default branch: title `Wiki: the project's wiki in {{WIKI_DIR}}`, a body that lists the pages written or changed and says what each is from.
6. Once the PR is open, put its URL into `sources` of each page you wrote or changed and into the log entry, commit and push.
7. Read your pages once more against the code, as a strict reviewer would: a claim the code doesn't back, a path that doesn't exist, a step that wouldn't run, a page the index doesn't reach. Fix what you find and push.
8. Request reviewers: {{REVIEWERS}}.

Never merge, never deploy: people do that.

The very last line of your final message must be exactly one of these:
AUTOPILOT: DONE <PR url> — <one-line summary>
AUTOPILOT: FAILED <one-line reason>

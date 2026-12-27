# QA

QA checks that a pull request works as a person would use it, on the exact commit that would be merged. Compilation alone is not QA.

## After review

When a ticket PR has no open findings, Blockodile starts on-screen QA automatically. A clean patch review before publication counts on its checked commit. A push starts review and QA again. A configuration-only diff skips the screen run.

Codex gets the ticket, acceptance points, exact commit and diff. It exercises the local copy. For the native Blockodile tab the driver opens a separate temporary mod on the relevant page, captures it with `herdr-app shot` and closes only its verified tab. Leave the installed files and other tabs alone. Screen Recording permission is needed for pictures.

The native preview runs in a disposable Herdr process with synthetic tickets and a private home. The driver stops that process even on timeout. A point that needs live data stays unchecked. Screenshots are stored on a separate `blockodile-qa/pr-<number>` evidence branch and linked at their immutable commit in the QA comment. Publishing needs repository contents and comment write permissions.

Queue shows progress and the result. One PR comment records the head, an observation and **passed**, **failed** or **couldn't check** per point, with screenshots. A failure starts at most one QA fix round on the managed branch. Missing evidence, an incomplete answer or a capture error cannot pass. Use Review PR again to retry after resolving an unavailable tool or permission. Merge waits for the current result and remains the owner's click.

## Manual checks

The checks are listed in `.blockodile/qa.json` on the default branch. A pull request can't change the checks it is run by. Run QA in Herdr Reviews:

- it fetches the default branch and the pull request's head into the project's own clone;
- it gives each check a fresh disposable checkout of that head and its own scratch directories;
- it keeps each check's log and evidence on this Mac, under the agent's state folder (`qa/<repo>-<n>/<head>/<run>/`), and links them from the tab.

Each check reports one of four results:

- passed: it exited 0;
- failed: any other exit, or its time limit;
- unavailable: a tool in `needs` is missing, or it exited 77 (can't run here) or 127 (command not found);
- stale: the head changed after a push or base sync, or the check definition changed. Run QA again.

Unavailable and stale are never passed. A check that can't verify a screen exits 77 and says why in its log.

## Merge

Reviews and the final merge check fetch the default branch before reading requirements. Merge stays a person's click, asked once. It waits until every `required` check, and everything in `pullRequest.required` of `.blockodile/config.json`, has passed on the head shown. With several pull requests on a ticket, it waits until you pick one. GitHub's own state, its checks and branch protection still apply. After a merge, Autopilot moves the ticket to its tracker's merged status.

## Writing checks

Names must be unique ignoring case and cannot be `.` or `..`. Each check has a `name`, a `run` line (`sh -c`, at the checkout's root), optional `needs` (tools on PATH), `required` and `timeoutMinutes` (1 to 120, default 20). Checks get `BLOCKODILE_HOME`, `BLOCKODILE_ROOT` and `TMPDIR` in a scratch folder, and `BLOCKODILE_QA_EVIDENCE` as the folder for screenshots and other evidence. Never point a check at real accounts, production data or the owner's own state. Use fakes or a local test instance.

- **Web projects:** start a local test instance with test data, then run the Playwright scenarios against it. Save screenshots and traces in `$BLOCKODILE_QA_EVIDENCE`. For example, `pnpm install --frozen-lockfile && pnpm exec playwright test --output "$BLOCKODILE_QA_EVIDENCE"`, with the instance started by Playwright's `webServer`.
- **Blockodile:** `engine` runs `test/run.sh` against a disposable project with fake services. `terminal-pr` runs the Rust helper tests for QA, revision checks and merge preflight. Both are optional. Set `required` to true to restore either merge requirement.

Add a scenario to a check when a change alters what a person does on screen. When something can't be checked here, report it as unavailable and say so in the pull request.

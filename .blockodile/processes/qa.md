# QA

QA checks that a pull request works as a person would use it, on the exact commit that would be merged. Compilation alone is not QA.

## The repeatable action

The checks are listed in `.blockodile/qa.json` on the default branch. A pull request can't change the checks it is run by. Run QA on the ticket's Changes tab:

- it fetches the default branch and the pull request's head into the project's own clone;
- it gives each check a fresh disposable checkout of that head and its own scratch directories;
- it keeps each check's log and evidence on this Mac, under the window's state folder (`qa/<repo>-<n>/<head>/<run>/`), and links them from the tab.

Each check reports one of four results:

- passed: it exited 0;
- failed: any other exit, or its time limit;
- unavailable: a tool in `needs` is missing, or it exited 77 (can't run here) or 127 (command not found);
- stale: the head changed after a push or base sync, or the check definition changed. Run QA again.

Unavailable and stale are never passed. A check that can't verify a screen exits 77 and says why in its log.

## Merge

The Changes tab and the final merge check fetch the default branch before reading requirements. Merge stays a person's click, asked once. It waits until every `required` check has passed on the head shown. With several pull requests on a ticket, it waits until you pick one. GitHub's own state, its checks and branch protection still apply. After a merge, Autopilot moves the ticket to its tracker's merged status.

## Writing checks

Names must be unique ignoring case and cannot be `.` or `..`. Each check has a `name`, a `run` line (`sh -c`, at the checkout's root), optional `needs` (tools on PATH), `required` and `timeoutMinutes` (1 to 120, default 20). Checks get `BLOCKODILE_HOME`, `BLOCKODILE_ROOT` and `TMPDIR` in a scratch folder, and `BLOCKODILE_QA_EVIDENCE` as the folder for screenshots and other evidence. Never point a check at real accounts, production data or the owner's own state. Use fakes or a local test instance.

- **Web projects:** start a local test instance with test data, then run the Playwright scenarios against it. Save screenshots and traces in `$BLOCKODILE_QA_EVIDENCE`. For example, `pnpm install --frozen-lockfile && pnpm exec playwright test --output "$BLOCKODILE_QA_EVIDENCE"`, with the instance started by Playwright's `webServer`.
- **Blockodile:** `engine` runs `test/run.sh`, the engine against a disposable project with fake `gh`, `claude`, `curl` and Herdr (`test/fakes`). `desktop` runs the window's `cargo test`. It includes GPUI test-harness scenarios (`#[gpui::test]`) that draw views and click them. The ticket-navigation regression, `qa_a_click_picks_which_of_a_tickets_prs_merge_acts_on`, clicks a ticket's second pull request and checks that Merge acts on it only. It also includes the conversation tests for ticket, review and fix-round selection.

Add a scenario to a check when a change alters what a person does on screen. When something can't be checked here, report it as unavailable and say so in the pull request.

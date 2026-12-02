# Approval takes a person's click — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Approving a flagged item takes a click in a macOS dialog, and runs are denied the commands
that approve, start or continue items.

**Architecture:** `autopilot.sh approve` asks `confirm_approval` first. It shows a dialog through the
program in `AUTOPILOT_DIALOG`, which only config.env can set, and only a returned Approve that didn't
time out counts. Runs get the commands in `DENIED_TOOLS`, and `hooks/protect-autopilot.sh` refuses
the same words.

**Tech Stack:** bash, `jq`, AppleScript through `osascript`, and `test/run.sh`.

**Spec:** `docs/superpowers/specs/2026-11-13-blockodile-agent-design.md`, section 2, "Approving takes a
person's click". The spec's section 2 is split: this plan is the click, and "one command" follows in
its own plan.

## Global Constraints

- **A run has a shell and runs as you.** Nothing a run can set may decide an approval: not the
  environment, not PATH. The dialog's program comes from config.env (a guard file) or is
  `/usr/bin/osascript`.
- **The dialog's text is passed as an argument (`on run argv`), never spliced into AppleScript.** The
  title is ticket text.
- **Its default button is Cancel and it gives up after 120 s.** Cancel, a timeout, a failure or an
  empty answer leave the item flagged.
- **No test reaches the owner's screen.** Every config the tests write names the stand-in.
- **Known limit, said in the docs:** until "one command" moves Autopilot's state under `~/.blockodile`
  (the policy hook's built-in protected path), a run that writes an item's file directly can still skip
  approval. This is the same limit the guard files already state.

## Review Focus

1. **A title with quotes or backslashes:** the dialog still shows, and nothing from the title runs.
2. **`AUTOPILOT_DIALOG` set in the environment by a run:** it's ignored.
3. **Over SSH on a Mac:** the dialog shows on the Mac's screen, and an approval there waits for it.
   That's the safe default.
4. **The window's Approve:** it calls the same command, so it shows the same dialog.

---

### Task 1: The dialog, and the commands denied to runs

**Files:**
- Modify: `autopilot.sh`:
  - `AUTOPILOT_DIALOG` with the defaults;
  - `confirm_approval`;
  - the `approve` case;
  - `DENIED_TOOLS`;
  - a `doctor` line off macOS.
- Modify: `hooks/protect-autopilot.sh`, which refuses the same commands.
- Modify: `test/fakes/osascript`, which answers a `display dialog`.
- Modify: `test/run.sh`:
  - `cfg()` names the stand-in;
  - the engine section's approve tests;
  - the protect hook's tests.

**Interfaces:**
- **`confirm_approval <id>`** returns 0 only when the dialog returned `button returned:Approve` without
  `gave up:true`. Otherwise it prints `not approved` and returns 1.
  - Off macOS (`/usr/bin/uname` isn't `Darwin`; bash takes `$OSTYPE` from the environment), it prints `no screen here for a dialog: approving on the
    command alone` and returns 0.
- **The dialog's text:** `Approve <id>: <title>?`, then a blank line and the item's note.

- [ ] **Step 1: Write the stand-in and the failing tests.**
  - **`test/fakes/osascript`:** for a call whose arguments contain `display dialog`, it logs as now,
    exits 1 when `FAKE_DIALOG_FAIL` is set (Cancel is error -128), and otherwise prints
    `${FAKE_DIALOG-button returned:Approve, gave up:false}`.
  - **`cfg()`:** adds the line `AUTOPILOT_DIALOG=$ROOT/test/fakes/osascript`.
  - **In the engine section, after the existing approve:**
    - The Approve click queues it: `queued` with an `approvedSha`. The dialog was asked with
      `Approve ABC-2:` and the ticket's title.
    - These each leave it flagged, print `not approved` and exit 1:
      - Cancel (`FAKE_DIALOG_FAIL=1`);
      - a timeout (`FAKE_DIALOG='button returned:, gave up:true'`);
      - no answer (`FAKE_DIALOG=''`).
    - An `AUTOPILOT_DIALOG` from the environment, pointing at a script that answers Approve, while the
      config's stand-in cancels: it stays flagged.
    - A run is denied approving: its claude call has `Bash(*autopilot.sh approve*)` and
      `Bash(*blockodile approve*)`.
  - **Protect hook, each one refused (2):**
    - `autopilot.sh approve ABC-1`, `$ROOT/autopilot.sh continue ABC-1` and `blockodile approve ABC-1`;
    - but `blockodile status` is fine (0).
- [ ] **Step 2: Run `test/run.sh` and see the new tests fail.**
  - Expected: the new tests FAIL.
  - The existing approve passes, because the stand-in answers Approve by default.
- [ ] **Step 3: Implement it in `autopilot.sh` and `hooks/protect-autopilot.sh`.**
  - **The dialog:** `"$AUTOPILOT_DIALOG" -e 'on run argv' -e 'display dialog (item 1 of argv) with
    title "Blockodile" buttons {"Cancel", "Approve"} default button "Cancel" cancel button "Cancel"
    giving up after 120' -e 'end run' "$text"`.
  - **The commands runs are denied:** `approve`, `continue`, `retry`, `run`, `next` and `unpause`,
    through `autopilot.sh` or `blockodile`, plus `blockodile start`.
- [ ] **Step 4: Run `test/run.sh`.** Expected: `all passed`.
- [ ] **Step 5: Commit.**

### Task 2: Docs, vault and the PR

- [ ] **Step 1: Update the docs.**
  - **`README.md`, Safety:** approving takes a click, the commands runs are denied, and the limit until
    "one command".
  - **The spec:**
    - Order: the click, then one command, then comments.
    - The limit, and the fix that comes with state under `~/.blockodile`.
  - **The vault:**
    - the decision note's status;
    - a `log.md` line;
    - `index.md` if a new page is added.
- [ ] **Step 2: Run `pnpm format && make check && test/run.sh`.** Expected: green.
- [ ] **Step 3: Push, open the PR and review it.**
  - **The PR:** "Approving a flagged item takes a click in a macOS dialog".
  - **The deploy step:** `trust-guards`.
  - **The review:** `/pr-review-toolkit:review-pr` and `/ponytail:ponytail-review`. Fix every Critical
    and Important finding.

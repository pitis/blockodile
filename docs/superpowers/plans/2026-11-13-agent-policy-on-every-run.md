# The policy on every run — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Autopilot starts a run only on a machine where `sudo blockodile apply` has installed Claude
Code's policy hook, and each run tells the hook which item it is.

**Architecture:** `blockodile status --json` gains `applied` and `hooksLocked`, read from what
`apply` recorded in `applied.json`. `autopilot.sh` asks the root-owned installed CLI before every
start: if runs must wait, the item stays queued with a note, the person is notified once, and
`doctor` says why. Runs get `BLOCKODILE_RUN=<item id>`.

**Tech Stack:** TypeScript and Vitest (`apps/cli`); bash and `jq` (`autopilot.sh`, `test/run.sh`).

**Spec:** `docs/superpowers/specs/2026-11-13-blockodile-agent-design.md`, section 1 ("The policy on
every run").

## Global Constraints

- The hook fails closed: exit 2, never 1. This plan doesn't touch the hook path.
- Luxon only: no `Date.now()` and no `.getTime()` (ESLint enforces it).
- ESM with `.js` import specifiers.
- The engine runs the installed wrapper by its root-owned path, never a `blockodile` found on `PATH`.
  A user-writable `PATH` entry could hold a stand-in that always says "applied".
- Editing `autopilot.sh` or `test/fakes/*` trips Autopilot's guard hashes. That's expected; the PR
  says to run `./autopilot.sh trust-guards` (or the window's Approve) after merge.
- No test reaches the owner's real `blockodile`, screen or system paths.
- Never `--no-verify`, never force-push. No AI attribution in commits or the PR.

## Review Focus

1. **A missing or broken CLI.** The wrapper exits 2 with "runtime missing", or the CLI prints
   something that isn't JSON. Both must count as "not applied". Pinned in Task 2, test 3.
2. **`managed-settings.json` edited or deleted after `apply`.** The file isn't what `apply` wrote, so
   `applied` is false. Pinned in Task 1.
3. **A manual start while runs wait** (`run`, `continue`, `unpause`). The person must hear why, and
   the item stays queued, not lost. Pinned in Task 2, test 1.
4. **The condition clearing and coming back.** One notification each time it starts, not one per
   tick. Pinned in Task 2, tests 2 and 5.
5. **No `BLOCKODILE_ROOT` in the CLI's tests.** `status` then reads the real `/Library/...`, and a
   test passes or fails depending on the Mac. Every status test sets a temporary root (Task 1).

---

### Task 1: `status` says whether Claude Code's hook is applied

**Files:**
- Modify: `apps/cli/src/agents/claude-code.ts`. Export the managed-settings path; `managedFiles`
  uses it.
- Modify: `apps/cli/src/commands/apply.ts`. Add `claudeHookState()`.
- Modify: `apps/cli/src/commands/status.ts`. Add the two fields and one text line.
- Test: `apps/cli/src/commands/status.test.ts`.

**Interfaces:**
- Produces: `export const claudeSettingsPath = (root: string): string`. It's the same path
  `managedFiles` writes today: `<root>/Library/Application Support/ClaudeCode/managed-settings.json`
  on macOS, `<root>/etc/claude-code/managed-settings.json` elsewhere.
- Produces: `export function claudeHookState(): { applied: boolean; hooksLocked: boolean }` in
  `apply.ts`.
  - `applied` is true only when `applied.json` has an entry for
    `claudeSettingsPath(rootDir())` with a `sha256`, and that path is a regular file (not a link)
    whose sha256 still matches. This is the same "changed since apply" test `off()` uses.
  - `hooksLocked` is true only when `applied` is true and that file sets
    `allowManagedHooksOnly: true` (the policy's `lockHooks`).
- Produces: `status --json` gains `applied: boolean` and `hooksLocked: boolean`. `applied` is true
  when `rules.json` can be read and `claudeHookState().applied`. Task 2 reads these.

- [ ] **Step 1: Give every test in `status.test.ts` its own empty root.**
  - A `beforeEach` sets `process.env.BLOCKODILE_ROOT` to a fresh `mkdtempSync` dir. An `afterEach`
    removes it and deletes the variable.

- [ ] **Step 2: Write the failing tests.**

  In the existing `prints JSON with --json` test, add `applied: false, hooksLocked: false` to the
  `toEqual` object, since the root is empty. Then add this test:

```ts
it("says whether Claude Code's hook is on this machine as apply wrote it", async () => {
  const root = process.env.BLOCKODILE_ROOT!;
  const settings = claudeSettingsPath(root);
  const appliedAs = (content: string) => {
    mkdirSync(dirname(settings), { recursive: true });
    mkdirSync(join(root, installDir()), { recursive: true });
    writeFileSync(settings, content);
    writeFileSync(
      join(root, installDir(), 'applied.json'),
      JSON.stringify({ files: [{ path: settings, sha256: sha(content) }] }),
    );
  };
  const json = async () => {
    const out: string[] = [];
    await statusCommand(['--json'], { write: (s) => void out.push(s) });
    return JSON.parse(out.join('')) as { applied: boolean; hooksLocked: boolean };
  };

  appliedAs('{"hooks":{}}\n');
  expect(await json()).toMatchObject({ applied: true, hooksLocked: false });
  const out: string[] = [];
  await statusCommand([], { write: (s) => void out.push(s) });
  expect(out.join('')).toContain('Claude Code hook: applied');

  appliedAs('{"hooks":{},"allowManagedHooksOnly":true}\n');
  expect(await json()).toMatchObject({ applied: true, hooksLocked: true });

  writeFileSync(settings, '{"hooks":{},"edited":true}\n'); // changed since apply
  expect(await json()).toMatchObject({ applied: false, hooksLocked: false });
  rmSync(settings);
  expect(await json()).toMatchObject({ applied: false });
  const out2: string[] = [];
  await statusCommand([], { write: (s) => void out2.push(s) });
  expect(out2.join('')).toContain(
    'Claude Code hook: not applied on this machine: run "sudo blockodile apply"',
  );
});
```

  The test's helpers:
  - `sha` is `createHash('sha256').update(s).digest('hex')`.
  - `dirname` and `join` come from `node:path`; `installDir` from `apply.ts`.

- [ ] **Step 3: Run the tests to see them fail.**

  Run: `pnpm --filter @blockodile/cli exec vitest run src/commands/status.test.ts`
  Expected: FAIL. `claudeSettingsPath` isn't exported, and the JSON has no `applied` field.

- [ ] **Step 4: Implement it.**
  1. Add `claudeSettingsPath` to `claude-code.ts` and make `managedFiles` use it.
  2. Add `claudeHookState()` to `apply.ts`. It reuses `readApplied`, `sha` and `lstatOrNull`.
  3. Add the fields in `status.ts`. Put one text line right after the `Policy:` line: `Claude Code
     hook: applied`, or `Claude Code hook: not applied on this machine: run "sudo blockodile
     apply"`. When `hooksLocked` is true, also add the line `Hooks: locked (lockHooks)`.

- [ ] **Step 5: Run the CLI's checks.**

  Run: `pnpm --filter @blockodile/cli exec vitest run`, then `pnpm --filter @blockodile/cli
  typecheck`, then `pnpm lint`.
  Expected: everything passes, the apply tests included, since they write through `managedFiles`.

- [ ] **Step 6: Commit.**

```bash
git add apps/cli/src
git commit -m "feat(cli): status says whether Claude Code's policy hook is applied on this machine, and whether hooks are locked"
```

### Task 2: Autopilot starts no run while the policy isn't applied

**Files:**
- Modify: `autopilot.sh`. Add the CLI's path, `policy_status`, `policy_why`, `policy_tell`, the
  `once` and `cleared` helpers, the gate in `start()`, lines in `doctor()`, and `BLOCKODILE_RUN` in
  `work()`.
- Create: `test/fakes/blockodile`.
- Modify: `test/fakes/claude`. It logs the run's `BLOCKODILE_RUN`.
- Modify: `test/run.sh`. Export `BLOCKODILE_BIN`, add the stand-in check, and add a new section
  `# the policy`.

**Interfaces:**
- Consumes: `status --json`'s `applied` and `hooksLocked` (Task 1).
- Produces, in `autopilot.sh`:
  - **`BLOCKODILE_BIN`:** the environment's value, else
    `/Library/Application Support/Blockodile/bin/blockodile` on Darwin and
    `/opt/blockodile/bin/blockodile` elsewhere.
  - **`policy_status`:** prints `"$BLOCKODILE_BIN" status --json` when it exits 0 with a JSON
    object, else `{}`.
  - **`policy_why <json>`:** prints nothing when runs may start, else exactly one of these:
    - `Blockodile's policy isn't applied on this machine: run sudo blockodile apply`, when
      `.applied != true`;
    - `the policy locks hooks (lockHooks), which may switch off Autopilot's own guard: runs wait until that's verified`,
      when `.hooksLocked == true`.
  - **`once <name> <title> <message>`:** sends the notification and a log line only when
    `$STATE/once/<name>` doesn't exist, then creates it.
  - **`cleared <name>`:** removes that marker and logs it, if it existed.
  - **`policy_tell <json>`:** calls `once policy-wait` while `policy_why` isn't empty (its message
    is the reason), and `cleared policy-wait` when it is. It never stops a run itself.

- [ ] **Step 1: Write the stand-in and the failing tests.**

  `test/fakes/blockodile`:
  - It logs `blockodile $*` to `$FAKE_LOG`.
  - With `FAKE_BLOCKODILE_FAIL` set, it prints `blockodile: runtime missing. Run "sudo blockodile
    apply".` to stderr and exits 2.
  - Otherwise it prints `$FAKE_BLOCKODILE_STATUS`, defaulting to
    `{"applied":true,"hooksLocked":false}`.
  - Put that default in a variable first: a `}` inside `${VAR:-…}` ends the expansion early.

  `test/fakes/claude`: also log `claude run ${BLOCKODILE_RUN:-}`.

  `test/run.sh`:
  - In the header, export `BLOCKODILE_BIN="$ROOT/test/fakes/blockodile"`.
  - In `# no test reaches the owner's screen`, add
    `eq "blockodile is a stand-in" "$ROOT/test/fakes/blockodile" "$BLOCKODILE_BIN"`.
  - Add the section `# the policy` after `# herdr`, reusing that section's Herdr fakes and
    items. Its tests:
    1. With `FAKE_BLOCKODILE_STATUS='{"applied":false}'`, `"$A" run <id>` exits non-zero, and:
       - its output has `<id> waits: Blockodile's policy isn't applied on this machine: run sudo blockodile apply`;
       - the item is `queued`, with the note `Waiting: Blockodile's policy isn't applied on this machine: run sudo blockodile apply`;
       - the calls have no `tab create`.
    2. The person is told once. `told` finds `isn't applied`, and after a second `run`,
       `grep -c "isn't applied" "$FAKE_LOG"` is still `1`.
    3. With `FAKE_BLOCKODILE_FAIL=1`, and again with `FAKE_BLOCKODILE_STATUS='not json'`, the item
       waits the same way.
    4. With `FAKE_BLOCKODILE_STATUS='{"applied":true,"hooksLocked":true}'` it waits, and the output
       has `locks hooks (lockHooks)`.
    5. With the default status:
       - the run starts (`tab create` in the calls);
       - `$AUTOPILOT_STATE/once/policy-wait` is gone;
       - then `{"applied":false}` again notifies again.
    6. `doctor` reports each case:
       - with `{"applied":false}` it prints `FAIL Blockodile's policy isn't applied on this machine: run sudo blockodile apply` and exits non-zero;
       - with the default status it prints `ok   Blockodile's policy is applied`;
       - `doctor` never notifies: no `osascript` or `terminal-notifier` in the calls.
    7. A run carries its item's id: running the item's `_work` logs `claude run <id>`.

- [ ] **Step 2: Run the suite to see the new tests fail.**

  Run: `test/run.sh 2>&1 | grep -E '^(FAIL|# the policy)'`
  Expected: the new section's tests FAIL. Every test outside the section passes as before, since the
  stand-in's default says the policy is applied.

- [ ] **Step 3: Implement it in `autopilot.sh`.**
  - **Where `BLOCKODILE_BIN` goes:** with the other defaults near the top, with a one-line comment
    saying why it's the root-owned path and never one found on `PATH`.
  - **The gate in `start()`:** it goes after the "already running" check and before
    `herdr_ready`. It reads `json="$(policy_status)"`, then calls `policy_tell "$json"`. If
    `why="$(policy_why "$json")"` isn't empty:
    - `put "$1" --arg n "Waiting: $why" '.status="queued" | .note=$n'`;
    - `echo "$1 waits: $why"`;
    - `return 1`.

    `work()` already clears `.note` when the run starts.
  - **In `doctor()`:** after the `inside_workspace` line, print the `ok` or `FAIL` line from
    `policy_why` (a `FAIL` sets `ok=0`). `doctor` calls `policy_why` only, never `policy_tell`.
  - **In `work()`:** `envs` always starts with `env "BLOCKODILE_RUN=$id"`. The compaction variable,
    when it's set, is added after it.

- [ ] **Step 4: Run the whole suite.**

  Run: `test/run.sh 2>&1 | tail -3`
  Expected: the last line reports 0 failures, `# the policy` included.

- [ ] **Step 5: Commit.**

```bash
git add autopilot.sh test/fakes/blockodile test/fakes/claude test/run.sh
git commit -m "feat(autopilot): a run starts only where Blockodile's policy hook is applied, and carries its item's id to the hook"
```

### Task 3: Docs, vault and the PR

**Files:**
- Modify: `README.md` (Autopilot's own). In its requirements, say that runs need Blockodile's policy
  on the machine (`sudo blockodile apply`), and that under `lockHooks` runs wait.
- Modify: `CLAUDE.md`. Add one sentence to the Autopilot paragraph: "A run starts only where `sudo
  blockodile apply` has installed the policy hook (`blockodile status --json`'s `applied`); under
  `lockHooks` runs wait."
- Modify: `docs/vault/wiki/architecture/cli.md`. Document `status --json`'s `applied` and
  `hooksLocked`, and what each one reads.
- Create: `docs/vault/wiki/decisions/2026-11-13-blockodile-agent.md`, following the vault's
  conventions. It records the decision to make Blockodile the agent, the three PRs, the owner's
  choices (approach 1, A and B with the person choosing, the window as an optional viewer,
  approval behind a dialog), and this PR's calls: the `lockHooks` hold, unverified;
  `BLOCKODILE_RUN`.
- Modify: `docs/vault/index.md` (its wikilink) and `docs/vault/log.md` (one
  `## [2026-11-13 HH:MM] decision | …` line).
- Add to git: the spec and this plan.

- [ ] **Step 1: Write the docs above.**
- [ ] **Step 2: Run the gate.**

  Run: `pnpm format && make check && test/run.sh 2>&1 | tail -1`
  Expected: all green.
- [ ] **Step 3: Commit, push and open the PR.**
  - **Title:** "Autopilot starts a run only where the policy is applied".
  - **Body:** what changed and why (the spec's link), how it was tested, and these deploy steps:
    1. After merge, Autopilot on a Mac starts nothing until `sudo blockodile apply` has run there.
    2. Then run `./autopilot.sh trust-guards`, or Approve in the window, because `autopilot.sh` and
       `test/fakes` changed.
    3. The `lockHooks` hold stays until someone with sudo confirms that `--settings` hooks still run
       under `allowManagedHooksOnly`.
- [ ] **Step 4: Review.** Run `/pr-review-toolkit:review-pr` and `/ponytail:ponytail-review` on
  `git diff origin/main...HEAD`. Fix every Critical and Important finding on the branch, re-run the
  gate, push, and post one PR comment listing each finding and its fix.

# Install without `sudo` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `blockodile apply` installs as you, with no password, and the root-owned install becomes an
opt-in Lock behind the admin password.

**Architecture:** `apply` copies the CLI, its Node and the engine into a folder you own and merges
the policy hook into each agent's user-level settings. Autopilot's runs carry the hook in their own
`--settings` layer, which a repo can't switch off. The engine catches tampering after the fact
(guard hashes over `rules.json` and the CLI). `sudo blockodile apply --lock` writes today's managed
files with a root-owned CLI. The window's Install needs no password; Settings → Safety locks and
unlocks.

**Tech Stack:** TypeScript (apps/cli, Vitest), bash (autopilot.sh, hooks, test/run.sh), Rust +
GPUI (apps/desktop, cargo test).

**Spec:** `docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`, Part 1. The owner
approved building it on 2026-12-06 ("yes, build part 1").

## Global Constraints

- No admin password in the default install (an anti-goal in the spec).
- Nothing weakens the default secret blocking; the hook still fails closed: exit 2, never 1.
- Your install folder: `~/Library/Application Support/Blockodile` on macOS,
  `~/.local/share/blockodile` elsewhere. Same layout as today: `bin/blockodile` (the wrapper),
  `lib/blockodile.mjs`, `node`, `lib/agent/` (the engine), `applied.json`.
- The Lock's folder is today's: `/Library/Application Support/Blockodile` (macOS) or
  `/opt/blockodile`, root-owned. It holds `bin/blockodile`, `lib/blockodile.mjs`, `node` and
  `applied.json`, nothing else.
- The PATH link is `~/.local/bin/blockodile`. The Lock links nothing.
- Chrome's host manifest: `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json`.
- The Lock writes the managed hook only, never `allowManagedHooksOnly`.
- Hook commands are quoted with `shQuote` (`apps/cli/src/agents/quote.ts`) everywhere, the engine
  included, so Claude Code runs the user-level and the run's copy of the same command once
  (it deduplicates identical commands).
- Luxon only; Node 24; TypeScript ~6; Zod 4.
- Editing `autopilot.sh` or `hooks/*` trips Autopilot's guard hashes: the PR says the owner approves
  them in the window once (or `./autopilot.sh trust-guards`).

## Review Focus

1. **A user's settings file Blockodile can't read** (comments, a trailing comma, `hooks` not an
   object): it is left exactly as it is, apply says so and goes on with the rest. Test in Task 2.
2. **`apply` run again from another folder** (a reinstall after moving): our old entries are
   replaced, never doubled; another tool's hooks stay. Test in Task 2.
3. **`apply --off` after the person added their own hooks**: only ours go, theirs and every other
   key stay, the file is never deleted. Test in Task 2.
4. **An install from before this change** (root, with the engine, the host and `/usr/local/bin`):
   status reports it as locked, and `--unlock` removes everything its `applied.json` lists.
   Test in Task 3.
5. **A home folder whose path holds a space or a quote** (`Application Support` always does): the
   hook command in the user's settings and in the run's settings is the same single word. Tests in
   Tasks 2 and 5.

---

### Task 1: `apply` installs as you

**Files:**
- Modify: `apps/cli/src/commands/apply.ts`, `apps/cli/src/main.ts:10`
- Test: `apps/cli/src/commands/apply.test.ts`

**Interfaces:**
- Produces (apply.ts):
  - `userDir(home = userHome()): string`: your install folder (Global Constraints), not under
    `rootDir()` (tests move `HOME`).
  - `lockDir(): string`: today's `installDir()` renamed, unprefixed; callers join `rootDir()`.
  - `engineDir(): string` = `join(userDir(), 'lib', 'agent')`.
  - `appliedPath(): string` = `join(userDir(), 'applied.json')`;
    `lockAppliedPath(): string` = `join(rootDir(), lockDir(), 'applied.json')`.
  - `nativeHostManifestPath(): string` = the user-folder path in Global Constraints.
  - `checkParents(path: string, stat: Stat = statSync, owners: number[] = [0]): string | null`:
    a parent owned by none of `owners`, or group/world-writable, is refused.
  - `wrapperScript(d: string, fix: string): string`: `fix` is the command the missing-runtime and
    missing-bundle messages tell you to run (`blockodile apply`, or `sudo blockodile apply --lock`).
  - `apply(opts: { mode: 'install' | 'off' | 'lock' | 'unlock'; stat?: Stat }, io?): Promise<number>`.
  - `Entry` gains `merged?: AuditSource` (Task 2 writes it).

- [ ] **Step 1: Write the failing tests** in `apply.test.ts` (rework the existing `describe`s; keep
  every behaviour they pin):
  - `installs into your own folder without root`: with `process.getuid` spied to return 501 and no
    `BLOCKODILE_ROOT` check in the way, `run()` returns 0; `<HOME>/Library/Application Support/Blockodile`
    (darwin) holds `bin/blockodile`, `lib/blockodile.mjs`, `node`, `applied.json`, and
    `~/.local/bin/blockodile` links to the wrapper.
  - `refuses to install as root`: `getuid` → 0, mode `install`: exit 1, stderr says
    `run it as yourself: blockodile apply (the Lock is sudo blockodile apply --lock)`, nothing written.
  - `the wrapper tells you to run blockodile apply`: `wrapperScript(d, 'blockodile apply')` contains
    `Run "blockodile apply".` and no `sudo`.
  - `checkParents accepts your own folders`: a stat that answers `uid: 501, mode: 0o755` passes with
    `owners [0, 501]` and fails with `[0]`.
  - The engine, extension-host and `--off` tests keep their assertions with the new paths
    (`engineDir()`, `nativeHostManifestPath()` under `HOME`).

- [ ] **Step 2: Run them to see them fail**

  Run: `pnpm --filter @blockodile/cli exec vitest run src/commands/apply.test.ts`
  Expected: FAIL (`userDir` is not exported; installs still go under the root folder).

- [ ] **Step 3: Implement** in `apply.ts`: `on()` and `off()` take the folder they work on and the
  parent check; mode `install` writes the runtime, bundle, wrapper (`fix` = `blockodile apply`),
  the PATH link at `~/.local/bin/blockodile` (same "never over another install" rule), the engine,
  and Chrome's host manifest (its `path` the wrapper in your folder), with
  `owners = [0, process.getuid()]`. Mode `off` is today's `off()` on `appliedPath()`. Agents'
  files are Task 2's: leave the managed-file loop out of mode `install`. `applyCommand` maps
  `--off` → `off`, `--lock` → `lock`, `--unlock` → `unlock` (Task 3 implements those two; until
  then they exit 1 with "not built yet"), anything else stays refused. `main.ts:10` says
  `Install the policy hook for your coding agents (no sudo; sudo … --lock locks it)`.

- [ ] **Step 4: Run them to see them pass**

  Run: `pnpm --filter @blockodile/cli exec vitest run src/commands/apply.test.ts`
  Expected: PASS.

- [ ] **Step 5: Commit**

  ```bash
  git add apps/cli/src/commands/apply.ts apps/cli/src/commands/apply.test.ts apps/cli/src/main.ts
  git commit -m "apply installs into your own folder, without sudo"
  ```

### Task 2: The hook goes into each agent's own settings

**Files:**
- Create: `apps/cli/src/agents/user-hooks.ts`, `apps/cli/src/agents/user-hooks.test.ts`
- Modify: `apps/cli/src/agents/types.ts`, `claude-code.ts`, `gemini-cli.ts`, `cursor.ts`,
  `codex.ts`, `apps/cli/src/commands/apply.ts`
- Test: `apps/cli/src/commands/apply.test.ts`, each adapter's test file

**Interfaces:**
- Consumes: Task 1's `apply` modes and `Entry.merged`.
- Produces:
  - `types.ts`: `UserHook = { path: string; add(s: Json): Json; remove(s: Json): Json; note?: string }`
    where `Json = Record<string, unknown>` and `note` is a line `apply` prints after writing it;
    `Adapter.userHook(bin: string, home: string): UserHook`.
  - `user-hooks.ts`: `isOurs(command: unknown): boolean`, true for a string matching
    `/blockodile'? hook (claude-code|codex|gemini-cli|cursor) /`;
    `eventHooks(entries: { event: string; matcher?: string; command: string; timeout: number }[]): Pick<UserHook, 'add' | 'remove'>`
    for the `hooks: { <event>: [{ matcher?, hooks: [{ type: 'command', command, timeout }] }] }`
    shape Claude Code, Gemini CLI and Codex share: `add` drops every group whose hooks are all ours,
    drops our hooks from mixed groups, then appends ours; `remove` does the first two only and
    deletes an event left empty and a `hooks` left empty; and
    `flatHooks(entries: { event: string; command: string; timeout: number; failClosed: true; matcher?: string }[]): Pick<UserHook, 'add' | 'remove'>`
    for Cursor's `{ version: 1, hooks: { <event>: [{ command, … }] } }` (the same rules per entry;
    `add` sets `version: 1` when absent).
  - `claude-code.ts`: `claudeUserState(s: Json, bin: string): 'on' | 'missing' | 'off'`: `off` when
    `disableAllHooks === true`, `on` when both events hold our command for `bin`, else `missing`.
  - Each adapter's `userHook`: see "Vendor files" below.

- [ ] **Step 1: Write the failing tests**
  - `user-hooks.test.ts`:
    - `keeps everything that isn't ours`: settings with `model`, `permissions` and a foreign
      `PreToolUse` hook keep all three after `add`, and after `add` then `remove`.
    - `replaces our old entries instead of doubling them`: an entry whose command is
      `'/old/place/bin/blockodile' hook claude-code PreToolUse` is gone after `add`, the new one is
      there once; `add` twice equals `add` once.
    - `remove leaves no empty event or hooks key` (`{}` in, `{}` out after add+remove).
    - `a path with a space and a quote stays one word`: bin `/Users/a b/it's/bin/blockodile` gives
      `'/Users/a b/it'\''s/bin/blockodile' hook claude-code PreToolUse`.
  - `apply.test.ts`:
    - `merges the hook into ~/.claude/settings.json, keeping your keys`: a file with
      `{"model":"opus","hooks":{"Stop":[…]}}` keeps both and gains ours; `applied.json` records
      `{ path, merged: 'claude-code' }`.
    - `leaves a settings file it can't read as it is`: `{"model": "opus",}` is byte-identical after
      `run()`, the output says `not changed <path>: it isn't JSON Blockodile can read`, exit 0, the
      runtime and engine are still installed.
    - `--off takes out only its own hooks and never deletes the file`.
    - `Reinstall turns disableAllHooks off`: `{"disableAllHooks":true}` → key gone, output says
      `turned disableAllHooks off in <path>`.
    - `writes Codex's hooks.json and says to trust it`: with `codex` on PATH, `~/.codex/hooks.json`
      holds our `PreToolUse` and `UserPromptSubmit`, and the output has the Codex `note`.
    - `writes Cursor's flat hooks with failClosed`: `~/.cursor/hooks.json` has `version: 1` and
      each of `EVENTS` with `failClosed: true`; a foreign `beforeShellExecution` entry stays.
    - `writes Gemini's hook with a timeout in milliseconds`: `timeout: 10000`.

- [ ] **Step 2: Run them to see them fail**

  Run: `pnpm --filter @blockodile/cli exec vitest run src/agents src/commands/apply.test.ts`
  Expected: FAIL (`user-hooks.js` missing).

- [ ] **Step 3: Implement**: `user-hooks.ts` and each adapter's `userHook`; in `apply.ts` a
  `mergeInto(file: string, change: (s: Json) => Json, source: AuditSource, ctx: Ctx): Entry | null`
  that checks parents and refuses a symlink (as `safeWrite`), reads the file (missing → `{}`),
  parses it (fails, or not an object → `null` and the "not changed" line), writes only when the JSON
  differs (`unchanged <path>` otherwise), through a temp file renamed over it, keeping the file's
  mode (new: 0o644). Mode `install` calls it for every detected agent with a `userHook`; `off` calls
  the adapter's `remove` for each `merged` entry.

- [ ] **Step 4: Run them to see them pass**: same command, PASS.

- [ ] **Step 5: Commit**: `git commit -m "The hook goes into each agent's own settings, merged"`

**Vendor files** (from each vendor's docs, checked 2026-12-06; Codex, Gemini CLI and Cursor are
marked untested in code comments and the vault, as today):

| Agent | File | Entries (command `` `${shQuote(bin)} hook <agent> <event>` ``) |
|---|---|---|
| Claude Code | `~/.claude/settings.json` | `PreToolUse` matcher `*`, `UserPromptSubmit`; timeout 10 (s). `add` also deletes `disableAllHooks: true` and the output says `turned disableAllHooks off in <path>`. |
| Gemini CLI | `~/.gemini/settings.json` | `BeforeTool` matcher `.*`, `BeforeAgent`; timeout 10000 (ms). No `hooksConfig` key: a project's beats yours anyway. |
| Codex | `~/.codex/hooks.json` (JSON, the Claude shape) | `PreToolUse` matcher `*`, `UserPromptSubmit`; timeout 10 (s). `note`: `Codex runs a hook from your settings only once you trust it: open /hooks in Codex and trust Blockodile's.` |
| Cursor | `~/.cursor/hooks.json` | today's `EVENTS`, each `timeout: 10, failClosed: true`, `preToolUse` with `PRE_TOOL_MATCHER` (reuse `hooksJson`'s entries). |

Sources: code.claude.com/docs/en/hooks and /settings ("If you define the same handler in more than
one settings file, it runs once"; `--settings` sits "above your user, project, and local files and
below managed settings"); geminicli.com/docs/hooks (timeout in milliseconds); learn.chatgpt.com/docs/hooks
(Codex: "new or changed hooks are marked for review and skipped until trusted"; managed hooks are
"trusted by policy"); docs.grok.com/build/agents-window/hooks (Cursor's docs moved there;
`failClosed` defaults to `false`).

Limits these add, for the vault and the README (Task 7): Codex skips your user-level hook until you
trust it in `/hooks`, and again after it changes, and without the Lock its `unified_exec` stays on
(`write_stdin` skips PreToolUse); Gemini skips settings hooks in a folder you haven't trusted (its
source, not its docs); Cursor also runs `~/.claude/settings.json`'s hooks by default ("Include
Third-Party Configs"), so the Claude Code hook may fire inside Cursor with Cursor's payload. All
three stay untested; the Lock writes their managed files as today.

### Task 3: The Lock, and `status` that tells them apart

**Files:**
- Modify: `apps/cli/src/commands/apply.ts`, `apps/cli/src/commands/status.ts`,
  `apps/cli/src/commands/agent.ts`
- Test: `apply.test.ts`, `status.test.ts`, `agent.test.ts`

**Interfaces:**
- Consumes: Task 1's modes and folders, Task 2's `UserHook.state`.
- Produces:
  - Mode `lock` (root, or `BLOCKODILE_ROOT` in tests): into `rootDir() + lockDir()` the runtime,
    bundle and wrapper (`fix` = `sudo blockodile apply --lock`), then each detected agent's
    `managedFiles(DEFAULT_POLICY, lockDir() + '/bin/blockodile', root)`, recorded in
    `lockAppliedPath()`. No engine, no PATH link, no host. Mode `unlock`: today's `off()` on
    `lockAppliedPath()` (an install from before this change is removed whole).
  - `lockState(): { locked: boolean; current: boolean; hooksLocked: boolean }`: today's
    `claudeHookState()` on the Lock's folder; `current` = the Lock's `lib/blockodile.mjs` has the
    same sha256 as yours.
  - `userHookState(): 'on' | 'missing' | 'off'`: `claudeUserState` of `~/.claude/settings.json`
    for `userDir() + '/bin/blockodile'` (missing or unreadable file → `missing`).
  - `status --json`: `{ agents, localRules, localRulesError, applied, userHook, locked, lockCurrent, hooksLocked, agent }`;
    `applied` = rules readable and (`userHook === 'on'` or `locked`).
  - Every "run sudo blockodile apply" in `status.ts` and `agent.ts` says `run blockodile apply`.

- [ ] **Step 1: Write the failing tests**
  - `apply.test.ts`: `--lock writes the managed hook and a root-owned CLI only` (files listed above,
    no `lib/agent`, no host, no link); `--lock refuses without root` (no `BLOCKODILE_ROOT`, uid 501:
    exit 1, `the Lock needs sudo: sudo blockodile apply --lock`); `--unlock removes an install from
    before this change`: a `lockAppliedPath()` listing an engine file, a host manifest and a
    `/usr/local/bin` link, all removed.
  - `status.test.ts`: `--json` gives `userHook: 'missing'`, `applied: false` before `apply`;
    `'on'`/`true` after; `'off'` with `disableAllHooks: true`; `locked: true, lockCurrent: false`
    with a Lock from another bundle; the text says `run blockodile apply` and never `sudo` except
    for `--lock`.

- [ ] **Step 2: Run them to see them fail**:
  `pnpm --filter @blockodile/cli exec vitest run src/commands`, FAIL.
- [ ] **Step 3: Implement** as in Interfaces.
- [ ] **Step 4: Run them to see them pass**: same command, PASS.
- [ ] **Step 5: Commit**: `git commit -m "sudo blockodile apply --lock is the opt-in Lock; status tells your hook from the Lock"`

### Task 4: Autopilot's runs can't start an unguarded agent, as far as text can tell

**Files:**
- Modify: `apps/cli/src/evaluate.ts` (`decide`)
- Test: `apps/cli/src/evaluate.test.ts`

**Interfaces:**
- Produces: in a run (`ctx.run !== null`) only:
  - `~/.claude/settings*.json` is protected like a policy file (reads too: the rule is
    `files:~/.claude/settings*.json`), by adding it to the protected list `decide` uses;
  - a command segment that runs `claude` (`runsProgram(seg, /^claude$/)`) with a word that is
    `--settings` or starts `--settings=`, any word containing `disableAllHooks`, or a
    `CLAUDE_CONFIG_DIR=` assignment in the segment, is blocked with rule `run:unguarded-claude` and
    message `blockodile: blocked rule "run:unguarded-claude"` (as every block reads).

- [ ] **Step 1: Write the failing tests** (`describe('in an Autopilot run')`, ctx `{ home: HOME, run: 'PR-1' }`):
  - `blocks claude with its own settings`: `claude -p --settings x.json hi`,
    `claude --settings='{"disableAllHooks":true}' -p hi`, `CLAUDE_CONFIG_DIR=/tmp/c claude -p hi`,
    `env CLAUDE_CONFIG_DIR=/tmp/c claude -p hi` → `block`, rule `run:unguarded-claude`.
  - `blocks writing your Claude settings`: `echo {} > ~/.claude/settings.json` and a `Write` to
    `<HOME>/.claude/settings.local.json` → `block`, rule `files:~/.claude/settings*.json`.
  - `lets the same through outside a run`: each of the above with `run: null` → `allow`.
  - `lets plain claude through in a run`: `claude -p "fix the test"` → `allow`.
- [ ] **Step 2: Run them to see them fail**:
  `pnpm --filter @blockodile/cli exec vitest run src/evaluate.test.ts`, FAIL.
- [ ] **Step 3: Implement** in `decide` (a policy copy with the extra protected pattern when in a
  run; the command check beside the existing per-segment checks).
- [ ] **Step 4: Run them to see them pass**: same command, PASS.
- [ ] **Step 5: Commit**: `git commit -m "A run can't start claude with its own settings or edit yours"`

### Task 5: The engine runs from your folder, carries the hook, and guards the CLI and your rules

**Files:**
- Modify: `autopilot.sh` (`BLOCKODILE_BIN`, `policy_why`, `policy_tell`, `run_settings`,
  `guard_sums`, `doctor`), `hooks/protect-autopilot.sh`, `test/fakes/blockodile`
- Test: `test/run.sh`

**Interfaces:**
- Consumes: Task 3's `status --json` fields.
- Produces:
  - `BLOCKODILE_BIN` default: installed (`$HERE/../blockodile.mjs` exists) →
    `$HERE/../../bin/blockodile`; a repo copy → `$HOME/Library/Application Support/Blockodile/bin/blockodile`
    on Darwin, `$HOME/.local/share/blockodile/bin/blockodile` elsewhere. Still never one on `PATH`.
  - `policy_why` (waits; exact texts, the window matches their starts):
    1. `Blockodile isn't installed on this machine ($BLOCKODILE_BIN): run blockodile apply`
    2. `Blockodile's status can't be read (autopilot.log has its error)` (unchanged)
    3. no `userHook` key → `the installed Blockodile is older than this check: run blockodile apply from a newer build`
    4. `localRulesError` (unchanged text)
    5. `hooksLocked` → `the policy locks hooks (lockHooks), which may switch off Autopilot's own guard: run sudo blockodile apply --lock to put the default back`
    The old `applied == true` wait is gone.
  - `policy_warn` (told once through `once`, never a wait; cleared when fixed): `userHook` `missing` →
    `your own Claude Code sessions run without Blockodile's hook: run blockodile apply (Autopilot's runs carry it)`;
    `off` → `disableAllHooks is on in ~/.claude/settings.json, so your own Claude Code sessions run unguarded: run blockodile apply to turn it off`.
  - `run_settings` writes `disableAllHooks: false`, the existing `protect-autopilot.sh` group, a
    `PreToolUse` group (matcher `*`) and a `UserPromptSubmit` group running
    `<shQuote($BLOCKODILE_BIN)> hook claude-code <event>` with timeout 10. Quote in bash as
    `"'${BLOCKODILE_BIN//\'/\'\\\'\'}'"`.
  - `guard_sums` adds `$HOME/.blockodile/rules.json` (when it exists) and the wrapper and
    `lib/blockodile.mjs` of the CLI `BLOCKODILE_BIN` names (when they exist). Add
    `# shortcut: the CLI's node isn't hashed (0.24 s on every json poll); hash it if a run is ever seen swapping it.`
  - `protect-autopilot.sh`: installed (`$guard_dir/../blockodile.mjs` exists), `guard_dir` is the
    install folder (`$guard_dir/../..`), so a run can't write the CLI or its node either.
  - `json` (the window's and the extension's snapshot) gains `warn`: `policy_warn`'s text, or
    `null`, from the policy status it already reads.
  - `test/fakes/blockodile`'s default status gains `"userHook":"on","locked":false,"lockCurrent":false`.

- [ ] **Step 1: Write the failing tests** in `test/run.sh`'s `# the policy` section (rewrite its
  waits to the texts above):
  - `a run starts without your own hook, and you're told once`: status `{"applied":false,"userHook":"missing",…}`
    → a tab is created, `told` the `policy_warn` text, a second start tells nothing new.
  - `disableAllHooks is said as such`.
  - `an installed CLI from before this check says so`: status `{"applied":true}` (no `userHook`) waits.
  - `the run's settings carry the policy hook, quoted as one word`: with
    `BLOCKODILE_BIN="$T/a b/it's/bin/blockodile"`, `jq` on `run-settings.json` finds
    `disableAllHooks == false` and a `PreToolUse` command equal to
    `'$T/a b/it'\''s/bin/blockodile' hook claude-code PreToolUse`.
  - `a changed rules.json pauses Autopilot`: trust, edit `$HOME/.blockodile/rules.json`, a start
    holds with `Guard files changed`.
  - `json says the warning`: with `userHook` `missing`, `json | jq -r .warn` is `policy_warn`'s text;
    `on` gives `null`.
  - `protect-autopilot refuses a write to the installed CLI`: a fake install
    (`$T/inst/lib/agent/hooks/protect-autopilot.sh`, `$T/inst/lib/blockodile.mjs`) refuses an
    `Edit` of `$T/inst/bin/blockodile` with exit 2.
- [ ] **Step 2: Run them to see them fail**: `bash test/run.sh 2>&1 | tail -20`, the new checks FAIL.
- [ ] **Step 3: Implement** as in Interfaces; `doctor` says `ok   Autopilot's runs carry Blockodile's hook`
  and a `warn` line with `policy_warn`'s text.
- [ ] **Step 4: Run them to see them pass**: `bash test/run.sh`, all ok.
- [ ] **Step 5: Commit**: `git commit -m "Runs carry the hook themselves; the CLI and rules.json are guard files"`

### Task 6: The window installs without the password, and locks on request

**Files:**
- Modify: `apps/desktop/src/install.rs`, `apps/desktop/src/settings_view.rs`,
  `apps/desktop/src/model.rs`, `apps/desktop/src/bar_panel.rs`
- Test: the `#[cfg(test)]` modules of those files

**Interfaces:**
- Consumes: Task 3's status fields, Task 5's `policy_why` texts.
- Produces (install.rs):
  - `dir() -> PathBuf`: your folder (as `userDir`, from `$HOME`); `lock_dir() -> PathBuf`: today's.
  - `chrome_host() -> PathBuf` replaces `CHROME_HOST` (the user-folder path).
  - `script(node, bundle, user, uid, path, args: &str, prompt: &str) -> String`: today's AppleScript
    with `apply` replaced by `args`.
  - `fixes`: `Blockodile isn't installed`, `the installed Blockodile is older` only.
  - `health`: `localRulesError` as today; no `userHook` → `OLDER`; `off` →
    `HOOK_OFF` = `"disableAllHooks is on in ~/.claude/settings.json: Install turns it off"`;
    `missing` → `NOT_APPLIED` (or `NO_CLAUDE` without Claude Code); `on` → `Applied`, or
    `Applied and locked`, or `Applied; the Lock is from an older build: Lock again in Settings → Safety`.
    `offers` adds `HOOK_OFF`.
- settings_view.rs:
  - `run_install` runs `node bundle apply` as you (no osascript), then
    `<dir>/bin/blockodile agent install [--from]`; a failure says apply's last line.
  - General's Install row reads
    `Its policy hook for your coding agents, and the agent. No password: Settings → Safety can lock it.`
  - Safety gets one button row after its settings, counted in `tab_rows` and clicked through its own
    `choose` arm (the Install row's pattern):

    ```
    Lock with admin password                                   [ Lock ]
    Puts the policy hook where nothing running as you can remove it.
    macOS asks for your password, and again after an update.
    ```
    Locked, the button says `Unlock` and the line below says `Locked. Unlock asks for your password again.`
    It runs `script(…, "apply --lock", "Blockodile locks its policy hook for your coding agents.")`
    or `"apply --unlock"` with `"Blockodile removes the lock on its policy hook."`; a cancel says
    nothing, a failure shows apply's words, then Health is read again.
  - Browser extension's host row: `Not registered: Install registers it`.
- model.rs / bar_panel.rs: the snapshot's `warn` shows in the menu bar panel as one amber line under
  the state line, and `state_text` uses it when nothing else needs you; the icon doesn't change
  (a warning, not a wait).

- [ ] **Step 1: Write the failing tests**:
  - `the_script_empties_the_environment_and_quotes_every_word`: now with `args` `apply --lock`, the
    exact text ends `… apply --lock" with administrator privileges with prompt "Blockodile locks its policy hook for your coding agents."`.
  - `health_says_what_the_installed_cli_says`: one case per state above.
  - `install_ends_only_the_waits_an_apply_ends`: the three wait texts of Task 5 that Install doesn't
    end (`lockHooks`, rules.json, status unreadable) are not `fixes`; the two it ends are.
  - `the_menu_bar_says_the_hook_warning`: a snapshot with `warn` gives that line in the panel and in
    `state_text` when nothing needs you; `warn: null` gives today's text.
  - `the_safety_page_has_the_lock_row`: Safety's row count is its settings plus one, and the last
    row's label is `Lock with admin password`.
- [ ] **Step 2: Run them to see them fail**: `cd apps/desktop && cargo test install settings_view model`, FAIL.
- [ ] **Step 3: Implement** as in Interfaces.
- [ ] **Step 4: Run them to see them pass**: same command, PASS; then `make check`.
- [ ] **Step 5: Commit**: `git commit -m "Install needs no password; Settings → Safety locks and unlocks"`

### Task 7: Every page says how it installs now

**Files:**
- Modify: `README.md` (install, Safety and its limits), `CLAUDE.md`, `apps/cli` and engine strings
  left over, `mods/autopilot/README.md`, `apps/web` (only where it shows `sudo blockodile apply`:
  `components/scene/product-window.tsx`, `apps/web/README.md`), the vault
  (`docs/vault/wiki/architecture/cli.md`, `ai-governance.md`, `extension.md`, `desktop-settings.md`,
  `index.md`, `log.md`), and the spec's status line (`Part 1 built (2026-12-06)`).

- [ ] **Step 1:** `rg -n "sudo blockodile" --glob '!docs/superpowers/plans/**' --glob '!docs/vault/raw/**'`
  and rewrite each live mention: the install is `blockodile apply`, the Lock is
  `sudo blockodile apply --lock`. Dated decision records and old plans stay as written.
- [ ] **Step 2:** README's Safety section writes the spec's limits as they are: within one run, a run
  can still edit `rules.json` or your settings (caught after the run); sessions you start outside
  the window get only the user-level hook, which a repo can switch off; a determined run can get
  past the text checks; the Lock closes the last two.
- [ ] **Step 3:** `pnpm format && make check`, all green.
- [ ] **Step 4: Commit**: `git commit -m "The docs say blockodile apply, and the Lock"`

## After the tasks

The ticket flow's own steps, not tasks: check it on this Mac (`blockodile apply` as you, then a run
from the window, then Lock and Unlock), before/after screenshots of Settings → General and Safety,
push, `gh pr create`, `/pr-review-toolkit:review-pr` and `/ponytail:ponytail-review`, one PR
comment, merge on the owner's go. The PR says the owner approves the guard change once.

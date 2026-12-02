# One command — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `sudo blockodile apply` installs Autopilot's engine next to the CLI. `blockodile` runs the
agent (`start`, `approve`, `reply`, `continue`, `retry`, `skip`, `cancel`, `pause`, `resume`, `tail`,
`agent install|uninstall|doctor|trust`). The installed engine keeps each person's config and state in
their home, and the window drives the installed engine when there is one.

**Architecture:**
- **The install:** `apply` copies the engine's files into `<installDir>/lib/agent/`, root-owned, the
  way it already copies the bundle.
- **The engine finds its files:** it knows it's installed when `../blockodile.mjs` sits beside its
  folder, and then defaults its config and state to the person's home.
- **The CLI's `agent.ts`:** each command runs the installed `autopilot.sh` with argv, never through a
  shell. `agent install --from <old folder>` copies an existing Autopilot's config and state, trusts
  the guards and installs the launchd tick, which replaces the old one (same label).

**Tech Stack:** TypeScript and Vitest (`apps/cli`), bash with `test/run.sh`, Rust (`apps/desktop`).

**Spec:** `docs/superpowers/specs/2026-11-13-blockodile-agent-design.md`, section 2 ("One command").

## Global Constraints

- **The engine is run by its installed path:** `<rootDir()><installDir()>/lib/agent/autopilot.sh`,
  through `spawnSync` with an argv array and `stdio: 'inherit'`. Never a shell string.
- **The installed engine's defaults:**
  - `AUTOPILOT_CONFIG` is `$HOME/.config/blockodile/config.env`, beside today's `settings.json`.
  - `AUTOPILOT_STATE` is `$HOME/.local/state/blockodile`.
  - An environment value still wins, as today.
- **The repo copy is unchanged:** `./autopilot.sh` keeps `config.env` and `.state/` beside itself.
- **Engine files** are what the guards hash, plus `config.example.env`: `autopilot.sh`,
  `config.example.env`, `hooks/*`, `prompts/*`, and `providers/**/*.sh` and `*.md`. `.sh` files get
  0755, the rest 0644.
- **`apply` finds them** in the first of these that holds an `autopilot.sh`:
  - `dirname(bundle)/agent`, the installed layout;
  - `dirname(bundle)/../../..`, the repo, for `apps/cli/dist/blockodile.mjs`.

  If neither has one, apply says `no Autopilot engine beside the CLI: the agent isn't installed` and
  goes on.
- Luxon only, ESM `.js` specifiers, the hook fails closed (not touched), and no AI attribution.

## Rulings carried from the spec

- **Ruling (owner-visible): the state goes to `~/.local/state/blockodile`, not `~/.blockodile/agent`.**
  - **Why:** the policy hook blocks every agent session from `~/.blockodile/**`, the owner's own
    included, so Claude couldn't read a run's log.
  - **And:** a review showed that protecting the folder doesn't stop a determined run anyway.
- **Ruling: `status --json` gains `agent: { installed }` only; the text output lists the queue.**
  - **Why:** the engine asks `status --json` before every start. Listing the queue there would run the
    engine's `json` inside each of those checks.

## Review Focus

1. **`agent install --from` when the new config or state already exists:** it never overwrites. It
   says what it kept and copies only what's missing.
2. **A broken or untrusted installed engine:** `status` still prints the policy part and says the
   agent couldn't be read.
3. **`apply --off`:** it removes the engine files like every other file it wrote, from its record.
4. **The window on a Mac with no installed engine:** it uses the repo engine, as today.

---

### Task 1: `apply` installs the engine

**Files:**
- Modify: `apps/cli/src/commands/apply.ts`. Add `engineFiles(bundle)`, and copy each file in `on()`.
- Test: `apps/cli/src/commands/apply.test.ts`.

**Interfaces:**
- Produces: `export const engineDir = () => join(rootDir(), installDir(), 'lib', 'agent')`.
- Produces: `export function engineFiles(bundle: string): { rel: string; abs: string }[]`. It returns
  `[]` when there's no engine beside the bundle.

- [ ] **Step 1: Write the failing tests.**
  - `"installs Autopilot's engine beside the CLI, root-owned, and --off takes it away"`:
    - **Setup:** a fake repo tree around `process.argv[1]`, at `<root>/repo/apps/cli/dist/bundle.mjs`
      with `<root>/repo/autopilot.sh`, `hooks/protect-autopilot.sh`, `prompts/ticket.md`,
      `providers/code/github.sh`, `providers/code/github.md` and `config.example.env`, plus a
      `providers/README.txt`, which isn't copied.
    - **After apply:** each copied file is under `engineDir()` with its content, `.sh` files are mode
      0755 and the rest 0644, `README.txt` is absent, and `applied.json` lists them.
    - **After `--off`:** `engineDir()` is gone.
  - `"says the agent isn't installed when no engine is beside the CLI"`: the existing setup, with no
    tree. Apply still returns 0, and its output has `no Autopilot engine beside the CLI`.
- [ ] **Step 2: Run** `pnpm --filter @blockodile/cli exec vitest run src/commands/apply.test.ts`.
  Expected: the new tests fail.
- [ ] **Step 3: Implement it.** Copy each file with `put(join(engineDir(), rel), readFileSync(abs), mode)`,
  after the wrapper and before the agents' files.
- [ ] **Step 4: Run the CLI suite, the typecheck and lint.** Expected: green.
- [ ] **Step 5: Commit.**

### Task 2: The installed engine keeps your files in your home

**Files:**
- Modify: `autopilot.sh`. Add an `INSTALLED` check near `HERE`, and the defaults for
  `AUTOPILOT_CONFIG` and `STATE`.
- Test: `test/run.sh`, a new section `# installed`.

- [ ] **Step 1: Write the failing tests.**
  - **Setup:**
    - Copy the engine files into `$T/inst/lib/agent/` and touch `$T/inst/lib/blockodile.mjs`.
    - Run it with `HOME=$T/home`, with `AUTOPILOT_CONFIG` and `AUTOPILOT_STATE` unset and
      `BLOCKODILE_SETTINGS` kept.
  - **The tests:**
    - `json` creates `$T/home/.local/state/blockodile/items`, and nothing under `$T/inst/lib/agent/.state`.
    - `doctor` names `$T/home/.config/blockodile/config.env`.
    - With `AUTOPILOT_STATE=$T/elsewhere`, the environment still wins.
    - The repo copy run the same way still uses `$ROOT/.state`. Use `json` with `AUTOPILOT_STATE`
      unset in a subshell, on a copy of the repo engine in `$T/repo-copy`.
- [ ] **Step 2: Run `test/run.sh`.** Expected: the new tests fail.
- [ ] **Step 3: Implement it.** `INSTALLED=1` when `[ -f "$HERE/../blockodile.mjs" ]`. Then the two
  defaults use `$HOME/.config/blockodile/config.env` and `$HOME/.local/state/blockodile`.
- [ ] **Step 4: Run `test/run.sh`.** Expected: `all passed`.
- [ ] **Step 5: Commit.**

### Task 3: `blockodile` runs the agent

**Files:**
- Create: `apps/cli/src/commands/agent.ts`.
- Modify: `apps/cli/src/main.ts`. Add the commands and the help.
- Modify: `apps/cli/src/commands/status.ts`. Add the agent part.
- Test: `apps/cli/src/commands/agent.test.ts` and `status.test.ts`.

**Interfaces:**
- Consumes: `engineDir()` (Task 1).
- Produces:
  - `export const AGENT_COMMANDS: Record<string, string>`: `start`→`run`, plus `approve`, `reply`,
    `continue`, `retry`, `skip`, `cancel`, `pause`, `resume`, `tail` (same name).
  - `export function agentCommand(name: string, argv: string[]): number`.
  - `export function agentSetup(argv: string[]): number`, for `install [--from dir]`, `uninstall`,
    `doctor` and `trust`.

- [ ] **Step 1: Write the failing tests.**
  - Use a fake engine at `engineDir()/autopilot.sh`, a sh script that appends `$*` to a log and exits
    `$FAKE_RC` (default 0).
  - **Commands:**
    - `start ABC-1` runs `run ABC-1`, and `approve ABC-1` runs `approve ABC-1`.
    - The exit code passes through.
    - With no engine, it prints `the agent isn't installed: run sudo blockodile apply` and returns 1.
  - **`agent install --from <old>`:**
    - **Setup:** `<old>/config.env` and `<old>/.state/items/A.json`, with `HOME` a temp dir.
    - It copies both into `$HOME/.config/blockodile/config.env` and `$HOME/.local/state/blockodile/`.
    - Then the engine gets `trust-guards`, then `install`.
    - A second run with a changed `<old>/config.env` keeps the new one and says `kept`.
  - **The rest:** `agent doctor` runs `doctor`, and `agent trust` runs `trust-guards`.
  - **`status`:**
    - Text: with the fake engine answering `status` with a line, the text has `Agent:` and that line.
    - Text, no engine: `Agent: not installed`.
    - `--json` has `agent: { installed: true }`.
    - A failing engine `status`: the policy lines are still printed, plus `Agent: couldn't be read`.
- [ ] **Step 2: Run the CLI suite.** Expected: the new tests fail.
- [ ] **Step 3: Implement it.**
  - Running the engine: `spawnSync(engine, [mapped, ...argv], { stdio: 'inherit' })`, returning
    `status ?? 1`.
  - Status's text part: `spawnSync(engine, ['status'], { encoding: 'utf8', timeout: 10_000 })`.
- [ ] **Step 4: Run the CLI suite, the typecheck and lint.** Expected: green.
- [ ] **Step 5: Commit.**

### Task 4: The window drives the installed engine when there is one

**Files:**
- Modify: `apps/desktop/src/cli.rs`. `from_env` picks the paths through a pure
  `paths(env, installed: Option<PathBuf>, home: PathBuf)`.

- [ ] **Step 1: Write a failing unit test in `cli.rs`.**
  - With `installed = Some(dir)` and empty env:
    - `autopilot` is `dir/autopilot.sh`;
    - `config` is `home/.config/blockodile/config.env`;
    - `state` is `home/.local/state/blockodile`.
  - With `None`: the repo paths, as today.
  - With `AUTOPILOT_HOME` set: it wins over the installed engine.
- [ ] **Step 2: Run** `cargo test --manifest-path apps/desktop/Cargo.toml cli::`. Expected: FAIL.
- [ ] **Step 3: Implement it.** `installed` is
  `/Library/Application Support/Blockodile/lib/agent` (macOS) or `/opt/blockodile/lib/agent`, when
  its `autopilot.sh` exists.
- [ ] **Step 4: Run the desktop tests.** Expected: green.
- [ ] **Step 5: Commit.**

### Task 5: Docs, vault and the PR

- [ ] **Step 1: Update the docs.**
  - **`CLAUDE.md`:** "What Blockodile is" says Blockodile is the agent plus the policy, and lists the
    CLI's agent commands.
  - **`README.md`:** a "With Blockodile" part: `sudo blockodile apply`, then `blockodile agent
    install --from <this folder>`.
  - **The vault:** `cli.md` (the agent commands and the engine's install), the decision note, and
    `log.md`.
  - **The spec:** the state-location ruling.
- [ ] **Step 2: Run `pnpm format && make check && test/run.sh`, plus the desktop's `cargo test`.**
  Expected: green.
- [ ] **Step 3: Push, open the PR and review it.**
  - **The PR:** "blockodile runs the agent: apply installs Autopilot's engine, and the CLI starts,
    approves and steers it".
  - **The review:** `/pr-review-toolkit:review-pr` and `/ponytail:ponytail-review`. Fix every
    Critical and Important finding.
  - **The deploy steps:**
    1. `sudo blockodile apply` (from a build of this branch);
    2. `blockodile agent install --from /Users/…/blockodile`;
    3. the window then reads the installed engine.

# Blockodile, a local agentic IDE: what comes next — design

2026-12-02. Status: draft for the owner's approval. Part 2 built (2026-12-03). Part 1 built (2026-12-06). Part 3 built (2026-12-09), unsigned (the owner, 2026-12-06) and not released: first release on the owner's go.

## Intent

Blockodile is a local agentic IDE: you install it like an editor, open it, and it works your
tickets and reviews on your Mac. Three things come next:

1. Installing without `sudo`, with an opt-in lock behind the admin password.
2. A browser extension that is the menu bar panel in the browser. (It was also to guard AI sites
   with your local rules; the owner dropped the guard on 2026-12-03.)
3. A Homebrew cask: `brew install`, then open the app.

The guardrails stay: the hook still stops agents (secrets blocked by default, plus your own rules),
and Autopilot still refuses to run unguarded.

**Why.** The owner, 2026-12-02:
- On the one-time `sudo` install: "will people trust the sudo installation? you dont need sudo for
  vs code or stuff like that."
- "it would be cool if people can do something like `brew install blockodile` and get it."

**The window is the front door.** The 2026-11-13 agent design
(`2026-11-13-blockodile-agent-design.md`) made the window an optional viewer. Here the window is
what you install and open, and the CLI keeps working on its own (see Calls made by the designer).

## Goals

1. **Everything runs on your Mac.** Nothing Blockodile does needs a network service of its own.
2. **Installs like an editor.** `brew install pitis/tap/blockodile`, then open the app. No password
   prompt in the default install.
3. **Guardrails stay, with honest limits.** The default policy and your local rules still bind every
   agent the hook covers. Tampering is caught and Autopilot pauses. Preventing it outright is an
   opt-in that asks for the admin password once.
4. **The browser extension is the menu bar panel in the browser** (no AI-site guard: dropped by
   the owner, 2026-12-03).

## Non-goals

- The flow builder (a screen where users lay out the run's steps, with the injection roast as a step
  they can add). It's the next project, designed separately.
- Windows and Linux packages. The engine and the CLI keep working there from a clone.

## Anti-goals (a failure even if it works)

- An admin-password prompt in the default install.
- A network port on the Mac for the extension to talk to.
- Anything that weakens the default secret blocking.
- Data leaving the Mac that the person didn't send.

## Constraints found

- **Claude Code reloads settings, hooks included, mid-session.** Its settings docs: Claude Code
  "watches your settings files and reloads them when they change, so it applies most edits to the
  running session without a restart, including edits to `permissions`, `hooks`…". So a hook in
  `~/.claude/settings.json` can be switched off by the session it guards.
- **A repository can switch hooks off.** In `-p` (Autopilot's runs) Claude Code "treats the folder
  as trusted, so hooks committed in a repository's `.claude/settings.json` run", and
  `disableAllHooks` is read "after settings precedence applies". A repo's committed settings can
  set it.
- **`--settings` outranks project, local and user files** (below managed). Autopilot already gives
  every run `--settings $STATE/run-settings.json`, which registers `hooks/protect-autopilot.sh`
  (`run_settings` in `autopilot.sh`). That it registers hooks is proven by use, though the hooks
  docs only mention `--settings` for `disableAllHooks`.
- **Managed hooks can't be removed by lower levels** ("user, project, and local settings add their
  own hooks without removing managed ones"), and `allowManagedHooksOnly` blocks every other hook.
  That's today's root-owned install (`sudo blockodile apply`), and it becomes the opt-in lock.
- **The app is ad-hoc signed** (`scripts/make-app.sh`: `codesign --sign -`). A downloaded ad-hoc
  app is stopped by Gatekeeper on first open, and a Homebrew tap's download URL must be public.
- Editing `autopilot.sh`, `hooks/*`, `prompts/*` or `providers/*` trips Autopilot's guard hashes:
  each PR that does says the owner approves it in the window (or `./autopilot.sh trust-guards`).

## Approaches

**The install.** Decided in conversation, 2026-12-02:
- (A) Keep the one-time `sudo` install: tamper-proof, but an editor asking for root looks wrong.
- (B) No `sudo`, nothing else: the guardrails become suggestions.
- (C) **Chosen:** no `sudo` by default, catch tampering instead of preventing it, and an opt-in
  "Lock with admin password". The owner: "C, yes".

  C was offered with the claim that Claude Code freezes hooks at session start. The docs say the
  opposite (Constraints). The design below makes up for that with the `--settings` layer for
  Autopilot's runs. The owner hears this correction with the design.

**How the extension reaches the Mac.** Decided by the designer (the owner gave the outcome, not the
how):
- **Chrome native messaging (chosen).** Chrome starts a Blockodile helper on demand over stdin and
  stdout. No port, only the extension's ID may connect, and it works with the window closed.
- A local HTTP port in the window: it needs the window open, and any web page can probe the port.
- No link at all (the guard only): it loses the panel, which is what the owner asked for.

**What the extension does.** Both the panel and the AI-site guard on local rules (the owner: "yes").
Overruled by the owner on 2026-12-03: the extension is the panel only, with no guard.

## Design

Three PRs, in this order (one feature = one PR). No GitHub issues for them: Autopilot works this
repository's issues, and an issue would start a second run of the same work.

### Part 1: Install without `sudo`

- **`blockodile apply` runs as you.** It writes each agent's user-level hook, merging into the file
  and keeping what's there:
  - Claude Code: `~/.claude/settings.json`;
  - Codex, Gemini CLI, Cursor: their user-level hook files, taken from each vendor's docs (today's
    code writes their managed files only).
- **The CLI and the engine live in the app bundle** (Part 3) and are linked into Homebrew's `bin`.
  The engine records the CLI's absolute path when it's installed and calls it by that path, never via
  `PATH` (a run controls its own `PATH`).
- **Autopilot's runs get the guard through `--settings`.** `run_settings` adds the policy hook beside
  `protect-autopilot.sh`, and `"disableAllHooks": false`. Because `--settings` outranks the project,
  local and user files, neither a repo's committed settings nor a run's edit of
  `~/.claude/settings.json` turns the guard off for that run. Runs start only when the CLI is
  installed and answers `status --json` (the user-level hook is for the person's own sessions;
  missing, it's a warning, not a stop).
- **Tampering is caught.**
  - Autopilot's guard hashes (`guard_sums`) cover `~/.blockodile/rules.json`. A change between runs
    pauses Autopilot until approved, as any guard change does.
  - `status`, the window's Health and the menu bar warn when the user-level hook is missing or
    `disableAllHooks` is on in user settings, with a one-click Reinstall.
  - `~/.claude/settings.json` isn't hashed: the person edits it all the time.
- **A run can't start an unguarded agent, as far as text can tell.** The policy hook refuses, in
  Autopilot's runs, a command that starts `claude` with `--settings`, `disableAllHooks` or
  `CLAUDE_CONFIG_DIR`, and any write to `~/.claude/settings*.json`. A determined run can get around
  text checks (the builder check, 2026-12-02: `claude -p --settings '{"disableAllHooks": true}'`
  leaves no file changed, so nothing is caught after the run). The Lock closes this: managed hooks
  can't be switched off from below.
- **The opt-in lock.** Settings → Safety → "Lock with admin password" runs today's root install
  behind macOS's password dialog (`install.rs` already does this). It writes the managed hook only,
  **not** `allowManagedHooksOnly`: the managed hook already can't be removed from below, and
  `allowManagedHooksOnly` would block the person's other hooks and holds Autopilot today
  (`policy_why`'s `hooksLocked`). The locked hook runs the root-owned copy of the CLI, so after a
  `brew upgrade` the window asks for the password again to refresh it (only for people who locked).
  "Unlock" removes the managed files, asking again.
- **Upgrades.** A `brew upgrade` replaces the engine's guard files in the app bundle, so Autopilot
  pauses until you approve the new version in the window (one click), as for any guard change.
  `guard_sums` also covers the CLI the run's hook calls, which now sits in a folder you own. Once
  releases are signed (see Open questions), a version whose Developer ID signature verifies could be
  trusted without the click: later.
- **Limits, written in the vault and the README:**
  - Within one run, the run can still edit `rules.json` or the user settings. It's caught after the
    run, not during it.
  - Sessions the person starts outside the window get only the user-level hook, which a repo can
    switch off. The window's Claude Code launcher passes the same `--settings` layer. Other launchers
    and other agents can't.

### Part 2: The extension, the menu bar in the browser (built)

Built 2026-12-03 (`apps/extension`; `docs/vault/wiki/architecture/extension.md`). As built, Chrome
starts `blockodile` itself with the extension's origin as its first argument (no `native-host`
command), `act` takes the window's item actions (approve, continue, retry, skip, run, unpause,
pause) plus the switch, Check GitHub and Open (Cancel isn't offered, as the window's panel doesn't
offer it either), and the manifest sits in Chrome's system folder (see Calls made by the designer).
The popup is heroui-vue at HeroUI's own look, its only change the lime accent (the owner,
2026-12-03). There is no guard on AI sites: the owner dropped it, so the helper answers only
`state` and `act`.

A new Chrome extension in the monorepo, built on what the window and core already have.

- **The toolbar icon** has the menu bar icon's states (`model::bar_icon`): failed read, needs you,
  stopped, running, queued, all done.
- **The popup** shows what the menu bar panel shows (`Desktop::bar_panel`), in the window's look:
  needs you, running with its step, queued, My PRs. Its actions are Open (the item's ticket or PR),
  Continue, Pause, Cancel and Approve. Approve still goes through the engine's macOS dialog
  (`confirm_approval`), so a web page can't approve anything.
- **The helper:** a `blockodile native-host` CLI command speaking Chrome's native messaging
  (length-prefixed JSON on stdio). Its manifest goes in
  `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/`, written by `apply`, with
  `allowed_origins` set to the extension's ID (pinned with a `key` in the extension's manifest). It
  answers a fixed set of messages, nothing else:
  - `state`: the engine's `json`;
  - `act`: `continue | pause | cancel | approve | open`, for an item id checked as the engine's
    `valid_id` checks it;
- **Getting it into Chrome.** v1: "Load unpacked" from the app bundle, with the steps in Settings.
  Publishing to the Chrome Web Store comes later and is the owner's call (designer's call).

### Part 3: `brew install`

- **A cask, `blockodile`**, in a new public tap `pitis/homebrew-tap`:
  `brew install pitis/tap/blockodile`.
  - It installs the app into `/Applications`, links the CLI with `binary`, and has
    `depends_on formula:` node, jq, bash and herdr (all in homebrew/core).
  - Plain `brew install blockodile` needs the official homebrew/cask, which asks for a notable
    project and a signed, notarized app. That comes later.
- **On first open**, Welcome runs `blockodile apply` (no `sudo`) with a click, then "Set up
  Autopilot".
- **A release** is `make release`, run by hand (there's no CI): build the app, sign and notarize it
  (see Open questions), zip it, upload it as a public download, and update the cask's `version` and
  `sha256`.
- **The installed layout** is already the engine's `INSTALLED` one: config in
  `~/.config/blockodile/`, state in `~/.local/state/blockodile/`. The engine runs from the app
  bundle.

## Left to the builder

- Exact vendor user-level hook files for Codex, Gemini CLI and Cursor (from their docs; mark each
  untested, as today).
- Where the extension sits in the workspace, and its build.
- The popup's layout details, matched to the menu bar panel.
- The release script's details, and arm64-only vs universal (start arm64).

## Calls made by the designer (the owner can overrule)

From the builder check, 2026-12-02:
- **Local rules stay as they are** (`commands`, `mcp.block`, `protectedFiles`; stricter only).
- **The Lock is the managed hook only**, and needs the password again after an upgrade (Part 1).
- **Upgrades pause Autopilot for one Approve click** until releases are signed (Part 1).
- **The window is the front door; one cask, no CLI-only formula.** "The CLI keeps working on its
  own" means its commands work with the window closed, through the cask's `binary` link. A clone
  still runs the CLI and the engine on Linux. The engine lives in the app bundle.
- **Nested unguarded sessions:** text refusals in the hook plus the Lock, and the limit is written
  down (Part 1).
- **The extension's host manifest sits in Chrome's system folder**,
  `/Library/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json`, not the user folder Part 2
  names (2026-12-03): `apply` runs as root today, so the manifest is root-owned and recorded like
  everything else it writes. That doesn't stop it being shadowed: Chrome reads the user folder
  first, so anything running as the person can point the extension at another host there. That
  host gets every request the extension sends, so it can show a made-up queue and badge. It gains
  no approval power from the extension: Approve is still the engine's own dialog
  (`confirm_approval`), and anything that can write that manifest already runs as the person. Part 1 moves the manifest to the user folder with the rest.

## Open questions for the owner

1. **Signing and downloads (Part 3 only).** Without an Apple Developer ID ($99 a year) and
   notarization, macOS blocks the downloaded app on first open, and the person has to allow it in
   System Settings → Privacy & Security. The cask's download needs a public home: this repository's
   GitHub Releases, or Releases on the public `pitis/homebrew-tap`.

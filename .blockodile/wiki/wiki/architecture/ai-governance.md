---
type: architecture
project: blockodile
tags: [ai-governance, policy, secrets, cli, traps]
created: 2026-10-29
updated: 2026-12-27
sources:
  [
    apps/cli/rust/src/policy.rs,
    apps/cli/rust/src/secrets.rs,
    apps/cli/rust/src/files.rs,
    apps/cli/rust/src/local.rs,
    apps/cli/rust/src/hook.rs,
  ]
---

# AI governance: the policy

Blockodile guards every coding agent on your Mac with one policy: the CLI's default plus
this Mac's `~/.blockodile/rules.json`. The hook enforces it on every action:
[[wiki/architecture/cli|the CLI]]. The window's Rules panel shows the two as "The default" and
"Yours", with the hook's latest decisions: [[wiki/architecture/desktop-dock|the dock]]. What comes
next (the first release, on the owner's go): [[wiki/decisions/2026-12-06-brew-install|brew install]],
`docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`.

## The default policy

It is `Policy::default` (`policy.rs`).

- **Secrets are blocked** (`secrets.action: block`) in a prompt and in every tool call's input,
  a command included.
- **An ask nobody can answer is blocked** (`agents.unattended.ask: block`): in an unattended run
  an ask rule matched as written blocks.
- **`~/.blockodile/**` is always protected** (`BUILT_IN_PROTECTED` in `files.rs`), whatever the
  rules say: the hook's own rules and log live there.
- No command, MCP or file rules of its own.

`Policy` also has knobs the default leaves off and `rules.json` can't set: `models` and an MCP
allowlist. Those for sites, `noBypass` and `lockHooks`, which nothing ever set, went with the TypeScript CLI.

Decisions are `allow | ask | warn | block`. A `Verdict` that allows names no
rule; any other names the rule that decided it.

## This Mac's rules

`~/.blockodile/rules.json` (`local.rs`), written by hand. It can only add restrictions:
`commands.block`, `commands.ask`, `mcp.block`, `protectedFiles`. Strict keys: a typo is an error,
not a rule dropped. A file that can't be read or parsed blocks every agent action, and `status`
says why. The hook decides with the default, then again with these added, and keeps the stricter
answer, named `local:<rule>` ("local rule" in the message). Why: the
[[wiki/decisions/2026-11-02-local-rules-and-decision-log|local rules decision]].

## The decision log

`~/.blockodile/decisions.jsonl` (`local.rs`): one line per ask, warn or block, never an
allow. When, which agent, the kind of action, the decision, the rule, and the agent's id for the
tool call. Never the command, file or prompt. The last 1,000 are kept. The Rules panel and the
chat read it. It holds sources (`claude-code`, `codex`, `gemini-cli`, `cursor`),
kinds (`command`, `mcp`, `model`, `secret`, `file`, `error`) and decisions
(`ask | warn | block`). `clean_run_tag` cleans `BLOCKODILE_RUN` for it: no control characters, 120
characters, secrets masked, empty is none.

## The policy code (`apps/cli/rust/src`)

`packages/core` holds only what the browser extension needs ([[wiki/architecture/extension|extension]]).

- **`policy.rs`**: `evaluate_command`, `evaluate_mcp`, `evaluate_model`, `evaluate_secrets`,
  `evaluate_file`. `with_local` (`local.rs`) adds `rules.json`, trimmed and deduped.
  - Command rules match each segment's head raw, or with wrappers unwrapped (`sudo command env
    exec nohup time nice` and more, options that take a value included) and shell keywords
    skipped. `COMMAND_WRAPPERS` includes zsh's precommand modifiers (`noglob`, `nocorrect`, `-`),
    `coproc`, `builtin` and `repeat N`. The CLI's shell parser uses it too.
  - A word known only at run time is a sentinel (`RUN_TIME_WORD`, `RUN_TIME_WORDS`). A rule that
    matches only through one asks, never blocks or allows. `is_rule_ask` tells an ask rule matched
    as written from such an ask: the hook blocks the latter in an unattended run.
  - Commands come already split, from the shell parser (`shell.rs`).
- **`files.rs`**: `file_matches`. `*` stays within a name, `**` crosses folders, a folder pattern
  covers the folder itself. Case-insensitive everywhere (macOS opens `.ENV` as `.env`). A relative
  pattern with a `/` (`config/master.key`) is a path suffix at any depth, as Claude Code's native
  rule reads it.
- **`secrets.rs`**: 9 secret types. A private key matches a whole PEM block with any label.
  `find_secrets` is linear: the JWT pattern starts only where a run of `[\w-]` starts (a plain
  `\beyJ…` restarts after every `-` and takes ~100 s on 512 kB of `eyJ-`), and overlaps are found
  in one sweep. Tests hold every pattern under 250 ms on 512 kB of adversarial input. `redact`
  masks, fits the result into `max` around the first marker, then re-checks: a cut can create a
  match, so it masks and re-fits up to 10 times; a secret still found after that makes it return
  `[REDACTED]`. Its output is at most `max` long. The JWT's skipped prefix is the named group
  `skip`, so another pattern's groups can't move a match's start.

## Traps

- **The secret shapes are written twice**: `secrets.rs` and the engine's `JQ_REDACT`.
  `apps/cli/test/secrets.test.ts` runs the same samples through both.

## Open for the owner

- **The Lock (`sudo blockodile apply --lock`) is untried on real system paths.** Settings →
  Safety runs it as root behind macOS's admin dialog on the Mac it's clicked on; not yet clicked
  on the owner's. `blockodile apply` (no sudo) is what Install runs (2026-12-06).
- **What a run can still do, with your hook only** ([[wiki/decisions/2026-12-06-install-without-sudo|install without sudo]]):
  get past the text checks and change `rules.json` (caught after it, by the guards) or your
  settings (only a hook taken out or `disableAllHooks` on is noticed after it, as the warning); a session
  started outside the window has only your settings' hook, which a repo's settings can switch off;
  a determined run gets past the text checks. The Lock closes the last two. A run's own plain
  `claude -p` has only your settings' hook (none before `blockodile apply`): refusing it in runs is
  the owner's call. Each agent's support mark says "tested" (Claude Code) or "from docs, untested".

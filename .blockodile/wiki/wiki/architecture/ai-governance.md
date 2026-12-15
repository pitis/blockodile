---
type: architecture
project: blockodile
tags: [ai-governance, policy, secrets, cli, traps]
created: 2026-10-29
updated: 2026-12-06
sources:
  [
    packages/core/src/site.ts,
    packages/core/src/policy.ts,
    packages/core/src/secrets.ts,
    packages/core/src/files.ts,
    packages/core/src/audit.ts,
    apps/cli/src/local-rules.ts,
    apps/cli/src/decision-log.ts,
    apps/cli/src/commands/hook.ts,
  ]
---

# AI governance: the policy

Blockodile guards every coding agent on your Mac with one policy: core's `DEFAULT_POLICY` plus
this Mac's `~/.blockodile/rules.json`. The hook enforces it on every action:
[[wiki/architecture/cli|the CLI]]. The window's Rules panel shows the two as "The default" and
"Yours", with the hook's latest decisions: [[wiki/architecture/desktop-dock|the dock]]. What comes
next (the first release, on the owner's go): [[wiki/decisions/2026-12-06-brew-install|brew install]],
`docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`.

## The default policy

`DEFAULT_POLICY` (`policy.ts`) is deeply frozen: every caller shares the one object.

- **Secrets are blocked** (`secrets.action: block`) in a prompt and in every tool call's input,
  a command included.
- **An ask nobody can answer is blocked** (`agents.unattended.ask: block`): in an unattended run
  an ask rule matched as written blocks.
- **`~/.blockodile/**` is always protected** (`BUILT_IN_PROTECTED` in `files.ts`), whatever the
  rules say: the hook's own rules and log live there.
- No command, MCP or file rules of its own.

The format also has knobs the default leaves off and `rules.json` can't set: approved sites and
`blockOtherAi`, `models`, `noBypass`, `lockHooks`, an MCP allowlist.

Decisions are `allow | ask | warn | block`. A `Verdict` is a discriminated union: an allow names no
rule, anything else names the rule that decided it.

## This Mac's rules

`~/.blockodile/rules.json` (`local-rules.ts`), written by hand. It can only add restrictions:
`commands.block`, `commands.ask`, `mcp.block`, `protectedFiles`. Strict keys: a typo is an error,
not a rule dropped. A file that can't be read or parsed blocks every agent action, and `status`
says why. The hook decides with the default, then again with these added, and keeps the stricter
answer, named `local:<rule>` ("local rule" in the message). Why: the
[[wiki/decisions/2026-11-02-local-rules-and-decision-log|local rules decision]].

## The decision log

`~/.blockodile/decisions.jsonl` (`decision-log.ts`): one line per ask, warn or block, never an
allow. When, which agent, the kind of action, the decision, the rule, and the agent's id for the
tool call. Never the command, file or prompt. The last 1,000 are kept. The Rules panel and the
chat read it. Its types are `audit.ts`'s: sources (`claude-code`, `codex`, `gemini-cli`, `cursor`,
`browser`, which nothing writes today), kinds (`command`, `mcp`, `model`, `site`, `secret`, `file`, `error`) and decisions
(`ask | warn | block`). `cleanRunTag` cleans `BLOCKODILE_RUN` for it: no control characters, 120
characters, secrets masked, empty is none.

## Core (`packages/core`)

- **`site.ts`**: `normalizeSite` (a host from a URL or bare host, else `null`); `hostMatches`
  (subdomains match; trailing dots are stripped with a loop, since `/\.+$/` is quadratic on a run
  of dots); `KNOWN_AI_HOSTS`, the AI chat sites `evaluateSite` blocks under `sites.blockOtherAi` (no hook
  calls it yet).
- **`policy.ts`**: `policyOutputSchema` (the plain shape, no transforms) and `policySchema`
  (strict, normalising, piped into the output schema: an unknown key such as `sites.aproved` is an
  issue at that path). `parsePolicy` returns the policy or its issues. `withLocal` (in the CLI)
  adds `rules.json` through `policySchema`, so local rules are trimmed and deduped like the rest.
  Evaluators: `evaluateCommandSegments`, `evaluateMcp`, `evaluateModel`, `evaluateSite`,
  `evaluateSecrets`, `evaluateFile`.
  - Command rules match each segment's head raw, or with wrappers unwrapped (`sudo command env
    exec nohup time nice` and more, options that take a value included) and shell keywords
    skipped. `COMMAND_WRAPPERS` includes zsh's precommand modifiers (`noglob`, `nocorrect`, `-`),
    `coproc`, `builtin` and `repeat N`. The CLI's shell parser uses it too.
  - A word known only at run time is a sentinel (`RUN_TIME_WORD`, `RUN_TIME_WORDS`). A rule that
    matches only through one asks, never blocks or allows. `isRuleAsk` tells an ask rule matched
    as written from such an ask: the hook blocks the latter in an unattended run.
  - `evaluateCommand` is a naive splitter (at `&& || ; | & \n`) for callers with no shell parser.
    Not parsed, so not matched: quotes, `$(...)`, backticks, `bash -c` strings, `env -S`, long
    options with a separate value (`sudo --user root …`), aliases and functions. The CLI passes
    segments from its own parser instead.
- **`files.ts`**: `fileMatches`. `*` stays within a name, `**` crosses folders, a folder pattern
  covers the folder itself. Case-insensitive everywhere (macOS opens `.ENV` as `.env`). A relative
  pattern with a `/` (`config/master.key`) is a path suffix at any depth, as Claude Code's native
  rule reads it.
- **`secrets.ts`**: 9 secret types. A private key matches a whole PEM block with any label.
  `findSecrets` is linear: the JWT pattern starts only where a run of `[\w-]` starts (a plain
  `\beyJ…` restarts after every `-` and takes ~100 s on 512 kB of `eyJ-`), and overlaps are found
  in one sweep. Tests hold every pattern under 250 ms on 512 kB of adversarial input. `redact`
  masks, fits the result into `max` around the first marker, then re-checks: a cut can create a
  match, so it masks and re-fits up to 10 times; a secret still found after that makes it return
  `[REDACTED]`. Its output is at most `max` long. The JWT's skipped prefix is the named group
  `skip`, so another pattern's groups can't move a match's start. The re-check passes are
  `redactWithin`'s, which the package doesn't export.

## Traps

- **A new policy field goes into both schemas.** Missing from the output schema, it is stripped
  (the pipe strips it); missing from the input schema, every parse fails.
- **`policySchema` has transforms that can't become JSON Schema.** Anything that must describe the
  shape uses `policyOutputSchema`.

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

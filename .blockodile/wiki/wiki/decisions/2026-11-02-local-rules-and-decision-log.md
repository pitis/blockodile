---
type: decision
project: blockodile
tags: [cli, hook, desktop, privacy]
created: 2026-11-02
updated: 2026-12-03
sources: [apps/cli/src/local-rules.ts, apps/cli/src/decision-log.ts, apps/cli/src/commands/hook.ts]
---

# This Mac's rules and the hook's decision log (2026-11-02)

**Status:** built: the hook enforces the rules and keeps the log; the window's Rules panel shows
both.

The owner's answers (2026-11-02), for the window's rules feed (local data only):

- **What the hook's local log keeps:** asks, warns and blocks only, never an allow; per line the
  time, agent, kind of action, decision and rule. **No command, file or prompt text**, even
  redacted. The last 1,000 lines. Chosen over keeping a redacted snippet, and over "every
  decision, allows included", as the least sensitive file on disk.
- **Rules written in a file are enforced by the hook, stricter only:** they can add command
  block and ask rules, MCP servers to block and protected files; nothing that could loosen the
  default policy (no allow lists, models, sites or unattended setting). **A file that can't be
  read fails closed** (every agent action blocked until it's fixed; `blockodile status` says
  so). Chosen over "shown only".
- The file is `~/.blockodile/rules.json`, not the window's `settings.json`: a typo while editing a
  chord there would then block every agent.
- A local rule's ask, warn or block is logged like any other, as `local:<rule>`.
- **Open, for the owner:** a local protected _name_ pattern (no folder) can be read by a
  folder-wide search under Claude Code, since `apply` writes native denies for the default
  policy's patterns only. Blocking such searches in the hook would block every Grep in a repo
  holding a matching file. Documented in the CLI page's traps until the owner decides.

The modules library was skipped the same day: no downloading modules from the third-party
AlekDob/blockodile-modules into the window.

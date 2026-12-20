# One agent configuration for every agent (`blockodile sync`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Status:** proposed. Not approved to build: the owner decides.

**Goal:** a repository keeps one copy of its agent instructions and skills, and every agent
Blockodile supports (Claude Code, Codex, Gemini CLI, Cursor) reads that copy in the place it
looks, the way one rules set serves every model in Cursor.

**Why:** the ways people share configuration today break.

- Codex's import from Claude Code copies `CLAUDE.md` to `AGENTS.md` and `.claude/skills/` to
  `.agents/skills/` once, renaming "Claude" to "Codex" in the text. In one workspace it
  produced paths that don't exist (`.Codex/worktrees/`, `.Codex/skills/<name>/…`),
  and the copies drift from their source from then on.
- An `AGENTS.md` that holds only `@CLAUDE.md` (this repository until this PR) relies on Claude
  Code's import syntax. Codex does not expand it, so it reads one line. **Unverified** for
  Gemini CLI and Cursor.
- A skill made for one agent loads in the others: three image-generation skills that need
  Codex's image tool loaded in Claude Code, which has none.
- Agents look in different places. Claude Code reads `CLAUDE.md` in every folder above the working
  directory; Codex reads `AGENTS.md` only from the git root down. A workspace of nested
  repositories (a root holding `repos/*` and `worktrees/*` checkouts) gives Codex none of the
  workspace's rules unless something points it there, today a hand-written line in
  `~/.codex/AGENTS.md`.

Blockodile already gives its own runs the project's `.blockodile/instructions.md` and
`.blockodile/skills/` (`autopilot.sh`, `apps/cli/src/readiness.ts`). This plan covers the other
case: an agent you open yourself in the repository, reading its own files.

**Architecture:** a new command, `blockodile sync [<repo>]` (`apps/cli/src/commands/sync.ts`).
Each agent's file locations go on its existing `Adapter` (`apps/cli/src/agents/types.ts`) as an
optional `config` part: the instructions file name it reads and the skills folder it reads. One
source per kind, and links for the rest; never a copy, never a text rewrite.

- **Instructions:** the source is whichever of `CLAUDE.md` and `AGENTS.md` is a real file. Each
  other agent's file becomes a relative link to it (`AGENTS.md` for Codex and Cursor, `CLAUDE.md`
  for Claude Code, Gemini CLI's file per task 1).
- **Skills:** the source is `.agents/skills/<name>/`. An agent that reads another folder gets one
  link per skill (`.claude/skills/<name>` → `../../.agents/skills/<name>`), so a skill can be left
  out for one agent: `.agents/sync.json`, `{"exclude": {"claude-code": ["image-to-code"]}}`
  (strict keys, as `rules.json`).
- **Fail closed:** a real file or folder where a link belongs, with different content, stops the
  command and names it; `sync` never overwrites one. Same content: replaced by the link.
- **`--check`:** changes nothing, lists every difference from the wanted state, exits 1 if there
  is one. Usable from a repository's own checks.

**Not in this version:** subagent definitions (`.claude/agents/*.md` vs `.codex/agents/*.toml`)
and MCP servers (`.mcp.json` vs `.codex/config.toml`) need generated files in different formats,
and MCP entries carry secrets; user-level files (`~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`),
where other tools (gortex) write their own blocks; nested-repository workspaces, where an
agent that stops at the git root needs a pointer to the workspace's rules. Each is a later plan if
this one is built and used.

**Tech Stack:** TypeScript (apps/cli, Vitest).

## Tasks

- [ ] **1. Confirm where each agent reads.** From each agent's own documentation, record: the
  instructions file name and whether a link to it is followed; the skills folder in the
  repository. Open points: Codex reading `.agents/skills/`; Gemini CLI's file name (`GEMINI.md`,
  or a setting that names `AGENTS.md`); Cursor reading `AGENTS.md`. Write them in a dated
  decision note, `wiki/decisions/YYYY-MM-DD-agent-config-sync.md`.
- [ ] **2. Adapter `config`.** Add the optional `config` part to `Adapter`, filled for the four
  adapters from task 1. Test: each adapter's values.
- [ ] **3. Plan, then act.** `sync.ts` first computes the actions (link, replace same-content
  file, refuse) from the repository and `.agents/sync.json`, then applies them. Tests with a
  scratch repository: links are created and relative; a differing real file stops the run and
  changes nothing; an excluded skill gets no link and a stale link to it is removed; a second
  run changes nothing.
- [ ] **4. Verify import after sync.** In a scratch repository without
  `.blockodile/instructions.md`, run `blockodile processes import` after syncing in each
  direction. Check that the importer in `apps/cli/src/commands/processes.ts` skips the
  relative alias and imports the regular file once. Keep the tests for dangling links,
  cycles and targets outside the repository.
- [ ] **5. `--check`.** Same plan, no changes, exit 1 on any difference. Test: clean repository
  exits 0; one stale copy exits 1 and names it.
- [ ] **6. Docs.** README command list; `wiki/architecture/cli.md` and a link in `index.md`;
  `log.md`.

## Success criteria

- In a repository that has `CLAUDE.md` and a skills folder, one `blockodile sync` leaves Claude
  Code and Codex reading the same instructions and skills, with no copied text.
- `blockodile sync --check` exits 0 right after, and 1 after someone replaces a link with a copy.
- No run overwrites a file whose content differs from the source.

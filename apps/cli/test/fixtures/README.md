# Hook payload fixtures

What each agent sends a pre-action hook on stdin. Adapter tests read these. A fixture with
`"_source": "docs"` was written by hand from the vendor docs, not recorded.

Recorded: **Claude Code 2.1.314** (2026-10-30), with `BLOCKODILE_RUN=REC-1` set, a recorder
script as `PreToolUse` (matcher `*`) and `UserPromptSubmit` hook. Scrubbed: home and project
paths (`/Users/dev/...`), session, prompt and tool-use ids. `env-headless.json` and
`env-interactive.json` are the `BLOCKODILE_*`/`CLAUDE*` variables the hook saw (secret-like
names dropped). The `-interactive` fixtures come from a real `claude` session in tmux.

## To record

| Agent                   | Status                                                                                                                                                                                                                                                                                       |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Gemini CLI 0.39.1       | Installed but cannot run: Google returns `UNSUPPORTED_CLIENT` for Gemini Code Assist for individuals ("migrate to Antigravity"). Fixtures are from the docs. Record on a machine with a Workspace or API-key login. Headless also needs `--skip-trust` or `GEMINI_CLI_TRUST_WORKSPACE=true`. |
| Codex CLI               | Not installed. Docs fixtures. Record once `codex` is installed.                                                                                                                                                                                                                              |
| Cursor (`cursor-agent`) | Not installed. Docs fixtures. Record once installed.                                                                                                                                                                                                                                         |

## Answers

|                                   | Claude Code (recorded)                                                                                              | Gemini CLI (docs)                       | Codex (docs)                               | Cursor (docs)                                         |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------- | --------------------------------------- | ------------------------------------------ | ----------------------------------------------------- |
| Shell                             | `Bash` (`tool_input.command`)                                                                                       | `run_shell_command`                     | `Bash`                                     | `beforeShellExecution` (`command`)                    |
| Read                              | `Read` (`file_path`)                                                                                                | `read_file`                             | none (via shell)                           | `beforeReadFile` (`file_path`, `content`)             |
| Edit                              | `Edit` (`file_path`, `old_string`, `new_string`)                                                                    | `replace`                               | `apply_patch` (matches `Edit`/`Write` too) | none                                                  |
| Write                             | `Write` (`file_path`, `content`)                                                                                    | `write_file`                            | `apply_patch`                              | none                                                  |
| Grep / Glob                       | `Grep` (`pattern`) / `Glob` (`pattern`)                                                                             | `grep_search` / `glob`                  | none                                       | none                                                  |
| MCP                               | `mcp__<server>__<tool>`                                                                                             | `mcp_<server>_<tool>` (+ `mcp_context`) | `mcp__<server>__<tool>`                    | `beforeMCPExecution` (`tool_name`, `mcp_server_name`) |
| `BLOCKODILE_RUN` reached the hook | **yes**, headless and interactive                                                                                   | unconfirmed                             | unconfirmed                                | unconfirmed                                           |
| Headless vs interactive           | **no payload field.** Env: `CLAUDE_CODE_ENTRYPOINT` = `sdk-cli` / `cli`, `CLAUDE_CODE_SESSION_ATTENDED` = `0` / `1` | unknown                                 | unknown                                    | unknown                                               |
| `model` field                     | **no**                                                                                                              | no                                      | yes (`model`)                              | yes (`model`)                                         |

Claude Code payload keys: `session_id`, `transcript_path`, `cwd`, `prompt_id`,
`permission_mode`, `effort.level` (not on `UserPromptSubmit`), `hook_event_name`, `tool_name`,
`tool_input`, `tool_use_id`; interactive also has `scratchpad_dir`. `UserPromptSubmit` adds
`prompt`.

## Answer formats (vendor docs)

**Claude Code** (https://code.claude.com/docs/en/hooks). Exit 2 blocks (stderr is the reason;
it still blocks if JSON is also printed). Exit 0 with no output = no decision. JSON on exit 0:

```json
{
  "hookSpecificOutput": {
    "hookEventName": "PreToolUse",
    "permissionDecision": "deny",
    "permissionDecisionReason": "..."
  }
}
```

`permissionDecision` is `allow`, `deny`, `ask` (prompts the user; the reason is shown there)
or `defer` (`-p` only). Precedence `deny > defer > ask > allow`. `UserPromptSubmit` blocks with
`{ "decision": "block", "reason": "..." }` or exit 2. There is no warn: print nothing, or add
`additionalContext`.

**Gemini CLI** (https://geminicli.com/docs/hooks/reference/). Exit 0 with JSON on stdout (only
the JSON), exit 2 blocks (stderr is the reason), other codes are warnings and the call goes on.
`{ "decision": "deny", "reason": "..." }` (`allow`; `block` is an alias). No `ask` documented.
Hooks live under `hooks` in `settings.json` (`BeforeTool`, `BeforeAgent`; entries
`{ matcher?, hooks: [{ type: "command", command, timeout? }] }`); no separate switch.

**Codex** (https://learn.chatgpt.com/docs/hooks, ex developers.openai.com/codex/hooks). Same
shape as Claude Code: `hookSpecificOutput.permissionDecision: "deny"` + reason, or the older
`{ "decision": "block", "reason": "..." }`; exit 2 blocks. `"ask"` is parsed but unsupported:
Codex reports the hook failed and the tool call continues.

**Cursor** (https://cursor.com/docs/hooks). `beforeShellExecution` / `beforeMCPExecution`:
`{ "permission": "allow" | "deny" | "ask", "user_message", "agent_message" }`. `beforeReadFile`:
`permission` allow/deny. `beforeSubmitPrompt`: `{ "continue": true | false, "user_message" }`.
Exit 2 blocks; invalid JSON on a permission hook also blocks.

None of the four has a "warn" answer: a warn is an allow plus an audit event.

## Adapter decisions (docs, 2026-10-30)

- No usable `ask` in Gemini or Codex, nor in Cursor's `preToolUse`, `beforeReadFile` and
  `beforeSubmitPrompt`: `decide` makes an ask a block there (Cursor asks for shell and MCP only).
- Gemini hook `timeout` is in milliseconds.
- Codex `requirements.toml` cannot allow an MCP server by name (it takes `command`/`url`), so
  none is written. Codex `write_stdin` skips `PreToolUse`: `unified_exec = false` is written.
- No agent documents a headless env var; `BLOCKODILE_RUN` is the only marker.
- Cursor `preToolUse` (matcher `Write|Delete|Grep|Read`): the docs give only Shell's
  `tool_input`, so a Write/Delete/Read naming no path is blocked. With `failClosed: true`, "no
  output" blocks, so Cursor's allow answers stay an explicit `{permission:"allow"}`; the other
  agents print nothing on allow.
- Gemini `read_many_files` takes `include` globs; its engine matches dotfiles, ignores case,
  reads `\` as an escape and has extglob (`@(…)`), so a search glob with `\` or an extglob group
  asks (and the on-disk walk still blocks a protected hit).
- Only Gemini's own `read_many_files`/`grep_search` skip the name check of a `~/` or `/`
  protected folder beside every root they may start at (cwd, `path`, `dir_path`: judged on disk
  instead); a folder that is a root, inside one or holds one (`~/**/id_rsa`) keeps it. An MCP
  tool's search keeps it always, from its `path` (the server's root is its own).
- `grep_search` (ripgrep, grep, git grep) applies an include at every depth: `*.local` is walked
  as `**/*.local`, `sub/*.local` as `sub/**/*.local`; `read_many_files`' glob is not.
- Gemini's multi-folder workspaces (`--include-directories`, `/directory add`) are not in the
  hook payload: the hook judges cwd and the call's own roots only.

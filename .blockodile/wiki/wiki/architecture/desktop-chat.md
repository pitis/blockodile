---
type: architecture
project: blockodile
tags: [desktop, chat, herdr, claude-code]
created: 2026-11-02
updated: 2026-12-15
sources:
  [
    apps/desktop/src/chat.rs,
    apps/desktop/src/chat_view.rs,
    apps/desktop/src/menu.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/herdr.rs,
    apps/desktop/src/layouts.rs,
    apps/desktop/src/launchers.rs,
    apps/desktop/src/dock.rs,
    apps/desktop/src/queue.rs,
    https://raw.githubusercontent.com/herdrdev/herdr/v0.9.5/docs/next/website/src/content/docs/integrations.mdx,
    https://github.com/pitis/blockodile/pull/69,
  ]
---

# The chat block

The selected session's agent as a chat, beside its terminal. It isn't on the default grid and has no tab: the session's own terminal is, with Claude Code started there at its first show (Terminal only; the owner found the chat slow, "the issue is the chat itself"); ⌘K Add Chat adds it ([[wiki/architecture/desktop-layouts|The window's layouts]]). It's inspired by ThinkRail's
chat panel; blockodile.dev's docs have no chat. The owner's choice (2026-11-02) is **one agent,
two views**: the chat is the terminal agent's own conversation, and its line types into that same
agent. It uses the agent's CLI, logged in on this laptop, never an API key or pi.

## How it works

- **A block** (`Block::Chat`, ⌘K Add Chat, at most once per grid, kept by saved layouts as
  `Part::Chat`). It follows the terminal block's session (a sidebar session, or an Autopilot run's tab). Put it above the
  terminal for ThinkRail's layout.
- **Which conversation**: herdr's Claude Code integration (`herdr integration install claude`, a
  `SessionStart` hook in `~/.claude/settings.json`) reports each pane's session to herdr. `pane
  list` then carries `agent_session: {agent: "claude", kind: "id", value: <uuid>}`. The transcript
  is `<CLAUDE_CONFIG_DIR or ~/.claude>/projects/<folder>/<id>.jsonl` (`chat::transcript` finds it
  by the id in any project folder, and accepts only a UUID). Installed on the owner's Mac with
  their OK (2026-11-02), and **not installed** on 2026-11-07 (`herdr integration status`): how it
  went is unknown. A ticket's chat doesn't need it (its session is on its record).
- **What it shows** (`chat::lines`):
  - Your messages: `user` lines with text. Claude Code's own markup (`<command-name>`,
    `<local-command-stdout>`, `<system-reminder>`, … listed in `MARKUP`) and "[Request
    interrupted…" notes are left out; anything else, `<Button>…` included, is yours.
  - Messages you sent while the agent worked: an `attachment` of type `queued_command` with
    `commandMode: "prompt"` and `origin.kind: "human"`. Background-task notices and other agents'
    messages are queued the same way and are left out. Counted on the owner's transcripts (keys and
    hashes only): queued human prompts aren't written again as `user` lines.
  - The agent's `text` blocks, its `thinking` dim and marked ✻, and each `tool_use` as one dim line
    (name, then `command`/`file_path`/`pattern`/… cut at 100 characters). The owner: "i also dont
    see its thinking or anything". Most thinking blocks hold only a signature (51 of 68 in a
    ticket's run, 2026-11-07), and those are left out.
  - While Herdr says the agent is `working`, a last line says so: a running command writes nothing
    to the transcript until it ends.
  - Left out: tool results, side chains, `isMeta`, compaction summaries
    (`isCompactSummary`, `isVisibleInTranscriptOnly`), and Claude Code's own records.
- **Reading** (`chat::Reader`), after each herdr read, on a new selection and when the block is
  added: the last 16 MiB first, then only what was appended, whole lines only. It keeps 400 lines
  and says when earlier ones aren't shown. Measured on the owner's 160 MB transcript: its own
  `api-request` records took 1.7 of the last 2 MiB (one message left); the last 16 MiB holds 6
  messages, 38 replies and 161 tool calls. Only lines naming `"type":"user"`, `"type":"assistant"`
  or `queued_command` are parsed (473 of that tail's 2,625). It's on the UI thread (a `shortcut:`
  comment says when to move it).
- **Sending**: with the block focused, typing writes the line, ⇧↵ adds a new line, ↵ sends, and
  Escape clears. Each session keeps its own draft, so switching sessions never sends one session's
  text to another; a failed send goes back into its own session's draft. It goes on herdr's socket as `agent.prompt {target: pane, text}`, which refuses
  unless the agent is in front and sends a paste and Enter. With an agent in the session, the line
  empties at once and gets the text back on a failure (a plain shell's ↵ starts one instead: Agent
  chip, below). Slash commands (`/model opus`) go to the agent like any message. While
  herdr says the agent is `blocked` (a permission prompt), nothing is typed, the chip's commands
  included: the paste's Enter would answer the prompt; the message stays in its draft.
- **Pasting** (the owner: "i cannot use ctrl + v or cmd v to paste screenshots"): ⌘V and
  Ctrl+V (Claude Code's own key for an image) put the clipboard's text in the line, and each image
  as the path it's saved at (`chat::pasted`, in `$TMPDIR/blockodile-pastes`, named by the image's
  hash). Claude opens an image path in a message like any other. A TIFF, BMP or SVG is saved as
  it is, which Claude can't read; gpui takes PNG first when the clipboard has it.

- **Model chip and context meter** (ThinkRail's composer; the owner: "what about the
  selecting the model and context window and stuff like that?"): in the message box, under what's
  typed, a chip with the model and effort the chat's Claude runs on, drawn as ThinkRail's ("Claude
  Opus 5.5", the effort as five bars lit up to its level, then "Xhigh"; the owner sent ThinkRail's
  row), and a Send button on the row's right (↵'s send, dim with nothing typed unless it starts an agent; ThinkRail's history
  button and ∞ aren't drawn: no prompt history here, and the ∞ isn't explained); a click opens a menu of ⌘K's
  "Agent" rows (`Model: Fable / Opus / Sonnet / Haiku`, `Effort: low … max`, the current one
  marked: `chat::agent_rows`), each typing `/model <alias>` or `/effort <level>` into the agent as
  a message is sent (`Cmd::Prompt`, `prompt_agent`). Claude Code's `/model` saves the pick as its
  default for new sessions, and `/effort` usually does too (its answer says which: "saved as your
  default" or "this session only"); the chip's tooltip warns. The same chip is in a Claude's
  terminal header while the chat block isn't on the grid ([[wiki/architecture/desktop-layouts|layouts]], Tabs). The header's meter: five cells and
  "35% of 1M" for the context the last reply was sent with (its `input_tokens` plus both cache
  counts) over its model's window (`Status::window`: 1M from the 4.6 models on, 200K before, per
  Anthropic's model table; 1M when more than 200K is in it), amber from 80%; the exact tokens on
  hover. Read from the transcript (`chat::status`): each reply's `message.model` and `effort` (a
  subagent's side chain and Claude Code's `<synthetic>` error replies left out), then Claude Code's
  own answer to a later `/model` ("Set model to `Fable 5 (default)`…", the mark left off) or
  `/effort` ("Set effort level to xhigh…", or a capped level's "…set to 'high' instead": what was
  set, not what was typed), so a switch shows before the next reply. Only a user line whose whole
  content is that answer counts: a tool's output quoting one (an agent reading `chat.rs`) doesn't.
  Right after a `/model` the meter shows the tokens alone ("349K tokens") until the next reply says
  the model's id. Whether Claude Code holds a plan's model at a smaller window than the model's is
  **unverified**. ThinkRail's "Resources" and "Skills" aren't built.

- **Agent chip: an agent started from the chat** (the owner, on a shell session's empty
  chat: "shouldnt here by defualt be the agent you have installed? … or even a menu to select by
  default instead of doing more work"). In a sidebar session herdr names no agent in (an
  Autopilot run's tab is its run's: none there), once the login shell's PATH is read and while an
  installed launcher runs a default's command, the message box shows the agent ↵ starts, a chip
  with its logo and name, and Send (lit even with nothing typed). Claude's is drawn as the model
  chip, with what a plain `claude` starts on there (the owner: "it should have the default values
  you have when opening a normal conversation with just claude"; `chat::start_status`, read off the
  UI thread each time a plain shell is shown or its folder changes, so a default a Claude run saved there shows once it's a plain shell again): the `model` the settings set (the folder's
  `.claude/settings.local.json`, then its `.claude/settings.json`, then the user's), else the one
  the newest interactive session (`entrypoint` `cli`, no `/model` before its first reply) started
  on, of the 20 newest transcripts: no file says Claude's own default (`~/.claude.json` has
  `orgModelDefaultCache: null` here). Its effort, as Claude Code 2.1.317's code reads (from a review of its minified code; recheck on an upgrade): the model's own `modelSettings` entry in any of those files, else the folder's `effortLevel`; the user's own `effortLevel` applies only to older models (Opus 4.x and 5, Sonnet 4.x and 5, Fable 5 and 5.1), so none is shown for those (a `shortcut:` comment), and `max` is never kept in settings. An alias (`opus`, which the chip's own `/model opus` may save) is the model of its family the newest interactive session started on, so its `modelSettings` effort is found under that id; an alias no recent session started on shows its family and no `modelSettings` effort. On this Mac (2026-11-03) no `model` is set and every recent interactive session
  started on `claude-opus-5-5`, whose own `modelSettings` effort is `xhigh`: "Claude Opus
  5.5", four bars, "Xhigh", found in 12 ms. A transcript's first reply comes after its opening
  records, 350–530 KB into the file here, so each is read line by line up to it (8 MiB at most).
  When ↵ starts Claude, its menu also holds Claude's Model and Effort rows (`chat::start_rows`):
  Claude isn't running to be asked, so a pick, kept per pane until the start (`start_flags`),
  shows on the chip at once (a model is read into `start_status` ahead of every setting; an
  effort replaces the shown one), and ↵, Send or Start Claude here types `claude --model <alias>
  --effort <level>` (Claude Code 2.1.317's `--help`: both for that session only, so no default is
  saved). A transcript doesn't say its model was picked (here every first reply's
  `requestedModel` is the model's id either way), so a start with a `--model` also gets
  `--session-id` with an id beginning `b10cd11e` (`chat::PICKED`), and the default's guess leaves
  those transcripts out: else the next plain shell would show the picked model as the default.
  Neither chip shows its
  tooltip while its menu is open: the click leaves the pointer on the chip, and the tooltip
  covered the menu (the owner's screenshot, 2026-11-03).
  Not seen: `--model` given on a past start outside this window, or a `model` set in that session's own folder (either would read as the default), the `ANTHROPIC_MODEL` and `CLAUDE_CODE_EFFORT_LEVEL` environment variables, and managed settings. ↵ or Send types that launcher's
  command into the session's own terminal (herdr `pane run`, as New: launchers type theirs), with
  a Ctrl-U first, only while `pane.process_info` says the shell is in front: whatever else runs
  there would get the text. The Ctrl-U clears what was left typed at the prompt: tried on a
  scratch herdr 0.9.5 session (2026-11-03), `pane run` after a half-typed `echo half` ran `echo
  halfecho RAN`, and with Ctrl-U (as a key or the text's first character) just the command. For
  `START_WAIT` (15 s), or until herdr names the agent, the chat says "Starting <name>…" and ↵
  starts nothing (a second command would land in the starting agent). What's typed, if anything,
  goes first on the session's TODO list (`change_queue`) only for a default's command and when
  herdr gives the terminal's `terminal_id`; the queue sends it once herdr names an agent there and
  says it's `idle` or `done` (`queue::due`, as any TODO), and the draft empties only once it's
  queued. herdr names the defaults' programs (its agent manifests list claude, codex, gemini,
  cursor and others, 2026-11-03), not any program (no aider): any other launcher's message stays in
  the draft. Claude Code's folder-trust dialog can't be answered by it: on the scratch session,
  `claude` in a never-trusted folder was reported `unknown`, then `blocked` while the dialog showed
  (its highlighted choice "No, exit"), never `idle`. The chip's menu, like ⌘K's "Agent" rows for a
  plain shell, has `Start <name> here` (`Cmd::StartAgent`) for every installed launcher; with no
  default installed there's no chip, the chat naming ⌘K's row instead, and with none at all it
  says to install an agent CLI. "Installed": the command's first word is an executable file (a
  link counts as what it points at: `~/.local/bin/claude` is one, to its version) on the PATH of
  the user's interactive login shell (`launchers::login_path`: `$SHELL -ilc`, a mark echoed and
  then `printenv PATH`, read once at start in a session of its own, given 10 s; the window's own
  PATH when it can't say). `~/.local/bin`, where Claude Code installs, comes from the shell's
  startup files (here `.zprofile` and `.zshrc`), which a window opened from the Dock never reads.
  A command whose first word holds a `/`, `~`, `$` or `=` counts as installed (only the shell can
  tell). ↵ starts the first installed one running a default's command, in the launchers' order
  (`launchers::default_agent`); any other only from the menu or ⌘K, which show its command before
  it runs, as New: does. On this Mac (2026-11-03) only `claude` is installed (`~/.local/bin`; no
  `codex`, `cursor-agent` or `gemini`). Starting a launcher whose program is `claude` marks the
  pane as the window's Claude (`started_claude`), as New: Claude does (the grid is left alone). Trap: `login_path` runs the user's startup files without a terminal at each start; one
  that never finishes is stopped at 10 s, and a job it leaves holding the output keeps one thread
  waiting. On screen **unverified**; a queued message reaching a just started agent **unverified**
  (the queue's sending is tested in `queue.rs`).

Tried on a scratch herdr 0.9.5 session (no window): Claude started in a pane reported its session
id at once; a prompt sent with `agent.prompt` was answered, and the transcript appeared at the first
message with `user` and `assistant` lines as above. On screen **unverified**.

## What the rules said, in the conversation

A tool call that Blockodile's hook stopped, asked about or warned on gets one line under it: red
when it stopped the call, amber when it asked or warned (`Who::Rule`, `chat.rs`).

- **Stopped** is read from the transcript. Claude Code records the hook's deny as the call's
  result, with `is_error: true` and the text `PreToolUse:<Tool> hook error: blockodile: <message>`
  (probed 2026-11-12 with a `claude -p` and a stand-in hook printing the CLI's own deny). When the
  hook fails closed (exit 2), the text is `PreToolUse:<Tool> hook error: [<command>]: blockodile:
  <message>`.
  - Only a result that starts so counts, and only its first line (`hook_said`): a failed
    command's output that quotes the marker isn't a stop.
  - The line reads "Blockodile stopped this: blocked by rule "files:.env"" ("local rule" for one of
    `rules.json`'s). The hook's message
    names the rule, and for a file, URL, MCP or model block also its target, redacted
    (`evaluate.ts`). It never names a secret.
  - A run with no prompt to ask at gets an ask as a deny ("confirmation needed for …"), so that
    shows here too.
- **Asked at its prompt, and warned** leave no trace in the transcript: a warn prints nothing to
  the agent. They come from the hook's log, `decisions.jsonl`, which records the call's
  id (`call`, Claude Code's `tool_use_id`) beside its time, agent and rule (`with_rules`).
  - Matched by that id, so another session's ask or warn never lands under this chat's call. A line
    without an id matches nothing.
  - An ask says how it was answered once the call's result came: "You said no" for Claude Code's
    "The user doesn't want to proceed…" (or an interruption), "You allowed it" for anything else,
    and nothing while it waits at its prompt.
  - A block in the log is skipped, because the transcript already has it.
- **Across reads**: a call's result often comes in a later read than the call (an ask waits for
  you), so results are matched against every line read so far (`extend`). An answer alone counts
  as a change.
- **Re-read**: the chat's shown lines are made again when its lines change, and the log is read
  again while a call still waits for its result.
- **A secret's call** (a rule `secrets:…`) shows its tool's name only, because its command could
  hold the secret.
- **This run** in the Specs panel counts them while the chat shows the ticket's own session
  ("Rules: 1 action stopped, 0 asked"), and a click opens the Rules panel. When the chat holds only
  a long run's last lines, it says "Rules, in the messages shown".
- **Tested** in `chat.rs`:
  - a deny, an exit 2, an ordinary failure and a failure quoting the marker;
  - parallel calls, and a secret's call;
  - asks (allowed, refused, waiting) and a warn by id, another session's id, and a line with no id;
  - a result arriving in a later read.

  Each was seen failing with its part undone. On screen **unverified**.

## Not yet

- Other agents' conversations: Codex, Gemini and Cursor keep theirs elsewhere. ↵ still sends to
  them.
- Markdown in the agent's text (shown as plain text).

## A ticket's conversation (#68)

A ticket's chat holds its run and the reviews and fix rounds on its pull request, each under a
header by when each last started (`model::chat_order`), read from each run's transcript
([[wiki/architecture/desktop-sidebar|the sidebar]], "One conversation per pull request"). A reply
goes to the conversation's active run (`model::thread_active`).

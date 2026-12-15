---
type: architecture
project: blockodile
tags: [desktop, herdr, terminal]
created: 2026-11-01
updated: 2026-12-03
sources:
  [
    apps/desktop/src/terminal.rs,
    apps/desktop/src/herdr.rs,
    apps/desktop/src/settings.rs,
    apps/desktop/src/launchers.rs,
    apps/desktop/src/settings_view.rs,
  ]
---

# The terminal block

How the window shows a Herdr pane and types into it. Split out of
[[wiki/architecture/desktop|Desktop window]] and [[wiki/architecture/desktop-grid|The window's grid]].

- **The terminal block** runs `herdr terminal session control <pane> --takeover` as a child. It
  prints NDJSON `terminal.frame` records (`width`, `height`, base64 `bytes`: ANSI that redraws the
  pane) and `terminal.closed`; the bytes go through alacritty_terminal's vte parser into a `Term`,
  painted with gpui `shape_line` (forced cell width); block elements (U+2580–U+259F) are painted as
  rectangles over the whole 17 px line, edges on whole pixels, at least one (`block_parts`): the font's glyphs
  are shorter than the line, so Claude Code's logo showed a gap between its rows (the owner's
  screenshot, 2026-11-09: "why is the claude logo chopped?"). Box drawing (─│╭) is still the font's.
  Keys go back as
  `{"type":"terminal.input","bytes":<base64>}`, size as `terminal.resize {cols, rows}`, the wheel
  as `terminal.scroll {direction: up|down, lines}`. These shapes are not in `herdr api schema`;
  they were checked against the 0.9.5 binary (its serde errors name the fields).
  A record of an unknown type is skipped; a broken one, a frame that isn't base64, a failed write
  or the stream's end closes the stream. Its reason: Herdr's own `terminal.closed` reason, else
  its last stderr line (read to the end first), else "the stream ended". The block then shows
  "Disconnected: <reason> — reconnecting" with a red border and a DISCONNECTED badge in place of
  LIVE, and the next poll connects again while the pane still exists.
- **Paste into terminal** (`terminal.paste` in the keyboard table, default `cmd+v`): ⌘
  only, not the docs' mod+v: under the default Both modifier mod+v is Ctrl+V too, and the owner
  chose (2026-11-01) to leave Ctrl+V the program's ^V (vim's visual block, a shell's literal next
  key), as a native Mac terminal does. A focused terminal view (the session's or a shell block's)
  answers it itself and stops the key, unless a web view is AppKit's first responder
  (`web::has_keys`: a click in a page without the SDK doesn't move gpui's focus); the window lets
  it go on anywhere else (a web module's Edit menu), and a module's `run("terminal.paste")` is
  refused (`settings::command`). Text: line breaks as `\r`, every other control character but Tab
  removed (xterm's default: a pasted ^O runs the line in zsh and bash, an ESC types a sequence);
  several lines go inside the bracketed-paste markers, so a shell runs none of them (zsh on a
  scratch Herdr session kept both lines of one in its buffer), one line as typed. An image alone is
  sent as ^V for the agent to read the clipboard itself (`paste_input`). It goes in 256 KiB pieces:
  Herdr 0.9.5 drops the stream on one `terminal.input` over 1 MiB (its log: "oversized input from
  client, closing"; 1.5 MiB did, 1 MiB didn't), and a 3 MiB paste in pieces arrived whole (tried).
  **Trap:** Herdr's frames never carry the pane's `?2004h` (nor `?1h`: `Term::mode` never has
  `APP_CURSOR`, so arrows always go as `ESC [`), its API doesn't report the input state, and
  `terminal.input` text and `pane send-text` are typed raw (all tried on 0.9.5): a program with
  bracketed paste off sees a multi-line paste's markers, and one with it on (vim in normal mode)
  takes a single line as keys. On screen **unverified**.
- **Copy terminal selection** (the docs' mod+shift+c, `terminal.copy`; never mod+c, the
  interrupt): a drag in a terminal view selects (alacritty_terminal's `Selection` on the view's
  `Term`; a double click a word, a triple the line with its break), drawn as one lime run a row,
  and the focused terminal copies `Term::selection_to_string` (row padding trimmed) to the
  clipboard and stops the key; the selection stays. ⌘C copies too (owner, 2026-11-01: as a native
  Mac terminal; `own_key`, unless settings.json gave ⌘C to another command), Ctrl+C stays the
  interrupt, and with the Both modifier Ctrl+Shift+C copies (sent as ^C, a program couldn't
  tell it from Ctrl+C). Like paste it is the terminal's own (`Key::terminals`): the window lets it
  go on elsewhere, a module's `run` of it is refused, a web view with the keys keeps it. A drag
  extends only a selection whose press began in that view (`drag`; a corner grip pulled across a
  terminal leaves its selection alone), follows the pointer past the view's edges (the window's
  mouse listeners, registered in paint), and redraws only on a new cell. **Trap:** the selection
  is screen cells. The partial frames seen from Herdr 0.9.5 on a scratch session (five)
  held only cursor moves and characters, no scroll or erase, and the full first one began with
  `ESC [2J`: output that moves the screen up then leaves the selection over newer text (a copy
  takes what is under it now), and a full frame or a new width drops it (tested through `replay`).
  How often Herdr sends a full frame is **unverified**. The wheel clears it (Herdr redraws the
  scrolled screen). Herdr's rows carry no wrap flag, so a long line copies as the rows it was
  drawn on. Tested (`cell_at`, `own_key`, `extend`, a selection over drawn and replayed frames);
  on screen **unverified**.
- **Launchers** (the docs: "Launchers (Claude, Cursor, …) keep their own store — Settings →
  Launchers — not this file. They still show up as New: … rows in the palette";
  `launchers.rs`): `~/.config/blockodile/launchers.json` (or `BLOCKODILE_LAUNCHERS`), `{"version":
  1, "launchers": [{"name", "command"}]}`; without it the agents the docs name: Claude (`claude`),
  Codex (`codex`), Cursor (`cursor-agent`), Gemini (`gemini`). ⌘K lists `New: <name>` after New
  terminal (the docs' Session group) once a session is selected; it opens a terminal in that
  session's project (`herdr tab create`) and types the command with its Enter (`herdr pane run`; a
  new tab's shell takes it, tried on a scratch session). A launcher whose command isn't a default's
  takes ↵ twice, its command shown first, as a module's: a run can write `~/.config`. Installed
  ones are also `Start <name> here` rows for a plain shell's session, typed into its own terminal
  (the chat's agent chip: [[wiki/architecture/desktop-chat|the chat block]]). A name or
  command with a hidden character (`modules::hides`: a second line would run a second command) is
  left out and said, and so is a name with `=` (Settings' line would split there). Settings →
  Agents (the docs' Launchers under a plainer name) edits them in place as `Name = command`
  (an empty line removes one; + Add an agent):
  the file is read when Settings opens and again at each save, and a save lands only on the
  launcher its field was opened on (`apply`; the file changed meanwhile: refused). A broken file,
  or one with a launcher left out, gives the defaults or the rest meanwhile and is never moved or
  saved over (⌘K reads it on each opening, maybe mid hand-edit): Settings says to fix it by hand.
  ⌘K reads the file on each opening, as the modules. **Habit:** ⌘K then `claude` ↵ opens a
  terminal running Claude (New: Claude is the best match). Not here: the docs' brand icons (no
  image files) and a kept project's launcher. Tested (`launchers.rs`, `Cmd::Launch` taking ↵
  twice for any other command); on screen **unverified** (no window opened).

---
type: architecture
project: blockodile
tags: [desktop, modules, webkit]
created: 2026-11-01
updated: 2026-12-03
sources:
  [
    apps/desktop/src/modules.rs,
    apps/desktop/src/web.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/layouts.rs,
  ]
---

# The window's modules

Command and web modules, as blockodile.dev documents them: how they are found, added and shown.
Split out of [[wiki/architecture/desktop-grid|The window's grid]], where their blocks
tile.

- **Modules, as blockodile.dev documents them** (/docs/modules, /docs/modules/manifest,
  /docs/modules/command-modules; `modules.rs`): each folder in `~/.config/blockodile/modules/` (or
  `BLOCKODILE_MODULES`; the demo's `apps/desktop/demo/modules`) whose `module.json` is `{"id":
  "btop", "name": "btop (monitor)", "kind": "command", "command": "btop", "w": 4, "h": 6}` is a ⌘K
  entry "Add btop (monitor)" (the docs' label), read when the window opens and each time ⌘K opens,
  and `add:btop` a command settings.json can bind. The folder name is the id (letters, digits, `-`,
  `_`); `name` is required; `kind` is `command` or `web`; `w` 1–12 and `h` 1–6 (default 4×3) are
  read but the window still splits the focused block (the docs' "Add (split)"); gallery fields
  (`description`, `author`…) are ignored. The docs drop a bad manifest without a word; here the
  footer says why, once per change (id not the folder's, no name, an unknown kind, a size out of
  range, JSON that doesn't parse, a web module's entry that isn't there). A
  command module is a shell block (a `block` tab) opened with `--cwd` the session's folder (the
  pane's `cwd`, which follows a `cd`) and `--env BLOCKODILE_FOLDER`, `BLOCKODILE_PANE`,
  `BLOCKODILE_CONNECTION=local` (the docs say a module gets the folder, pane and connection; these
  names are ours); once Herdr answers the command is typed in with `pane run` (tried live), and an
  empty command, none, or only spaces is a plain shell (the docs' skill). When the program exits the
  shell stays, as the docs' "drops into a login shell", and the docs' slim bar shows under it:
  "Exited · ↻ Restart · <command> · Change command" (also ⌘K rows for the focused block). Each read
  asks herdr's socket `pane.process_info` for the shown grid's command blocks: the shell is in front
  when the foreground group is the shell's pid (tried: the program's group while it runs, the
  shell's at a prompt; `herdr::shell_in_front`; the socket is found once per read). An exit shows
  only from the second read after the command was typed in (`exit_shows`): one started before
  would find the old exit, and the next may catch the login shell starting, in front. Restart runs
  the command in one click only when it's the one this window typed there (`Desktop::runs`: shown
  whole when the module was added, or typed in Change command); any other (a run can rewrite a
  module's folder or `layouts.json`, and the bar cuts a long command) opens ⌘K armed on Restart,
  its whole command shown, ↵ runs it; ⌘K's own Restart rows take ↵ twice. Change command takes a
  new one in the titlebar's field (`Naming::Command`, the palette's naming mode), runs it, and keeps
  it on the block (`Block::Shell.command`, saved with the grid) for later restarts; read back, a
  command on a block without a module, or one hiding a character, is dropped (the window writes
  neither). The block's header names the module
  (`Block::Shell.module`, its id, saved with the grid). Adding one takes two steps, and the first
  shows its whole command before anything runs: ↵ arms it, and so does a click (`Palette::press`: a
  click on any risky entry arms it as the first ↵ does); an `add:<id>` chord opens the palette on
  that module, armed, since its folder may have changed since the chord was bound. A name is
  trimmed, at most 40 characters, and neither it nor the command may hold a control character (a
  second line `pane run` would run, an escape) or a bidi override or zero-width character
  (U+200B–200F, 202A–202E, 2066–2069, FEFF). A module's `w`/`h` size its block on add: the
  focused block splits along its long axis as the tiling page says, and the new part takes the
  module's `w` side by side or its `h` stacked, never more than half (`Grid::split_sized`: the
  manifest page sets them "so the block looks right on first add", read here as the split's size,
  so the old block keeps at least a plain split's share). The modules dir is read again each second
  off the UI thread (`MODULES_EVERY`, the docs' "shows up in about a second") and on ⌘K: block
  names, the restart bar's command and ⌘K follow an edit; what it refuses is said when that
  changes.
- **Web modules** (/docs/modules/web-modules, /docs/modules/sdk; `web.rs`): `"kind": "web"` and
  `entry` (default `index.html`; a path down into the folder, no `..`, and the file must be there)
  is an "Add <name>" too, armed showing the file. Its block is `Block::Web {module, n}`, saved with
  the grid; `n` is its own number so a module can be added twice, and `Layouts::from_json` starts
  new numbers past those read back. It shows a WKWebView (wry 0.57, `build_as_child` on gpui's
  NSView; wry flips y itself) placed over the block's body each frame (`canvas` prepaint,
  `web::place`), cut to the grid's area. The page loaded is ours: the module's HTML with the SDK
  script put after its doctype (before it, quirks mode) as the `srcdoc` of an
  `<iframe sandbox="allow-scripts">`, an opaque origin as the docs say. The SDK: `call` with
  `ctx`, `fs.list` (folders first, then by name in any case), `fs.read`, `fs.write`, `shell.run`
  (`$SHELL -lc` in the session's folder, waiting for it; relative paths from that folder, absolute
  as given, none fenced: a module runs commands anyway), anything else rejects; `run(id, extra)`, a
  keyboard-table id or `add:<id>`, answered as a call; `onContext`, sent when the session's cwd, pane
  or agent status changes (no `home`, as the docs' skill says); `onCommand`, registered, but nothing
  in this window sends module commands yet; `theme`, the window's own colours (accent `#b4ee35`,
  not the docs' `#b6ff3b`) and font; `window.crocofile`, the docs' old alias. The SDK posts JSON
  strings carrying the page's nonce (16 bytes of `/dev/urandom`, a new one on each reload, and an
  answer goes only to the page that asked) to the host page, which passes on its frame's to wry's
  IPC. **The nonce is the guard**, not the host page: WebKit defines `webkit.messageHandlers.ipc`
  in every frame (wry's `window.ipc` is only a main-frame wrapper), so the module's frame, a frame
  it embeds or a page it was sent to by a link can all post directly; only the module's own
  document knows the nonce. What the window sends (answers, context) goes back only on a
  `MessageChannel` the SDK hands over with a `{hello: nonce}` message, so a page the module's frame
  was sent to gets none of it; and the window's script checks the host page's nonce first
  (`N === … && deliver(…)`), so a page a dropped link put in its place, or the page a reload is
  replacing, gets nothing (WebKit can still run a script in the old page once the URL already reads
  the new one: seen with a Swift probe). Alt with Ctrl or Cmd chords (the tiling family,
  read from `e.code`: on a Mac Alt changes `e.key`) are sent on and run as the window's chords; a
  click in the page focuses its block, and a web block focused takes the keys natively
  (`focus_parent` gives them back). **Traps:** a WKWebView that has the keys hands them to the
  NSWindow, not to gpui's view, when it is removed or hidden, and a click never brings them back
  (gpui's view takes them once, at window creation; checked with an AppKit probe): `Web`'s drop
  and the palette or Settings opening give them to gpui's view. A Cmd chord reaches gpui first as
  a key equivalent and, unhandled, AppKit then sends it to the focused web view, whose SDK sent it
  back to run twice (⌘⌥F on and off): `key_down` stops propagation once a chord ran, which tells
  AppKit it was handled. a native view draws over everything, so it is
  hidden under the palette and Settings and whenever its block isn't drawn, and it can't fade or be
  clipped (it is cut to the grid's area instead). Pages live only while their grid is shown (like
  shell streams; reopened on the way back). An edit of the file reloads the page (its modified time,
  checked by the one-second modules read). A dropped file would navigate the host page: `file:`
  navigations are refused. A dropped link still replaces it (wry can only block every drop, in-page
  drags too): nothing is sent to that page, and the one-second read (`Web::refresh`) loads the
  module again, as it does when the page's web process died. Its URL is nil then, and wry's `url()`
  unwraps it (a panic, the whole window gone), so `home` reads WebKit's `URL` itself.
  **Copy and paste:** WebKit has no shortcuts of its own for a text field's ⌘C / ⌘V
  / ⌘X / ⌘A / ⌘Z / ⇧⌘Z: it takes them from the menu bar's items, whose AppKit actions (`copy:`,
  `paste:`, `undo:` …) go to the focused view. `web::menu_bar` sets one (Quit, and Edit) with
  objc2-app-kit rather than gpui's `set_menus`, whose Undo and Redo don't send `undo:` / `redo:`
  (gpui gets only a placeholder, below). gpui is
  offered every ⌘ key first (a bound chord wins), the menu next, then the page's own `keydown`
  (⌘S reaches it). WebKit keeps a field's edits on the window's undo manager, so the menu's Undo
  reached them from a terminal or the palette too: `Web::release_keys`, wherever the window takes
  the keys back, empties it, and a module loses its undo history when it loses the keys. The
  terminals' paste is ⌘V ([[wiki/architecture/desktop-terminal|The terminal block]]); their copy is
  mod+shift+c (same page). **Trap, the window froze for good:** while gpui's
  view has the keys, Cut, Copy, Paste and Select All go to gpui's app delegate, and with no key
  window Undo and Redo too (it answers `cut:`, `copy:`, `paste:`, `selectAll:`, `undo:`, `redo:`
  and `validateMenuItem:`). It reads the item's tag as an index into the actions of menus set
  through gpui; on an index with no action gpui 0.2.2 keeps its state locked and locks it again
  (`validate_menu_item`, `handle_menu_item`): a deadlock. The owner hit it typing in the chat and in
  a terminal (2026-11-03: "if i write anything in the client chat it breaks"): a sample of the
  frozen window had its main thread in parking_lot's `lock_slow` under `validate_menu_item`, under
  AppKit's `routeKeyEquivalent` and `-[NSMenu _enableItem:]`. Which keys take that path is
  **unverified**. Two 2026-11-01 hang reports of a probe build (738 s and 496 s unresponsive) are
  unsymbolicated but have the same shape, `_enableItem:` into the app and a wait; the 496 s one came
  through `routeKeyEquivalent`. `menu_bar` sets one gpui menu first, with `NoAction` at tag 0
  (AppKit's default, which every item keeps), and puts its own in its place: the lookup finds
  `NoAction`, which nothing handles, and answers off. gpui numbers its actions in the order it gets
  them and never drops one, so `menu_bar` must stay the first `set_menus` / `set_dock_menu` call
  (`main` makes it first). A probe (the app run without its window, the Edit menu's `update`, which
  validates each item) hung before the fix and returned after, each of the six off; on screen
  **unverified**. **Probe traps:** a key event made with `NSApp sendEvent` from inside a gpui update
  never reaches gpui's handlers (it can't re-enter): queue it with `postEvent`; a menu check
  (`NSMenu update`, `performKeyEquivalent:`) from inside one now reaches gpui's answer, whose
  `AsyncApp::update` finds the app borrowed and panics, aborting the window (without the fix it hung; read
  from the code, not run): make it between updates; and focusing the
  frame from script is not a click (the menu's actions then went to the host page): post a mouse
  down and up. Tried with the window on a scratch herdr session and a probe module reporting
  through `fs.write`: `ctx`, the fs calls, `shell.run`, a rejected method, the alias and a reload
  (with its new nonce) worked, the page sized to its block. A probe (queued key and click
  events): with the menu, paste, undo, redo, select all, copy and cut each reached the text field
  and the clipboard; without it the page only saw `keydown`s. A local trap page given the module's
  frame (a link) got a `shell.run` answer, and given the main frame (as a drop does) got the
  window's next message without the nonce guard; with it neither, and the module came back. The review
  fixes after it (the nonce check, the nil URL, the undo emptied) are **unverified** in the window:
  the test windows came to the front over the owner's work, so they stopped. How it looks is
  **unverified** (no screen capture here). A template saved from the grid keeps each module
  block's module as it was then ([[wiki/architecture/desktop-grid|The window's grid]], Layout
  templates).
- **Examples that ship** (/docs/modules/web-modules: files, gitdiff, localhost, "Copy one to
  start"): `apps/desktop/examples/<id>/`, each a module folder to copy into
  `~/.config/blockodile/modules/` (`examples/README.md`). A Rust test reads the folder with
  `modules::read`, so an example passes the checks a user's module does; `examples.test.mjs` (run by
  `make desktop-test` with `node --test`) runs each page's inline script without the SDK and tests
  its pure parts. **localhost**: `/usr/sbin/lsof -nP -iTCP -sTCP:LISTEN` every 5 s (one read at a time),
  one row a port and process (IPv4 and IPv6 together; lsof's `\x20` read back as a space); an lsof
  that fails says why (it exits 1 with nothing to say when nothing listens: that alone is "0
  listeners"). Each new port and process is asked with `curl --noproxy '*' -m 2 -w '%{http_code}'`
  (a login shell's `http_proxy` turned every probe away, tried), and again only after a timeout
  (exit 28: a dev server compiling its first page); one that answers HTTP is a link (`open
  http://localhost:<port>`). Stop, then "sure?" within 3 s, sends `kill <pid>` (a double click
  doesn't confirm; lsof shows the user's own processes). The list is rebuilt only when it changed.
  The docs' palette rows for it (stop a port's process from ⌘K) aren't built: the window has no way
  for a module to add ⌘K rows. On screen **unverified** (no window opened); the parser and the probe
  were run on this Mac's real listeners. **gitdiff**: a block a file (`<details>`, its diff read when it opens, cut at 2000 lines)
  with +n/-n from `git … --numstat -z` (`-z`: paths as git has them; a conflicted path once; binary
  files say so), with `--no-ext-diff --no-color --no-renames` (a user's difftool or colours change
  nothing), in Unstaged (untracked files as new, `git diff --no-index /dev/null`), Staged, Last
  commit, History (30 commits, each opening to its files; read once) and This turn: when a
  session's `agentStatus` turns to `working` (not back from `blocked`: a permission prompt is the
  same turn), `SNAPSHOT` takes its working tree as a tree, untracked files in, through a copy of the
  index (`GIT_INDEX_FILE`: the real index and its lock untouched, a repo with no commits works; it
  writes the files as objects, as `git add` does), and the mode shows that tree against one taken
  now, so a file untracked then and edited since shows. A turn is kept a session; one that couldn't
  be taken says why. **Every command goes to `/bin/sh` as base64** (`viaSh`): `shell.run` is
  `$SHELL -lc`, and fish reads a quoted `\'` as an escape, so POSIX quoting (`q`) alone would let a
  crafted file name run under fish (localhost goes this way too: fish has no `$?`). Hashes are
  checked hex. Read every 4 s (not History, not while hidden); a read or diff answered after the
  mode, session or turn changed is dropped (`gen`) and read again. A diff is redrawn only when it
  changed. On screen **unverified**; the page's own commands are tested on a scratch repository and
  on sh, zsh and bash (fish isn't installed here). **files**: a fuzzy finder (`git ls-files -co --exclude-standard --deduplicate`, else `find`
  six levels down with hidden folders pruned and 4 MB of names at most; the home folder isn't
  listed, by physical path: a walk of it reads every app's data; read again each time the finder is
  focused) and a CodeMirror 6 editor (basicSetup, `blockodile.theme`'s colours, JS/TS, JSON,
  Markdown, CSS, HTML/Vue, Python and Rust). ⌘S is CodeMirror's `Mod-s` (⌘S isn't in the Edit menu,
  so the page's keydown gets it); ⌘Z and ⇧⌘Z come as the menu's native undo, which CodeMirror's
  history takes from `beforeinput` historyUndo (**unverified** in WKWebView; and `release_keys`
  empties WebKit's undo manager when gpui takes the keys, which may leave Undo off until the next
  edit). A file is held by its absolute path (`~/` is home), so a save goes where it was opened
  whatever session is shown; one over 2 MB is refused. Opening always reads the disk first: "New
  file" opens what's there when the path exists but wasn't listed (`.env`), and a new file isn't
  "unsaved" until something is typed. **Saving over a change:** every 3 s the open file is read
  again; an unedited file takes the disk's text (not an undo step: ⌘Z can't bring the old one back,
  and a reload never lands over keys typed meanwhile); over unsaved edits, and at any save, a change
  on disk (a deletion too) asks, and only Save over it allows the save, for that disk text alone
  (`maySave`): a double ⌘S, or an agent writing again, asks again. A read answered after another
  file opened, or after a save or reload, is dropped. A new file's folder is made first (`mkdir -p`
  through `viaSh`). **Built**: the module is one file, so `examples/src/files/build.mjs` (esbuild,
  already in the workspace) bundles `editor.js` and inlines it into `page.html` as
  `files/index.html` (754 KB, Prettier skips it), with a function replacement (the docs' `$&` trap)
  and `</script` escaped. The bundle opens with one `/*! … */` comment holding every bundled
  package's LICENSE, grouped by text (from esbuild's metafile): MIT asks for each one's notice in
  every copy, and CodeMirror's and Lezer's files have no license comment for `legalComments` to keep
  (a test checks the notice); `apps/desktop/package.json` (`@blockodile/desktop`, a workspace package
  with no build/test scripts) holds CodeMirror as dev dependencies. A test builds the page again
  and checks the committed one is the same, byte for byte. Checked in headless Chrome (no window)
  with a fake SDK, 24 checks: finding, opening, ⌘S, an agent's edit with and without unsaved edits,
  a double ⌘S, Save over it, an unlisted existing file, an empty new file, a new file and its
  folder, ⌘Z after a reload. Not in the window's WKWebView: **unverified** there.

---
type: architecture
project: blockodile
tags: [desktop, autopilot, menu-bar]
created: 2026-11-03
updated: 2026-12-03
sources:
  [
    apps/desktop/src/model.rs,
    apps/desktop/src/cli.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/settings_view.rs,
    apps/desktop/src/status_bar.rs,
    apps/desktop/src/bar_panel.rs,
    apps/desktop/src/login.rs,
    autopilot.sh,
  ]
---

# The menu bar icon and panel

Blockodile shows Autopilot in the macOS menu bar: its own icon, and a panel drawn in the window's
style. The window's Queue page holds the controls: the at-once limits, Run now, Done's times and
today's cost, and the log. The owner's choices:

- Closing the window keeps Blockodile running in the menu bar.
- There's an option to start Blockodile at login.

## The window's controls

All of these live at the top of [[wiki/architecture/desktop-queue|the Queue page]]. Each also has
a ⌘K row.

- **At-once limits.** "Tickets at once" and "Reviews at
  once", each with Off / 1 / 2 / 3. The one in force is lit. The ⌘K rows read "Tickets at once:
  2 (current)" and so on.
  - **The file:** a pick writes `.state/limits.env` (`Cli::limits`). It is never config.env, a
    guard file whose change pauses Autopilot until trust-guards.
  - **How it's written:** the key's line is rewritten where it is, or one is added
    (`model::set_limit`). The write goes through `layouts::write` (`limits.env.part`, synced, then
    renamed) on the UI thread, so two quick clicks land in order.
  - **A run can reach `.state`** (autopilot.sh's own comment on limits.env), so two links are
    refused:
    - limits.env is rewritten only from a plain file (`Cli::limits_text`). Through a link, its
      target's lines would be written back whole.
    - `layouts::write` removes a stale `.part` and creates it `create_new`, so a link planted at
      that name isn't written through. layouts.json and projects.json are written the same way.
  - **After a pick:** `autopilot.sh _continue` runs in the background. While Autopilot is on,
    raising a limit starts queued work at once. While it's stopped, `continue_queue` returns at
    once, and the flash says nothing starts until Start. Lowering a limit lets running items
    finish.
  - **In ⌘K, rows 1 to 3 are risky (↵ twice):** raising a limit can start paid runs. Off isn't
    risky.
  - **Settings' value stops applying.** Once a lane's chip has been clicked, limits.env decides
    it for good: nothing in the window removes its line, so Settings' `maxTickets` (Runs) and
    `maxReviews` (Reviews) stop applying. Delete the line by hand to go back.
  - **The lit value** (`model::at_once`) follows `autopilot.sh`'s own order. First comes
    limits.env's last single-digit line, capped at 3, the same as autopilot.sh's
    `sed 's/^KEY=\([0-9]\)$/…/'` and cap. A line ending `\r` isn't matched, as sed doesn't
    match it either. Then settings.json's `autopilot.maxTickets` or `maxReviews` (any whole
    number, `2.0` too, as jq's `count`), then config.env, then the default, 1.
  - **When it's read:** beside every `autopilot.sh json` (`Cli::autopilot_snapshot`), which
    doesn't report them.
  - **Known gaps:**
    - Whether settings.json or config.env is trusted isn't checked. autopilot.sh ignores an
      untrusted one (an untrusted config.env stops it altogether), so the chip could then light
      a value that isn't in force.
    - config.env lines `config_value` doesn't read are missed: `export MAX_TICKETS=2`, or
      `MAX_TICKETS=-1`.
    - A value above 3 from settings or config lights no chip.
- **▶ Run now** (on the Tickets at once row). It runs `autopilot.sh next`, which starts the next queued item even
  while Autopilot is off.
  - **When it's dimmed** (`model::next_fits`): unless something is queued and the first queued
    item's kind still has room under its at-once limit. At the limit, `next` leaves the item
    queued, and since it runs through Herdr the window would only have heard "sent". With
    something queued but the lane full, "Its lane is full" shows beside it.
  - **The ⌘K row** "Run the next queued item now" is listed only while Run now would start
    something. It's risky (↵ twice), since it starts a paid run, as an item's Start now does.
- **Done.** "Today · 2 done · $3.75" is in the Done group's header (`model::today_done`).
  - The count is items done or cancelled today.
  - The cost adds up every item that finished today, but only each one's last run:
    autopilot.sh clears `.cost` at each start. So a run that finished earlier today and was then
    continued drops out.
  - Each row leads with when it finished and its cost, then its summary, which a long row cuts:
    "21:05 · $1.23 · …" today, or "2 Nov 21:05 · …" on another day (`model::when`).
  - Local time comes from libc's `timegm` and `localtime_r`. The crate has no date library.
    Only autopilot.sh's `date -u +%FT%TZ` form is read; any other gets no time.
  - The test checks `local` against `/bin/date -r`.
- **Log.** ⌘K's "Open Autopilot's log" opens
  `.state/autopilot.log` in its default app (`open_with_system`). A link there is refused.
- **Settings.** In Settings' Runs and Reviews, `maxTickets` and `maxReviews` say the Queue's
  Off / 1 / 2 / 3 win.

Tested:

- `at_once`'s order and cap, including a saved limit reading back, `maxReviews`, 0, 5, 2.0 and
  `\r`;
- `set_limit`;
- `epoch`, `when` (against `/bin/date`) and `today_done`;
- `next_fits`;
- `Cli::limits_text` refusing a link;
- `layouts::write` not writing through a planted `.part` link;
- the ⌘K rows (`the_palette_offers_what_applies_now`).

On screen: **unverified**.

## The menu bar

- **The owner's look** (2026-11-04): a panel in Blockodile's style, not a native menu of item
  names and not a native SwiftUI or `NSPopover` panel ("maybe we can go with the blockodile
  style?").
- **The icon** (`status_bar::Bar`, an `NSStatusItem`) is an SF Symbol for each state
  (`model::bar_icon`, its `symbol` and `symbolPalette`):
  - a failed read: `exclamationmark.triangle`;
  - something needs you, stopped or not: `exclamationmark.circle.fill`, black on yellow;
  - stopped: `pause.circle`;
  - running: `airplane.departure`;
  - only queued: `airplane`;
  - all done: `checkmark.circle.fill`, white on green;
  - not read yet: `circle.dotted`, shown from launch.

  A failed palette falls back to the symbol uncoloured, and a missing symbol to the word
  "Autopilot". Its tooltip is `model::state_text`.
- **A click opens the panel** (`bar_panel`), drawn by the window's own code in a gpui
  `WindowKind::PopUp` (a non-activating `NSPanel`, 400 pt wide) under the icon. Its layout is the
  owner's approved mockup (2026-11-04): Vorssaint's structure in the window's look, with one lime
  accent, one radius inside cards (7) and cards at 10.
  - **The header:** the croc (`logo()`) centred, and the state once (`state_text`).
  - **The tabs:** a segmented row of Tickets, Reviews and Done with their counts. The picked one
    sits on a lime tint.
  - **Failures** in red: the last read's error, and the window's last failure (a pick's).
  - **The Autopilot card,** one row:
    - a drawn switch, which flips with Pause or Resume and dims while that's in flight. Its hover
      says what it means: "Picking up work. Next check at HH:MM", or "Stopped: running items
      finish, nothing new starts until you switch it on";
    - "Picking up work" or "Stopped";
    - "At once" and the lane's chips Off/1/2/3 as a small segmented control, solid lime when
      picked;
    - on Done, today's count and cost instead of the chips;
    - Run now in a row of its own, on the tab of the item it would start (`model::next_lane`):
      `autopilot.sh next` takes the first queued item of either kind, so on the Tickets tab alone
      it could start a review. "Its lane is full" when that kind is at its limit.
  - **The tab's sections,** each a sentence-case title over a card:
    - Needs you, with summaries, actions (Dismiss for Skip) and Open;
    - Now: each run with how long it has gone, Open and Pause, its step bar, what it's doing
      (none while it's ""), and its last log lines;
    - Paused, Unfinished (queued with a session), and the Queue of those not started. The
      Queue's "next" is the lane's first queued item, which may be an unfinished one;
    - on Reviews: Needs you, Paused, *Review requests* (those waiting for your OK), *Reviewing
      for others* (the reviews running and not started, in place of Now and Queue), *My PRs ·
      autopilot fixing* (fix rounds), *My open PRs* ([[wiki/architecture/my-prs|my-prs]]), then
      Unfinished;
    - on Done, Today and Earlier;
    - on Tickets, last, *To do*: the tracker's tickets Autopilot has no record of
      (`autopilot.sh board`, so any tracker, `model::board_waiting`), each opening its link, with
      ▶ Start. Autopilot's own queue takes only what's assigned to you; To do shows the rest. One
      it finished or you skipped stays out, or ▶ would run a still-open issue again; the window's
      Board tab shows those. A board nobody set up is a dim hint (`model::board_unset`), not a
      failed read. Read when the panel opens and by Check GitHub; the tab's count includes them.
      On screen: **unverified**.

    They scroll past 420 pt. At its tallest the panel is then about 830 pt (the reviewers'
    estimate, **unverified**), past the bottom of a screen under ~870 pt: a `shortcut:` at
    `BODY_MAX`, since this Mac's screens fit it.
  - **The footer:** three equal buttons, Open, Check GitHub and Quit. Log is in the window's Queue
    and ⌘K.
  - **Its height is its content's:** a `canvas` measures the panel after layout, and
    `status_bar::fitter` sets the window's frame on the next turn, top kept, since AppKit's own
    resize keeps the bottom. On this Mac the idle panel came out 374 pt, its top still at y 37.
  - **How it draws and acts:** the panel's view observes the window's `Desktop` and draws through it
    (`Desktop::bar_panel`), so its buttons are the window's own. Open selects the item in the window
    and brings it up after the click's update.
  - **Closing:** on Esc, and on losing the keys (`observe_window_activation`). A click on the icon
    closes it, and the click that made it lose the keys doesn't reopen it (400 ms).
  - gpui's window buttons are hidden (`status_bar::bare`).
- **Where it opens:** `Bar::anchor` gives the icon's left edge and bottom in global coordinates
  from the main display's top left, plus its own screen's right edge. The panel opens with no
  display, so gpui places it from the main display's top left, and that reaches any display's
  menu bar. Not through `cx.displays()`: gpui 0.2.2 gives every display an origin of 0, 0, so on a
  second display it would open in the wrong place.
- **gpui and AppKit:**
  - The icon's click reaches gpui through `update_window`, whose `try_borrow_mut` drops a click
    that finds gpui busy (said on stderr).
  - `toggle` must not run inside a `Desktop` update: opening draws the panel at once, and its view
    updates the `Desktop`.
  - There's no menu: the button has our own target and action (`click:`).
- **Closing the window takes it off screen** (`orderOut`, `status_bar::hide_main`; the owner's
  choice). It doesn't hide the app, because a hidden app's panel wouldn't show.
  `on_window_should_close` refuses the close.
  - **In full screen it leaves full screen first** (`status_bar::close_main`): ordered out in full
    screen, the window would leave its Space behind, empty and black with only Blockodile's menu
    bar, the process idle with 0 windows. So it calls `toggleFullScreen`, then `orderOut` when
    `NSWindowDidExitFullScreenNotification` comes (`ExitWatch`, registered in `set_main`; gpui's
    window delegate has no `windowDidExitFullScreen:`). Not on the style mask: it loses FullScreen
    as the exit starts, and Chromium and Electron wait for the notification for the same reason. A
    second close while it leaves is ignored; a reopen meanwhile cancels the hide; with no
    notification in 3 s the close is dropped and the next one tries again. `show_main` puts it back
    into full screen, if it was hidden from there. A gap left: a close during an exit this didn't
    start (the green button) reads as windowed and orders out mid-animation. **Unverified on
    screen.**
  - The Dock icon (`on_reopen`, spawned for the same reason as Open) and the panel's Open bring it
    back.
  - ⌘Q and the panel's Quit quit, and the layouts' save on release runs then.
  - `on_window_closed` quits only once no window is left, since the panel closes as a window.
  - Unknowns, both **unverified**: whether App Nap slows the off-screen window's poll, and gpui
    allowing the close when it's busy (`unwrap_or(true)`).
- **Start at login** (the owner's option) is Settings → General's Open at login, a switch, off
  until chosen.
  - **The file:** On writes `~/Library/LaunchAgents/app.blockodile.desktop.plist` (`login::plist`).
    Its `RunAtLoad` runs this binary (`current_exe`) with `--hidden`: its window isn't shown
    (`WindowOptions` `show` and `focus` off) until the Dock icon or the panel's Open brings it up.
    The menu bar icon and the Dock icon show. stderr goes to `~/Library/Logs/Blockodile.log`. Off removes the file.
    launchd reads that folder at login, so writing it starts nothing at once.
    The label follows the site's domain, blockodile.app.
  - **The row's three states:** "On" (it starts this binary), "Other" (it names another build's,
    and ↵ points it here; `login::starts` reads the binary back), or "Off". It's re-read each time
    Settings opens.
  - **The environment it carries** (`login::env`), since launchd's own PATH has no Homebrew or
    cargo folder:
    - the PATH the agents were found on (the login shell's, `agent_path`, else this process's);
    - every `AUTOPILOT_*` and `BLOCKODILE_*` variable, plus `SHELL`, `LANG`, `LC_ALL`,
      `LC_CTYPE` and `CLAUDE_CONFIG_DIR`;
    - `AUTOPILOT_HOME`, pinned to this window's Autopilot. Otherwise the login build would use the
      folder it was compiled in (`Cli::from_env`'s `CARGO_MANIFEST_DIR`), maybe a removed
      worktree.

    The PATH written is the one at the time it was turned on. Without `BLOCKODILE_PATH` (a
    release), the window launchd starts reads the login shell's again at each start
    (`startup_path`), and keeps the written one when that shell can't say.
  - **Refused in the demo** (`BLOCKODILE_DEMO`, which `demo/run.sh` exports): its state,
    config and Claude config go when it quits, and a login item using them would show "all done"
    forever.
  - **A known limit** (a `shortcut:` comment in `login::set`): it starts this binary where it is.
    That's the shared cargo target's `release/blockodile`, which any branch's build replaces, so
    the switch shows off, and its line names the other copy, when another build turned it on.
  - **Another known gap:** there's no single-instance guard. A login instance plus one started by
    hand means two icons and two writers of layouts.json.
- **Settings' row clamp** applies on the Launchers tab only. Clamped to the launchers' count on
  every tab, Keyboard and Autopilot rows past it picked the wrong row, and with 3 launchers,
  herdr's fix row wrote a login item.
- **Tested:**
  - `bar_icon` and `state_text` (against the demo snapshot, stopped with items needing you too);
  - a run card's fields from the demo, `elapsed`, and `step_marks`;
  - `plist` (`<`, `>` and `&` in the binary and an env value, read back by `program_of`);
  - `env` (what's kept, the pinned home, the demo refused);
  - the Settings row clamp (`choice`: Launchers' rows only).

  The panel's drawing and the AppKit part have no harness. On screen: a scripted click opened it at
  400×374, under the icon. Its look is the owner's to judge.

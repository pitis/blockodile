---
type: architecture
project: blockodile
tags: [extension, chrome, native-messaging, popup, heroui-vue]
created: 2026-12-03
updated: 2026-12-14
sources:
  [
    apps/extension/wxt.config.ts,
    apps/extension/entrypoints/background.ts,
    apps/extension/entrypoints/popup/App.vue,
    apps/extension/lib/panel.ts,
    apps/extension/assets/style.css,
    apps/cli/src/main.ts,
    apps/cli/src/native-host.ts,
    apps/cli/src/commands/apply.ts,
    packages/core/src/extension.ts,
    apps/desktop/src/install.rs,
    apps/desktop/src/settings_view.rs,
    scripts/bundle-app.sh,
    docs/superpowers/plans/2026-12-03-browser-extension.md,
  ]
---

# The browser extension (`apps/extension`)

A Chrome extension (WXT, Vue 3, heroui-vue) that is the menu bar panel in the browser, and nothing
else: no content script, nothing on web pages. No login, no server, no network: its only channel is
`runtime.sendNativeMessage` to `blockodile` on this Mac. The spec is Part 2 of
`docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`. The spec also planned a guard
against pasting secrets into AI sites; the owner dropped it (2026-12-03), and it was never merged.

## What it is

- **The toolbar badge** (`badge` in `lib/panel.ts`) has the menu bar icon's states: `!` in RED when
  the read failed, the needs-you count in systemYellow (`!` when only Autopilot's guard approval
  waits), `off` when stopped, the running count on LIME, the queued count on LINE2. The background
  reads it every minute (`alarms`), and the popup asks for a refresh after each action.
- **The popup** is `Desktop::bar_panel`: Queue and Projects (#31: Queue replaced Tickets, Reviews and Done),
  Autopilot's switch. Queue (`components/QueueTab.vue`) is one timeline: Earlier (finished, oldest at the top, the
  last 3, "Show N earlier" for the rest, today's count and cost), Now (running: start, step, minutes of its limit,
  Pause; what waits on you, with its actions), Up next (`upNext`: queued and paused by `[queued, rank, id]`, the engine's order, numbered;
  a queued row moves by its arrows, Alt+Up/Down or a drag, each the host's `order` act, the engine's
  `order <id> up|down [<places>]`; a paused row keeps its place and shows Unpause), then My open PRs. It reads every 3 s while open. Approve runs the engine's
  `approve <id>`, which asks in the engine's own macOS dialog (`confirm_approval`), so a page can't
  approve anything. Autopilot's guard approval (`trust-guards`) is never offered: the popup says
  "Open the window to approve".
- **The look is HeroUI's own** (the owner, 2026-12-03: "i dont see heroui-vue being used as i told
  you"). The popup is made of heroui-vue's components as they ship: `Avatar` and `Switch` in the
  header, `Alert` for a failure or Autopilot's approval, `Tabs` with a count `Chip`, one `Card`
  per section with `Separator`s between rows, a status `Chip` per item (a word per status, after
  the window's marks), `Link`, `Button`, `ScrollShadow`, `Spinner` and `EmptyState`. `assets/style.css`
  changes one thing, HeroUI's `--accent` (and its foreground), to Blockodile's lime, in the dark
  theme (`<html class="dark">`). It doesn't copy the window's palette, radii or switch: an earlier
  version did, and it read as hand-made.

The manifest asks for exactly `nativeMessaging`, `storage` and `alarms`, and no `host_permissions`.
Widening either disables the installed extension until the person approves it again.

## How the popup reaches Autopilot

Native messaging, **one message per process**. Each `sendNativeMessage` makes Chrome start
`blockodile` with the caller's origin as `argv[0]` (`main.ts`): another origin is refused. The host
(`native-host.ts`) reads one framed message (a 4-byte little-endian length, then JSON, at most
64 KiB), writes one reply and exits. It answers three requests (core's `hostRequestSchema`, strict):

- `state`: the engine's `json`, slimmed (`slimState`).
- `board`: the Projects tab's (issue #17): `board all` and `json` at once, slimmed (`slimBoard`) to
  the projects (`json`'s `repos` in order, each with its own tracker from `trackerByRepo`, else
  `tracker`, and `own`) and the open tickets (`done` dropped) with `key`, `title` (200 characters),
  `url`, `status`, `ready`, `mine`, `repo`, and `held`: the status of the agent's item for it from
  the whole snapshot, finished ones too, an unfinished one first; and `failed`, `board all`'s stderr
  lines (5 at most) when it exits 0: it answers when one tracker does, and a tracker that couldn't be
  read says why there (and in `autopilot.log`). Every line counts, though a tracker that answered
  may print there too: not every failure is a provider's `<name>.sh:` line. With none answering, the
  reply gives each line, not only the first. `json` must carry `repos` and `items` and `board all` must be a JSON array,
  and what goes out must parse as core's `panelBoardSchema`; else the reply names which command sent
  nothing, no JSON, or not that (issue #24). Too large is "Your boards are too large to show here".
- `act`: an item action (`approve`, `continue`, `retry`, `skip`, `run`, `unpause`, `pause`) with an
  id checked first (`isItemId`: alphanumeric first, then `[A-Za-z0-9._-]`, 200 at most), or an
  engine action (`stop` → `pause`, `start` → `resume`, `refresh`, `window` → `open -a Blockodile`),
  or `queue` with a ticket's `url` (`https://`, 2,000 characters at most, no whitespace or control
  character) → `run <url>`, the window's ▶ Start. Engine commands run with `execFile` and an argv
  array, never a shell; the pattern alone doesn't stop shell syntax (`https://x/$(id)` passes), the
  argv and the engine's quoted `"$1"` do. A refused `queue` gives every line `run` printed (one per
  tracker it asked, 5 at most), so a Jira link's own reason shows beside GitHub's.

The engine is `engineDir()/autopilot.sh` (installed by `blockodile apply`). Without it, the
reply is `not-installed` and the popup says to open the window and click Install. Waits: 15 s for
`state`, 30 s for an action, 130 s for `approve` and `retry` (the dialog gives up at 120 s), 300 s
for `start`, `refresh`, `board` and `queue` (both read the trackers), as the window waits for them with no limit: `resume` hands off to Herdr
and returns at once; `refresh` reads the tracker and code host, then detaches the rest. An engine
that fails and prints nothing is answered with its exit code.

**Chrome starts the host with a bare PATH** (`/usr/bin:/bin:/usr/sbin:/sbin`), where the engine's
`#!/usr/bin/env bash` finds macOS's bash 3.2. The engine then runs itself again under a 4.4+ bash
from `/opt/homebrew/bin/bash` or `/usr/local/bin/bash` (each asked its version first, so an old one
there can't loop), and says "autopilot needs bash 4.4+" only when neither is one, naming both paths
(a MacPorts or Nix bash, or a Homebrew one a partial upgrade broke, would otherwise read as "brew
install bash", which says it's already installed). It starts its
providers with its own `$BASH` too: their `#!/usr/bin/env bash` would find 3.2 again, under
launchd's tick as well (issue #13; `test/run.sh`, "an old bash"). A released window, which has no
`LSEnvironment`, gets the same.

**The 1 MiB reply cap.** Chrome refuses a host message over 1 MiB, so the host never sends one.
`slimState` keeps every unfinished item, plus finished ones newest first: all finished today and
the 50 newest, 200 at most, each note cut to 500 characters. A state still too large is answered
"Autopilot's state is too large to show here", never a failure.

## Where the host manifest sits, and why

`~/Library/Application Support/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json`, your
Chrome's own folder, written by `blockodile apply` as you (`nativeHostManifestPath`) and recorded in
`applied.json`; `apply --off` removes it. Its `allowed_origins` is the extension's origin only, and
its `path` is your install's wrapper. Before Part 1 (2026-12-06) it was root-owned in Chrome's
system folder; `--unlock` removes that one. Anything running as you can rewrite it to point the
extension at another host, which then gets every request the extension sends and can show a
made-up queue and badge. It gains no approval power: Approve is still the engine's own dialog
(`confirm_approval`), and anything that can write that file already runs as you, the limit
`confirm_approval`'s comment states. `apply` writes the manifest last, and skips it
(`not registered <path>: <problem>`) when a Chrome folder fails the parent check, so the rest is
still installed.

## The ID and its key

The extension's ID is pinned: `EXTENSION_ID` = `fgnmfkhakhajabhcjipchhncbibhfhkg`, from the public
key in the manifest's `key` (`EXTENSION_KEY` in `packages/core/src/extension.ts`). The private key
lives outside the repo, at `~/.config/blockodile/extension-key.pem`: Load unpacked doesn't need
it, a packed `.crx` with the same ID would. The Chrome Web Store is the owner's call, for later.

## Loading it

Settings → Browser extension (`settings_view.rs`) shows the folder (`install::extension_dir`) with
Copy, whether it's built, whether Chrome's host is registered (the manifest file exists), and the
steps: open `chrome://extensions` and turn on Developer mode, Load unpacked and paste the folder
(⌘⇧G), pin Blockodile. The folder is the app bundle's `Contents/Resources/extension`, which
`bundle-app.sh` builds and copies, else this checkout's `apps/extension/.output/chrome-mv3`. The path
stays the same across updates, so the extension needn't be loaded again, but Chrome picks up a
changed unpacked folder only after Reload on `chrome://extensions` or a restart of Chrome.

## Checking it in a real browser

`pnpm --filter @blockodile/extension test` runs in happy-dom, which has no layout. The end-to-end
check (2026-12-03) ran Playwright's Chromium against a scratch copy of `apps/desktop/demo/state`
with the real engine, nothing installed, and opened `chrome-extension://<id>/popup.html` in a tab:

- **Branded Google Chrome ignores `--load-extension`.** Use Playwright's Chromium (`channel:
  'chromium'`, headless works) with `--disable-extensions-except` and `--load-extension`.
- **Its native-messaging folder is the profile's**: `<user-data-dir>/NativeMessagingHosts/`. A host
  manifest there, pointing at a wrapper that runs `apps/cli/dist/blockodile.mjs` with
  `BLOCKODILE_ROOT`, `BLOCKODILE_HOME`, `AUTOPILOT_STATE` and `AUTOPILOT_CONFIG` in scratch,
  works without writing anything under `~/Library`.
- **The running item needs a live pid**: `autopilot.sh json` marks a running item whose pid is gone
  as failed, so give `BLK-142.json` the pid of a `sleep`.
- **The popup remembers its tab** (`storage.local`), so a reused profile opens on the last one.
- **The background reads the boards, not the popup** (issue #24): Chrome closes a popup on any click
  outside it, which ended its read, so the read never landed until someone held the popup open for
  all of it. The popup sends `read-board`; the service worker (`readBoard` in `background.ts`) asks
  the host over `connectNative`, and writes `board`, `boardError` (a failed read's reason, the
  last read kept) and `boardReading` (when a read started) to `storage.local`, which the popup
  follows (`storage.onChanged`): the spinner, a failure and the read all survive a reopen. Relied on
  (Chrome's service worker lifecycle page, from memory, **unverified** against the page in this
  run): a worker stops after 30 s idle, and an open native-messaging port keeps it alive since
  Chrome 105, where a `sendNativeMessage` past 30 s has no such promise. A read still marked after
  6 minutes (the host's 300 s, and one more) is taken as lost and the next ask reads again. A
  Queue's `act` stays in the popup: the click reaches the engine anyway; only a refusal shown in
  the popup's alert is lost if it closes first.
- **The Projects tab keeps its last read** in `storage.local` (`board`, with when it landed) and
  shows it at once: `board all` took 18 s on the owner's Mac, a Jira project read through Claude
  Code's connection most of it (about 6 s since its reads go at once, 2026-12-14). It reads again when the tab opens and that read is over 10 minutes
  old, and after Check GitHub; a failed read shows the engine's reason and keeps the last one. Its
  open projects (`openProjects`) and sub-tab (`projectsView`) are remembered too. Can start is
  `ready`, yours first; Mine is the window's `yours`, `mine !== false` or held by the agent (an
  engine that can't say who you are lists them all). "read 14:02" names the day when it isn't today's.
  `not-installed` shows nothing in the tab (the top alert explains it) and `refused` (an installed
  CLI older than the extension) says to install again (`inWords`). A ticket the agent has any item for, finished too (same `key`), shows that
  item's state in place of Queue, as the window's `board_waiting` hides ▶: `run <link>` on a done
  item runs it again (`lib/panel.ts`, `projectRows`, `heldStatus`). A kept read that doesn't parse
  as `panelBoardSchema`, or whose `at` doesn't parse, is dropped and read again (`keptBoard`).
- **Chrome's `storage.local` keeps a Vue reactive proxy's arrays as objects** (`{"0": …}`), and
  happy-dom's storage fake keeps the proxy as it is, so a unit test can't see it: store the plain
  value, then put it in the ref (PR #21's first round stored `board.value`, and every reopen threw
  `tickets.filter is not a function`).
- **Four tabs fit 400px only with less padding** (heroui's tab has 16px a side: the last of 4 ended at 415px of
  400). Since #31 there are two, at heroui's own padding.
- **Chrome cuts a popup off at 600px.** With Autopilot's approval waiting, a long list made the
  popup 650px; the popup is capped at 600 and its list (a `ScrollShadow`) gives way first
  (`App.vue`).
- **HeroUI's `Tabs.Panel` has its own top margin**: a `gap` on `Tabs` on top of it leaves a hole
  above the first card.

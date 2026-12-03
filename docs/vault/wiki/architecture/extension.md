---
type: architecture
project: blockodile
tags: [extension, chrome, native-messaging, guard, popup]
created: 2026-12-03
updated: 2026-12-03
sources:
  [
    apps/extension/wxt.config.ts,
    apps/extension/entrypoints/background.ts,
    apps/extension/entrypoints/guard.content.ts,
    apps/extension/entrypoints/popup/App.vue,
    apps/extension/lib/guard.ts,
    apps/extension/lib/install.ts,
    apps/extension/lib/panel.ts,
    apps/extension/assets/style.css,
    apps/cli/src/main.ts,
    apps/cli/src/native-host.ts,
    apps/cli/src/commands/apply.ts,
    packages/core/src/extension.ts,
    packages/core/src/policy.ts,
    packages/core/src/site.ts,
    apps/desktop/src/install.rs,
    apps/desktop/src/settings_view.rs,
    scripts/make-app.sh,
    docs/superpowers/plans/2026-12-03-browser-extension.md,
  ]
---

# The browser extension (`apps/extension`)

A Chrome extension (WXT, Vue 3, heroui-vue) that is the menu bar panel in the browser, and a guard
on AI sites. No login, no server, no network: its only channel is `runtime.sendNativeMessage` to
`blockodile` on this Mac. The spec is Part 2 of
`docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`.

## What it is

- **The toolbar badge** (`badge` in `lib/panel.ts`) has the menu bar icon's states: `!` in RED when
  the read failed, the needs-you count in systemYellow (`!` when only Autopilot's guard approval
  waits), `off` when stopped, the running count on LIME, the queued count on LINE2. The background
  reads it every minute (`alarms`), and the popup asks for a refresh after each action.
- **The popup** is `Desktop::bar_panel`: Tickets, Reviews and Done, Autopilot's switch, Needs you,
  Now, Paused, queued items, My open PRs. It reads every 3 s while open. Approve runs the engine's
  `approve <id>`, which asks in the engine's own macOS dialog (`confirm_approval`), so a page can't
  approve anything. Autopilot's guard approval (`trust-guards`) is never offered: the popup says
  "Open the window to approve".
- **The guard** is a content script on core's `KNOWN_AI_HOSTS` (11 hosts, `*://*.<host>/*`, which
  matches the host itself too), top frame only, from `document_start`. It checks pastes (every
  clipboard type, and any files), a file input's `input` and `change`, and drops, against the
  policy the host gives it: secrets (core's scanning) and protected files (`evaluateFileName`).
  A block shows a notice in the page's corner and sends one line to the decision log.

The manifest asks for exactly `nativeMessaging`, `storage` and `alarms`, and no `host_permissions`.
Widening either disables the installed extension until the person approves it again.

## How the popup reaches Autopilot

Native messaging, **one message per process**. Each `sendNativeMessage` makes Chrome start
`blockodile` with the caller's origin as `argv[0]` (`main.ts`): another origin is refused. The host
(`native-host.ts`) reads one framed message (a 4-byte little-endian length, then JSON, at most
64 KiB), writes one reply and exits. It answers four requests (core's `hostRequestSchema`, strict):

- `state`: the engine's `json`, slimmed (`slimState`).
- `act`: an item action (`approve`, `continue`, `retry`, `skip`, `run`, `unpause`, `pause`) with an
  id checked first (`isItemId`: alphanumeric first, then `[A-Za-z0-9._-]`, 200 at most), or an
  engine action (`stop` → `pause`, `start` → `resume`, `refresh`, `window` → `open -a Blockodile`).
  Engine commands run with `execFile` and an argv array, never a shell.
- `policy`: the default policy plus this Mac's rules. A broken `rules.json` gives the default
  policy and the error, so secrets stay blocked. The background stores both, and the popup shows
  the error: "This Mac's rules can't be read (…). The guard uses the default rules until they're
  fixed."
- `log`: one guard decision, appended as `{at, agent: "browser", kind, decision, rule}`. Never the
  pasted text, a file name, a page or a host.

The engine is `engineDir()/autopilot.sh` (installed by `sudo blockodile apply`). Without it, the
reply is `not-installed` and the popup says to open the window and click Install. Waits: 15 s for
`state`, 30 s for an action, 130 s for `approve` and `retry` (the dialog gives up at 120 s), 300 s
for `start` and `refresh`, as the window waits for them with no limit: `resume` hands off to Herdr
and returns at once; `refresh` reads the tracker and code host, then detaches the rest. An engine
that fails and prints nothing is answered with its exit code.

**The 1 MiB reply cap.** Chrome refuses a host message over 1 MiB, so the host never sends one.
`slimState` keeps every unfinished item, plus finished ones newest first: all finished today and
the 50 newest, 200 at most, each note cut to 500 characters. A state still too large is answered
"Autopilot's state is too large to show here", never a failure.

## The guard's two limits

- **Path patterns aren't checked on upload.** A browser gives a file's name, not its path, so
  `evaluateFileName` matches the name as a path with no folder: `.env*` blocks `.env` and
  `**/*.pem` blocks `key.pem`, but a pattern that needs a folder (`config/master.key`, `~/…`, `/…`)
  matches no upload.
- **Only the first 512 kB of each file** is scanned for secrets (`READ_LIMIT`). A secret deeper in
  a big file isn't found.

It fails closed: a check that throws, or a file that can't be read, blocks. An upload is held
while it's checked (the input emptied at once) and replayed with an untrusted event when allowed;
untrusted events are the replay or the page's own, and are never checked. A replayed drop has no
default action, so an allowed drop onto a file input the page doesn't take itself gets its files
set, then `input` and `change`, as the browser would. Not covered: dragged
text, a file input in a closed shadow root, iframes, `showOpenFilePicker` and
`navigator.clipboard.read` (no events), tabs open before the install (a reload starts it). After a
blocked dialog pick, the page still sees the trusted `change`, with no files in it.

## Where the host manifest sits, and why

`/Library/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json`, Chrome's system-wide
folder, written by `sudo blockodile apply` (`nativeHostManifestPath`), root-owned and recorded in
`applied.json`; `apply --off` removes it. Its `allowed_origins` is the extension's origin only.
The spec put it in the user folder (`~/Library/Application Support/Google/Chrome/...`); the
designer's call against it: `apply` runs as root, so the manifest goes where root's other files
go. That doesn't stop it being shadowed: Chrome reads the user folder first, so a same-name
manifest there, written by anything running as the person, points the extension at another host.
So the guard never applies a policy weaker than `DEFAULT_POLICY` (`floored` in `install.ts`):
secrets stay blocked, and the protected files are the defaults plus the stored ones. `apply`
writes the manifest last, and skips it (`not registered <path>: <problem>`) when a Chrome folder
fails the parent check, so the hooks are still applied. Installing without `sudo` (the spec's
Part 1) moves it to the user folder with the rest.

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
`make-app.sh` builds and copies, else this checkout's `apps/extension/.output/chrome-mv3`. The path
stays the same across updates, so the extension needn't be loaded again, but Chrome picks up a
changed unpacked folder only after Reload on `chrome://extensions` or a restart of Chrome.

## Checking it in a real browser

`pnpm --filter @blockodile/extension test` runs in happy-dom, which has no layout, no trusted
events and no real `DataTransfer`. The end-to-end check (2026-12-03) ran Playwright's Chromium
against a scratch copy of `apps/desktop/demo/state` with the real engine, nothing installed:

- **Branded Google Chrome ignores `--load-extension`.** Use Playwright's Chromium (`channel:
  'chromium'`, headless works) with `--disable-extensions-except` and `--load-extension`.
- **Its native-messaging folder is the profile's**: `<user-data-dir>/NativeMessagingHosts/`. A host
  manifest there, pointing at a wrapper that runs `apps/cli/dist/blockodile.mjs` with
  `BLOCKODILE_ROOT`, `BLOCKODILE_HOME`, `AUTOPILOT_STATE` and `AUTOPILOT_CONFIG` in scratch,
  works without writing anything under `~/Library`.
- **`setInputFiles` with a buffer fires untrusted events**, which the guard ignores by design. Give
  it file paths: Playwright then uses CDP's `DOM.setFileInputFiles`, whose events are trusted, as a
  dialog's are. A trusted drop: CDP `Input.dispatchDragEvent` (dragEnter, dragOver, drop) with
  `data.files`.
- **Chrome cuts a popup off at 600px.** With guards waiting, a long list made the popup 650px; the
  popup is capped at 600 and its list gives way first (`App.vue`).
- **HeroUI's switch is near-square** under the window's `--radius`: `style.css` draws the window's
  30×18 pill (`bar_switch`), FG thumb on LINE2, INK on LIME.

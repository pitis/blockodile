# Browser extension: the menu bar panel in Chrome, and the AI-site guard — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Chrome extension whose popup is the window's menu bar panel, whose toolbar icon shows the menu bar icon's state, and whose content script blocks secrets and protected files pasted or uploaded on AI sites, all through a local native-messaging helper, with no login and no network.

**Architecture:** `apps/extension` (WXT, Vue 3, heroui-vue) talks only to `blockodile`, which Chrome starts as a native-messaging host: one JSON request in, one reply out, then it exits. The host runs Autopilot's engine (`autopilot.sh json` and its item commands), hands the guard the default policy plus this Mac's rules, and appends guard blocks to the decision log. The protocol (host name, extension ID, request and reply types) lives once in `@blockodile/core`, so the CLI and the extension cannot drift.

**Tech Stack:** WXT ^0.21.5 + @wxt-dev/module-vue ^1.0.3, Vue ^3.5.44, heroui-vue (tarball v3.2.8.4) + @heroui/styles 3.2.7, Tailwind ^4.3.3, vitest ^5.0.5, TypeScript ~6.0, zod (core's), Node 24, pnpm 12. Rust/GPUI for the window's Settings page.

**Changed after review (2026-12-03):** the owner dropped the AI-site guard (Task 6, and its
parts in Tasks 1, 2, 4 and 7: the `policy` and `log` requests, `evaluateFileName`, the background's
policy poll and log relay, the manifest description, and the guard's end-to-end check), and the popup is HeroUI's own
look with a lime accent rather than a copy of the window's (Task 5). See
`docs/vault/wiki/architecture/extension.md` for what was built.

**Spec:** `docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`, Part 2. The extension's paste guard, notice and theme handling (Tasks 4 and 6) follow an earlier prototype, with this plan's copy.

## Global Constraints

- No login, no server, no network. The extension's only channel is `runtime.sendNativeMessage`. No `host_permissions`, no Sentry, no analytics. "Nothing else leaves the extension."
- Manifest `permissions` exactly `['nativeMessaging', 'storage', 'alarms']`. Content-script `matches` = `KNOWN_AI_HOSTS.map((h) => \`*://*.${h}/*\`)`. Never widen either casually: each widening disables the installed extension until the person approves it again.
- Approve goes only through the engine's own macOS dialog (`approve <id>` → `confirm_approval`). Autopilot's guard approval (`trust-guards`) is never offered from the browser. The popup says "Open the window to approve" instead.
- A decision-log line from the browser carries only `agent: 'browser'`, `kind` (`secret` | `file`), `decision`, `rule`. Never the pasted text, a file name, a page or a host.
- Engine commands run with `execFile` and an argv array, never a shell. An item id must match `^[A-Za-z0-9._-]+$` (the engine's `valid_id`), checked in the host before anything runs.
- Chrome refuses a host reply over 1 MiB: the host never sends one.
- The look is the window's, dark only: BG `#0a0a0a`, PANEL `#0e0e0e`, LINE `#232323`, LINE2 `#303030`, FG `#d0d0d0`, BRIGHT `#f2f2f2`, DIM `#808080`, LIME `#b4ee35` (text on it INK `#0a0a0a`), RED `#ff6b5e`, HOVER `#1b1b1b`, radius 7px, popup width 400px. Needs-you yellow is macOS systemYellow `#ffd60a`; all-done green is systemGreen `#30d158`.
- Copy: plain sentences, like the window's; no "team", "account" or "sign in".
- Public repo: no former-employer names, no ticket keys from elsewhere, no mention of anything server-side. Commit as `Pitis <38134956+pitis@users.noreply.github.com>`, no AI attribution, never `--no-verify`, never force-push. `make check` passes before every push.
- No file under `autopilot.sh`, `hooks/`, `prompts/` or `providers/` changes, so Autopilot's guard hashes stay as they are.
- One branch `feat/browser-extension`, worktree `worktrees/7--browser-extension`, one PR.

## Review Focus

1. **A large queue:** hundreds of finished items, or long notes, push `autopilot.sh json` past 1 MiB. The person expects the popup to still open. Pinned by `slimState` keeps a 5,000-item snapshot under 1 MiB (Task 2).
2. **Autopilot not installed, or the engine failing or hanging:** the person expects a sentence saying why and an "!" badge, not a blank popup. Pinned by the host's not-installed, non-zero-exit and timeout replies (Task 2) and `badge` on an error (Task 4).
3. **A crafted request:** an action outside the list, an id like `../x` or `-rf`, or an extra field. The person expects nothing to run. Pinned by `handle` refusing each one before the engine is called (Task 2).
4. **A broken `~/.blockodile/rules.json`:** the person expects secrets still blocked and the error shown. Pinned by the `policy` reply giving the default policy plus the error (Task 2), and by the guard falling back to `DEFAULT_POLICY` (Task 6).
5. **The extension reloaded while an AI tab stays open:** the orphaned content script can't reach the background. The person expects the paste still blocked and told to reload the page. Pinned by `guardPaste` blocking when `send` returns false (Task 6).

---

### Task 1: The protocol in core, the pinned extension ID, and file-name checks

**Files:**
- Create: `packages/core/src/extension.ts`, `packages/core/src/extension.test.ts`
- Modify: `packages/core/src/policy.ts` (add `evaluateFileName` beside `evaluateFile`), `packages/core/src/policy.test.ts`, `packages/core/src/index.ts`

**Interfaces:**
- Produces (in `extension.ts`):
  - `NATIVE_HOST = 'app.blockodile.host'`, `EXTENSION_KEY: string` (base64 DER public key), `EXTENSION_ID: string` (32 chars a–p), `EXTENSION_ORIGIN = \`chrome-extension://${EXTENSION_ID}/\``.
  - `ITEM_ACTIONS = ['approve','continue','retry','skip','run','unpause','pause'] as const`, `ENGINE_ACTIONS = ['stop','start','refresh','window'] as const`, and types `ItemAction`, `EngineAction`.
  - `isItemId(s: unknown): s is string`, true for `^[A-Za-z0-9._-]{1,200}$`.
  - `hostRequestSchema` (zod, strict objects), one of:
    `{type:'state'}` | `{type:'act', action: ItemAction, id: string}` | `{type:'act', action: EngineAction}` | `{type:'policy'}` | `{type:'log', kind:'secret'|'file', decision:'block'|'warn', rule: string}`.
    `rule` must match `^(secrets|files):` and be at most 200 chars.
  - `type HostRequest = z.infer<typeof hostRequestSchema>`.
  - `type HostReply<T> = {ok: true, data: T} | {ok: false, error: string}`.
  - `type PanelItem`: `id, kind, status`, and optional `key, title, url, note, wait, queued, manual, finished, repo, number, rank, prs, session, cost, doing, steps, step, started`, named as the engine's item JSON names them (see `apps/desktop/src/model.rs` `Item`).
  - `type MyPr`: as `model.rs`'s `MyPr` (`repo, number, url, title, isDraft, decision, ci`).
  - `type PanelState = {paused: boolean, nextTick: string, items: PanelItem[], mine: MyPr[], mineAt: string, mineFailed: string, guardsWaiting: boolean}`.
  - `type PolicyReply = {policy: Policy, error?: string}`.
- Produces (in `policy.ts`): `evaluateFileName(policy: Policy, name: string): Verdict`. It tests `BUILT_IN_PROTECTED` and `policy.agents.protectedFiles` patterns that hold no `/` against the bare name, case-insensitively, the way `fileMatches` does. Patterns with a `/` are skipped: a browser upload has no path (shortcut: a path pattern such as `config/master.key` isn't checked on upload; upgrade if Chrome ever exposes paths).

- [ ] **Step 1: Generate the key pair, outside the repo**

```bash
mkdir -p ~/.config/blockodile && umask 077
openssl genrsa -out ~/.config/blockodile/extension-key.pem 2048
openssl rsa -in ~/.config/blockodile/extension-key.pem -pubout -outform DER | base64   # → EXTENSION_KEY
openssl rsa -in ~/.config/blockodile/extension-key.pem -pubout -outform DER | shasum -a 256 | head -c 32 | tr 0-9a-f a-p   # → EXTENSION_ID
```

The `.pem` never enters the repo. It is needed only to publish to the Chrome Web Store under the same ID later.

- [ ] **Step 2: Write the failing tests**

`extension.test.ts`:
- `'the ID is the one Chrome derives from the key'`: `createHash('sha256').update(Buffer.from(EXTENSION_KEY, 'base64')).digest('hex').slice(0, 32)` with each hex digit mapped `0-f → a-p` equals `EXTENSION_ID`.
- `'accepts each request the host answers'`: `hostRequestSchema.parse` succeeds for `{type:'state'}`, `{type:'act', action:'continue', id:'ABC-12'}`, `{type:'act', action:'refresh'}`, `{type:'policy'}` and `{type:'log', kind:'secret', decision:'block', rule:'secrets:anthropic-key'}`.
- `'refuses anything else'`: `safeParse(...).success` is false for each of:
  - `{type:'act', action:'trust-guards'}`
  - `{type:'act', action:'continue'}` (no id)
  - `{type:'act', action:'refresh', id:'x'}`
  - `{type:'act', action:'skip', id:'../x'}` and `id:'-rf'`
  - `{type:'state', extra:1}`
  - `{type:'log', kind:'site', decision:'block', rule:'secrets:x'}`
  - `{type:'log', kind:'secret', decision:'block', rule:'paste: sk-ant-…'}`
  - a `rule` 201 chars long
  - `{type:'shell', cmd:'ls'}`

`policy.test.ts`, describe `evaluateFileName`:
- `.env` under a policy with `protectedFiles: ['.env']` → `{decision:'block', rule:'files:.env'}`
- `.ENV` → block
- `*.pem` matches `id.pem`
- `notes.txt` → allow
- `master.key` under `['config/master.key']` → allow (path patterns are skipped)

- [ ] **Step 3: Run them to see them fail**

Run: `pnpm --filter @blockodile/core test`
Expected: FAIL. `extension.js` doesn't exist and `evaluateFileName` isn't exported.

- [ ] **Step 4: Implement `extension.ts` and `evaluateFileName`, and export both from `index.ts`**

The id check inside the schema uses `isItemId`, so the host and the popup share one rule.

- [ ] **Step 5: Run the tests to see them pass**

Run: `pnpm --filter @blockodile/core test && pnpm --filter @blockodile/core typecheck`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add packages/core
git commit -m "feat(core): the browser extension's protocol, its pinned ID, and file-name checks for uploads"
```

---

### Task 2: `blockodile` as Chrome's native-messaging host

**Files:**
- Create: `apps/cli/src/native-host.ts`, `apps/cli/src/native-host.test.ts`
- Modify: `apps/cli/src/main.ts`, `apps/cli/src/main.test.ts`

**Interfaces:**
- Consumes:
  - from Task 1: `hostRequestSchema`, `HostReply`, `PanelState`, `PolicyReply`, `EXTENSION_ORIGIN`.
  - existing: `engineDir()` (commands/apply.ts), `readLocalRules`, `withLocal` (local-rules.ts), `logDecision` (decision-log.ts), `DEFAULT_POLICY`.
- Produces:
  - `readMessage(input: NodeJS.ReadableStream, max = 64 * 1024): Promise<unknown>`: Chrome's framing, a 4-byte little-endian length then UTF-8 JSON. It rejects a length over `max` and a stream that ends early.
  - `encodeMessage(value: unknown): Buffer`: throws `RangeError` over 1 MiB (1,048,576 bytes).
  - `type Engine = (argv: string[], timeoutMs: number) => Promise<{code: number, stdout: string}>`.
  - `type HostDeps = {engine: Engine | null, openWindow: () => Promise<void>, policy: () => PolicyReply, log: (d: {kind: 'secret'|'file', decision: 'block'|'warn', rule: string}) => void}`.
  - `handle(raw: unknown, deps: HostDeps): Promise<HostReply<PanelState | PolicyReply | null>>`.
  - `slimState(snapshot: unknown, today: string /* YYYY-MM-DD, local */): PanelState`.
  - `nativeHost(origin: string): Promise<number>`: reads one message from stdin, writes one reply, returns 0. A foreign origin gets exit 1 and nothing runs.
  - `main.ts`: `argv[0] === EXTENSION_ORIGIN` → `nativeHost(argv[0])`. Any other `chrome-extension://…` → exit 1, unknown caller. Chrome passes the caller's origin as the first argument, so the manifest points at the existing `bin/blockodile` wrapper and no second wrapper is needed.

Behaviour `handle` pins:
- **state:**
  - `engine(['json'], 15_000)`; exit 0 → `{ok:true, data: slimState(JSON.parse(stdout), today)}`.
  - `engine === null` (no `engineDir()/autopilot.sh`) → `{ok:false, error:'not-installed'}`.
  - A non-zero exit or unparsable output → `{ok:false, error:'Autopilot didn\'t answer: <first line of stdout, ≤200 chars>'}`.
  - A timeout → `{ok:false, error:'Autopilot didn\'t answer in 15 s'}`.
- **act, item:** `engine([action, id], action === 'approve' ? 130_000 : 30_000)`. The approve dialog gives up after 120 s.
- **act, engine-wide:**
  - `stop` → `['pause']`
  - `start` → `['resume']`
  - `refresh` → `['refresh']`
  - `window` → `openWindow()`, which runs `execFile('/usr/bin/open', ['-a', 'Blockodile'])`.
- **act replies:** `{ok:true, data:null}` on exit 0, else `{ok:false, error:<first stdout line>}`. The engine prints "not approved", "isn't paused" and the like there.
- **policy:** `deps.policy()`. The real one returns:
  - `{policy: withLocal(DEFAULT_POLICY, rules)}` with rules;
  - `{policy: DEFAULT_POLICY}` without;
  - `{policy: DEFAULT_POLICY, error: e.message}` when `readLocalRules` throws.
- **log:** `deps.log(...)` → `{ok:true, data:null}`. The real one calls `logDecision({agent:'browser', ...})`.
- **Anything `hostRequestSchema` refuses:** `{ok:false, error:'refused'}`, and `deps.engine`, `deps.log` and `deps.openWindow` are never called.

`slimState` keeps:
- every unfinished item;
- every item finished today;
- the 50 newest other finished items.

Each item keeps only `PanelItem`'s fields, with `note` cut to 500 chars. `guardsWaiting = guards.fresh || guards.changed.length > 0`.

- [ ] **Step 1: Write the failing tests** (`native-host.test.ts`; fake `Engine` and deps, no real engine)
  - `'reads a framed message and refuses one over the limit'`: `readMessage` of `[len 15 LE][{"type":"state"}]` → `{type:'state'}`; a header saying 70,000 → rejects; a stream that ends after 2 header bytes → rejects.
  - `'encodes as Chrome reads it, and never over 1 MiB'`: `encodeMessage({a:1}).readUInt32LE(0) === 7`; an object of 1,048,577 bytes throws `RangeError`.
  - `'state runs the engine's json and slims it'`: the fake returns a snapshot with one running item carrying `log`, `pid` and `recent`; the reply's item has no `log`, `pid` or `recent`; `engine` was called with `(['json'], 15000)`.
  - `'a 5,000-item queue still fits'`: 5,000 finished items, each with a 2,000-char note, newest first → `encodeMessage({ok:true, data: slimState(...)})` doesn't throw, and `items.length` is ≤ 50 + those finished today.
  - `'says why when Autopilot is missing, fails or hangs'`:
    - `engine: null` → `{ok:false, error:'not-installed'}`;
    - exit 1 with stdout `"bad id\n"` → error contains `bad id`;
    - a fake that rejects with `{killed: true}` → error `Autopilot didn't answer in 15 s`.
  - `'item actions reach the engine with the id as its own argument'`: `{type:'act', action:'skip', id:'ABC-1'}` → engine called with `(['skip','ABC-1'], 30000)`; `approve` → timeout `130000`.
  - `'engine-wide actions map to its commands'`: stop → `['pause']`, start → `['resume']`, refresh → `['refresh']`, window → `openWindow` called once.
  - `'refuses a crafted request before anything runs'`: each refused request from Task 1's list → `{ok:false, error:'refused'}`, with the engine, log and openWindow spies never called.
  - `'a broken rules file still blocks secrets'`: point `BLOCKODILE_HOME` at a temp dir whose `rules.json` is `{` → the real policy dep returns `DEFAULT_POLICY` and an `error` naming the file.
  - `'a guard block is logged with nothing but its rule'`: `{type:'log', kind:'secret', decision:'block', rule:'secrets:anthropic-key'}` → `logDecision` spy gets exactly `{agent:'browser', kind:'secret', decision:'block', rule:'secrets:anthropic-key'}`.

  In `main.test.ts`:
  - `'the extension's origin starts the host'`: `nativeHost` is mocked and called with `EXTENSION_ORIGIN`.
  - `'another extension is refused'`: `main(['chrome-extension://aaaa/'])` → 1, and `nativeHost` isn't called.

- [ ] **Step 2: Run them to see them fail**

Run: `pnpm --filter @blockodile/core build && pnpm --filter @blockodile/cli test -- native-host main`
Expected: FAIL. `native-host.js` doesn't exist.

- [ ] **Step 3: Implement `native-host.ts` and the `main.ts` dispatch**

The real `Engine` uses `execFile(join(engineDir(), 'autopilot.sh'), argv, {timeout, maxBuffer: 32 MiB})`, and is `null` when that file doesn't exist. Chrome's bare PATH is fine: the engine adds Homebrew and `~/.local/bin` itself (`autopilot.sh` line 10).

- [ ] **Step 4: Run the tests to see them pass**

Run: `pnpm --filter @blockodile/cli test && pnpm --filter @blockodile/cli typecheck && pnpm --filter @blockodile/cli lint`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/cli
git commit -m "feat(cli): blockodile answers the browser extension as Chrome's native-messaging host"
```

---

### Task 3: `apply` registers the host with Chrome

**Files:**
- Modify: `apps/cli/src/commands/apply.ts`, `apps/cli/src/commands/apply.test.ts`

**Interfaces:**
- Consumes: `NATIVE_HOST`, `EXTENSION_ORIGIN` (Task 1); apply's own `put`, the `applied.json` record and `off`.
- Produces: `nativeHostManifestPath = () => join(rootDir(), '/Library/Google/Chrome/NativeMessagingHosts', \`${NATIVE_HOST}.json\`)` (macOS only), with content:
  `{"name": NATIVE_HOST, "description": "Blockodile", "path": "<installDir>/bin/blockodile", "type": "stdio", "allowed_origins": [EXTENSION_ORIGIN]}`.

Designer's call, against the spec's `~/Library/...` path: `apply` runs as root today, and everything it writes is root-owned and recorded. Chrome's system-wide folder keeps the manifest that way. It can still be shadowed: Chrome reads the user folder first, so a same-name manifest there points the extension at another host. So the guard never applies a policy weaker than the default (`installGuard`). Part 1 (install without `sudo`) moves it to the user folder along with the rest.

- [ ] **Step 1: Write the failing tests** (under `BLOCKODILE_ROOT`, as the file's other tests run)
  - `'registers the browser extension's host'`: after `apply({off:false})` on darwin, the manifest parses, `path` ends `/Blockodile/bin/blockodile`, and `allowed_origins` is `[EXTENSION_ORIGIN]`; `applied.json` lists the manifest's path.
  - `'--off takes the host out'`: after `apply({off:true})` the manifest is gone.
  - `'not on Linux'`: with `process.platform` stubbed to `linux`, no manifest is written.

- [ ] **Step 2: Run them to see them fail**

Run: `pnpm --filter @blockodile/cli test -- apply`
Expected: FAIL. No manifest is written.

- [ ] **Step 3: Write the manifest in `on()` through `put` (mode 0o644), creating its folders as apply creates others**

- [ ] **Step 4: Run the tests to see them pass**

Run: `pnpm --filter @blockodile/cli test`
Expected: PASS, the file's existing tests included.

- [ ] **Step 5: Commit**

```bash
git add apps/cli/src/commands
git commit -m "feat(cli): apply registers the extension's native-messaging host with Chrome, and --off removes it"
```

---

### Task 4: The extension package, the panel's model, and the toolbar badge

**Files:**
- Create:
  - `apps/extension/package.json` (`@blockodile/extension`, private; scripts `build: wxt build`, `dev: wxt`, `typecheck: wxt prepare && vue-tsc --noEmit`, `lint: eslint .`, `test: wxt prepare && vitest run`)
  - `apps/extension/wxt.config.ts`, `apps/extension/tsconfig.json`, `apps/extension/vitest.config.ts` (WXT's fake browser, as before)
  - `apps/extension/public/icon/{16,32,48,128}.png`: from `apps/desktop/assets/blockodile-512.png` with `sips -z`
  - `apps/extension/lib/host.ts`, `apps/extension/lib/panel.ts`, `apps/extension/lib/panel.test.ts`
  - `apps/extension/entrypoints/background.ts`, `apps/extension/lib/badge.test.ts`

**Interfaces:**
- Consumes: Task 1's types, constants and `KNOWN_AI_HOSTS`.
- Produces:
  - `wxt.config.ts` manifest: `name: 'Blockodile'`; `description: 'Your Autopilot queue in the toolbar, and a guard against pasting secrets into AI sites.'`; `key: EXTENSION_KEY`; `permissions: ['nativeMessaging','storage','alarms']`; no `host_permissions`.
  - `host<T>(req: HostRequest): Promise<HostReply<T>>` (lib/host.ts) wraps `browser.runtime.sendNativeMessage(NATIVE_HOST, req)`. "Specified native messaging host not found." or "Access to the specified native messaging host is forbidden." → `{ok:false, error:'not-installed'}`; any other rejection → `{ok:false, error: e.message}`.
  - `lib/panel.ts`, a port of `apps/desktop/src/model.rs`, same names in camelCase and the same rules:
    - `NEEDS_YOU = ['behind','blocked','failed','flagged']`, `FINISHED = ['done','cancelled','skipped']`
    - `isReview(i)` (kind `review`, `fix`, `mention` or `findings`, as `Item::is_review`)
    - `inLane(i, lane: 0|1)`, `needsYou(items)`, `upNext(items)`, `done(items)` (newest finished first)
    - `needsYouActions(i): ItemAction[]`, `queueActions(i): ItemAction[]`
    - `label(i)`, `summary(i)`
    - `todayDone(items, today: string): {n: number, cost: number}`
    - `stateText(s: PanelState | null, error: boolean): string`
  - `badge(s: PanelState | null, error: boolean): {text: string, color: string, textColor: string}`, the menu bar icon's states (`model::bar_icon`), in order:
    - failed read → `!` on RED
    - needs you or guards waiting → the needs-you count (`!` when only guards wait) on `#ffd60a`, black text
    - stopped → `off` on LINE2
    - running → the running count on LIME, INK text
    - queued → the queued count on LINE2
    - else → `''`
  - `background.ts`:
    - an alarm `poll` every minute, plus on install and startup:
      - `host({type:'state'})` → `action.setBadgeText`, `setBadgeBackgroundColor`, `setBadgeTextColor`, and `setTitle(stateText(...))`;
      - `host({type:'policy'})` → `storage.local.set({policy: PolicyReply})`;
      - a `not-installed` reply stores nothing, so the guard uses the default.
    - `runtime.onMessage` `{type:'log', ...}` from the content script → `host` with the same object; nothing else is relayed.
    - `{type:'refresh-badge'}` from the popup → a fresh state read.

- [ ] **Step 1: Write the failing tests**

`panel.test.ts`, mirroring `model.rs`'s tests for the same functions:
- a `flagged` item's needs-you actions are `['approve','retry','skip']`
- `failed` with a session → `['continue','retry','skip']`; `behind` → `['continue','skip']`
- `queued` → `['run','skip']`; `paused` → `['unpause','skip']`
- `upNext` sorts queued by `queued` then `rank`, with paused after
- `done` puts newest first and items with no finish time last
- `label` of a review with repo `acme/shop` and number 55 is `shop #55`
- `summary` drops `DONE` and links
- `stateText`:
  - paused → `Stopped`
  - idle → `Idle · next check 10:40`
  - 2 running and 1 needing you → `Working on 2 · 1 needs you`
  - guards waiting adds `needs your approval`
  - `null` → `Loading…`; `null` with an error → `Status unknown`
- `todayDone` counts `done` and `cancelled` finished today and sums their cost

`badge.test.ts`: one test per state above, plus `'a failed read wins over everything'`.

- [ ] **Step 2: Run them to see them fail**

Run: `pnpm install && pnpm --filter @blockodile/extension test`
Expected: FAIL. `lib/panel.ts` doesn't exist.

- [ ] **Step 3: Add the package, then implement `host.ts`, `panel.ts`, `badge` (in panel.ts) and `background.ts`**

Add the dependencies at the versions in Tech Stack, plus `@fontsource-variable/geist`. If pnpm 12 stops on a build script, add an `allowBuilds` line with its reason, as `pnpm-workspace.yaml` asks.

- [ ] **Step 4: Run the tests, the typecheck and the build**

Run: `pnpm --filter @blockodile/extension test && pnpm --filter @blockodile/extension typecheck && pnpm --filter @blockodile/extension build`
Expected: PASS. `.output/chrome-mv3/manifest.json` has the `key` and exactly the three permissions.

- [ ] **Step 5: Commit**

```bash
git add apps/extension pnpm-lock.yaml pnpm-workspace.yaml
git commit -m "feat(extension): the package, the panel's model from the window, and the toolbar badge"
```

---

### Task 5: The popup: the menu bar panel, in heroui-vue

**Files:**
- Create:
  - `apps/extension/assets/style.css`: Tailwind, `@heroui/styles`, Geist, and HeroUI's tokens set to the window's palette (Global Constraints). Dark only: the window has no light mode.
  - `apps/extension/entrypoints/popup/{index.html, main.ts, App.vue}`
  - `apps/extension/components/{LaneBody.vue, ItemRow.vue, DoneList.vue}`
  - `apps/extension/entrypoints/popup/App.test.ts` (with `@vue/test-utils` and happy-dom; add both as devDependencies)

**Interfaces:**
- Consumes: `host` and `lib/panel.ts` (Task 4), `PanelState`, `ITEM_ACTIONS`, `ENGINE_ACTIONS` (Task 1).
- Produces: a popup laid out as `Desktop::bar_panel` (apps/desktop/src/bar_panel.rs), top to bottom:
  1. **Header:** the croc (34px) and `stateText`.
  2. **Tabs:** Tickets · Reviews · Done, each with its count (open items in lane 0, open items in lane 1, `done(items).length`). The tab picked last is kept in `storage.local`.
  3. **Problems:** the error in RED. `not-installed` reads: "Blockodile isn't installed on this Mac yet. Open the window and click Install."
  4. **Autopilot card:**
     - a heroui-vue `Switch`: on = "Picking up work" (act `stop` when switched off), off = "Stopped" (act `start`);
     - on Done, `Today: <n> done, $<cost>` with two decimals;
     - when `guardsWaiting`: "Autopilot needs your approval" and a button "Open the window to approve" (act `window`). No approve button here.
  5. **Body:**
     - **Tickets:** Needs you, then Now (running, with `doing` and step `n/m`), Paused, then Unfinished · resumes where it stopped, then Queue (`<n> not started · next <label>`).
     - **Reviews:** Needs you, Reviewing for others, My PRs · autopilot fixing, then My PRs from `mine` (title, CI and review state, linked).
     - **Done:** `done(items)` with their PR links.
     - The body scrolls past 360px.
  6. **Footer:** Open (act `window`, then `window.close()`) and Check GitHub (act `refresh`).

  An item's label opens its `url` in a new tab (`browser.tabs.create`); a PR link opens the PR. Each action button is a heroui-vue `Button` that calls `host({type:'act', action, id})`. The button stays disabled until the next state read lands, as the window's `Pending` does. The popup reads state on open and every 3 s while open, and asks the background to refresh the badge after each action.

  Left out on purpose (they stay in the window):
  - the at-once chips, Run now, the @mentions switch;
  - the tracker's To do tickets;
  - reply boxes and take over;
  - Autopilot's guard approval.

- [ ] **Step 1: Write the failing component tests** (`App.test.ts`, mounting App.vue with `host` mocked)
  - `'shows what needs you, with its actions'`: a state with one `flagged` ticket titled "Rate-limit checkout" → the text includes "Needs you" and "Rate-limit checkout", with buttons Approve, Retry and Skip; clicking Approve calls `host` with `{type:'act', action:'approve', id}`.
  - `'the switch stops and starts Autopilot'`: `paused:false` → toggling calls act `stop`; `paused:true` → it reads "Stopped", and toggling calls `start`.
  - `'approval for Autopilot itself goes to the window'`: `guardsWaiting:true` → "Open the window to approve" is shown, and no button calls `trust-guards` or approve without an id.
  - `'says when Blockodile isn't installed'`: `host` resolves `{ok:false, error:'not-installed'}` → the install sentence shows.
  - `'Reviews lists my PRs'`: `mine` with one PR → its title links to its url.

- [ ] **Step 2: Run them to see them fail**

Run: `pnpm --filter @blockodile/extension test -- App`
Expected: FAIL. `App.vue` doesn't exist.

- [ ] **Step 3: Implement the popup**

Use heroui-vue's `Button`, `Switch`, `Card`, `Tabs` and `Chip` where the panel has the same control. Follow `bar_panel.rs` for the order and wording; follow the window's palette and radius for the look.

- [ ] **Step 4: Run the tests and look at it**

Run: `pnpm --filter @blockodile/extension test && pnpm --filter @blockodile/extension typecheck && pnpm --filter @blockodile/extension build`
Expected: PASS.

Then screenshot `popup.html` at 400px wide against Task 7's demo host, and look for clipping, overflow and contrast. The screenshot stays in the scratchpad, never in the repo.

- [ ] **Step 5: Commit**

```bash
git add apps/extension
git commit -m "feat(extension): the popup is the menu bar panel: needs you, running, queued, my PRs, and Autopilot's switch"
```

---

### Task 6: The guard on AI sites: pastes and uploads

**Files:**
- Create:
  - `apps/extension/entrypoints/guard.content.ts`
  - `apps/extension/lib/guard.ts`, `apps/extension/lib/guard.test.ts`
  - `apps/extension/lib/notice.ts`: the earlier prototype's, unchanged in behaviour
  - `apps/extension/lib/messages.ts`: `type GuardMessage = {type:'log', kind:'secret'|'file', decision:'block', rule:string}`

**Interfaces:**
- Consumes: `evaluateSecrets`, `evaluateFileName`, `DEFAULT_POLICY`, `KNOWN_AI_HOSTS`, `PolicyReply` (core); `storage.local.policy` written by the background (Task 4).
- Produces:
  - `guardPaste(policy, event: ClipboardEvent, send: (m: GuardMessage) => boolean): void`: the earlier prototype's, but any non-allow verdict blocks (local rules can't set `warn`), and the copy reads:
    - "Blockodile blocked this paste: it holds a secret (<types>)."
    - When `send` is false: " Reload this page: Blockodile was updated, so this block wasn't logged."
    - A paste that can't be checked is blocked: "Blockodile couldn't check this paste, so it was blocked."
    - A paste carrying files goes through `guardFiles`.
  - `checkFiles(policy, files: File[]): Promise<{decision: 'allow'} | {decision: 'block', rule: string, kind: 'secret'|'file', what: string}>`:
    - each name is checked with `evaluateFileName` first;
    - then the first 512 kB of each file with `evaluateSecrets`;
    - `what` is the sentence the notice shows, e.g. "`.env` is a protected file" or "`notes.txt` holds a secret (anthropic-key)".
  - `guardFiles(policy, event: Event, files: File[], send, replay: () => void): void`:
    - stops a trusted `input`, `change`, `drop` or file-carrying `paste` in the capture phase;
    - runs `checkFiles`;
    - on allow, calls `replay()`, which re-dispatches an equivalent event with the same files (`input` then `change` on the same `<input type=file>`; a `drop` or `paste` with a new `DataTransfer` holding them);
    - on block, clears the input (`value = ''`), shows the notice and sends the log;
    - on a check that throws, blocks.
    - Untrusted events are ignored, so a replay is never checked twice and never loops.
  - `guard.content.ts`: matches `KNOWN_AI_HOSTS`, `runAt: 'document_start'`, top frame. The policy is `storage.local.policy?.policy ?? DEFAULT_POLICY`, kept current with `storage.onChanged`. It listens on `window`, capture phase, for `paste`, `input`, `change` and `drop`.

- [ ] **Step 1: Write the failing tests** (`guard.test.ts`, happy-dom)
  - `'a pasted secret is blocked and logged by its rule only'`: a trusted paste of `sk-ant-api03-` + 95 chars → `preventDefault` called, notice text includes "holds a secret (anthropic-key)", `send` called once with exactly `{type:'log', kind:'secret', decision:'block', rule:'secrets:anthropic-key'}`.
  - `'an orphaned page still blocks'`: `send` returns false → still blocked, and the notice includes "Reload this page".
  - `'a clean paste goes through'`: "hello" → not prevented, nothing sent.
  - `'a page's own synthetic paste is ignored'`: `isTrusted` false → no check, nothing sent.
  - `'a protected file name is blocked on upload'`: `protectedFiles: ['.env']`, a `change` with `.env` → input cleared, `replay` not called, `send` gets `{kind:'file', rule:'files:.env'}`.
  - `'a file holding a secret is blocked'`: `notes.txt` whose text holds a GitHub token → blocked with `secrets:github-token`. Use the type name core's `findSecrets` reports.
  - `'only the first 512 kB are read'`: a 2 MB file with the secret at 1 MB → allowed, `replay` called. This pins the documented limit.
  - `'a clean upload is replayed once'`: `replay` is called exactly once, and the replayed (untrusted) event isn't checked again.
  - `'the default policy blocks secrets when no policy is stored'`: `storage.local` is empty → the guard uses `DEFAULT_POLICY`, and the secret paste is blocked.

- [ ] **Step 2: Run them to see them fail**

Run: `pnpm --filter @blockodile/extension test -- guard`
Expected: FAIL. `lib/guard.ts` doesn't exist.

- [ ] **Step 3: Implement `guard.ts`, `notice.ts`, `messages.ts` and `guard.content.ts`**

- [ ] **Step 4: Run every extension check**

Run: `pnpm --filter @blockodile/extension test && pnpm --filter @blockodile/extension typecheck && pnpm --filter @blockodile/extension lint && pnpm --filter @blockodile/extension build`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/extension
git commit -m "feat(extension): the guard blocks secrets and protected files pasted or uploaded on AI sites, and logs each block to this Mac's decision log"
```

---

### Task 7: The window's Settings page, the app bundle, docs, and the end-to-end check

**Files:**
- Modify:
  - `apps/desktop/src/settings_view.rs` (a "Browser extension" page in the "This Mac" group, built like its neighbours)
  - `apps/desktop/src/install.rs` (`extension_dir()` and its test)
  - `scripts/make-app.sh`
  - `CLAUDE.md`: the Extension row and section back, and the "Next" line updated
  - `README.md`: one bullet
  - `docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`: Part 2 marked built, the host-folder call recorded
- Create: `docs/vault/wiki/architecture/extension.md`, with its `[[extension]]` line in `docs/vault/index.md`

**Interfaces:**
- Consumes: `.output/chrome-mv3` from Task 4's build; `EXTENSION_ID` (Task 1); the manifest path (Task 3).
- Produces:
  - `install::extension_dir() -> PathBuf`: `<exe>/../../Resources/extension` when that exists (the app bundle), else `<repo>/apps/extension/.output/chrome-mv3` (from `CARGO_MANIFEST_DIR`, as `cli.rs` finds the repo).
  - The Settings page shows:
    - the folder, with a Copy button;
    - whether Chrome's host is registered (the manifest exists at `/Library/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json`);
    - the steps: 1. Open `chrome://extensions` and turn on Developer mode. 2. Click Load unpacked, press ⌘⇧G and paste the folder. 3. Pin Blockodile to the toolbar.
  - `make-app.sh` runs `pnpm --filter @blockodile/extension build` and copies `.output/chrome-mv3` to `$APP/Contents/Resources/extension`. The path stays the same across updates, so Chrome reloads the extension from there.

- [ ] **Step 1: Write the failing Rust test**

In `install.rs`: `'the extension's folder is the bundle's, else the build's'`. Under a temp exe path with a `Resources/extension` folder it returns that; without one it ends with `apps/extension/.output/chrome-mv3`.

- [ ] **Step 2: Run it to see it fail**

Run: `make desktop-test`
Expected: FAIL. `extension_dir` doesn't exist.

- [ ] **Step 3: Implement `extension_dir`, the Settings page and the `make-app.sh` lines; write the docs**

The vault page covers how the popup reaches Autopilot (native messaging, one message per process), what the guard checks and its two limits (path patterns, 512 kB), the 1 MiB reply cap, why the manifest sits in the system folder, and where the signing key lives (outside the repo).

- [ ] **Step 4: Run the whole gate**

Run: `pnpm format && make check`
Expected: PASS. The engine's suite, `desktop-test` (cargo test and clippy) and `pnpm quality:check`, the extension included.

- [ ] **Step 5: The end-to-end check in a real browser** (nothing installed system-wide; everything in the scratchpad, removed after)

1. Build the CLI and the extension.
2. Write a scratch host wrapper, `#!/bin/sh` + `BLOCKODILE_ROOT=<scratch root> AUTOPILOT_STATE=<copy of apps/desktop/demo/state> exec node <worktree>/apps/cli/dist/blockodile.mjs "$@"`. The scratch root holds a copy of the engine at `Library/Application Support/Blockodile/lib/agent/autopilot.sh`.
3. Register it as a user-level Chromium host at `~/Library/Application Support/Chromium/NativeMessagingHosts/app.blockodile.host.json`.
4. Launch Playwright's Chromium (headless; `--load-extension`, since branded Chrome ignores it) and confirm:
   - the badge shows the demo's state;
   - `chrome-extension://<EXTENSION_ID>/popup.html`, opened as a tab, lists the demo items. Screenshot each tab.
   - Skip on a queued demo item moves it to Done after the next read;
   - a page on a known AI host, served through `page.route` (no network), blocks a pasted `sk-ant-…` key, shows the notice, and adds a `browser` line to the scratch decision log.

   Remove the user-level host manifest afterwards.

- [ ] **Step 6: Commit**

```bash
git add apps/desktop scripts CLAUDE.md README.md docs
git commit -m "feat(desktop): Settings shows how to load the browser extension, and the app bundle carries it"
```

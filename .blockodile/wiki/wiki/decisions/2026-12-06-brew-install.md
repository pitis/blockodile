---
type: decision
project: blockodile
tags: [install, homebrew, release, desktop, cli]
created: 2026-12-09
updated: 2026-12-09
sources:
  [
    docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md,
    docs/superpowers/plans/2026-12-06-brew-install.md,
    scripts/bundle-app.sh,
    scripts/check-bundle.sh,
    scripts/make-app.sh,
    scripts/release.sh,
    packaging/homebrew/blockodile.rb,
    Makefile,
    apps/desktop/src/install.rs,
    apps/desktop/src/cli.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/welcome.rs,
    apps/cli/src/commands/apply.ts,
  ]
---

# brew install: the app carries the CLI and the engine

**Status:** built 2026-12-09 on `feat/brew-install` (PR #10). **Nothing is published**: the tap repo, the
first release and the first `brew install` each wait for the owner's go, and one finding below is
the owner's to settle first.

## Decided

- **A cask in our own tap**: `brew install pitis/tap/blockodile`, cask `blockodile` in the public
  `pitis/homebrew-tap`; the download is `Blockodile-<version>-arm64.zip` on `pitis/blockodile`'s
  GitHub Releases. Plain `brew install blockodile` needs homebrew/cask (a notable project, signed
  and notarized): later.
- **Unsigned for now** (the owner, 2026-12-06). Ad hoc signature only: macOS blocks the first open
  until Open Anyway in System Settings → Privacy & Security. The cask's caveats say so.
- **arm64 only, macOS 13 or newer** (the first with the `realpath` the bundled CLI's wrapper uses).
- **A release is `make release`, by hand**, from `main`. There is no CI.
- **The version** is `apps/desktop/Cargo.toml`'s, tagged `v<version>`.

## The bundle (`scripts/bundle-app.sh <out-dir> [--release]`)

`make app` and `make release` both build `Blockodile.app` with it: the window, the icon, the
extension, and under `Contents/Resources`:

- `lib/blockodile.mjs` and `lib/agent/`: the CLI and the engine **as `apply` installs them**. The
  script runs this checkout's `apply` into a scratch home (`HOME`, `BLOCKODILE_HOME` and
  `BLOCKODILE_ROOT` all scratch) and copies its `lib/`, so the engine's files are `engineFiles`'
  own list and no second one can drift.
- `bin/blockodile`: a `sh` wrapper that runs the CLI with the PATH's `node`. The cask's `binary`
  links it onto your PATH.
- `--release` leaves out `LSEnvironment` (the builder's PATH and shell variables).

`scripts/check-bundle.sh <app> [--release]` runs before a bundle goes anywhere (`make-app.sh` runs
it before replacing `/Applications/Blockodile.app`): the three paths exist, the wrapper's
`status --json` answers, `apply` from the bundle installs the engine (all under a scratch home), and
a release carries no `LSEnvironment`.

**Trap:** `HOME` alone does not move the CLI's state: `paths()` reads `~/.blockodile` from the
passwd home, so a scratch run sets `BLOCKODILE_HOME` too.

## The window

- **Its CLI** (`install::bundle`): the bundle's `lib/blockodile.mjs` when the running binary sits in
  an app bundle, else the checkout's `apps/cli/dist`. Every path comes from the running executable,
  so the app works outside `/Applications`.
- **Its engine** (`Cli::with`): `AUTOPILOT_HOME`, else the installed one, else the bundle's
  (`install::bundled_engine`), else the checkout's. The bundle's is in the installed layout
  (`../blockodile.mjs` beside it), so it keeps config in `~/.config/blockodile/` and state in
  `~/.local/state/blockodile/` (tried: `status` from the bundle wrote only there). Install moves
  files in only from a repo copy (`Cli::repo_copy`): the bundle's engine has none.
- **Until you install, runs wait.** The bundle's `bin/blockodile` is brew's plain wrapper (the
  PATH's node, the caller's environment, any exit status), so the engine takes the CLI beside it
  only where `apply`'s own `node` copy is there too (`autopilot.sh`, `BLOCKODILE_BIN`); the
  bundle's engine asks your install's, and says "Blockodile isn't installed" until there is one,
  which Install ends. Found by the PR's review: the first build let runs start with that wrapper
  as their hook.
- **An older install** (`install::outdated`): when your install's `lib/` misses a file of the
  app's `Resources/lib/` (the CLI and the engine) or has other bytes for it, Health's Policy hook
  row says "Installed from an older build: Install updates it", so a release that changes the
  engine alone is offered too. A `brew upgrade` or `make app` replaces the app, never your
  install. A missing or broken install keeps its own words. `apply` writes the CLI after checking
  the Node it copies, so a refused Node leaves the install older, not half new.
- **Its PATH** (`startup_path` in `main.rs`): `BLOCKODILE_PATH` from `make app`'s `LSEnvironment`
  wins. Else, only when launchd started the window (parent pid 1: the Dock, Finder, `open`, the
  login item), the login shell's PATH, read before the window opens (`launchers::login_path`, 10 s
  at most, asked once: the chat's read takes the same answer), or `/opt/homebrew/bin:/usr/local/bin:`
  before launchd's when that shell can't say, unless they're on it already (the login item's PATH
  was a login shell's). The window then says "Your login shell didn't say its PATH: what it adds
  (claude, node) may not be found". A window a shell started (`make desktop`, the demo) keeps the
  PATH it was given. Apps launchd starts have `SHELL` (seen 2026-12-09 on Ghostty and Slack, parent
  pid 1).
- **Welcome** has a second step, "Install Blockodile" (see
  [[wiki/architecture/desktop-welcome|the welcome guide]]).

## The release (`scripts/release.sh [--dry-run]`)

Refuses, before building or uploading anything: a tree with changes, files git ignores in `hooks/`
or `prompts/` (`engineFiles` ships every plain file there: a `.DS_Store`), a tag `v<version>` here
or on `origin`, a HEAD that isn't `origin/main`, a GitHub release of that version, a tap that
can't be cloned, and a cask already at that version. Then it builds (touching `src/main.rs`: the
shared target dir may hold another worktree's binary; `--locked`), bundles with `--release`,
checks, zips with `ditto -c -k --keepParent`, fills `packaging/homebrew/blockodile.rb`
(`@VERSION@`, `@SHA256@`), refuses if HEAD moved during the build (the main checkout is shared),
creates the release at the commit it checked, and pushes `Casks/blockodile.rb` to the tap. If
writing or pushing the cask fails the release is already up: it keeps its temp folder and says to
commit the cask by hand. `make release-dry` stops after the cask is filled. `make app` touches
`src/main.rs` too.

Checked 2026-12-09: the dry run's cask has the zip's sha256; `ruby -c` and `brew style` pass; the
unzipped app verifies and passes `check-bundle.sh --release`; the dirty-tree, tag and branch
refusals each stopped before building (the branch refusal is now the HEAD one). `check-bundle.sh`
runs the CLI through a link, as brew does: a wrapper without `realpath` fails it (tried).

## Open: Install fails with Homebrew's Node (the owner's call)

`apply` copies the Node it runs with into the install folder, for the hook. Homebrew's node (tried:
26.13.1_4) links `@rpath/libnode.147.dylib`, so a copy of the binary alone can't start, and `apply`
exits 1: "this node can't run from … install the official Node binary". The cask depends on that
node, so on a Mac with no other one, Welcome's Install stops there. It works where nvm's, fnm's or
nodejs.org's node is first on the login shell's PATH.

Not changed here: the hook's runtime is `apply`'s security, and shipping Node in the app was turned
down on 2026-11-15 (112 MB). The options:

1. **The release app carries the official Node.** No `depends_on node`; the Lock stays sound; the
   download grows from 6 MB to about 44 MB (measured: the dry run's zip is 6.0 MB; nvm's official
   v24.13.0 arm64 binary is 118 MB, 38 MB zipped).
2. **`apply` also copies libnode beside the node copy.** Works until Homebrew renames a library it
   links (`/opt/homebrew/opt/…`), when Health says the status failed and Install copies the current
   node; a Lock's node would load libraries from a folder you can write.
3. **Drop `node` from the cask** and ask for Node from nodejs.org first.

## Limits

- **Homebrew 7 refuses a cask from a tap it wasn't told to trust**, but a fully qualified
  `brew install pitis/tap/blockodile` trusts that one cask (brew's own `docs/Tap-Trust.md`).
- **A `make app` window drives its own engine**, never the checkout's: a repo copy nobody installed
  shows in `make desktop`, and moves in with `blockodile agent install --from <folder>`.
- **A release's window reads the login shell before it opens**, so a slow shell start delays it.
  It takes PATH alone: `LANG`, `LC_*` and `CLAUDE_CONFIG_DIR` (which `make app` saves) are
  launchd's, so a `CLAUDE_CONFIG_DIR` set in your shell isn't the one the chat reads.
- **"Older" means different.** Health compares bytes, so an install newer than the app is called
  older too, and Install would put the app's files back.
- **`make app` and `make release` run `apply`** (for the bundle's `lib/`, and in the check), so they
  too need a Node that can be copied: not Homebrew's.
- **Not tried:** `brew install` itself (no tap, no release), the app opened from the Dock, macOS's
  first-open block, and the window's Welcome step on screen.

# brew install Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `brew install pitis/tap/blockodile` installs the window, the CLI and the engine on any Apple Silicon Mac, and a first open gets you to a protected Mac with one click.

**Architecture:** The app bundle carries the CLI and the engine in the same layout `apply` installs (`Contents/Resources/{bin/blockodile, lib/blockodile.mjs, lib/agent/…}`). The window takes the CLI, the engine and its PATH from there, not from the checkout it was built in. `make release` builds that bundle, zips it onto this repo's GitHub Releases, and writes the cask in `pitis/homebrew-tap`.

**Tech Stack:** bash (`scripts/`), Rust + GPUI (`apps/desktop`), Ruby cask DSL (the tap), `gh`.

**Spec:** `docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`, Part 3.

## Global Constraints

- Tap `pitis/homebrew-tap`, a public repo; `brew install pitis/tap/blockodile`.
- The cask installs the app into `/Applications`, links the CLI with `binary`, and has `depends_on formula:` node, jq, bash and herdr.
- **Unsigned for now** (the owner, 2026-12-06). Ad hoc signature only; the first open is blocked once, until you allow it in System Settings → Privacy & Security.
- Downloads go on `pitis/blockodile`'s GitHub Releases, as `Blockodile-<version>-arm64.zip`. arm64 only.
- The version comes from `apps/desktop/Cargo.toml` (`0.1.0` today) and is tagged `v<version>`.
- `make release` is run by hand; there is no CI.
- Config lives in `~/.config/blockodile/` and state in `~/.local/state/blockodile/`: the engine's INSTALLED layout.
- Welcome runs `blockodile apply` (no `sudo`) with a click, then "Set up Autopilot".
- No release is published, and no tap repo is created, without the owner's go.

## Review Focus

1. **A brew upgrade leaves the installed copy (`~/Library/Application Support/Blockodile`) on the old CLI.** Health must say "Installed from an older build: Install updates it" whenever the app's CLI differs from the installed one (Task 1).
2. **A window opened from the Dock has launchd's PATH**: no Homebrew, so no node, herdr or claude. A release build must take PATH from your login shell, and still open, with Homebrew's folder added, when that shell hangs or fails (Task 2).
3. **The app somewhere other than `/Applications`** (brew's `--appdir`, or a dragged copy). Every path comes from the running executable, never a fixed `/Applications` (Tasks 1 and 4).
4. **Brew's node links Homebrew's own libraries.** The copy `apply` makes can stop starting after a `brew upgrade` removes a library it needs. Health then shows the status failing, and offers Install, which copies the current node. This is already covered (`offers` takes `FAILED`); Task 6 writes it down as a limit.
5. **A release built from a dirty tree, an existing tag, or a version already in the cask** must refuse before uploading anything (Task 5).

---

### Task 1: The window takes the CLI and the engine from its app bundle

**Files:**
- Modify: `apps/desktop/src/install.rs` (`bundle`, `health` via a new `older`)
- Modify: `apps/desktop/src/cli.rs` (`Cli::with`)

**Interfaces:**
- Produces: `install::bundle_of(exe: Option<&Path>) -> PathBuf` returns `<exe>/../../Resources/lib/blockodile.mjs` when that is a file, else the checkout's `apps/cli/dist/blockodile.mjs`. `bundle()` calls it with `current_exe`, as `extension_dir_of` does.
- Produces: `install::bundled_engine(exe: Option<&Path>) -> Option<PathBuf>` returns `<exe>/../../Resources/lib/agent` when it holds `autopilot.sh`.
- Produces: `install::older(installed: &[u8], app: &[u8]) -> bool`. The Health row becomes `OLDER` when the installed `lib/blockodile.mjs` differs from the app's.

- [ ] **Step 1: Write the failing tests** in `install.rs`:
  - `the_cli_and_engine_are_the_bundles_else_the_checkouts`: a temp dir `X.app/Contents/{MacOS/blockodile, Resources/lib/blockodile.mjs, Resources/lib/agent/autopilot.sh}`. Expect `bundle_of(Some(exe))` to be the Resources file and `bundled_engine(Some(exe))` to be `Some(…/lib/agent)`. With no `Resources/lib`, expect the checkout path and `None`.
  - `an_install_unlike_the_apps_cli_is_older`: `older(b"a", b"a") == false`, `older(b"a", b"b") == true`.
- [ ] **Step 2: Run them, and watch them fail.** Run `cd apps/desktop && cargo test the_cli_and_engine older`. Expected: they don't compile, because the functions don't exist yet.
- [ ] **Step 3: Implement.**
  - In `Cli::with`, the engine is the installed `lib/agent` when it is there, else `bundled_engine(current_exe)`.
  - Leave `paths` unchanged: a bundled engine has `../blockodile.mjs` beside it, so it gets the INSTALLED config and state, the same as the copy Install makes.
  - Where Health is computed from the installed status (`installed_status` → `health`): when the app carries a CLI (`bundle_of` is a Resources file) and `older(installed_bytes, app_bytes)`, the row is `Err(OLDER)`.
- [ ] **Step 4: Run the tests and `cargo clippy --all-targets -- -D warnings`.** Expected: PASS.
- [ ] **Step 5: Commit.** "The window takes the CLI and the engine from its app bundle".

### Task 2: A release build takes its PATH from your login shell

**Files:**
- Modify: `apps/desktop/src/main.rs` (`main`, the `BLOCKODILE_PATH` block)

**Interfaces:**
- Produces: `fn startup_path(saved: Option<OsString>, login: impl FnOnce() -> Option<String>, launchd: Option<OsString>) -> Option<OsString>`. The order:
  1. `saved` (the `make app` build) wins.
  2. Else the login shell's PATH (`launchers::login_path`, at most `LOGIN_WAIT`).
  3. Else `/opt/homebrew/bin:/usr/local/bin:` followed by launchd's PATH.

- [ ] **Step 1: Write the failing test** `a_release_reads_the_login_shells_path_else_adds_homebrews`. Cover all three branches; a login closure that panics proves `saved` short-circuits it.
- [ ] **Step 2: Run it, and watch it fail.** Expected: it doesn't compile.
- [ ] **Step 3: Implement**, and call it in `main` before gpui starts. The existing SAFETY comment stays true, since no thread runs yet.
- [ ] **Step 4: Run the test.** Expected: PASS.
- [ ] **Step 5: Commit.** "A window not built on this Mac takes its PATH from your login shell".

### Task 3: Welcome's first step installs Blockodile

**Files:**
- Modify: `apps/desktop/src/welcome.rs` (`steps`, `Fix`, the click handler)

**Interfaces:**
- Consumes: `Desktop::install_blockodile`; `setup_policy` (Health's Policy hook row).
- Produces: `steps(herdr, policy, projects, tracker) -> [Step; 4]` in this order:
  1. "Install Herdr"
  2. **"Install Blockodile"**: `done` when `policy` is `Ok`; its fix is `Fix::Install`, which calls `install_blockodile`.
  3. "Add a project"
  4. "Set up Autopilot"

- [ ] **Step 1: Update the existing `steps` tests and add `install_blockodile_is_a_step_ticked_by_health`.** `Some(Err(NOT_INSTALLED))` gives `(Some(false), Fix::Install)`, `Some(Ok("Applied"))` gives `Some(true)`, and `None` gives `None`.
- [ ] **Step 2: Run, and watch it fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test welcome` and clippy.** Expected: PASS.
- [ ] **Step 5: Commit.** "Welcome's first step installs Blockodile".

### Task 4: The app bundle carries the CLI and the engine

**Files:**
- Create: `scripts/bundle-app.sh <out-dir> [--release]`, which builds `Blockodile.app` into `<out-dir>`. It takes what `make-app.sh` does today up to the signature (icon, binary, extension, `Info.plist`), and adds:
  - `Contents/Resources/lib/blockodile.mjs`: `apps/cli/dist/blockodile.mjs`.
  - `Contents/Resources/lib/agent/`: `autopilot.sh`, `config.example.env`, `hooks/`, `prompts/`, and `providers/`'s `.sh` and `.md` files. This is the same set as `engineFiles` in `apps/cli/src/commands/apply.ts`; a comment there and here says to change them together.
  - `Contents/Resources/bin/blockodile` (0755):
    ```sh
    #!/bin/sh
    # The cask's `binary`: brew links it onto your PATH; node is Homebrew's (the cask depends on it).
    here="$(cd "$(dirname "$(realpath "$0")")" && pwd -P)"
    exec node "$here/../lib/blockodile.mjs" "$@"
    ```
  - `CFBundleShortVersionString` comes from `apps/desktop/Cargo.toml`'s version.
  - The `LSEnvironment` block (the builder's PATH and `BLOCKODILE_PATH`) is written only without `--release`.
- Modify: `scripts/make-app.sh`, so it runs `scripts/bundle-app.sh "$S"`, then installs as today.
- Create: `scripts/check-bundle.sh <app>`, which exits non-zero, naming what failed, unless:
  - the three paths above exist;
  - `<app>/Contents/Resources/bin/blockodile status --json`, run under a scratch `HOME`, prints JSON that has `userHook`;
  - `apply`, run from the bundle under that scratch HOME, finds the engine: its output has no `no Autopilot engine`, and it writes `lib/agent/autopilot.sh` under the scratch install folder;
  - a `--release` bundle's `Info.plist` has no `LSEnvironment.PATH`.
- Modify: `Makefile`: `app` runs `scripts/check-bundle.sh` on what it built.

- [ ] **Step 1: Write `scripts/check-bundle.sh`**, and run it on today's `/Applications/Blockodile.app`. Expected: FAIL, "no Contents/Resources/lib/blockodile.mjs".
- [ ] **Step 2: Write `bundle-app.sh`, and make `make-app.sh` use it.**
- [ ] **Step 3: Run** `pnpm turbo run build --filter=@blockodile/cli && (cd apps/desktop && cargo build --release) && scripts/bundle-app.sh <scratch> --release && scripts/check-bundle.sh <scratch>/Blockodile.app`. Expected: PASS. Never touch `/Applications` from a worktree.
- [ ] **Step 4: Commit.** "The app bundle carries the CLI and the engine".

### Task 5: `make release`, and the cask

**Files:**
- Create: `packaging/homebrew/blockodile.rb`, the cask with `@VERSION@` and `@SHA256@` placeholders:
  ```ruby
  cask "blockodile" do
    version "@VERSION@"
    sha256 "@SHA256@"
    url "https://github.com/pitis/blockodile/releases/download/v#{version}/Blockodile-#{version}-arm64.zip"
    name "Blockodile"
    desc "Coding agent that works your tickets under a policy on your own Mac"
    homepage "https://blockodile.app"
    depends_on arch: :arm64
    depends_on formula: ["node", "jq", "bash", "herdr"]
    app "Blockodile.app"
    binary "#{appdir}/Blockodile.app/Contents/Resources/bin/blockodile"
    caveats "Blockodile isn't signed yet: on first open, allow it in System Settings → Privacy & Security."
  end
  ```
- Create: `scripts/release.sh [--dry-run]`. In order:
  1. Refuse a dirty tree, a branch other than `main`, or an existing tag `v<version>`.
  2. Build the CLI and the release binary.
  3. Run `bundle-app.sh <S> --release`, then `check-bundle.sh`.
  4. Zip with `ditto -c -k --keepParent` into `Blockodile-<v>-arm64.zip`, then compute its `shasum -a 256`.
  5. Fill in the cask.
  6. Only without `--dry-run`:
     - run `gh release create v<v> <zip> --repo pitis/blockodile --title "Blockodile <v>"`;
     - clone `pitis/homebrew-tap` into `<S>`;
     - write `Casks/blockodile.rb`, commit "blockodile <v>", and push.

  `--dry-run` prints the zip and the filled cask's paths. It skips the branch check, so it can run in a worktree.
- Modify: `Makefile`, adding `release:` → `scripts/release.sh` and `release-dry:` → `scripts/release.sh --dry-run`.

- [ ] **Step 1: Run `scripts/release.sh --dry-run` before it exists.** Expected: FAIL (no file).
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Check the dry run.**
  - Run `make release-dry`. Expected: a zip, plus a cask whose `sha256` matches `shasum -a 256` of the zip.
  - Run `ruby -c` on the filled cask. Expected: "Syntax OK".
  - Run `brew style` on it in a scratch tap (`brew tap-new --no-git <user>/blockodile-scratch`, copy it into `Casks/`), then `brew untap` that scratch tap. Expected: no offenses.
- [ ] **Step 4: Check that it refuses.** A dirty tree (`touch x` in the worktree) makes the real path refuse before building. A tag that exists makes it refuse.
- [ ] **Step 5: Commit.** "make release: the app zipped onto GitHub Releases, and the cask in pitis/homebrew-tap".

### Task 6: Docs

**Files:**
- Modify: `README.md`. The install section leads with `brew install pitis/tap/blockodile` and says:
  - the app isn't signed yet, and how to allow it;
  - the first open's Welcome installs the hook.
  - A source install (clone, `make app`) stays as the second way.
- Modify: `CLAUDE.md`: "Next" no longer names the cask; the Commands line gains `make release`.
- Modify: the spec's status, "Part 3 built (2026-12-06), first release on the owner's go".
- Vault:
  - `docs/vault/wiki/architecture/desktop.md` (the app bundle's layout, PATH at start, Welcome's step);
  - a decision note `docs/vault/wiki/decisions/2026-12-06-brew-install.md` (unsigned; arm64; the bundle's engine as the window's fallback, in the INSTALLED layout; brew's node limit);
  - `index.md` and `log.md`.
- [ ] **Step 1: Write them.** Then `pnpm format && make check`. Expected: PASS.
- [ ] **Step 2: Commit.** "Docs: brew install".

### After the PR merges (the owner's go, each one)

1. Create the public repo `pitis/homebrew-tap` with a README; the first `make release` writes its `Casks/blockodile.rb`.
2. Run `make release` from the main checkout. That publishes `v0.1.0`.
3. Check on a Mac: `brew install pitis/tap/blockodile`, open the app, allow it, and run Welcome's Install. On the owner's Mac this installs Homebrew's node (they use nvm), and the existing `make app` copy in `/Applications` has to be moved aside first.

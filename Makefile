.PHONY: worktree worktree-setup update check

worktree:
	scripts/worktree.sh new "$(name)" "$(branch)" $(base)

worktree-setup:
	scripts/worktree.sh setup

update:
	scripts/update.sh

check:
	test/run.sh
	@if ! command -v cargo >/dev/null; then echo "desktop-test skipped: cargo is not installed"; \
	elif base=$$(git merge-base HEAD origin/main 2>/dev/null) && git diff --quiet $$base -- apps/desktop autopilot.sh; then \
		echo "desktop-test skipped: apps/desktop and autopilot.sh are as on origin/main"; \
	else $(MAKE) desktop-test; fi
	pnpm quality:check

.PHONY: desktop desktop-test app release release-dry

# The desktop window (Rust + GPUI): apps/desktop/demo/run.sh runs it against demo data instead.
# Release: a debug gpui spends a third of a core redrawing the spinners. One target dir for every
# worktree, so gpui is built once.
CARGO_TARGET_DIR ?= $(HOME)/.cache/blockodile/desktop-target

desktop:
	cd apps/desktop && CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) cargo run --release

# The window in /Applications, built from this checkout: after a merge, `git pull && make app`.
# The CLI too: the app carries it and the engine (scripts/bundle-app.sh), checked before it replaces the app.
app:
	pnpm turbo run build --filter=@blockodile/cli
	cd apps/desktop && touch src/main.rs && CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) cargo build --release
	CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) scripts/make-app.sh

# A release, by hand (there is no CI): the app for another Mac on this repo's GitHub Releases, and its cask in
# pitis/homebrew-tap (scripts/release.sh). release-dry builds the zip and the cask, and uploads nothing.
release:
	CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) scripts/release.sh

release-dry:
	CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) scripts/release.sh --dry-run

# The touch: every worktree builds into the one target dir under the same package id, and cargo calls
# a build fresh when this checkout's sources are older than the last build, which may be another
# worktree's. Untouched, the tests that run can be that worktree's.
desktop-test:
	cd apps/desktop && touch src/main.rs && CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) cargo test && \
		CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) cargo clippy --all-targets -- -D warnings && \
		node --test examples/examples.test.mjs

# Install the CLI, shared engine and headless PR commands. No .app or extension build.
.PHONY: terminal
terminal:
	pnpm turbo run build --filter=@blockodile/cli
	cd apps/desktop && touch src/main.rs && CARGO_TARGET_DIR=$(CARGO_TARGET_DIR) cargo build --release
	cp "$(CARGO_TARGET_DIR)/release/blockodile" apps/cli/dist/terminal-pr
	node apps/cli/dist/blockodile.mjs apply

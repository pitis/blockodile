.PHONY: worktree worktree-setup update check check-engine check-terminal check-workspace

worktree:
	scripts/worktree.sh new "$(name)" "$(branch)" $(base)

worktree-setup:
	scripts/worktree.sh setup

update:
	scripts/update.sh

check:
	$(MAKE) -j3 check-engine check-terminal check-workspace check-rust-cli

check-engine: build-cli
	test/run.sh

# Dependency reuse is optional, including on machines without Python.
cargo_cache = cd apps/terminal-pr && if command -v python3 >/dev/null; then python3 ../../scripts/cargo-cache.py $(1) || :; fi

check-terminal:
	$(call cargo_cache,restore debug)
	cd apps/terminal-pr && cargo fmt --check && cargo test --locked && cargo clippy --locked --all-targets -- -D warnings
	$(call cargo_cache,save debug)

check-workspace:
	pnpm quality:check

# Its tests as a program (apps/cli/test) are the workspace's.
check-rust-cli:
	cd apps/cli/rust && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked

.PHONY: check-rust-cli build-cli build-terminal install-terminal install-herdr-app terminal herdr-app
# Never over the old file: macOS ends a program whose file changes under it.
# By a name of its own: `check` builds twice at once.
put = mkdir -p apps/cli/dist && new=apps/cli/dist/.new-$$$$ && cp $(1) $$new && mv -f $$new apps/cli/dist/$(notdir $(1))

build-cli:
	cd apps/cli/rust && CARGO_TARGET_DIR=target cargo build --locked --release
	$(call put,apps/cli/rust/target/release/blockodile)

build-terminal: build-cli
	$(call cargo_cache,restore release)
	cd apps/terminal-pr && CARGO_TARGET_DIR=target cargo build --locked --release
	$(call cargo_cache,save release)
	$(call put,apps/terminal-pr/target/release/terminal-pr)

install-terminal:
	apps/cli/dist/blockodile apply

# A tab that is installed goes with its CLI: an older one's settings run the Node this takes out.
terminal: build-terminal
	if [ -d "$(HERDR_MOD_DIR)" ]; then $(MAKE) install-herdr-app; else $(MAKE) install-terminal; fi

HERDR_MOD_DIR ?= $(HOME)/.config/herdr-app/mods/blockodile
herdr-app: build-terminal
	$(MAKE) install-herdr-app

install-herdr-app: install-terminal
	mkdir -p "$(HERDR_MOD_DIR)"
	cp integrations/herdr-app/blockodile/*.js integrations/herdr-app/blockodile/mod.json "$(HERDR_MOD_DIR)/"
	rm -f "$(HERDR_MOD_DIR)/settings-store.mjs" # from when the settings were a Node script

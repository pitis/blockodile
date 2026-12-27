.PHONY: worktree worktree-setup update check check-engine check-terminal check-workspace

worktree:
	scripts/worktree.sh new "$(name)" "$(branch)" $(base)

worktree-setup:
	scripts/worktree.sh setup

update:
	scripts/update.sh

check:
	$(MAKE) -j3 check-engine check-terminal check-workspace check-rust-cli

check-engine:
	test/run.sh

# Dependency reuse is optional, including on machines without Python.
cargo_cache = cd apps/terminal-pr && if command -v python3 >/dev/null; then python3 ../../scripts/cargo-cache.py $(1) || :; fi

check-terminal:
	$(call cargo_cache,restore debug)
	cd apps/terminal-pr && cargo fmt --check && cargo test --locked && cargo clippy --locked --all-targets -- -D warnings
	$(call cargo_cache,save debug)

check-workspace:
	pnpm quality:check

# After the workspace's: the comparison runs the TypeScript CLI on the core those build.
check-rust-cli: check-workspace
	cd apps/cli/rust && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
	pnpm --filter @blockodile/cli test:rust

.PHONY: build-terminal install-terminal install-herdr-app terminal herdr-app
build-terminal:
	pnpm install --frozen-lockfile
	pnpm turbo run build --filter=@blockodile/cli
	$(call cargo_cache,restore release)
	cd apps/terminal-pr && CARGO_TARGET_DIR=target cargo build --locked --release
	$(call cargo_cache,save release)
	cp apps/terminal-pr/target/release/terminal-pr apps/cli/dist/terminal-pr

install-terminal:
	node apps/cli/dist/blockodile.mjs apply

terminal: build-terminal
	$(MAKE) install-terminal

HERDR_MOD_DIR ?= $(HOME)/.config/herdr-app/mods/blockodile
herdr-app: build-terminal
	$(MAKE) install-herdr-app

install-herdr-app: install-terminal
	mkdir -p "$(HERDR_MOD_DIR)"
	cp integrations/herdr-app/blockodile/*.js integrations/herdr-app/blockodile/*.mjs integrations/herdr-app/blockodile/mod.json "$(HERDR_MOD_DIR)/"

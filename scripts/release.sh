#!/bin/bash
# `make release`, run by hand (there is no CI): builds Blockodile.app for another Mac, puts it on this repo's
# GitHub Releases as Blockodile-<version>-arm64.zip, and writes the cask in pitis/homebrew-tap, so
# `brew install pitis/tap/blockodile` gets it. The version is apps/desktop/Cargo.toml's, tagged v<version>.
# --dry-run: builds the zip and fills in the cask, uploads nothing, and runs anywhere (a worktree too).
set -euo pipefail

DRY="${1:-}"
[ -z "$DRY" ] || [ "$DRY" = --dry-run ] || { echo "usage: release.sh [--dry-run]"; exit 1; }
[ -f autopilot.sh ] || { echo "run from the repo root"; exit 1; }
REPO=pitis/blockodile
TAP=pitis/homebrew-tap
V="$(sed -n 's/^version = "\(.*\)"/\1/p' apps/desktop/Cargo.toml | head -1)"
[ -n "$V" ] || { echo "no version in apps/desktop/Cargo.toml"; exit 1; }
[ "$(uname -m)" = arm64 ] || { echo "the release is arm64: build it on Apple Silicon"; exit 1; }
# One target dir for cargo and for bundle-app.sh, the Makefile's.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/blockodile/desktop-target}"
S="$(mktemp -d)"

if [ -z "$DRY" ]; then
  trap 'rm -rf "$S"' EXIT
  # Before anything is built or uploaded: a release is what origin/main has, once per version.
  if [ -n "$(git status --porcelain)" ]; then echo "the tree has changes: commit or drop them first"; exit 1; fi
  # apply installs every plain file in hooks/ and prompts/ (engineFiles): one git ignores (.DS_Store) would ship.
  stray="$(git ls-files --others --ignored --exclude-standard -- hooks prompts)"
  if [ -n "$stray" ]; then echo "git ignores these, and they would ship with the engine: $stray"; exit 1; fi
  if git rev-parse -q --verify "refs/tags/v$V" >/dev/null || git ls-remote --exit-code --tags origin "v$V" >/dev/null 2>&1; then
    echo "v$V is already tagged: raise the version in apps/desktop/Cargo.toml"; exit 1
  fi
  git fetch -q origin main
  AT="$(git rev-parse HEAD)"
  if [ "$AT" != "$(git rev-parse origin/main)" ]; then echo "HEAD isn't origin/main: a release is what's merged (pull, or push first)"; exit 1; fi
  if gh release view "v$V" --repo "$REPO" >/dev/null 2>&1; then echo "$REPO already has a release v$V"; exit 1; fi
  # The tap now, not after the upload: a release nobody can install is worse than none.
  gh repo clone "$TAP" "$S/tap" -- -q || { echo "can't clone $TAP: create it first (public, with a README)"; exit 1; }
  if grep -q "version \"$V\"" "$S/tap/Casks/blockodile.rb" 2>/dev/null; then echo "the cask in $TAP is already at $V"; exit 1; fi
fi

pnpm turbo run build --filter=@blockodile/cli
# The touch: every worktree builds into the one target dir, and cargo calls a build fresh when this checkout's
# sources are older than the last build, which may be another worktree's (Makefile, desktop-test).
(cd apps/desktop && touch src/main.rs && cargo build --release --locked)
scripts/bundle-app.sh "$S" --release
scripts/check-bundle.sh "$S/Blockodile.app" --release

ZIP="$S/Blockodile-$V-arm64.zip"
ditto -c -k --keepParent "$S/Blockodile.app" "$ZIP"
SHA="$(shasum -a 256 "$ZIP" | cut -d' ' -f1)"
sed -e "s/@VERSION@/$V/" -e "s/@SHA256@/$SHA/" packaging/homebrew/blockodile.rb >"$S/blockodile.rb"

if [ -n "$DRY" ]; then
  echo "dry run, nothing uploaded:"
  echo "$ZIP"
  echo "$S/blockodile.rb"
  exit 0
fi

# The main checkout is shared: a pull during the build would tag a commit this app wasn't built from.
[ "$(git rev-parse HEAD)" = "$AT" ] || { echo "HEAD moved during the build: run it again"; exit 1; }
gh release create "v$V" "$ZIP" --repo "$REPO" --target "$AT" --title "Blockodile $V" --generate-notes
if ! { mkdir -p "$S/tap/Casks" && cp "$S/blockodile.rb" "$S/tap/Casks/blockodile.rb" \
  && git -C "$S/tap" add Casks/blockodile.rb && git -C "$S/tap" commit -q -m "blockodile $V" \
  && git -C "$S/tap" push -q origin HEAD; }; then
  trap - EXIT
  echo "v$V is on GitHub Releases, but the cask wasn't pushed: commit $S/tap/Casks/blockodile.rb to $TAP by hand"
  exit 1
fi
echo "released v$V: brew install pitis/tap/blockodile"

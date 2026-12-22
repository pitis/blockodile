#!/usr/bin/env bash
# Optional real Cargo benchmark, with no writes to the developer's repo or cache.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export BLOCKODILE_CARGO_CACHE="$tmp/cache"
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR
mkdir "$tmp/no-python"
ln -s /usr/bin/true "$tmp/no-python/cargo"
/usr/bin/make check-terminal PATH="$tmp/no-python"
git init -q -b main "$tmp/repo"
mkdir -p "$tmp/repo/apps/terminal-pr" "$tmp/repo/scripts"
cp -R apps/terminal-pr/{Cargo.toml,Cargo.lock,src,rust-toolchain.toml} "$tmp/repo/apps/terminal-pr/"
cp scripts/cargo-cache.py "$tmp/repo/scripts/"
cd "$tmp/repo"
git add .
git -c user.email=test@example.invalid -c user.name=test commit -qm base
for name in a b; do git worktree add --quiet --detach "$tmp/$name" HEAD; done
free_kib() { df -kP "$tmp" | awk 'END {print $4}'; }
build(){
  cd "$tmp/$1/apps/terminal-pr"
  python3 ../../scripts/cargo-cache.py restore debug
  cargo build --locked --offline 2>"$tmp/$1.log" || { cat "$tmp/$1.log"; exit 1; }
  if [ "$1" = a ]; then
    touch target/debug/private-note target/debug/deps/unrelated
  fi
  python3 ../../scripts/cargo-cache.py save debug
}
before=$(free_kib)
build a
first=$(free_kib)
cd "$tmp/b/apps/terminal-pr"
mkdir "$tmp/other"
printf '#!/bin/sh\necho different-compiler\n' > "$tmp/other/rustc"
chmod +x "$tmp/other/rustc"
PATH="$tmp/other:$PATH" python3 ../../scripts/cargo-cache.py restore debug
test ! -e target/debug
CARGO_TARGET_DIR="$tmp/override" python3 ../../scripts/cargo-cache.py restore debug
test ! -e target/debug
python3 ../../scripts/cargo-cache.py restore release
test ! -e target/release
build b
second=$(free_kib)
echo "Volume free KiB: $before -> $first -> $second. Growth: A=$((before-first)), B=$((first-second))"
grep 'Compiling serde ' "$tmp/a.log"
if grep 'Compiling serde ' "$tmp/b.log"; then exit 1; fi
grep 'Compiling terminal-pr ' "$tmp/b.log"
sed -i '' 's/Use blockodile/Checkout B uses blockodile/' src/main.rs
(cd "$tmp/a/apps/terminal-pr" && cargo build --offline --locked) &
other=$!
cargo build --offline --locked
wait "$other"
for name in a b; do
  ("$tmp/$name/apps/terminal-pr/target/debug/terminal-pr" 2>"$tmp/$name.out" || test $? = 2) &
done
wait
grep '^Use blockodile' "$tmp/a.out"
grep '^Checkout B uses blockodile' "$tmp/b.out"
# A replacement snapshot must retire the old key in this repository and profile.
(cd "$tmp/a/apps/terminal-pr" && RUSTFLAGS='-C debuginfo=1' python3 ../../scripts/cargo-cache.py save debug)
test "$(find "$tmp/cache" -name .fingerprint -type d | wc -l)" -eq 1
test ! -e target/debug/private-note
test ! -e target/debug/deps/unrelated
echo "Cargo cache isolation passed"

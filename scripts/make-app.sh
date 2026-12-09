#!/bin/bash
# Puts this checkout's Blockodile.app (scripts/bundle-app.sh) in /Applications, replacing what's there (`make app`
# builds it first). From the main checkout: /Applications holds what's merged, never the branch a worktree is on.
set -euo pipefail

S="$(mktemp -d)"
trap 'rm -rf "$S"' EXIT
DEST=/Applications/Blockodile.app
LSREG=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

[ -f autopilot.sh ] || { echo "run from the repo root"; exit 1; }
[ -d .git ] || { echo "run from the main checkout, not a worktree: /Applications holds what's merged"; exit 1; }

scripts/bundle-app.sh "$S"
# Before it replaces the app that works.
scripts/check-bundle.sh "$S/Blockodile.app"

ditto "$S/Blockodile.app" "$DEST.new"
rm -rf "$DEST"
mv "$DEST.new" "$DEST"
"$LSREG" -f "$DEST"

echo "--- installed"
ls -ld "$DEST" | cut -c1-90
du -sh "$DEST" | cut -f1
echo "LSEnvironment keys: $(plutil -extract LSEnvironment xml1 -o - "$DEST/Contents/Info.plist" | sed -nE 's/.*<key>(.*)<\/key>.*/\1/p' | tr '\n' ' ')"
path="$(plutil -extract LSEnvironment.BLOCKODILE_PATH raw -o - "$DEST/Contents/Info.plist")"
for t in herdr claude gh git node pnpm; do printf '%s: %s\n' "$t" "$(PATH="$path" command -v "$t" || echo MISSING)"; done
echo "If Blockodile is open, quit it and open it again."

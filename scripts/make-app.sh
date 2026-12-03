#!/bin/bash
# Wraps the release binary in /Applications/Blockodile.app, replacing what's there (`make app` builds it first).
# The app runs Autopilot from this checkout, so it has to be the main one: a worktree goes away with its PR.
set -euo pipefail

REPO="$(pwd)"
S="$(mktemp -d)"
trap 'rm -rf "$S"' EXIT
BIN="${CARGO_TARGET_DIR:-$HOME/.cache/blockodile/desktop-target}/release/blockodile"
DEST=/Applications/Blockodile.app
LSREG=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

[ -x "$BIN" ] || { echo "no build at $BIN"; exit 1; }
[ -f autopilot.sh ] || { echo "run from the repo root"; exit 1; }
[ -d .git ] || { echo "run from the main checkout, not a worktree: the app runs Autopilot from here"; exit 1; }

APP="$S/Blockodile.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$S/Blockodile.iconset"

# The icon: the repo's own recipe at 1024, every size macOS asks for from it.
swift apps/desktop/assets/dock-icon.swift docs/branding/blockodile/blockodile-head.svg "$S/dock.png" >/dev/null
[ "$(sips -g pixelWidth "$S/dock.png" | awk '/pixelWidth/{print $2}')" = 1024 ] || { echo "icon is not 1024"; exit 1; }
for n in 16 32 128 256 512; do
  sips -z "$n" "$n" "$S/dock.png" --out "$S/Blockodile.iconset/icon_${n}x${n}.png" >/dev/null
  d=$((n * 2))
  sips -z "$d" "$d" "$S/dock.png" --out "$S/Blockodile.iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$S/Blockodile.iconset" -o "$APP/Contents/Resources/Blockodile.icns"

cp "$BIN" "$APP/Contents/MacOS/blockodile"

# Chrome loads the extension unpacked from here (Settings → Browser extension): one path across updates, picked up at Reload on chrome://extensions or a Chrome restart.
pnpm --filter @blockodile/extension build
ditto apps/extension/.output/chrome-mv3 "$APP/Contents/Resources/extension"

# What the login item keeps (login.rs), read from the interactive login shell the way login_path does:
# a window opened from Finder has launchd's PATH, with no Homebrew or cargo folder.
out="$(perl -e 'alarm 20; exec @ARGV' "${SHELL:-/bin/zsh}" -ilc \
  'echo __blockodile_env__; for k in PATH SHELL LANG LC_ALL LC_CTYPE CLAUDE_CONFIG_DIR; do printf "%s=%s\n" "$k" "$(printenv "$k")"; done; echo __overrides__; env | sed -nE "s/^((AUTOPILOT|BLOCKODILE)_[A-Z_]*)=.*/\1/p"' \
  </dev/null 2>/dev/null)"
vars="$(printf '%s\n' "$out" | sed -n '/^__blockodile_env__$/,/^__overrides__$/p' | sed '1d;$d')"
overrides="$(printf '%s\n' "$out" | sed -n '/^__overrides__$/,$p' | sed '1d')"
printf '%s\n' "$vars" | grep -q '^PATH=/' || { echo "could not read the login shell's PATH"; exit 1; }

P="$APP/Contents/Info.plist"
plutil -create xml1 "$P"
add() { plutil -insert "$1" -string "$2" "$P"; }
add CFBundleName Blockodile
add CFBundleDisplayName Blockodile
add CFBundleIdentifier app.blockodile.desktop
add CFBundleExecutable blockodile
add CFBundleIconFile Blockodile
add CFBundlePackageType APPL
add CFBundleShortVersionString 0.1.0
add CFBundleVersion "$(git rev-parse --short HEAD)"
plutil -insert NSHighResolutionCapable -bool true "$P"
plutil -insert LSEnvironment -dictionary "$P"
# No AUTOPILOT_HOME: the window drives the installed engine once there is one, else this checkout's, the one it was
# built in (cli.rs), which is this one. A pin would keep it on this copy after Install moved the queue out (#196).
while IFS= read -r line; do
  k="${line%%=*}"; v="${line#*=}"
  [ -n "$v" ] && add "LSEnvironment.$k" "$v"
done <<<"$vars"
# launchd drops PATH from LSEnvironment, and a window opened from the Dock or Finder gets
# /usr/bin:/bin:/usr/sbin:/sbin: the window sets PATH from this one (main.rs).
add LSEnvironment.BLOCKODILE_PATH "$(printf '%s\n' "$vars" | sed -n 's/^PATH=//p')"
plutil -lint "$P"

codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict "$APP" && echo "signature ok (ad hoc)"

ditto "$APP" "$DEST.new"
rm -rf "$DEST"
mv "$DEST.new" "$DEST"
"$LSREG" -f "$DEST"

echo "--- installed"
ls -ld "$DEST" | cut -c1-90
du -sh "$DEST" | cut -f1
echo "LSEnvironment keys: $(plutil -extract LSEnvironment xml1 -o - "$DEST/Contents/Info.plist" | sed -nE 's/.*<key>(.*)<\/key>.*/\1/p' | tr '\n' ' ')"
path="$(printf '%s\n' "$vars" | sed -n 's/^PATH=//p')"
for t in herdr claude gh git node pnpm; do printf '%s: %s\n' "$t" "$(PATH="$path" command -v "$t" || echo MISSING)"; done
echo "overrides in the shell, not copied: ${overrides:-none}"
echo "If Blockodile is open, quit it and open it again."

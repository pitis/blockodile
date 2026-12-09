#!/bin/bash
# Builds Blockodile.app in <out-dir> from this checkout's builds (`make app` and `make release` build them first):
# the window, the browser extension, and the CLI with the engine beside it, so the app works wherever it sits.
# --release: for another Mac, with nothing of the builder's shell in it.
set -euo pipefail

OUT="${1:?usage: bundle-app.sh <out-dir> [--release]}"
RELEASE="${2:-}"
[ -z "$RELEASE" ] || [ "$RELEASE" = --release ] || { echo "usage: bundle-app.sh <out-dir> [--release]"; exit 1; }
S="$(mktemp -d)"
trap 'rm -rf "$S"' EXIT
BIN="${CARGO_TARGET_DIR:-$HOME/.cache/blockodile/desktop-target}/release/blockodile"
CLI=apps/cli/dist/blockodile.mjs

[ -f autopilot.sh ] || { echo "run from the repo root"; exit 1; }
[ -x "$BIN" ] || { echo "no build at $BIN"; exit 1; }
[ -f "$CLI" ] || { echo "no CLI built at $CLI"; exit 1; }

APP="$OUT/Blockodile.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/bin" "$S/Blockodile.iconset"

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

# The CLI and the engine, as `apply` installs them (lib/blockodile.mjs, lib/agent/): installed into a scratch
# home and copied from it, so the engine's files are apply's own list (engineFiles), never a second one here.
# HOME moves the install; BLOCKODILE_HOME the state, which the CLI reads from your real home whatever HOME
# says; BLOCKODILE_ROOT every system path: nothing of yours is read or written.
mkdir -p "$S/home" "$S/root"
# SUDO_USER too: the CLI takes the home from it before HOME (home.ts).
env -u SUDO_USER HOME="$S/home" BLOCKODILE_HOME="$S/home/.blockodile" BLOCKODILE_ROOT="$S/root" node "$CLI" apply \
  >"$S/apply.log" 2>&1 || { cat "$S/apply.log"; echo "apply failed"; exit 1; }
ditto "$S/home/Library/Application Support/Blockodile/lib" "$APP/Contents/Resources/lib"

# The cask's `binary`: brew links it onto your PATH. Node is the PATH's (the cask depends on Homebrew's).
cat >"$APP/Contents/Resources/bin/blockodile" <<'EOF'
#!/bin/sh
here="$(cd "$(dirname "$(realpath "$0")")" && pwd -P)"
exec node "$here/../lib/blockodile.mjs" "$@"
EOF
chmod 755 "$APP/Contents/Resources/bin/blockodile"

P="$APP/Contents/Info.plist"
plutil -create xml1 "$P"
add() { plutil -insert "$1" -string "$2" "$P"; }
add CFBundleName Blockodile
add CFBundleDisplayName Blockodile
add CFBundleIdentifier app.blockodile.desktop
add CFBundleExecutable blockodile
add CFBundleIconFile Blockodile
add CFBundlePackageType APPL
add CFBundleShortVersionString "$(sed -n 's/^version = "\(.*\)"/\1/p' apps/desktop/Cargo.toml | head -1)"
add CFBundleVersion "$(git rev-parse --short HEAD)"
plutil -insert NSHighResolutionCapable -bool true "$P"

if [ -z "$RELEASE" ]; then
  # What the login item keeps (login.rs), read from the interactive login shell the way login_path does:
  # a window opened from Finder has launchd's PATH, with no Homebrew or cargo folder. A release has none
  # of this: its window asks the login shell of the Mac it runs on for PATH alone (main.rs); LANG, LC_*
  # and CLAUDE_CONFIG_DIR are what launchd gives it.
  out="$(perl -e 'alarm 20; exec @ARGV' "${SHELL:-/bin/zsh}" -ilc \
    'echo __blockodile_env__; for k in PATH SHELL LANG LC_ALL LC_CTYPE CLAUDE_CONFIG_DIR; do printf "%s=%s\n" "$k" "$(printenv "$k")"; done; echo __overrides__; env | sed -nE "s/^((AUTOPILOT|BLOCKODILE)_[A-Z_]*)=.*/\1/p"' \
    </dev/null 2>/dev/null)"
  vars="$(printf '%s\n' "$out" | sed -n '/^__blockodile_env__$/,/^__overrides__$/p' | sed '1d;$d')"
  overrides="$(printf '%s\n' "$out" | sed -n '/^__overrides__$/,$p' | sed '1d')"
  printf '%s\n' "$vars" | grep -q '^PATH=/' || { echo "could not read the login shell's PATH"; exit 1; }
  plutil -insert LSEnvironment -dictionary "$P"
  # No AUTOPILOT_HOME: the window drives the installed engine once there is one, else the one this bundle
  # carries (cli.rs). A pin would keep it on a repo copy after Install moved the queue out (#196).
  while IFS= read -r line; do
    k="${line%%=*}"; v="${line#*=}"
    [ -n "$v" ] && add "LSEnvironment.$k" "$v"
  done <<<"$vars"
  # launchd drops PATH from LSEnvironment, and a window opened from the Dock or Finder gets
  # /usr/bin:/bin:/usr/sbin:/sbin: the window sets PATH from this one (main.rs).
  add LSEnvironment.BLOCKODILE_PATH "$(printf '%s\n' "$vars" | sed -n 's/^PATH=//p')"
  echo "overrides in the shell, not copied: ${overrides:-none}"
fi
plutil -lint "$P"

codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict "$APP"
echo "signature ok (ad hoc)"

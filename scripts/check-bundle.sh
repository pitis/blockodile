#!/bin/bash
# Checks that a Blockodile.app carries a CLI and an engine that work from wherever it sits: `make app` and
# `make release` run it before the bundle goes anywhere. What it runs, it runs under a scratch home:
# nothing of yours is read or written. --release: the bundle is for another Mac.
set -euo pipefail

APP="$(cd "${1:?usage: check-bundle.sh <Blockodile.app> [--release]}" && pwd -P)"
R="$APP/Contents/Resources"
fail() { echo "check-bundle: $*" >&2; exit 1; }

for f in lib/blockodile.mjs lib/agent/autopilot.sh bin/blockodile; do
  [ -f "$R/$f" ] || fail "no Contents/Resources/$f"
done
[ -x "$R/bin/blockodile" ] || fail "Contents/Resources/bin/blockodile can't be run"

S="$(mktemp -d)"
trap 'rm -rf "$S"' EXIT
mkdir -p "$S/home" "$S/root"
# HOME moves the install and the agents' settings; BLOCKODILE_HOME the state, which the CLI reads from
# your real home whatever HOME says; BLOCKODILE_ROOT every system path; SUDO_USER, which it reads before HOME.
# Run through a link, as brew's `binary` puts it on your PATH: the wrapper finds the bundle from there.
ln -s "$R/bin/blockodile" "$S/blockodile"
cli() { env -u SUDO_USER HOME="$S/home" BLOCKODILE_HOME="$S/home/.blockodile" BLOCKODILE_ROOT="$S/root" "$S/blockodile" "$@"; }

status="$(cli status --json)" || fail "status --json failed"
case "$status" in *'"userHook"'*) ;; *) fail "status --json has no userHook: $status" ;; esac

out="$(cli apply 2>&1)" || fail "apply failed: $out"
[ -f "$S/home/Library/Application Support/Blockodile/lib/agent/autopilot.sh" ] || fail "apply installed no engine: $out"

# A release has no builder's PATH in it: the window asks your login shell (main.rs).
if [ "${2:-}" = --release ] && plutil -extract LSEnvironment xml1 -o /dev/null "$APP/Contents/Info.plist" 2>/dev/null; then
  fail "a release bundle carries the builder's environment (LSEnvironment)"
fi
echo "bundle ok: $APP"

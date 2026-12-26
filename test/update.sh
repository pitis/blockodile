#!/usr/bin/env bash
# `blockodile update`: main as GitHub has it, built and installed by the trusted version, asks nothing. Anything else waits.
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
t="$(cd "$(mktemp -d)" && pwd -P)"; trap 'chflags -R nouchg "$t" 2>/dev/null; kill "${live:-}" 2>/dev/null; rm -rf "$t"' EXIT
failed=0
is() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected [$2], got [$3]"; failed=1; fi; }
has() { case "$3" in *"$2"*) echo "ok   $1" ;; *) echo "FAIL $1: no [$2] in [$3]"; failed=1 ;; esac; }

state="$t/it's state"; cli="$t/home/an install"; agent="$cli/lib/agent"
mkdir -p "$agent" "$cli/bin" "$t/home/.blockodile" "$t/main/prompts"
cp -R "$root/autopilot.sh" "$root/hooks" "$root/prompts" "$root/providers" "$agent/"
echo old > "$cli/lib/blockodile.mjs"; echo n > "$cli/node"; echo w > "$cli/bin/blockodile"; chmod +x "$cli/node"
echo '{}' > "$t/home/.blockodile/rules.json"

# A stand-in for main: its Makefile installs what it holds, and says how it was called.
cat > "$t/main/Makefile" <<MAKE
build-terminal:
	@test "\$\$HOME" != "$t/home"
	mkdir -p apps/cli/dist && cp bundle apps/cli/dist/blockodile.mjs
	@if [ -e "$t/meddle" ]; then echo x >> "$agent/prompts/review.md"; fi
	@if [ -e "$t/garble" ]; then echo '{' > "$state/items/zz.json"; fi
	@if [ -e "$t/blank" ]; then : > "$state/items/zz.json"; fi
	@if [ -e "$t/plant" ]; then mkdir "$t/tmp/.cargo"; fi
install-terminal:
	@ls -d "$state/disk.lock" "$state/tick.lock" > "$t/locks"
	@test ! -t 0 && test -z "\$\$NODE_OPTIONS" && test "\$\$HOME" = "$t/home"
	cp apps/cli/dist/blockodile.mjs "$cli/lib/blockodile.mjs"
	cp prompts/review.md "$agent/prompts/review.md"
	@if [ -e "$t/slip" ]; then echo x >> "$agent/prompts/review.md"; fi
	@if [ -e "$t/loosen" ]; then echo '{"x":1}' > "$t/home/.blockodile/rules.json"; fi
MAKE
save() { git -C "$1" add -A && git -C "$1" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm "$2"; }
git init -q -b main "$t/main"
echo merged > "$t/main/bundle"; echo merged > "$t/main/prompts/review.md"; save "$t/main" merged

printf '%s\n' "UPDATE_FROM=file://$t/main" "AUTOPILOT_DIALOG=$root/test/fakes/osascript" > "$t/config.env"
export AUTOPILOT_CONFIG="$t/config.env" AUTOPILOT_STATE="$state" BLOCKODILE_SETTINGS="$t/settings.json" FAKE_LOG="$t/log"
mkdir "$t/tmp"; export TMPDIR="$t/tmp" BLOCKODILE_BIN="$cli/bin/blockodile" HOME="$t/home" NODE_OPTIONS=--no-warnings
unset BLOCKODILE_RUN HERDR_MOD_DIR
: > "$FAKE_LOG"
A() { "$agent/autopilot.sh" "$@"; }
waiting() { A json | jq -r '.guards.changed | join(" ")'; }
bundle() { cat "$cli/lib/blockodile.mjs"; }
A trust-guards >/dev/null

said="$(A update 2>&1)"; is "an update of what you merged succeeds" 0 "$?"
is "it installs main" "merged merged" "$(bundle) $(cat "$agent/prompts/review.md")"
is "nothing waits for you" "" "$(waiting)"
is "and nothing was asked" "" "$(grep 'display dialog' "$FAKE_LOG")"
has "it names the commit" "$(git -C "$t/main" rev-parse --short HEAD)" "$said"
is "queued work carries on" "" "$(ls "$state/PAUSED" 2>/dev/null)"
is "nothing can start while files are replaced: both locks are held" 2 "$(wc -l < "$t/locks" | tr -d " ")"
is "it leaves no lock" "" "$(ls -d "$state"/*.lock 2>/dev/null)"
is "nor its copy of main" "" "$(ls -A "$t/tmp")"

# Your git config is a file a run can write: it can't send the update elsewhere.
cp -R "$t/main" "$t/other"; echo other > "$t/other/bundle"; save "$t/other" other
printf '[url "file://%s/other"]\n\tinsteadOf = file://%s/main\n' "$t" "$t" > "$t/home/.gitconfig"
A update >/dev/null 2>&1; is "a git config that points main elsewhere is ignored" merged "$(bundle)"
rm "$t/home/.gitconfig"

echo next > "$t/main/bundle"; save "$t/main" next
echo "# one line" >> "$agent/prompts/review.md"
said="$(A update 2>&1)"; is "a hand edit before the update stops it" 1 "$?"
has "it names the file and what to do" "prompts/review.md" "$said"
has "and the command" "blockodile herdr guards" "$said"
is "nothing is installed and the edit still waits" "merged prompts/review.md" "$(bundle) $(waiting)"
A trust-guards >/dev/null

touch "$t/meddle"; A update >/dev/null 2>&1; is "an edit during the build stops it too" 1 "$?"
is "and still waits" "merged prompts/review.md" "$(bundle) $(waiting)"
rm "$t/meddle"; A trust-guards >/dev/null

mkdir "$t/tmp/.cargo"; touch "$t/tmp/.cargo/config.toml"; said="$(A update 2>&1)"
is "build settings planted above the copy stop it" "1 merged" "$? $(bundle)"
has "and it names them" "$t/tmp/.cargo" "$said"; rm -r "$t/tmp/.cargo"

touch "$t/plant"; A update >/dev/null 2>&1; is "nor does one planted during the build" "1 merged" "$? $(bundle)"
rm -r "$t/plant" "$t/tmp/.cargo"

# Without a temp folder there is no copy to clean up: never the folder you are in.
mkdir "$t/here"; touch "$t/here/yours"
(cd "$t/here" && TMPDIR="$t/missing" A update >/dev/null 2>&1); is "no temp folder: it stops" "1 merged" "$? $(bundle)"
is "and the folder you are in is left alone" yours "$(ls "$t/here" 2>/dev/null)"

BLOCKODILE_RUN=ABC-1 A update >/dev/null 2>&1; is "a run can't update" "1 merged" "$? $(bundle)"
sleep 60 & live=$!
jq -n --argjson p "$live" '{id:"ABC-1",kind:"ticket",status:"running",pid:$p}' > "$state/items/ABC-1.json"
said="$(A update 2>&1)"; is "nor does it replace files under a run" "1 merged" "$? $(bundle)"
has "and it says what to wait for" "ABC-1" "$said"
rm "$state/items/ABC-1.json"; kill "$live"

touch "$t/garble"; said="$(A update 2>&1)"; is "nor when a record can't be read, as it may be running" "1 merged" "$? $(bundle)"
has "and it names the record" "zz.json" "$said"; rm "$t/garble" "$state/items/zz.json"
touch "$t/blank"; said="$(A update 2>&1)"; is "nor when one is empty" "1 merged" "$? $(bundle)"; rm "$t/blank" "$state/items/zz.json"
touch "$t/loosen"; said="$(A update 2>&1)"; is "rules changed during the install aren't trusted with it" 1 "$?"
has "they wait for you" "$t/home/.blockodile/rules.json" "$(waiting)"
rm "$t/loosen"; A trust-guards >/dev/null
touch "$t/slip"; said="$(A update 2>&1)"; is "nor is an engine file that isn't as main has it" 1 "$?"
has "it names that one" "prompts/review.md" "$said"
is "and only an approval clears it" "$cli/lib/blockodile.mjs prompts/review.md" "$(echo again > "$cli/lib/blockodile.mjs"; waiting)"
rm "$t/slip"; A trust-guards >/dev/null

mv "$t/main" "$t/gone"; echo kept > "$cli/lib/blockodile.mjs"; A trust-guards >/dev/null
A update >/dev/null 2>&1; is "GitHub out of reach: nothing is installed" "1 kept" "$? $(bundle)"
is "nor waits" "" "$(waiting)"
mv "$t/gone" "$t/main"; git -C "$t/main" tag main; git -C "$t/main" branch -m main trunk
A update >/dev/null 2>&1; is "a tag named main isn't main" "1 kept" "$? $(bundle)"
git -C "$t/main" branch -m trunk main; git -C "$t/main" tag -d main >/dev/null; printf 'build-terminal:\n\tfalse\n' > "$t/main/Makefile"; save "$t/main" broken
A update >/dev/null 2>&1; is "nor when the build fails" "1 kept" "$? $(bundle)"
"$root/autopilot.sh" update >/dev/null 2>&1; is "a copy run from its repo has nothing to update" 1 "$?"
exit "$failed"

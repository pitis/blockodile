#!/usr/bin/env bash
# #81/#86 and #83/#84 were completed on GitHub but remained in review on Projects.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'chflags -R nouchg "$tmp" 2>/dev/null || :; rm -rf "$tmp"' EXIT
export PATH="$PWD/test/fakes:$PATH" FAKE_LOG="$tmp/calls" AUTOPILOT_STATE="$tmp/state"
export AUTOPILOT_CONFIG="$tmp/config" BLOCKODILE_SETTINGS="$tmp/settings" BLOCKODILE_BIN="$PWD/test/fakes/blockodile"
export FAKE_PROJECT_ITEMS="$tmp/cards" FAKE_CLOSERS="$tmp/links" AUTOPILOT_IN_HERDR=1
mkdir -p "$tmp/state/items" "$tmp/ws" "$tmp/links"
touch "$tmp/state/PAUSED"
printf 'CODE_HOST=github\nREPOS="pitis/blockodile pitis/lib"\nTICKETS=github\nGITHUB_PROJECT=pitis/4\nWORKSPACE="%s/ws"\n' "$tmp" > "$tmp/config"
./autopilot.sh trust-guards
jq -n '{items:[81,83,85,87,89,91,93,97,99,101,109,111,113]|map({id:("card"+tostring),status:"In Review",content:{type:"Issue",repository:"pitis/blockodile",number:.,url:("https://github.com/pitis/blockodile/issues/"+tostring)}})}
  | (.items[]|select(.id=="card109"))["linked pull requests"]=["https://github.com/pitis/blockodile/pull/200"]
  | (.items[]|select(.id=="card99"))["linked pull requests"]=["https://github.com/pitis/blockodile/pull/105","https://github.com/pitis/blockodile/pull/106"]' > "$tmp/cards"
fixture() {
  jq -n --argjson issue "$1" --argjson prs "$2" '{data:{repository:{issue:{number:$issue,state:"CLOSED",stateReason:"COMPLETED",closedByPullRequestsReferences:{pageInfo:{hasNextPage:false},nodes:[$prs[]|{number:.[0],state:.[1],repository:{nameWithOwner:(.[2]//"pitis/blockodile")},url:("https://github.com/"+(.[2]//"pitis/blockodile")+"/pull/"+(.[0]|tostring))}]}}}}}' > "$tmp/links/$1"
}
fixture 81 '[[86,"MERGED"]]'
fixture 83 '[[84,"MERGED"]]'
fixture 85 '[[88,"CLOSED"]]'
fixture 87 '[[90,"MERGED"],[92,"OPEN"]]'
fixture 89 '[[94,"MERGED","other/repo"]]'
fixture 91 '[]'
fixture 93 '[[98,"MERGED"]]'
fixture 97 '[[104,"MERGED","pitis/lib"]]'
fixture 99 '[[105,"CLOSED"],[106,"MERGED"]]'
fixture 101 '[]'
fixture 109 '[[110,"MERGED"]]'
fixture 111 '[]'
fixture 113 '[[114,"CLOSED"]]'
jq '.data.repository.issue.state="OPEN"' "$tmp/links/111" > "$tmp/open111" && mv "$tmp/open111" "$tmp/links/111"
items="$tmp/state/items"
echo '{"kind":"ticket","key":"pitis/blockodile#81","id":"pitis-blockodile-81","status":"done","note":"Draft PR ready for the owner","prs":["https://github.com/pitis/blockodile/pull/86"]}' > "$items/pitis-blockodile-81.json"
echo '{"kind":"ticket","key":"pitis/blockodile#93","id":"pitis-blockodile-93","status":"failed","note":"Build failed","prs":["https://github.com/pitis/blockodile/pull/98"]}' > "$items/pitis-blockodile-93.json"
# 97 merged in another project of REPOS. 99 merged through a replacement. 101 records a PR that doesn't link its issue.
# 109 has another PR on its card alone. 111 is open and waits for an answer.
# 113's linked PR was replaced by one that doesn't link it.
for row in 97:lib/pull/104 99:blockodile/pull/106 101:blockodile/pull/107 109:blockodile/pull/110 111:blockodile/pull/112 113:blockodile/pull/115; do
  jq -n --arg n "${row%%:*}" --arg pr "https://github.com/pitis/${row#*:}" '{kind:"ticket",key:("pitis/blockodile#"+$n),id:("pitis-blockodile-"+$n),status:"done",note:"Draft PR ready",prs:[$pr]}' > "$items/pitis-blockodile-${row%%:*}.json"
done
jq '.status="blocked" | .questions=["Which colour?"]' "$items/pitis-blockodile-111.json" > "$tmp/asks" && mv "$tmp/asks" "$items/pitis-blockodile-111.json"
echo '{"kind":"ticket","key":"pitis/blockodile#95","id":"waiting","status":"queued"}' > "$items/waiting.json"
: > "$FAKE_LOG"
FAKE_GH_FAIL="item-edit --id card83" ./autopilot.sh tick
grep -q 'item-edit --id card81 ' "$FAKE_LOG"
grep -q 'item-edit --id card83 ' "$FAKE_LOG"
for n in 97 99; do
  grep -q "item-edit --id card$n " "$FAKE_LOG"
  jq -e '.note=="PR merged" and .prEnded=="merged" and (.prs|length)==1' "$items/pitis-blockodile-$n.json" >/dev/null
done
! grep -Eq 'item-edit --id card(85|87|89|91|101|109|111|113) |pane run|pane create' "$FAKE_LOG" || exit 1
jq -e '.note=="PR merged" and .prEnded=="merged"' "$items/pitis-blockodile-81.json" >/dev/null
jq -e '.status=="failed" and .note=="Build failed"' "$items/pitis-blockodile-93.json" >/dev/null
./autopilot.sh json | jq -e '.mergeSync["pitis/blockodile#83"].pending and .warn==null' >/dev/null
: > "$FAKE_LOG"
fixture 87 '[[90,"MERGED"],[92,"MERGED"]]'
./autopilot.sh reconcile
grep -q 'item-edit --id card83 ' "$FAKE_LOG"
grep -q 'item-edit --id card87 ' "$FAKE_LOG"
! grep -q 'item-edit --id card81 ' "$FAKE_LOG" || exit 1
./autopilot.sh json | jq -e '.paused and any(.items[]; .id=="waiting" and .status=="queued") and
  (.mergeSync["pitis/blockodile#83"] | .merged and (.pending|not) and .prs==["https://github.com/pitis/blockodile/pull/84"])' >/dev/null
: > "$FAKE_LOG"
./autopilot.sh reconcile
! grep -Eq 'item-edit|pane run' "$FAKE_LOG" || exit 1
# An old draft receipt can outlive a project outage. A retry must repair its note.
jq '.prEnded="merged" | .note="Draft PR ready" | .questions=["Main moved"]' "$items/pitis-blockodile-81.json" > "$tmp/old"
mv "$tmp/old" "$items/pitis-blockodile-81.json"
FAKE_GH_FAIL="project item-list" ./autopilot.sh reconcile
./autopilot.sh json | jq -e '.mergeSync.board.pending' >/dev/null
./autopilot.sh reconcile
jq -e '.note=="PR merged" and .questions==null' "$items/pitis-blockodile-81.json" >/dev/null
# A lookup outage must not become a release signal via a worker URL.
echo '{"kind":"ticket","key":"pitis/blockodile#85","id":"pitis-blockodile-85","status":"failed","note":"Source limit 650000 bytes","prs":["https://github.com/pitis/blockodile/pull/88"]}' > "$items/pitis-blockodile-85.json"
FAKE_GH_STATE=MERGED FAKE_GH_FAIL='TicketClosers' ./autopilot.sh reconcile
./autopilot.sh json | jq -e '.mergeSync["pitis/blockodile#85"].pending and any(.items[]; .key=="pitis/blockodile#85" and .prEnded==null)' >/dev/null
./autopilot.sh reconcile
./autopilot.sh json | jq -e '.warn==null' >/dev/null
# The tracker can move a card to Done between two polls while its PR disappears from open search.
echo '{"kind":"ticket","key":"pitis/blockodile#91","id":"pitis-blockodile-91","status":"done","note":"Draft ready","prs":["https://github.com/pitis/blockodile/pull/102"]}' > "$items/pitis-blockodile-91.json"
fixture 91 '[[102,"OPEN"]]'
./autopilot.sh reconcile
jq '(.items[]|select(.id=="card91").status)="Done" | (.items[]|select(.id=="card85").status)="In review"' "$tmp/cards" > "$tmp/moved"
mv "$tmp/moved" "$tmp/cards"
fixture 85 '[[88,"CLOSED"],[103,"MERGED"]]'
echo '{"kind":"findings","id":"review","status":"failed","url":"https://github.com/pitis/blockodile/pull/102"}' > "$items/review.json"
FAKE_GH_STATE=MERGED ./autopilot.sh reconcile
grep -q 'pr view 200 ' "$FAKE_LOG"
jq -e '.prEnded=="merged" and .note=="PR merged"' "$items/pitis-blockodile-113.json" >/dev/null
if grep -q 'pr view 114 ' "$FAKE_LOG"; then exit 1; fi
jq -e '.note=="PR merged"' "$items/pitis-blockodile-91.json" >/dev/null
jq -e '.status=="skipped" and .prEnded=="merged"' "$items/review.json" >/dev/null
./autopilot.sh json | jq -e '.mergeSync["pitis/blockodile#85"] | (.merged|not) and (.pending|contains("closed without merging"))' >/dev/null
jq -e '.note=="PR merged"' "$items/pitis-blockodile-101.json" >/dev/null
jq -e '.status=="blocked" and .questions==["Which colour?"] and .prEnded==null' "$items/pitis-blockodile-111.json" >/dev/null
# Merged once, then reopened. Its card is back in Todo and the new run waits for approval.
jq '.items |= map(select(.id!="card81"))' "$tmp/cards" > "$tmp/reopened"
mv "$tmp/reopened" "$tmp/cards"
jq -e '.prEnded=="merged" and (.prs|length)==1' "$items/pitis-blockodile-81.json" >/dev/null
./autopilot.sh retry pitis-blockodile-81
jq '.status="flagged" | .note="Needs approval"' "$items/pitis-blockodile-81.json" > "$tmp/held"
mv "$tmp/held" "$items/pitis-blockodile-81.json"
FAKE_GH_FAIL='TicketClosers' ./autopilot.sh reconcile || :
grep -q "pitis-blockodile-81: couldn't look up" "$tmp/state/autopilot.log"
jq -e '.status=="flagged"' "$items/pitis-blockodile-81.json" >/dev/null
cp "$tmp/links/81" "$tmp/closed81"
jq '.data.repository.issue |= (.state="OPEN" | .stateReason="REOPENED")' "$tmp/closed81" > "$tmp/links/81"
# The first check drops the saved merge. The second must not find the old PR on the item either.
FAKE_GH_STATE=MERGED ./autopilot.sh reconcile
FAKE_GH_STATE=MERGED ./autopilot.sh reconcile
jq -e '.status=="flagged" and .note=="Needs approval" and .prEnded==null' "$items/pitis-blockodile-81.json" >/dev/null
./autopilot.sh json | jq -e '.mergeSync["pitis/blockodile#81"]==null' >/dev/null
echo "ticket reconciliation passed"

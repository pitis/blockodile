#!/usr/bin/env bash
# GitHub (github.com or Enterprise through GH_HOST), via the gh CLI (gh auth login).
# Config: GITHUB_OWNER (only review requests and my PRs in this org's or user's repos, optional).
. "$(dirname "$0")/../common.sh"
command -v gh >/dev/null || die "needs the gh CLI"

# `gh api` where a failure matters: on an HTTP error gh prints the response's body on stdout and exits 1, so its
# answer is printed only when the call worked. 4 when GitHub said 404, 1 for any other failure; gh's words on stderr.
api() {
  local out err rc=0
  out="$({ err="$(gh api "$@" 2>&1 >&3)" || { printf '%s\n' "$err" >&2; [[ "$err" == *"HTTP 404"* ]] && exit 4; exit 1; }; } 3>&1)" || rc=$?
  [ "$rc" != 0 ] || printf '%s\n' "$out"
  return "$rc"
}

case "${1:-}" in
  review-requests)
    gh search prs --review-requested=@me --state=open ${GITHUB_OWNER:+--owner "$GITHUB_OWNER"} \
      --json number,repository,isDraft,author,url,title --limit 50 \
      | jq -c '.[] | select(.isDraft | not) | {repo: .repository.nameWithOwner, number, url, title, author: .author.login}' \
      | while read -r pr; do
          sha="$(gh pr view "$(jq -r .number <<<"$pr")" --repo "$(jq -r .repo <<<"$pr")" --json headRefOid -q .headRefOid)" || continue
          jq -c --arg sha "$sha" '. + {sha: $sha}' <<<"$pr"
        done ;;
  review-diff) safe_repo "$2" "$3"; gh pr diff "$3" --repo "$2" --color never ;;
  # Whether my verdict marked $5 on the commit $4 is already there: "true" or "false", or a failure when that can't be read.
  review-submitted) safe_repo "$2" "$3"; [[ "${4:-}" =~ ^[A-Za-z0-9]{4,64}$ ]] || die "review-submitted needs a head commit"
    [[ "${5:-}" =~ ^[a-fA-F0-9-]{36}$ ]] || die "invalid review marker"
    me="$(api user -q .login)" && [ -n "$me" ] || exit 1
    api "repos/$2/pulls/$3/reviews?per_page=100" --paginate | jq -es --arg me "$me" --arg h "$4" --arg marker "<!-- blockodile-review:$5 -->" '
      if length==0 or any(.[];type!="array") then error("missing reviews") else
      any(.[][]; .user.login==$me and .commit_id==$h and ((.body // "")|endswith($marker))) end | tostring' -r ;;
  submit-review) safe_repo "$2" "$3"; gh api "repos/$2/pulls/$3/reviews" --method POST --input - ;;
  ticket-titles)
    safe_key "$2"
    args=()
    for r in $REPOS; do args+=(--repo "$r"); done
    for filter in --state=open --merged; do
      gh search prs "${args[@]}" "$filter" --match title --limit 100 --json title -- "$2" |
        jq -c 'if type!="array" or length>=100 then error("incomplete PR search") else .[] end' || exit 1
    done ;;
  ticket-closers)
    safe_repo "$2" "$3"
    api graphql -f o="${2%%/*}" -f r="${2#*/}" -F n="$3" -f query='query TicketClosers($o:String!,$r:String!,$n:Int!) {
      repository(owner:$o,name:$r) { issue(number:$n) { number state stateReason
        closedByPullRequestsReferences(first:100,includeClosedPrs:true) {
          pageInfo { hasNextPage } nodes { number url state repository { nameWithOwner } }
        }
      } }
    }' | jq -ce --arg repos "$2 $REPOS" --argjson n "$3" '
      select(.errors==null) | .data.repository.issue | select(.number==$n)
      | .closedByPullRequestsReferences as $refs
      | select($refs.pageInfo.hasNextPage==false and ($refs.nodes|type)=="array")
      # A PR closed unmerged was replaced when another one completed the issue.
      | [$refs.nodes[] | select(.state!="CLOSED")] as $live
      | (.state=="CLOSED" and .stateReason=="COMPLETED" and ($live|length)>0
          and all($live[]; .repository.nameWithOwner as $repo | .state=="MERGED" and ($repos|split(" ")|index($repo)!=null)
            and .url==("https://github.com/"+$repo+"/pull/"+(.number|tostring)))) as $merged
      | {prs:[(if $merged then $live else $refs.nodes end)[].url] | unique, $merged,
         closed:[$refs.nodes[] | select(.state=="CLOSED") | .url], open:(.state=="OPEN")}
      | if ($merged|not) and (.closed|length)>0 and any($live[]; .state=="MERGED")
        then .pending="A linked PR closed without merging. Check the required PRs" else . end' ;;
  pr-state) safe_repo "$2" "$3"; gh pr view "$3" --repo "$2" --json state -q .state ;;
  # What a review by itself (#16) starts from: the PR's head commit, its branch and base, and whether it is a draft or over.
  pr-head) safe_repo "$2" "$3"
    # `mine`: I opened it; `fork`: its branch is another repository's (anything but a plain false counts as one).
    # A login that couldn't be read is a failure, never "someone else's": the PR would stop being reviewed for good.
    me="$(api user -q .login)" && [ -n "$me" ] || die "pr-head: your GitHub login couldn't be read"
    pr="$(gh pr view "$3" --repo "$2" --json headRefOid,headRefName,baseRefName,isDraft,state,title,url,author,isCrossRepository,baseRefOid)" || exit 1
    jq -c --arg me "$me" '{sha: .headRefOid, branch: .headRefName, base: .baseRefName, baseSha: .baseRefOid, draft: .isDraft, state, title, url,
        mine: (.author.login == $me), fork: (.isCrossRepository != false)}' <<<"$pr" ;;
  # How far a PR's head ($4) is behind its base branch ($5) as GitHub has that branch now: compare reads the branch's
  # current tip, never the PR's cached baseRefOid (#71: a PR showed an old base after another merged). A stacked or
  # non-main base is just another branch here.
  pr-behind) safe_repo "$2" "$3"; [[ "${4:-}" =~ ^[A-Za-z0-9]{4,64}$ ]] && git check-ref-format "refs/heads/${5:-}" || die "pr-behind needs a head commit and a base branch"
    base="$(urlenc "$5")" || exit 1
    api "repos/$2/compare/$base...$4" -q '{behind: .behind_by, ahead: .ahead_by, baseTip: .base_commit.sha}' ;;
  default-review-base)
    safe_repo "$2" 0
    api graphql -f o="${2%%/*}" -f r="${2#*/}" -f query='query DefaultReviewBase($o: String!, $r: String!) {
      repository(owner: $o, name: $r) { defaultBranchRef { name target { oid } } }
    }' --jq '.data.repository.defaultBranchRef | .name + "@" + .target.oid' ;;
  # The project's review rules as the branch $3 has them: never the PR's own copy. Nothing, and 0, when the branch has
  # no such file (GitHub's 404); any other failure fails, so "couldn't be read" is never taken for "no rules".
  rules-file) safe_repo "$2" 0; [[ "${3:-}" =~ ^[A-Za-z0-9._/-]{1,200}$ ]] || die "rules-file needs a branch"
    path="${4:-review.md}"
    case "$path" in config.json|instructions.md|processes/review.md|review.md) ;; *) die "unknown project file" ;; esac
    api "repos/$2/contents/.blockodile/$path?ref=$3" -H "Accept: application/vnd.github.raw" || [ $? = 4 ] ;;
  # A review's one summary comment on the PR: $5 its id, edited in place. A new one only with no id, or when GitHub
  # says that comment is gone (404): any other failed edit fails, and posts no second comment. Prints the comment's id.
  find-summary) safe_repo "$2" "$3"
    [[ "$4" =~ ^[a-f0-9-]{36}$ ]] || die "invalid summary marker"
    me="$(api user -q .login)" && [ -n "$me" ] || exit 1
    api "repos/$2/issues/$3/comments?per_page=100" --paginate | jq -ers --arg me "$me" --arg marker "<!-- blockodile-summary:$4 -->" '
      if length==0 or any(.[];type!="array") then error("missing comments")
      else [.[][] | select(.user.login==$me and (.body | endswith($marker))) | .id] | first // "" end' ;;
  summary) safe_repo "$2" "$3"; [[ "${5:-}" =~ ^[0-9]{0,20}$ ]] || die "summary: bad comment id"
    if [ -n "${5:-}" ]; then
      api -X PATCH "repos/$2/issues/comments/$5" -f body="$4" --jq .id && exit 0
      [ $? = 4 ] || exit 1
    fi
    api "repos/$2/issues/$3/comments" -f body="$4" --jq .id ;;
  pr-text)  # A PR's, or an issue's (a mention's thread): its title, its text and its comments.
    # $4 "review": without the engine's own summary comment. It changes with each attempt, and a review's saved
    # work is keyed by this text.
    safe_repo "$2" "$3"
    me="$(gh api user -q .login 2>/dev/null)"
    # GraphQL for each comment's edit history: yours only while every edit was yours too.
    gh api graphql --paginate -f o="${2%%/*}" -f r="${2#*/}" -F n="$3" -f query='query($o: String!, $r: String!, $n: Int!, $endCursor: String) {
      repository(owner: $o, name: $r) { issueOrPullRequest(number: $n) {
        ... on PullRequest { title body comments(first: 100, after: $endCursor) { ...C } }
        ... on Issue { title body comments(first: 100, after: $endCursor) { ...C } } } } }
      fragment C on IssueCommentConnection {
        pageInfo { hasNextPage endCursor } nodes { body author { login } userContentEdits(first: 20) { totalCount nodes { editor { login } } } } }' \
      | jq -rs --arg me "$me" --arg for "${4:-}" "$PR_TEXT_JQ"'map(.data.repository | .issueOrPullRequest // .pullRequest) | .[0] as $p
        | "# " + ($p.title | line) + "\n\n" + ($p.body // "" | esc) + ([.[].comments.nodes[]
            | (.author.login == $me and .userContentEdits.totalCount <= 20 and all(.userContentEdits.nodes[]; .editor.login == $me)) as $mine
            | select(($for == "review" and .author.login == $me and ((.body // "") | contains("<!-- blockodile-summary:"))) | not)
            | comment(.author.login; .body; $mine)] | join(""))' ;;
  mine)
    # asks: what a fix round answers (#117, as the old fork did): change requests, and comments that open a thread or
    # hold a question, a "must fix", "important" or "blocking"; a reply in a thread ("thanks") alone isn't one.
    # Whether the asker is on the team (owner, member, collaborator) decides if the round waits for you.
    # shortcut: my 100 most recently updated open PRs (GITHUB_OWNER's, as review-requests' --owner: user:),
    # each with its last 40 reviews; page both if someone has more.
    gh api graphql -f q="is:pr is:open author:@me sort:updated-desc${GITHUB_OWNER:+ user:$GITHUB_OWNER}" \
      -f query='query($q: String!) { viewer { login } search(query: $q, type: ISSUE, first: 100) {
      nodes { ... on PullRequest { number url title isDraft updatedAt headRefName headRefOid repository { nameWithOwner } reviewDecision mergeable
        closingIssuesReferences(first: 50) { nodes { number repository { nameWithOwner } } }
        reviewRequests(first: 10) { nodes { requestedReviewer { ... on User { login } } } }
        reviews(last: 40) { nodes { author { login } authorAssociation state body submittedAt
          comments(first: 30) { nodes { body replyTo { id } } } } }
        commits(last: 1) { nodes { commit { statusCheckRollup { state
          contexts(first: 100) { nodes { ... on CheckRun { conclusion checkSuite { app { slug } } } } } } } } } } } } }' \
      | jq -c '.data.viewer.login as $me | .data.search.nodes[] | select(.number)
        | [.reviews.nodes[] | select(.author.login != null and .author.login != $me)] as $others
        | {repo: .repository.nameWithOwner, number, url, title, isDraft, updatedAt, branch: .headRefName, sha: (.headRefOid // ""),
           closing: [.closingIssuesReferences.nodes[]? | select(.number) | "\(.repository.nameWithOwner)#\(.number)"],
           decision: (.reviewDecision // ""),
           ci: (.commits.nodes[0].commit.statusCheckRollup.state // ""), mergeable: (.mergeable // ""),
           # A failed GitHub Actions job starts a CI round (#118); an external gate (SonarCloud) does not.
           ciRed: any(.commits.nodes[0].commit.statusCheckRollup.contexts.nodes[]?; .checkSuite.app.slug == "github-actions"
             and (.conclusion | IN("FAILURE", "TIMED_OUT", "STARTUP_FAILURE"))),
           requested: [.reviewRequests.nodes[].requestedReviewer.login // empty],
           # Each reviewer by their latest review, an empty comment (a reply in a thread) not overriding a verdict.
           reviewers: ($others | map(select(.state != "PENDING" and .state != "DISMISSED")) | group_by(.author.login)
             | map((map(select(.state != "COMMENTED" or (.body // "") != "")) | last) // last | {login: .author.login, state})),
           commented: ($others | map(select(.state == "COMMENTED")) | length),
           asks: [$others[] | select(.state == "CHANGES_REQUESTED" or (.state == "COMMENTED"
               and (any(.comments.nodes[]?; .replyTo == null) or any(.body, .comments.nodes[]?.body;
                 (. // "") | test("should[- ]fix|important|blocking|must[- ]fix|\\?"; "i")))))
             | {at: .submittedAt, by: .author.login, trusted: ((.authorAssociation // "") | IN("OWNER", "MEMBER", "COLLABORATOR"))}]}' ;;
  merged)  # My PRs merged since the day $2 (YYYY-MM-DD), GITHUB_OWNER's as review-requests' are: what moves their tickets on.
    # shortcut: the first 100; a check runs every few minutes, so only a week's catch-up on the first one could have more.
    [[ "${2:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || die "usage: merged <YYYY-MM-DD>"
    # Read closing links in the search itself, including PRs with a plain-language title.
    api graphql -f q="is:pr is:merged author:@me merged:>=$2${GITHUB_OWNER:+ user:$GITHUB_OWNER}" \
      -f query='query MergedTickets($q: String!) { search(query: $q, type: ISSUE, first: 100) {
        nodes { ... on PullRequest { number url title repository { nameWithOwner }
          closingIssuesReferences(first: 50) { nodes { number state repository { nameWithOwner } } }
        } } } }' | jq -c '.data.search.nodes[] | select(.number)
        | .repository.nameWithOwner as $repo
        | {repo:$repo, number, url, title, closing: [.closingIssuesReferences.nodes[]?
            | select(.state=="CLOSED" and .repository.nameWithOwner==$repo) | "\($repo)#\(.number)"]}' ;;
  review-text)
    safe_repo "$2" "$3"
    # The team's reviews that ask or say something, with their inline comments: what a fix round answers. Only the
    # repository's owner, members and collaborators, and the outsiders you approved ($4, comma separated): another
    # outsider's text can't ride along in a round a member started.
    gh api graphql -f o="${2%%/*}" -f r="${2#*/}" -F n="$3" -f query='query ReviewText($o: String!, $r: String!, $n: Int!) {
      viewer { login } repository(owner: $o, name: $r) { pullRequest(number: $n) { reviews(last: 40) {
        nodes { author { login } authorAssociation state body comments(first: 50) { nodes { path line originalLine body } } } } } } }' \
      | jq -r --arg also "${4:-}" "$PR_TEXT_JQ"'.data.viewer.login as $me | ($also | split(",")) as $also
        | [.data.repository.pullRequest.reviews.nodes[]
          | select(.author.login != null and .author.login != $me and (.state == "CHANGES_REQUESTED" or .state == "COMMENTED")
              and (((.authorAssociation // "") | IN("OWNER", "MEMBER", "COLLABORATOR")) or (.author.login | IN($also[])))
              and ((.body // "") != "" or (.comments.nodes | length) > 0))
          | (.author.login | line) as $who
          | "\n--- review by " + $who + " (" + (.state | ascii_downcase | gsub("_"; " ")) + "):\n" + (.body // "" | esc)
            + ([.comments.nodes[] | "\n--- " + $who + " on " + (.path | line) + ":" + ((.line // .originalLine // "") | tostring)
                + ":\n" + (.body // "" | esc)] | join(""))] | join("")' ;;
  # Comments by others that @-mention me, made after $2 (an ISO time), on the PRs and issues search finds: one line each.
  mentions)  # Comments, and new threads' own text, by others that @-mention me, made after $2, in REPOS only (elsewhere
    # anyone can be an OWNER). Each with the thread's outsiders: anyone not an owner, member or collaborator who wrote in
    # it, whose text the run would read. On a PR of mine the inline comments are the fix rounds' (they answer each one).
    # A failed read fails it all: the engine reads again from the same time. A quoted line ("> @me …") isn't a mention.
    [[ "${2:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$ ]] || die "mentions needs an ISO time"
    [ -n "${REPOS:-}" ] || exit 0
    me="$(gh api user -q .login)" || exit 1
    q="mentions:$me updated:>=$2"; for r in $REPOS; do q+=" repo:$r"; done
    hits="$(gh api "search/issues?q=$(urlenc "$q")&per_page=50&sort=updated" | jq -c '.items[] | {repo: (.repository_url | split("/") | .[-2:] | join("/")),
      number, url: .html_url, title, pr: (.pull_request != null), by: .user.login, assoc: (.author_association // ""), at: .created_at,
      body: (.body // "")}')" || exit 1
    trusted='IN("OWNER", "MEMBER", "COLLABORATOR")'
    while read -r hit; do
      [ -n "$hit" ] || continue
      repo="$(jq -r .repo <<<"$hit")"; n="$(jq -r .number <<<"$hit")"; safe_repo "$repo" "$n"
      comments="$({ gh api "repos/$repo/issues/$n/comments?per_page=100" --paginate || exit 1
        if [ "$(jq -r .pr <<<"$hit")" = true ] && [ "$(jq -r .by <<<"$hit")" != "$me" ]; then
          gh api "repos/$repo/pulls/$n/comments?per_page=100" --paginate || exit 1
        fi; } | jq -cs '[.[][]]')" || exit 1
      jq -c --argjson h "$hit" --arg me "$me" '
        ([$h | select(.by != null and .by != $me and (.assoc | '"$trusted"' | not)) | .by] + [.[] | select(.user.login != $me
          and ((.author_association // "") | '"$trusted"' | not)) | .user.login] | unique) as $out
        | ([$h | {by, assoc, at, link: .url, body}] + [.[] | {by: .user.login, assoc: (.author_association // ""), at: .created_at,
          link: .html_url, body: (.body // "")}])[]
        | {repo: $h.repo, number: $h.number, url: $h.url, title: $h.title, by, trusted: (.assoc | '"$trusted"'), at, link, body,
          threadOutsiders: $out}' <<<"$comments" || exit 1
    done <<<"$hits" | jq -c --arg me "$me" --arg s "$2" 'select(.by != $me and .at > $s
      and (.body | gsub("(?m)^>.*$"; "") | test("@" + $me + "(?![A-Za-z0-9-])"; "i")))' ;;
  # yes when I commented on or reviewed $2#$3 after $4 (an ISO time), else no.
  replied)  # When I commented on or reviewed it after $4: one time a line. Autopilot's runs post as me too: the engine
    # sorts them out by when they ran.
    safe_repo "$2" "$3"; [[ "${4:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$ ]] || die "replied needs an ISO time"
    me="$(gh api user -q .login)" || exit 1
    { gh api "repos/$2/issues/$3/comments?since=$4&per_page=100" --paginate --jq '.[] | {by: .user.login, at: .created_at}' || exit 1
      # An issue has no reviews (404): its comments alone answer.
      gh api "repos/$2/pulls/$3/reviews?per_page=100" --paginate --jq '.[] | {by: .user.login, at: .submitted_at}' 2>/dev/null || true; } \
      | jq -r --arg me "$me" --arg s "$4" 'select(.by == $me and (.at // "") > $s) | .at' ;;
  comment) safe_repo "$2" "$3"; gh_comment "$2" "$3" "$4" ;;  # on the PR's conversation; prints its time
  replies) safe_repo "$2" "$3"; since_ok "${4:-}"; gh_replies "$2" "$3" "$4" ;;  # my comments there after $4
  clone-url) echo "https://${GH_HOST:-github.com}/$2.git" ;;
  *) die "usage: review-requests | pr-state <repo> <n> | pr-text <repo> <n> | mine | merged <since> | review-text <repo> <n> [<logins>] | mentions <since> | replied <repo> <n> <since> | comment <repo> <n> <text> | replies <repo> <n> <since> | pr-head <repo> <n> | rules-file <repo> <branch> | summary <repo> <n> <text> [<comment id>] | clone-url <repo>" ;;
esac

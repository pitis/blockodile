use serde::Deserialize;

/// What `gh pr view --json` is asked for: one GraphQL query, whatever the pull request's size.
pub const FIELDS: &str = "title,url,number,state,isDraft,additions,deletions,changedFiles,mergeable,\
                          mergeStateStatus,reviewDecision,statusCheckRollup,headRefOid,isCrossRepository";

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pr {
    pub title: String,
    pub url: String,
    pub number: u64,
    /// OPEN, MERGED or CLOSED.
    pub state: String,
    pub is_draft: bool,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: usize,
    /// MERGEABLE, CONFLICTING or UNKNOWN (GitHub hasn't worked it out yet).
    pub mergeable: String,
    /// CLEAN, UNSTABLE, HAS_HOOKS, BLOCKED, BEHIND, DIRTY, DRAFT or UNKNOWN.
    pub merge_state_status: String,
    /// APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED, or empty when no review is required.
    pub review_decision: String,
    pub status_check_rollup: Vec<Check>,
    /// The commit read: Merge passes it to `--match-head-commit`, so a later push isn't merged unseen.
    pub head_ref_oid: String,
    /// From a fork: QA, which runs its code here, refuses it.
    pub is_cross_repository: bool,
}

/// A check run (`status`, `conclusion`) or a commit status (`state`), as GitHub rolls them up.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Check {
    /// A check run's name, or a commit status's `context`.
    #[serde(alias = "context")]
    pub name: String,
    /// A check run's workflow: two workflows' `test` jobs are two checks.
    pub workflow_name: String,
    /// When it started (ISO 8601, so it sorts as text): a re-run is the later one.
    pub started_at: String,
    pub status: String,
    pub conclusion: String,
    pub state: String,
}

/// A GitHub pull request's link as its repository and number: the only host read here.
pub fn github(url: &str) -> Option<(&str, u64)> {
    let (repo, number) = url
        .strip_prefix("https://github.com/")?
        .split_once("/pull/")?;
    let number = number.split(['/', '#', '?']).next()?.parse().ok()?;
    (repo.split('/').count() == 2).then_some((repo, number))
}

/// A pull request by its repository and number, "pitis/perch#30": two repositories' #30 differ.
pub fn name(url: &str) -> Option<String> {
    github(url).map(|(repo, n)| format!("{repo}#{n}"))
}

/// What a write goes by: the read on screen, of the head commit shown when it was asked (`head`).
/// A push since is another commit, so nothing is approved or merged unseen.
pub fn read_of<'a>(read: Option<&'a Pr>, head: &str) -> Result<&'a Pr, String> {
    let pr = read.ok_or("Open its Changes first: it isn't read yet")?;
    match pr.head_ref_oid.as_str() {
        "" => Err("its head commit wasn't read: Refresh".into()),
        h if h != head => Err("commits were pushed since: look at them first".into()),
        _ => Ok(pr),
    }
}

/// `gh pr merge`'s arguments, when the read of `head` can be merged: `--match-head-commit`, so
/// GitHub refuses it if a commit was pushed since the read.
pub fn merge_args(
    read: Option<&Pr>,
    head: &str,
    flag: &str,
    url: &str,
) -> Result<Vec<String>, String> {
    let pr = read_of(read, head).map_err(|why| format!("Not merged: {why}"))?;
    if let Some(why) = blocked(pr) {
        return Err(format!("Not merged: {why}"));
    }
    let head = format!("--match-head-commit={head}");
    Ok(["pr", "merge", flag, &head, "--", url]
        .map(String::from)
        .to_vec())
}

/// The checks as (passed, failed, running): a check run by how it ended, a commit status by its
/// state. One skipped or neutral didn't fail.
pub fn checks(all: &[Check]) -> (usize, usize, usize) {
    let (mut passed, mut failed, mut running) = (0, 0, 0);
    // One entry per check (its workflow and its name), its latest run: a run superseded by a
    // re-run doesn't count. GitHub's list isn't in run order, so by its start, then its place.
    let latest = |i: usize, c: &Check| {
        c.name.is_empty()
            || !all.iter().enumerate().any(|(j, d)| {
                (&d.workflow_name, &d.name) == (&c.workflow_name, &c.name)
                    && (d.started_at.as_str(), j) > (c.started_at.as_str(), i)
            })
    };
    for (_, c) in all.iter().enumerate().filter(|(i, c)| latest(*i, c)) {
        let ended = match c.state.is_empty() {
            true if c.status == "COMPLETED" => c.conclusion.as_str(),
            true => "",
            false => c.state.as_str(),
        };
        match ended {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => passed += 1,
            "" | "PENDING" | "EXPECTED" => running += 1,
            _ => failed += 1,
        }
    }
    (passed, failed, running)
}

/// Why it can't be merged now, if it can't: Merge is off then, and says this.
pub fn blocked(pr: &Pr) -> Option<String> {
    let (_, failed, _) = checks(&pr.status_check_rollup);
    let why = match (pr.state.as_str(), pr.merge_state_status.as_str()) {
        ("MERGED", _) => "It is merged already".to_string(),
        ("CLOSED", _) => "It is closed".to_string(),
        _ if pr.is_draft => "It is a draft: mark it ready on GitHub first".to_string(),
        _ if pr.mergeable == "CONFLICTING" => "It has conflicts with its base branch".to_string(),
        (_, "DIRTY") => "It has conflicts with its base branch".to_string(),
        (_, "BLOCKED") if pr.review_decision == "CHANGES_REQUESTED" => {
            "Changes were requested on it".to_string()
        }
        (_, "BLOCKED") if failed > 0 => format!("A check failed ({failed} failed)"),
        (_, "BLOCKED") if pr.review_decision == "REVIEW_REQUIRED" => {
            "A required review is still missing".to_string()
        }
        (_, "BLOCKED") => "A required check or review is still missing".to_string(),
        (_, "BEHIND") => "Its branch is behind its base: update it first".to_string(),
        (_, "CLEAN" | "UNSTABLE" | "HAS_HOOKS") => return None,
        (_, "" | "UNKNOWN") => {
            "GitHub is still working out whether it can be merged: Refresh in a moment".to_string()
        }
        // A state this doesn't know: not offered on a guess, and named.
        (_, other) => format!("GitHub says {other}: not merged on a guess"),
    };
    Some(why)
}

/// What Merge says once gh is done, by the state read after it: gh exits 0 after queueing too.
pub fn merged_says(state: &str, name: &str) -> String {
    match state {
        "MERGED" => format!("Merged {name}"),
        _ => format!("{name} is queued to merge, not merged yet"),
    }
}

/// What a merge is checked against at the click (#71), read again then, never the tab's last read
/// or what GitHub's pull request page cached: GitHub showed an old base commit after another pull
/// request merged, and a pull request it calls mergeable can still be behind.
pub const FRESH: &str = "url,number,state,isDraft,mergeable,mergeStateStatus,reviewDecision,\
                         statusCheckRollup,headRefOid,baseRefName,isCrossRepository";

/// A pull request read for a merge: `Pr`'s fields, its base branch and whether its branch is a fork's.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Fresh {
    #[serde(flatten)]
    pub pr: Pr,
    pub base_ref_name: String,
}

/// What a merge click does once the pull request and its base were read again.
#[derive(Debug, PartialEq)]
pub enum Preflight {
    Merge,
    /// Behind its base's tip: the merge waits for a sync of its branch.
    Sync {
        base: String,
        behind: u64,
    },
    Refuse(String),
}

/// The merge's check (#71), shared by the Changes tab and the board: `head`, the commit the person
/// saw when they clicked (none on the board, which shows none), `behind`, how many commits the head
/// lacks of its base branch's tip as GitHub has it now. A changed head, a stale branch or one GitHub
/// says can't be merged is never merged.
pub fn preflight(
    fresh: &Fresh,
    head: Option<&str>,
    behind: u64,
    qa: impl FnOnce(&str) -> Result<(), String>,
) -> Preflight {
    let (pr, base) = (&fresh.pr, &fresh.base_ref_name);
    if pr.head_ref_oid.is_empty() {
        return Preflight::Refuse("Not merged: its head commit wasn't read: Refresh".into());
    }
    if head.is_some_and(|h| h != pr.head_ref_oid) {
        return Preflight::Refuse(
            "Not merged: commits were pushed since: look at them first".into(),
        );
    }
    if behind > 0 && pr.state == "OPEN" && !pr.is_draft {
        return match pr.is_cross_repository {
            true => Preflight::Refuse(format!(
                "Not merged: it is {behind} commits behind {base}, and its branch is in a fork: merge {base} in there first"
            )),
            false => Preflight::Sync {
                base: base.clone(),
                behind,
            },
        };
    }
    match blocked(pr) {
        Some(why) => Preflight::Refuse(format!("Not merged: {why}")),
        // Sync changes the head. Only an actual merge needs QA, even if the UI expected a sync.
        None => match qa(&pr.head_ref_oid) {
            Ok(()) => Preflight::Merge,
            Err(why) => Preflight::Refuse(why),
        },
    }
}

fn merge_result(state: Result<String, String>, name: &str) -> (bool, String) {
    match state {
        Ok(state) => (state == "MERGED", merged_says(&state, name)),
        Err(why) => (
            false,
            format!("Merge sent for {name}; its state couldn't be read: {why}"),
        ),
    }
}

fn compare_base(base: &str, dir: &std::path::Path) -> Result<String, String> {
    crate::git::run_first(
        "git",
        &["check-ref-format", &format!("refs/heads/{base}")],
        dir,
    )?;
    // Match the provider's jq @uri, including slashes inside stacked branch names.
    use std::fmt::Write;
    let mut encoded = String::new();
    for byte in base.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            write!(encoded, "%{byte:02X}").unwrap();
        }
    }
    Ok(encoded)
}

/// A merge as both the Changes tab and the board run it, off the UI thread: the pull request and
/// its base branch's tip read again (`preflight`), then `gh pr merge --match-head-commit` of the
/// head just checked, or a sync (`sync`, the engine's `sync <owner/repo>#<n>`) when it is behind.
/// Ok(true, what it says) only once GitHub confirms the merge.
pub fn merge_fresh(
    url: &str,
    head: Option<&str>,
    dir: &std::path::Path,
    qa: impl FnOnce(&str) -> Result<(), String>,
    sync: impl FnOnce(&str) -> Result<String, String>,
) -> Result<(bool, String), String> {
    let run = crate::git::run_first;
    let (Some((repo, _)), Some(name)) = (github(url), name(url)) else {
        return Err("Not merged: it isn't a GitHub pull request".into());
    };
    let json = run("gh", &["pr", "view", url, "--json", FRESH], dir)?;
    let fresh: Fresh = serde_json::from_str(&json).map_err(|e| format!("gh pr view: {e}"))?;
    let compare = format!(
        "repos/{repo}/compare/{}...{}",
        compare_base(&fresh.base_ref_name, dir)?,
        fresh.pr.head_ref_oid
    );
    let behind = run("gh", &["api", &compare, "-q", ".behind_by"], dir)?;
    let behind = behind
        .trim()
        .parse()
        .map_err(|_| format!("Not merged: GitHub's compare with its base said {behind:?}"))?;
    match preflight(&fresh, head, behind, qa) {
        Preflight::Refuse(why) => Err(why),
        Preflight::Sync { base, behind } => match sync(&name) {
            Ok(said) => Ok((
                false,
                format!(
                    "Not merged yet: {}. Merge again once it is synced and reviewed",
                    said.trim()
                ),
            )),
            Err(why) => Err(format!(
                "Not merged: {behind} commits behind {base}, and not synced: {why}"
            )),
        },
        Preflight::Merge => {
            let allowed = "mergeCommitAllowed,squashMergeAllowed,rebaseMergeAllowed";
            let json = run("gh", &["repo", "view", repo, "--json", allowed], dir)?;
            let json = serde_json::from_str(&json).map_err(|e| format!("gh repo view: {e}"))?;
            let flag = crate::git::merge_flag(&json).ok_or("The repository allows no merge")?;
            let checked = fresh.pr.head_ref_oid.clone();
            let args = merge_args(Some(&fresh.pr), &checked, flag, url)?;
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            run("gh", &args, dir)?;
            // gh is done: whatever the read after it says, it isn't a failed merge.
            let view = ["pr", "view", url, "--json", "state", "-q", ".state"];
            Ok(merge_result(run("gh", &view, dir), &name))
        }
    }
}

/// The line under its title: its files, its lines, whether it can be merged, and its checks.
pub fn says(pr: &Pr) -> String {
    let files = match pr.changed_files {
        1 => "1 file".to_string(),
        n => format!("{n} files"),
    };
    let merge = match blocked(pr) {
        None => "Can be merged".to_string(),
        Some(why) => why,
    };
    let checks = match checks(&pr.status_check_rollup) {
        (0, 0, 0) => "No checks".to_string(),
        (_, 0, 0) => "Checks passed".to_string(),
        (p, 0, r) => format!("{r} of {} checks running", p + r),
        (p, f, r) => format!("{f} of {} checks failed", p + f + r),
    };
    format!(
        "{files} · +{} −{} · {merge} · {checks}",
        pr.additions, pr.deletions
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_github_pull_request_is_read() {
        let url = "https://github.com/pitis/perch/pull/30";
        assert_eq!(github(url), Some(("pitis/perch", 30)));
        assert_eq!(
            github(&format!("{url}/files#diff-1")),
            Some(("pitis/perch", 30))
        );
        assert_eq!(github("https://github.com/pitis/perch/issues/30"), None);
        assert_eq!(github("https://gitlab.com/a/b/-/merge_requests/3"), None);
        assert_eq!(
            github("https://github.com/pitis/pull/3"),
            None,
            "no repository"
        );
        assert_eq!(github("http://github.com/a/b/pull/3"), None, "https only");
    }

    fn pr(state: &str, mergeable: &str, status: &str) -> Pr {
        Pr {
            state: state.into(),
            mergeable: mergeable.into(),
            merge_state_status: status.into(),
            changed_files: 6,
            additions: 138,
            deletions: 14,
            ..Default::default()
        }
    }

    fn check(status: &str, conclusion: &str, state: &str) -> Check {
        Check {
            status: status.into(),
            conclusion: conclusion.into(),
            state: state.into(),
            ..Default::default()
        }
    }

    #[test]
    fn merge_is_off_with_why_unless_github_says_it_can() {
        assert_eq!(blocked(&pr("OPEN", "MERGEABLE", "CLEAN")), None);
        assert_eq!(
            blocked(&pr("OPEN", "MERGEABLE", "UNSTABLE")),
            None,
            "a check that isn't required"
        );
        let why = |p: &Pr| blocked(p).unwrap();
        assert!(why(&pr("OPEN", "CONFLICTING", "DIRTY")).contains("conflicts"));
        assert!(why(&pr("OPEN", "MERGEABLE", "BLOCKED")).contains("still missing"));
        assert!(why(&pr("OPEN", "MERGEABLE", "BEHIND")).contains("behind"));
        assert!(why(&pr("OPEN", "UNKNOWN", "UNKNOWN")).contains("Refresh"));
        assert!(
            why(&pr("OPEN", "MERGEABLE", "")).contains("Refresh"),
            "not on a guess"
        );
        assert!(why(&pr("MERGED", "MERGEABLE", "CLEAN")).contains("merged already"));
        assert!(why(&pr("CLOSED", "MERGEABLE", "CLEAN")).contains("closed"));
        let mut draft = pr("OPEN", "MERGEABLE", "DRAFT");
        draft.is_draft = true;
        assert!(why(&draft).contains("draft"));
        let mut failed = pr("OPEN", "MERGEABLE", "BLOCKED");
        failed.status_check_rollup = vec![check("COMPLETED", "FAILURE", "")];
        assert!(why(&failed).contains("A check failed (1 failed)"));
    }

    #[test]
    fn blocked_names_its_cause_from_the_review_and_each_checks_last_run() {
        let mut p = pr("OPEN", "MERGEABLE", "BLOCKED");
        let run = |name: &str, conclusion: &str| Check {
            name: name.into(),
            ..check("COMPLETED", conclusion, "")
        };
        p.status_check_rollup = vec![run("test", "FAILURE"), run("test", "SUCCESS")];
        assert_eq!(checks(&p.status_check_rollup), (1, 0, 0), "the re-run only");
        // Two workflows' `test` jobs are two checks: the passed one doesn't hide the failed one.
        let job = |workflow: &str, conclusion: &str, at: &str| Check {
            workflow_name: workflow.into(),
            started_at: at.into(),
            ..run("test", conclusion)
        };
        let two = [
            job("CI", "FAILURE", "2026-11-11T10:00:00Z"),
            job("E2E", "SUCCESS", "2026-11-11T10:00:00Z"),
        ];
        assert_eq!(checks(&two), (1, 1, 0), "two workflows' test");
        // A re-run listed before the run it replaced: the later start is the one.
        let rerun = [
            job("CI", "SUCCESS", "2026-11-11T11:00:00Z"),
            job("CI", "FAILURE", "2026-11-11T10:00:00Z"),
        ];
        assert_eq!(checks(&rerun), (1, 0, 0), "by its start, not its place");
        p.review_decision = "REVIEW_REQUIRED".into();
        assert_eq!(blocked(&p).unwrap(), "A required review is still missing");
        p.review_decision = "CHANGES_REQUESTED".into();
        assert_eq!(blocked(&p).unwrap(), "Changes were requested on it");
        assert!(
            blocked(&pr("OPEN", "MERGEABLE", "SOMETHING_NEW"))
                .unwrap()
                .contains("SOMETHING_NEW")
        );
    }

    #[test]
    fn merge_merges_only_the_head_commit_read_and_only_when_it_can() {
        let url = "https://github.com/a/b/pull/7";
        let mut p = pr("OPEN", "MERGEABLE", "CLEAN");
        p.head_ref_oid = "abc".into();
        assert_eq!(
            merge_args(Some(&p), "abc", "--squash", url).unwrap(),
            [
                "pr",
                "merge",
                "--squash",
                "--match-head-commit=abc",
                "--",
                url
            ],
            "GitHub refuses it if a commit was pushed since"
        );
        let refused = |r: Option<&Pr>, head: &str| merge_args(r, head, "--merge", url).unwrap_err();
        assert!(refused(None, "abc").contains("isn't read yet"));
        assert!(
            refused(Some(&p), "old").contains("pushed since"),
            "asked on another commit"
        );
        let mut blank = p.clone();
        blank.head_ref_oid.clear();
        assert!(refused(Some(&blank), "").contains("head commit wasn't read"));
        let mut behind = p.clone();
        behind.merge_state_status = "BEHIND".into();
        assert!(refused(Some(&behind), "abc").contains("behind"));
    }

    #[test]
    fn a_pull_request_is_named_with_its_repository() {
        assert_eq!(
            name("https://github.com/pitis/perch/pull/30").as_deref(),
            Some("pitis/perch#30")
        );
        assert_eq!(merged_says("MERGED", "a/b#3"), "Merged a/b#3");
        assert!(
            merged_says("OPEN", "a/b#3").contains("queued"),
            "gh exits 0 after queueing too"
        );
    }

    #[test]
    fn only_a_confirmed_merge_closes_the_task() {
        let result = |state: Result<&str, &str>| {
            merge_result(state.map(String::from).map_err(String::from), "a/b#3")
        };
        assert_eq!(result(Ok("MERGED")), (true, "Merged a/b#3".into()));
        for state in ["OPEN", "CLOSED", ""] {
            assert_eq!(result(Ok(state)), (false, merged_says(state, "a/b#3")));
        }
        let (done, message) = result(Err("offline"));
        assert!(!done);
        assert!(message.contains("Merge sent") && message.contains("offline"));
    }

    #[test]
    fn compare_uses_one_encoded_branch_segment() {
        assert_eq!(
            compare_base("feat/release+hotfix#2%é", std::path::Path::new(".")).unwrap(),
            "feat%2Frelease%2Bhotfix%232%25%C3%A9"
        );
        assert!(compare_base("bad..ref", std::path::Path::new(".")).is_err());
    }

    #[test]
    fn the_line_under_the_title_says_its_size_its_merge_and_its_checks() {
        let mut p = pr("OPEN", "MERGEABLE", "CLEAN");
        assert_eq!(says(&p), "6 files · +138 −14 · Can be merged · No checks");
        p.status_check_rollup = vec![
            check("COMPLETED", "SUCCESS", ""),
            check("COMPLETED", "SKIPPED", ""),
            check("", "", "SUCCESS"),
        ];
        assert_eq!(checks(&p.status_check_rollup), (3, 0, 0));
        assert!(says(&p).ends_with("Checks passed"));
        p.status_check_rollup.push(check("IN_PROGRESS", "", ""));
        p.status_check_rollup.push(check("", "", "PENDING"));
        assert!(says(&p).ends_with("2 of 5 checks running"));
        p.status_check_rollup
            .push(check("COMPLETED", "TIMED_OUT", ""));
        p.status_check_rollup.push(check("", "", "ERROR"));
        assert!(says(&p).ends_with("2 of 7 checks failed"));
        p.changed_files = 1;
        assert!(says(&p).starts_with("1 file ·"));
    }

    #[test]
    fn gh_pr_views_json_reads_as_a_pull_request() {
        let json = r#"{"additions":138,"changedFiles":6,"deletions":14,"isDraft":false,
            "mergeStateStatus":"CLEAN","mergeable":"MERGEABLE","number":30,"reviewDecision":"",
            "state":"OPEN","title":"Cards resize","url":"https://github.com/pitis/perch/pull/30","headRefOid":"abc123","isCrossRepository":false,
            "statusCheckRollup":[{"__typename":"CheckRun","name":"test","workflowName":"CI","startedAt":"2026-11-11T10:00:00Z","status":"COMPLETED","conclusion":"SUCCESS"},
                                 {"__typename":"StatusContext","context":"ci","state":"PENDING"}]}"#;
        let p: Pr = serde_json::from_str(json).unwrap();
        assert_eq!(
            (p.number, p.changed_files, p.state.as_str()),
            (30, 6, "OPEN")
        );
        assert_eq!(checks(&p.status_check_rollup), (1, 0, 1));
        assert_eq!(blocked(&p), None);
        assert_eq!(p.head_ref_oid, "abc123", "what Merge matches");
        let run = &p.status_check_rollup[0];
        assert_eq!(
            (run.workflow_name.as_str(), run.started_at.as_str()),
            ("CI", "2026-11-11T10:00:00Z")
        );
        assert_eq!(
            p.status_check_rollup[1].name, "ci",
            "a status's context is its name"
        );
        // FIELDS asks for every field the fixture has, and the fixture has every field asked.
        let keys: Vec<String> = (serde_json::from_str::<serde_json::Value>(json).unwrap())
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        let mut keys = keys;
        keys.sort();
        let mut asked: Vec<&str> = FIELDS.split(',').collect();
        asked.sort();
        assert_eq!(
            keys, asked,
            "headRefOid among them: Merge refuses without it"
        );
    }

    fn fresh(state: &str, mergeable: &str, status: &str) -> Fresh {
        let mut p = pr(state, mergeable, status);
        p.head_ref_oid = "abc".into();
        Fresh {
            pr: p,
            base_ref_name: "main".into(),
        }
    }

    #[test]
    fn qa_only_gates_the_merge_even_when_a_sync_was_expected() {
        let mut f = fresh("OPEN", "MERGEABLE", "CLEAN");
        for shown in [None, Some("abc")] {
            assert!(matches!(
                preflight(&f, shown, 1, |_| panic!("sync must not wait for QA")),
                Preflight::Sync { .. }
            ));
            assert_eq!(
                preflight(&f, shown, 0, |_| Err("QA failed".into())),
                Preflight::Refuse("QA failed".into())
            );
        }
        f.pr.head_ref_oid = "synced".into();
        for shown in [None, Some("synced")] {
            assert_eq!(
                preflight(&f, shown, 0, |head| {
                    assert_eq!(head, "synced");
                    Err("QA stale".into())
                }),
                Preflight::Refuse("QA stale".into())
            );
        }
    }

    #[test]
    fn a_merge_goes_by_the_head_and_the_base_tip_read_at_the_click() {
        let preflight =
            |f: &Fresh, head: Option<&str>, behind| super::preflight(f, head, behind, |_| Ok(()));
        let clean = fresh("OPEN", "MERGEABLE", "CLEAN");
        assert_eq!(preflight(&clean, Some("abc"), 0), Preflight::Merge, "clean");
        assert_eq!(
            preflight(&clean, None, 0),
            Preflight::Merge,
            "the board's, with no head shown"
        );
        let sync = |base: &str, behind| Preflight::Sync {
            base: base.into(),
            behind,
        };
        assert_eq!(
            preflight(&clean, Some("abc"), 2),
            sync("main", 2),
            "GitHub's page says it can merge, its base moved on since: stale, so a sync"
        );
        let mut stacked = fresh("OPEN", "CONFLICTING", "DIRTY");
        stacked.base_ref_name = "feat/parent".into();
        assert_eq!(
            preflight(&stacked, Some("abc"), 1),
            sync("feat/parent", 1),
            "behind a stacked base, with conflicts: the sync merges it in"
        );
        let refused = |f: &Fresh, head: Option<&str>, behind| match preflight(f, head, behind) {
            Preflight::Refuse(why) => why,
            other => panic!("{other:?}"),
        };
        assert!(
            refused(&clean, Some("old"), 0).contains("pushed since"),
            "a changed head"
        );
        assert!(
            refused(&clean, Some("old"), 3).contains("pushed since"),
            "a changed head first"
        );
        let mut fork = clean.clone();
        fork.pr.is_cross_repository = true;
        assert!(
            refused(&fork, Some("abc"), 2).contains("fork"),
            "a fork's branch isn't synced"
        );
        let mut draft = clean.clone();
        draft.pr.is_draft = true;
        assert!(
            refused(&draft, None, 2).contains("draft"),
            "a draft isn't synced"
        );
        assert!(
            refused(&fresh("MERGED", "MERGEABLE", "CLEAN"), None, 4).contains("merged already")
        );
        let mut red = fresh("OPEN", "MERGEABLE", "BLOCKED");
        red.pr.status_check_rollup = vec![check("COMPLETED", "FAILURE", "")];
        assert!(
            refused(&red, Some("abc"), 0).contains("A check failed"),
            "failed checks"
        );
        assert!(
            refused(&fresh("OPEN", "MERGEABLE", "BEHIND"), None, 0).contains("behind"),
            "GitHub still saying behind when the compare doesn't: not merged on either's word"
        );
        let mut unread = clean.clone();
        unread.pr.head_ref_oid.clear();
        assert!(refused(&unread, None, 0).contains("Refresh"));
    }

    #[test]
    fn the_fresh_read_has_the_base_and_whose_branch_it_is() {
        let f: Fresh = serde_json::from_str(
            r#"{"url":"https://github.com/a/b/pull/3","number":3,"state":"OPEN","isDraft":false,
            "mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","reviewDecision":"","statusCheckRollup":[],
            "headRefOid":"abc","baseRefName":"release/1.2","isCrossRepository":true}"#,
        )
        .unwrap();
        assert_eq!(
            (
                f.pr.head_ref_oid.as_str(),
                f.base_ref_name.as_str(),
                f.pr.is_cross_repository
            ),
            ("abc", "release/1.2", true)
        );
        for field in [
            "headRefOid",
            "baseRefName",
            "isCrossRepository",
            "mergeStateStatus",
        ] {
            assert!(FRESH.split(',').any(|f| f == field), "{field} is read");
        }
    }
}

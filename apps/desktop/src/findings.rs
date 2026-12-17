//! Findings on a pull request for the Changes tab (#156): Claude's, from a Review now run
//! (`autopilot.sh findings`, which writes them beside Autopilot's state), and your own comments on
//! its lines. Each shows under the diff line it is about, to send back to the PR's run, post on the
//! PR as you, or dismiss. `findings/<repo>-<n>.json`, as `{"findings": [{path, line, text, by, state}]}`.
//! A PR Autopilot opened is reviewed by itself (#16): the file then also says the review's rounds and
//! each finding's priority and what became of it, which the tab shows (`state`, `outcome`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub path: String,
    /// Its line on the new side of the diff.
    pub line: usize,
    pub text: String,
    /// "claude", "codex", "both" or "you".
    pub by: String,
    /// "open", "sent" (to the PR's run), "posted" (on the PR), "dismissed", or "fixed" (a review
    /// confirmed its fix).
    pub state: String,
    #[serde(default)]
    pub at: String,
    /// The commit it was made on: its line is that commit's. Empty when that wasn't read.
    #[serde(default)]
    pub head: String,
    /// "P0", "P1" or "P2" (#16): empty on your own comments and on findings from before.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub priority: String,
    /// The commit a fix round says fixes it, and why one didn't.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub commit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// What else autopilot.sh keeps on it (its number): written back as read.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Findings {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub url: String,
    /// When Claude's were written: empty before any Review now.
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// Reviewed by itself (#16): a PR Autopilot opened. Its findings are fixed on its branch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// How many fix rounds its findings had, of how many. Whether one is under way is its fix
    /// item's to say (`state`): the file never keeps it, or a round that died would leave it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rounds: u32,
    #[serde(default, rename = "maxRounds", skip_serializing_if = "is_zero")]
    pub max_rounds: u32,
    /// What you want this pull request's reviews to look at, typed on its page: the next review's
    /// prompt has it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus: String,
    /// What else autopilot.sh keeps there (the head reviewed, the summary comment's id, what the PR
    /// changes, a review that didn't finish): written back as read, or a Dismiss here would lose it.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Findings {
    pub fn open(&self) -> impl Iterator<Item = (usize, &Finding)> {
        (self.findings.iter().enumerate()).filter(|(_, f)| f.state == "open")
    }

    /// The last review ended without a result (autopilot.sh's `failed`): what the file holds is
    /// an earlier head's, so it is never shown as this one's verdict.
    pub fn unfinished(&self) -> bool {
        self.rest.get("failed").is_some_and(|f| !f.is_null())
    }
}

/// The review's state in a few words, for the tab's bar. `review` is the status of the pull
/// request's review run, whatever it is, and `fix` that of its fix round while that is one on the
/// review's findings. A review that ended without a result is said before anything the file
/// holds: that is an earlier head's. On a PR reviewed by itself the count is of Claude's findings,
/// as its summary comment counts them, and your own open comments are said apart.
pub fn state(f: &Findings, review: Option<&str>, fix: Option<&str>) -> String {
    let count = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    let automated = f.open().filter(|(_, x)| x.is_review()).count();
    let yours = f.open().count() - automated;
    let left = count(automated, "finding");
    let said: String = match (review, fix) {
        (Some("paused"), _) => "Review paused".into(),
        (Some("queued"), _) => "Review waits to start".into(),
        // The button beside it says Reviewing….
        (Some("running"), _) => "A review is running".into(),
        (Some("flagged"), _) => "The review waits for your Approve".into(),
        (Some("blocked"), _) => "The last review is blocked: its item says why".into(),
        (Some("failed"), _) => "The last review failed: its item says why".into(),
        _ if f.unfinished() => "The last review didn't finish".into(),
        (_, Some(s @ ("running" | "queued" | "paused"))) => {
            let of = match f.max_rounds {
                0 => String::new(),
                m => format!(" of {m}"),
            };
            let doing = match s {
                "paused" => "Fix paused",
                "queued" => "Fix waits to start",
                _ => "Fixing",
            };
            format!("{doing}, round {}{of}", f.rounds.max(1))
        }
        (_, Some("flagged")) if automated > 0 => {
            format!("{left} left: the fix round waits for your Approve")
        }
        (_, Some("failed" | "blocked")) if automated > 0 => {
            format!("{left} left: the fix round didn't finish")
        }
        _ if f.at.is_empty() => "No review yet".into(),
        _ if !f.auto && automated + yours > 0 => {
            format!("{} open", count(automated + yours, "finding"))
        }
        _ => {
            let found = f.findings.iter().any(|x| x.is_review());
            let said = match (automated, found) {
                (0, false) => "Clean".to_string(),
                (0, true) => "No finding open".to_string(),
                _ => format!("{left} left"),
            };
            match yours {
                0 => said,
                y => format!("{said}, {} of yours open", count(y, "comment")),
            }
        }
    };
    // autopilot.sh's `postFailed`: the PR's summary comment doesn't say this yet.
    match f.rest.get("postFailed").and_then(|v| v.as_bool()) {
        Some(true) => {
            format!("{said} · its summary couldn't be posted on the PR: tried again at each check")
        }
        _ => said,
    }
}

/// What became of one of Claude's findings, as the PR's summary comment says it (autopilot.sh's
/// SUMMARY_JQ), to you.
pub fn outcome(f: &Finding, fixing: bool) -> String {
    let short = |c: &str| c.chars().take(7).collect::<String>();
    match f.state.as_str() {
        "fixed" if f.commit.is_empty() => "Fixed".into(),
        "fixed" => format!("Fixed in {}", short(&f.commit)),
        "dismissed" => "Dismissed by you".into(),
        "sent" => "Sent to the PR's run".into(),
        "posted" => "Posted on the PR as a comment".into(),
        _ if !f.why.is_empty() => format!("Not fixed: {}", f.why),
        _ if !f.commit.is_empty() => format!(
            "A fix was pushed in {}: the next review checks it",
            short(&f.commit)
        ),
        _ if fixing => "Being fixed".into(),
        _ => "Not fixed".into(),
    }
}

/// Where a GitHub pull request's findings are kept: the name `autopilot.sh` gives them.
pub fn path(state: &Path, url: &str) -> Option<PathBuf> {
    let (repo, n) = crate::pr::github(url)?;
    let old = legacy_path(state, url)?;
    if !repo.contains('-') {
        return Some(old);
    }
    if !repo
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
    {
        return None;
    }
    let current = state
        .join("findings")
        .join(format!("{}-{n}.json", repo.replace('/', "+")));
    if !current.exists() && read(&old).is_some_and(|f| f.url == url) {
        Some(old)
    } else {
        Some(current)
    }
}

pub fn legacy_path(state: &Path, url: &str) -> Option<PathBuf> {
    let (repo, n) = crate::pr::github(url)?;
    let id: String = (repo.chars())
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    Some(state.join("findings").join(format!("{id}-{n}.json")))
}

/// The findings kept: none when there is no file yet, and None when there is one that can't be
/// read, which is then never written over (it may hold your comments).
pub fn read(path: &Path) -> Option<Findings> {
    match std::fs::read_to_string(path) {
        Ok(t) => serde_json::from_str(&t).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Findings::default()),
        Err(_) => None,
    }
}

/// Writes them whole (a temp file renamed over it): a crash leaves the old file or the new one.
pub fn write(path: &Path, f: &Findings) -> Result<(), String> {
    let dir = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.part");
    let text = serde_json::to_string(f).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Each row of a file's diff (as `files::styled` cuts it: its lines, in order) with its line on the
/// new side: a hunk header sets where it starts, an added or unchanged row has one, a removed row,
/// the header and the hunk's own line none.
pub fn new_lines(part: &str) -> Vec<Option<usize>> {
    let mut next: Option<usize> = None;
    (part.lines().take(crate::files::MAX_LINES))
        .map(|l| {
            if let Some(h) = l.strip_prefix("@@ ") {
                // `@@ -a,b +c,d @@`: the new side starts at c.
                next = (h.split(' ').find_map(|w| w.strip_prefix('+')))
                    .and_then(|w| w.split(',').next()?.parse().ok());
                return None;
            }
            let at = next?;
            match l.as_bytes().first() {
                Some(b'-') | Some(b'\\') => None,
                _ => {
                    next = Some(at + 1);
                    Some(at)
                }
            }
        })
        .collect()
}

/// Where each open finding of `path` shows: under the row of its line, else above the file: its
/// line isn't in the diff any more, or it was made on an earlier commit than `head` (its line
/// numbers are that commit's). By its index in `all`.
pub fn placed(
    all: &Findings,
    path: &str,
    rows: &[Option<usize>],
    head: &str,
) -> (Vec<usize>, BTreeMap<usize, Vec<usize>>) {
    let (mut top, mut under) = (Vec::new(), BTreeMap::<usize, Vec<usize>>::new());
    for (i, f) in all.open().filter(|(_, f)| f.path == path) {
        let now = f.head.is_empty() || f.head == head;
        match rows.iter().position(|r| *r == Some(f.line)).filter(|_| now) {
            Some(row) => under.entry(row).or_default().push(i),
            None => top.push(i),
        }
    }
    (top, under)
}

/// Whether a finding can go under your name: nothing hidden or reordering in its path or text (its
/// lines, tabs and joined emoji are fine), as for what you type.
pub fn plain(f: &Finding) -> bool {
    !crate::modules::hides(&f.text.replace(['\n', '\t', '\u{200d}'], ""))
        && !crate::modules::hides(&f.path)
}

impl Finding {
    pub fn is_review(&self) -> bool {
        matches!(self.by.as_str(), "claude" | "codex" | "both")
    }

    pub fn reviewer(&self) -> &'static str {
        match self.by.as_str() {
            "codex" => "Codex review",
            "both" => "Claude + Codex review",
            _ => "Claude's review",
        }
    }
}

/// What Send to Claude to fix says to the PR's run: one message naming each place.
pub fn fix_message(fs: &[&Finding]) -> String {
    let mut m =
        String::from("Review findings on your pull request: please fix each one, then push.\n");
    for f in fs {
        let who = if f.by == "you" {
            "my comment"
        } else {
            f.reviewer()
        };
        m.push_str(&format!("\n{}:{} ({who})\n{}\n", f.path, f.line, f.text));
    }
    m
}

/// `gh api`'s arguments for Post on the PR: a review comment as you, on the commit read, on its line,
/// or on its file when the line isn't in the diff (GitHub refuses a line comment there).
pub fn comment_args(url: &str, head: &str, f: &Finding, on_line: bool) -> Option<Vec<String>> {
    let (repo, n) = crate::pr::github(url)?;
    // On the commit it was made on: GitHub marks it outdated if that line has moved since.
    let head = if f.head.is_empty() {
        head
    } else {
        f.head.as_str()
    };
    (!head.is_empty()).then_some(())?;
    let mut a: Vec<String> = [
        "api",
        "-X",
        "POST",
        &format!("repos/{repo}/pulls/{n}/comments"),
    ]
    .map(String::from)
    .to_vec();
    // `-f` is a raw string: a text starting with `@` isn't read as a file.
    for field in [
        format!("body={}", f.text),
        format!("commit_id={head}"),
        format!("path={}", f.path),
    ] {
        a.extend(["-f".into(), field]);
    }
    match on_line {
        true => a.extend(["-F", &format!("line={}", f.line), "-f", "side=RIGHT"].map(String::from)),
        false => a.extend(["-f", "subject_type=file"].map(String::from)),
    }
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(path: &str, line: usize, text: &str) -> Finding {
        Finding {
            path: path.into(),
            line,
            text: text.into(),
            by: "claude".into(),
            state: "open".into(),
            at: String::new(),
            head: String::new(),
            ..Default::default()
        }
    }

    #[test]
    fn what_autopilot_keeps_in_the_file_outlives_a_write_from_the_window() {
        let dir = std::env::temp_dir().join(format!("findings-keep-{}", std::process::id()));
        let p = dir.join("findings").join("a-b-7.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let kept = r#"{"version":1,"url":"u","at":"t","head":"sha12","comment":501,"changes":"Adds x.",
            "auto":true,"failed":{"sha":"sha34","why":"x"},"idle":true,"posted":"abc","skipped":["tidy"],
            "rounds":1,"maxRounds":2,"focus":"the quoting",
            "findings":[{"id":3,"path":"a.rs","line":1,"priority":"P1","text":"x","by":"claude",
            "state":"open","at":"t","head":"sha12","commit":"abc1234"}]}"#;
        std::fs::write(&p, kept).unwrap();
        let mut f = read(&p).unwrap();
        assert_eq!(
            (f.auto, f.rounds, f.max_rounds, f.focus.as_str()),
            (true, 1, 2, "the quoting")
        );
        assert_eq!(f.findings[0].priority, "P1");
        f.findings[0].state = "dismissed".into();
        write(&p, &f).unwrap();
        let after: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let mut want: serde_json::Value = serde_json::from_str(kept).unwrap();
        want["findings"][0]["state"] = "dismissed".into();
        assert_eq!(after, want, "a Dismiss changes its state and nothing else");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn both_reviewers_count_as_automated_and_keep_their_attribution() {
        let mut f = finding("a.rs", 3, "This fails.");
        for (by, label) in [("codex", "Codex review"), ("both", "Claude + Codex review")] {
            f.by = by.into();
            assert!(f.is_review());
            assert!(fix_message(&[&f]).contains(label));
        }
        f.by = "you".into();
        assert!(!f.is_review());
    }

    #[test]
    fn the_bar_says_where_the_review_stands() {
        let mut f = Findings::default();
        assert_eq!(state(&f, None, None), "No review yet");
        assert_eq!(state(&f, Some("queued"), None), "Review waits to start");
        assert_eq!(state(&f, Some("paused"), None), "Review paused");
        f.at = "t".into();
        assert_eq!(state(&f, None, None), "Clean");
        assert_eq!(state(&f, Some("done"), Some("done")), "Clean");
        f.findings = vec![finding("a.rs", 1, "x"), finding("a.rs", 2, "y")];
        assert_eq!(state(&f, None, None), "2 findings open", "Review now's");
        (f.auto, f.rounds) = (true, 1);
        assert_eq!(
            state(&f, None, Some("running")),
            "Fixing, round 1",
            "of how many isn't known"
        );
        f.max_rounds = 2;
        assert_eq!(state(&f, None, Some("running")), "Fixing, round 1 of 2");
        assert_eq!(state(&f, None, Some("paused")), "Fix paused, round 1 of 2");
        assert_eq!(
            state(&f, None, Some("queued")),
            "Fix waits to start, round 1 of 2"
        );
        assert_eq!(
            state(&f, Some("running"), Some("running")),
            "A review is running"
        );
        // A round that isn't under way is never "being fixed": its item says what it is.
        assert_eq!(
            state(&f, Some("done"), Some("flagged")),
            "2 findings left: the fix round waits for your Approve"
        );
        assert_eq!(
            state(&f, Some("done"), Some("failed")),
            "2 findings left: the fix round didn't finish"
        );
        assert_eq!(state(&f, Some("done"), Some("done")), "2 findings left");
        f.findings[0].state = "fixed".into();
        assert_eq!(state(&f, None, None), "1 finding left");
        // Your own comment isn't one of the review's findings: the PR's summary doesn't count it.
        let mut own = finding("a.rs", 3, "mine");
        own.by = "you".into();
        f.findings.push(own);
        assert_eq!(
            state(&f, None, None),
            "1 finding left, 1 comment of yours open"
        );
        f.findings[1].state = "dismissed".into();
        assert_eq!(
            state(&f, None, None),
            "No finding open, 1 comment of yours open"
        );
        f.findings[2].state = "posted".into();
        assert_eq!(state(&f, None, None), "No finding open");
    }

    #[test]
    fn a_review_that_ended_without_a_result_is_never_shown_as_clean() {
        let mut f = Findings {
            at: "t".into(),
            auto: true,
            ..Default::default()
        };
        assert_eq!(
            state(&f, Some("failed"), None),
            "The last review failed: its item says why"
        );
        assert_eq!(
            state(&f, Some("flagged"), None),
            "The review waits for your Approve"
        );
        assert_eq!(
            state(&f, Some("blocked"), None),
            "The last review is blocked: its item says why"
        );
        // Its item is gone, or went on to something else: the file still says so.
        f.rest.insert(
            "failed".into(),
            serde_json::json!({"sha": "sha34", "why": "x"}),
        );
        assert_eq!(state(&f, None, None), "The last review didn't finish");
        assert_eq!(
            state(&f, Some("queued"), None),
            "Review waits to start",
            "its one more try"
        );
        f.rest.remove("failed");
        assert_eq!(state(&f, Some("done"), None), "Clean");
        f.rest.insert("postFailed".into(), serde_json::json!(true));
        assert_eq!(
            state(&f, Some("done"), None),
            "Clean · its summary couldn't be posted on the PR: tried again at each check"
        );
        f.rest.remove("postFailed");
        assert_eq!(
            state(&f, Some("done"), None),
            "Clean",
            "once a post went through"
        );
    }

    #[test]
    fn each_finding_says_what_became_of_it() {
        let mut f = finding("a.rs", 1, "x");
        assert_eq!(outcome(&f, false), "Not fixed");
        assert_eq!(outcome(&f, true), "Being fixed");
        f.commit = "abc1234def".into();
        assert_eq!(
            outcome(&f, true),
            "A fix was pushed in abc1234: the next review checks it"
        );
        f.state = "fixed".into();
        assert_eq!(outcome(&f, false), "Fixed in abc1234");
        (f.state, f.commit, f.why) = ("open".into(), String::new(), "A product call.".into());
        assert_eq!(outcome(&f, true), "Not fixed: A product call.");
        f.state = "dismissed".into();
        assert_eq!(outcome(&f, false), "Dismissed by you");
        f.state = "sent".into();
        assert_eq!(outcome(&f, true), "Sent to the PR's run");
        f.state = "posted".into();
        assert_eq!(outcome(&f, true), "Posted on the PR as a comment");
        (f.state, f.commit) = ("fixed".into(), String::new());
        assert_eq!(outcome(&f, false), "Fixed", "by a commit nobody named");
    }

    const PART: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n\
@@ -10,3 +10,4 @@ fn a() {\n keep\n-old\n+new\n+more\n tail\n\\ No newline at end of file\n";

    #[test]
    fn each_diff_row_has_its_new_sides_line() {
        assert_eq!(
            new_lines(PART),
            [
                None,
                None,
                None,
                None,
                None,
                Some(10),
                None,
                Some(11),
                Some(12),
                Some(13),
                None
            ]
        );
    }

    #[test]
    fn a_finding_lands_on_its_line_and_on_its_file_when_the_line_is_gone() {
        let all = Findings {
            findings: vec![
                finding("a.rs", 12, "on +more"),
                finding("a.rs", 99, "line gone"),
                finding("b.rs", 12, "another file"),
                Finding {
                    state: "dismissed".into(),
                    ..finding("a.rs", 11, "dismissed")
                },
            ],
            ..Default::default()
        };
        let (top, under) = placed(&all, "a.rs", &new_lines(PART), "h2");
        assert_eq!(top, [1], "its line isn't in the diff: above the file");
        assert_eq!(
            under.into_iter().collect::<Vec<_>>(),
            [(8, vec![0])],
            "under +more"
        );
        // Made on an earlier commit: its line numbers are that commit's, so above the file.
        let mut old = all.clone();
        old.findings[0].head = "h1".into();
        assert_eq!(placed(&old, "a.rs", &new_lines(PART), "h2").0, [0, 1]);
    }

    #[test]
    fn two_findings_reach_the_agent_as_one_message_naming_both_places() {
        let (a, b) = (
            finding("src/a.rs", 3, "Breaks on empty."),
            Finding {
                by: "you".into(),
                ..finding("src/b.rs", 9, "Rename it.")
            },
        );
        let m = fix_message(&[&a, &b]);
        assert!(
            m.contains("src/a.rs:3 (Claude's review)\nBreaks on empty."),
            "{m}"
        );
        assert!(m.contains("src/b.rs:9 (my comment)\nRename it."), "{m}");
    }

    #[test]
    fn ambiguous_repo_names_keep_only_their_own_legacy_report() {
        let d = tempfile::tempdir().unwrap();
        let a = "https://github.com/acme-web/api/pull/8";
        let b = "https://github.com/acme/web-api/pull/8";
        assert_ne!(path(d.path(), a), path(d.path(), b));
        let old = legacy_path(d.path(), a).unwrap();
        write(
            &old,
            &Findings {
                url: a.into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(path(d.path(), a), Some(old.clone()));
        assert_ne!(path(d.path(), b), Some(old));
    }

    #[test]
    fn a_dismissed_finding_stays_dismissed_after_it_is_read_again() {
        let dir = std::env::temp_dir().join(format!("findings-{}", std::process::id()));
        let p = path(&dir, "https://github.com/a/b/pull/7").unwrap();
        assert!(
            p.ends_with("findings/a-b-7.json"),
            "{p:?}: the name autopilot.sh gives it"
        );
        let mut f = Findings {
            findings: vec![finding("a.rs", 1, "x")],
            ..Default::default()
        };
        f.findings[0].state = "dismissed".into();
        write(&p, &f).unwrap();
        assert_eq!(read(&p).unwrap().open().count(), 0);
        assert_eq!(
            read(&dir.join("none.json")),
            Some(Findings::default()),
            "none yet"
        );
        std::fs::write(dir.join("bad.json"), r#"{"findings": [{"line": 3.0}]}"#).unwrap();
        assert_eq!(
            read(&dir.join("bad.json")),
            None,
            "unreadable isn't none: never written over"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn post_on_the_pr_comments_on_the_line_read_or_on_its_file() {
        let url = "https://github.com/a/b/pull/7";
        let f = finding("src/a.rs", 3, "@x breaks");
        let on = comment_args(url, "abc", &f, true).unwrap();
        assert_eq!(
            on,
            [
                "api",
                "-X",
                "POST",
                "repos/a/b/pulls/7/comments",
                "-f",
                "body=@x breaks",
                "-f",
                "commit_id=abc",
                "-f",
                "path=src/a.rs",
                "-F",
                "line=3",
                "-f",
                "side=RIGHT"
            ]
        );
        let file = comment_args(url, "abc", &f, false).unwrap();
        assert_eq!(file[file.len() - 2..], ["-f", "subject_type=file"]);
        assert_eq!(
            comment_args(url, "", &f, true),
            None,
            "no commit read: not posted"
        );
        let made_on = Finding {
            head: "old".into(),
            ..f.clone()
        };
        let args = comment_args(url, "new", &made_on, true).unwrap();
        assert!(
            args.contains(&"commit_id=old".to_string()),
            "on its own commit"
        );
        assert!(plain(&Finding {
            text: "fine\n\tok 👨\u{200d}💻".into(),
            ..f.clone()
        }));
        assert!(
            !plain(&Finding {
                text: "a\u{202e}b".into(),
                ..f.clone()
            }),
            "no reversal posted as you"
        );
    }
}

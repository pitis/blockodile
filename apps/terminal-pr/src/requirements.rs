//! What a project requires of a pull request before Blockodile merges it (#61): its required QA
//! checks, a finished review, screenshots and Wiki updates. Read from the default branch, so a pull
//! request can't relax its own, and worked out again for the exact head each time it's asked.
//! Reviews shows this list and Merge waits for it. GitHub's branch rules are GitHub's own.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{git, qa};

pub const CONFIG: &str = ".blockodile/config.json";

/// `pullRequest.required`. A path is a file, a folder or a pattern, as git reads them.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Required {
    review: bool,
    screenshots: Vec<String>,
    wiki: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Passed,
    Failed,
    Waiting,
    Inapplicable,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Requirement {
    pub name: String,
    pub state: State,
    pub why: String,
    /// What to do about it, or nothing.
    pub fix: String,
    /// A file, folder or link to look at, or nothing.
    pub evidence: String,
}

impl Requirement {
    fn new(name: &str, state: State, why: impl Into<String>, fix: &str) -> Self {
        Self {
            name: name.into(),
            state,
            why: why.into(),
            fix: fix.into(),
            evidence: String::new(),
        }
    }
    fn with(mut self, evidence: &str) -> Self {
        self.evidence = evidence.into();
        self
    }
}

/// What the engine knows of this pull request's reviews on this Mac.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Review {
    /// The commit its last finished review was of.
    head: String,
    open: u64,
    file: String,
    runs: Vec<Run>,
    screen: Option<Screen>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Screen {
    head: String,
    state: String,
}

impl Screen {
    fn requirement(&self, head: &str) -> Requirement {
        let (state, why) = match self.state.as_str() {
            _ if self.head != head => (State::Waiting, "Awaiting QA on this commit"),
            "skipped" => (State::Inapplicable, "Only configuration changed"),
            "passed" => (State::Passed, "Every acceptance point passed"),
            "running" => (State::Waiting, "QA is running"),
            "failed" => (State::Failed, "An acceptance point failed"),
            _ => (State::Waiting, "QA couldn't check every point"),
        };
        Requirement::new("On-screen QA", state, why, "")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Run {
    sha: String,
    /// Its base branch's tip then, or nothing for a run from before it was kept.
    base: String,
    status: String,
    note: String,
}

pub struct Pull<'a> {
    pub url: &'a str,
    pub head: &'a str,
    pub base: &'a str,
    pub base_name: &'a str,
}

fn parse(text: &str) -> Result<Required, String> {
    let bad = |why: String| format!("{CONFIG}: {why}");
    let all: serde_json::Value = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
    // A misspelt key must not read as "nothing required".
    let object = |value: &serde_json::Value, known: &[&str]| {
        let object = value
            .as_object()
            .ok_or_else(|| bad("expected an object".into()))?;
        match object.keys().find(|k| !known.contains(&k.as_str())) {
            Some(key) => Err(bad(format!("unknown setting {key}"))),
            None => Ok(()),
        }
    };
    let sections = [
        "providers",
        "providerFallback",
        "review",
        "wiki",
        "pullRequest",
    ];
    object(&all, &sections)?;
    let Some(pull) = all.get("pullRequest") else {
        return Ok(Required::default());
    };
    object(pull, &["screenshots", "requireHumanMerge", "required"])?;
    let Some(set) = pull.get("required") else {
        return Ok(Required::default());
    };
    object(set, &["review", "screenshots", "wiki"])?;
    let required =
        Required::deserialize(set).map_err(|e| bad(format!("pullRequest.required: {e}")))?;
    // As the engine, the CLI and Settings check it. A leading colon is git's pathspec magic: `:!`
    // would turn a requirement around. One outside the repository would block every merge.
    let odd = |p: &String| {
        p.starts_with([':', '/'])
            || p.is_empty()
            || p.starts_with(char::is_whitespace)
            || p.chars().count() > 200
            || p.contains(|c: char| c == ',' || c.is_control())
            || p.split('/').any(|part| part == "..")
    };
    for paths in [&required.screenshots, &required.wiki] {
        if paths.len() > 50 || paths.iter().any(odd) {
            return Err(bad("pullRequest.required: list up to 50 paths".into()));
        }
    }
    Ok(required)
}

fn tests(cfg: Option<&qa::Config>, kept: Option<&qa::Results>, head: &str) -> Vec<Requirement> {
    let busy = kept.is_some_and(|r| r.in_progress && r.head == head);
    (cfg.into_iter().flat_map(|c| qa::shown(c, kept, head)))
        .filter(|(spec, ..)| spec.required)
        .map(|(spec, state, outcome)| {
            let name = format!("QA: {}", spec.name);
            let log = outcome.map_or("", |o| &o.log);
            match state {
                _ if busy => Requirement::new(&name, State::Waiting, "QA is running", ""),
                qa::State::Passed => {
                    Requirement::new(&name, State::Passed, "Passed on this commit", "").with(log)
                }
                qa::State::Failed | qa::State::Unavailable => {
                    let why = outcome.map_or(String::new(), |o| o.why.clone());
                    Requirement::new(
                        &name,
                        State::Failed,
                        format!("{}: {why}", state.word()),
                        "Read its log, fix it, then run QA again",
                    )
                    .with(log)
                }
                qa::State::Stale => Requirement::new(
                    &name,
                    State::Waiting,
                    "Its last run was on another commit or an older check",
                    "Run QA",
                ),
                qa::State::NotRun => {
                    Requirement::new(&name, State::Waiting, "Not run yet", "Run QA")
                }
            }
        })
        .collect()
}

fn reviewed(review: &Review, head: &str, base: &str) -> Requirement {
    const NAME: &str = "Review";
    let runs = || review.runs.iter().filter(|r| r.sha == head);
    let (same, moved): (Vec<&Run>, Vec<&Run>) = runs()
        .filter(|r| r.status == "done")
        .partition(|r| r.base.is_empty() || r.base == base);
    if review.head == head && moved.is_empty() {
        let why = match review.open {
            0 => "This commit was reviewed. No open findings".into(),
            1 => "This commit was reviewed. 1 open finding".into(),
            n => format!("This commit was reviewed. {n} open findings"),
        };
        Requirement::new(NAME, State::Passed, why, "").with(&review.file)
    } else if !same.is_empty() {
        Requirement::new(NAME, State::Passed, "This commit was reviewed", "")
    } else if review.runs.iter().any(|r| r.status == "queued")
        || runs().any(|r| r.status == "running")
    {
        Requirement::new(NAME, State::Waiting, "The review is queued or running", "")
    } else if let Some(r) = runs().find(|r| r.status == "failed") {
        let why = format!("The review failed: {}", r.note);
        Requirement::new(NAME, State::Failed, why, "Retry the review")
    } else if !moved.is_empty() {
        let why = "Its base branch changed since its last review";
        Requirement::new(NAME, State::Waiting, why, "Review the PR again")
    } else if review.head.is_empty() {
        Requirement::new(NAME, State::Waiting, "Not reviewed yet", "Review the PR")
    } else {
        let old: String = review.head.chars().take(8).collect();
        let why = format!("Its last review was of {old}");
        Requirement::new(NAME, State::Waiting, why, "Review the PR again")
    }
}

/// The files the pull request changes under `paths`.
fn changed(dir: &Path, pr: &Pull, only: &[&str], paths: &[String]) -> Result<Vec<String>, String> {
    let range = format!("{}...{}", pr.base, pr.head);
    let quote = "core.quotePath=false";
    let mut args = vec!["-c", quote, "diff", "--name-only", "--no-renames"];
    args.extend(only);
    args.extend([range.as_str(), "--"]);
    args.extend(paths.iter().map(String::as_str));
    Ok(git::run_first("git", &args, dir)?
        .lines()
        .map(String::from)
        .collect())
}

/// When the pull request's last commit under `paths` was made, in Unix seconds.
fn last_change(dir: &Path, pr: &Pull, paths: &[String]) -> Result<i64, String> {
    let range = format!("{}..{}", pr.base, pr.head);
    let mut args = vec!["log", "-1", "--format=%ct", &range, "--"];
    args.extend(paths.iter().map(String::as_str));
    let time = git::run_first("git", &args, dir)?;
    time.trim()
        .parse()
        .map_err(|_| "Cannot date the last change to the listed files".into())
}

fn wiki(files: &[String], pages: &[String], folder: &str) -> Requirement {
    const NAME: &str = "Wiki";
    match (files.first(), pages.first()) {
        (None, _) => Requirement::new(NAME, State::Inapplicable, "No listed file changed", ""),
        (_, Some(page)) => {
            Requirement::new(NAME, State::Passed, "The Wiki was updated", "").with(page)
        }
        (Some(file), None) => Requirement::new(
            NAME,
            State::Failed,
            format!("{file} changed, and nothing in {folder} did"),
            "Update the affected Wiki pages on this branch",
        ),
    }
}

/// A pull request's text or one of its comments. Times are Unix seconds.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Post {
    at: i64,
    body: String,
    author: String,
    role: String,
    url: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Talk {
    text: Post,
    comments: Vec<Post>,
}

const TALK: &str = "{text:{at:(.createdAt|fromdateiso8601),body,author:.author.login,url},\
    comments:[.comments[]|{at:(.createdAt|fromdateiso8601),body,author:.author.login,\
    role:.authorAssociation,url}]}";

/// Whether Markdown shows an image: `![…](https://…)` or an `<img src>` tag.
fn has_image(body: &str) -> bool {
    let shown = |rest: &str| {
        rest.split_once("](")
            .is_some_and(|(alt, link)| !alt.contains('\n') && link.starts_with("https://"))
    };
    // A template's hidden example isn't a picture.
    let body: String = body
        .split("<!--")
        .enumerate()
        .map(|(i, part)| match i {
            0 => part,
            _ => part.split_once("-->").map_or("", |(_, rest)| rest),
        })
        .collect();
    body.split("![").skip(1).any(shown)
        || body
            .split("<img ")
            .skip(1)
            .any(|tag| tag.split('>').next().unwrap_or("").contains("src="))
}

/// `since` is when the last commit to change one of `files` was made. A picture from before it shows
/// something else. Only the author's and collaborators' count: anyone can comment on a public one.
fn screenshots(files: &[String], since: i64, talk: &Talk) -> Requirement {
    const NAME: &str = "Screenshots";
    const FIX: &str = "Comment on the PR with before and after screenshots";
    let Some(file) = files.first() else {
        return Requirement::new(NAME, State::Inapplicable, "No listed file changed", "");
    };
    let trusted = |p: &&Post| {
        p.author == talk.text.author
            || matches!(p.role.as_str(), "OWNER" | "MEMBER" | "COLLABORATOR")
    };
    let pictures: Vec<&Post> = std::iter::once(&talk.text)
        .chain(&talk.comments)
        .filter(trusted)
        .filter(|p| has_image(&p.body))
        .collect();
    if let Some(post) = pictures.iter().rfind(|p| p.at >= since) {
        Requirement::new(NAME, State::Passed, "Posted since the last change", "").with(&post.url)
    } else if let Some(post) = pictures.last() {
        let why = format!("They are older than the last change to {file}");
        Requirement::new(NAME, State::Waiting, why, FIX).with(&post.url)
    } else {
        let why = format!("{file} changed, and the PR shows no screenshot");
        Requirement::new(NAME, State::Failed, why, FIX)
    }
}

/// Every requirement for this head. An unreadable configuration is an error, never "none".
pub fn check(
    dir: &Path,
    pr: &Pull,
    state: &Path,
    local: Option<&serde_json::Value>,
    review: &Review,
    wiki_dir: &str,
) -> Result<Vec<Requirement>, String> {
    let git = |args: &[&str]| git::run_first("git", args, dir);
    let base = qa::fetch_base(dir)?;
    let cfg = qa::with_local(qa::config_at(dir, &base), local)?;
    let kept = qa::path(state, pr.url).and_then(|p| qa::read(&p));
    let mut all = tests(cfg.as_ref(), kept.as_ref(), pr.head);
    if let Some(screen) = &review.screen {
        all.push(screen.requirement(pr.head));
    }
    if git(&["ls-tree", "--full-tree", &base, "--", CONFIG])?.is_empty() {
        return Ok(all);
    }
    let required = parse(&git(&["show", &format!("{base}:{CONFIG}")])?)?;
    if required.review {
        all.push(reviewed(review, pr.head, pr.base));
    }
    if required.screenshots.is_empty() && required.wiki.is_empty() {
        return Ok(all);
    }
    // QA reads FETCH_HEAD: leave it alone, and name commits instead.
    let (_, n) = crate::pr::github(pr.url).ok_or("Requirements need a GitHub pull request")?;
    let (target, head) = (
        format!("refs/heads/{}", pr.base_name),
        format!("refs/pull/{n}/head"),
    );
    git(&[
        "fetch",
        "--quiet",
        "--no-write-fetch-head",
        "origin",
        &target,
        &head,
    ])?;
    if !required.screenshots.is_empty() {
        let files = changed(dir, pr, &[], &required.screenshots)?;
        let (mut since, mut talk) = (0, Talk::default());
        if !files.is_empty() {
            since = last_change(dir, pr, &required.screenshots)?;
            let fields = "author,body,createdAt,comments,url";
            let json = git::run_first(
                "gh",
                &["pr", "view", pr.url, "--json", fields, "-q", TALK],
                dir,
            )?;
            talk = serde_json::from_str(&json).map_err(|e| format!("gh pr view: {e}"))?;
        }
        all.push(screenshots(&files, since, &talk));
    }
    if !required.wiki.is_empty() {
        let files = changed(dir, pr, &[], &required.wiki)?;
        let pages = changed(dir, pr, &["--diff-filter=d"], &[wiki_dir.to_string()])?;
        all.push(wiki(&files, &pages, wiki_dir));
    }
    Ok(all)
}

/// Why Merge must wait, if it must.
pub fn gate(all: &[Requirement]) -> Result<(), String> {
    let unmet: Vec<String> = all
        .iter()
        .filter(|r| matches!(r.state, State::Failed | State::Waiting))
        .map(|r| format!("{} {}", r.name, r.why))
        .collect();
    if unmet.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Not merged: the project requires more. {}",
        unmet.join(". ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/web/pull/7";

    fn review(json: serde_json::Value) -> Review {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn screen_qa_requires_a_complete_result_on_this_commit() {
        for state in ["passed", "failed", "unavailable", "running", "skipped", ""] {
            let result = Screen {
                head: "abc".into(),
                state: state.into(),
            };
            assert!(gate(&[result.requirement("def")]).is_err());
            assert_eq!(
                gate(&[result.requirement("abc")]).is_ok(),
                matches!(state, "passed" | "skipped")
            );
        }
    }

    #[test]
    fn only_a_known_and_sane_requirement_is_read() {
        assert_eq!(parse("{}").unwrap(), Required::default());
        assert_eq!(
            parse(r#"{"pullRequest":{"requireHumanMerge":true}}"#).unwrap(),
            Required::default()
        );
        let set = parse(r#"{"pullRequest":{"required":{"review":true,"wiki":["src"]}}}"#).unwrap();
        assert!(set.review && set.wiki == ["src"] && set.screenshots.is_empty());
        for bad in [
            "",
            r#"{"pullRequest":{"required":{"reviews":true}}}"#,
            r#"{"pullRequest":{"required":{"review":"yes"}}}"#,
            r#"{"pullRequest":{"required":{"wiki":[" "]}}}"#,
            r#"{"pullRequest":{"required":{"wiki":[":!src"]}}}"#,
            r#"{"pullRequest":{"required":true}}"#,
            r#"{"pullRequest":{"required":null}}"#,
            r#"{"pullRequest":{"requird":{"review":true}}}"#,
            r#"{"pullrequest":{"required":{"review":true}}}"#,
            r#"{"pullRequest":[]}"#,
            "[]",
            r#"{"pullRequest":{"required":{"wiki":["/src"]}}}"#,
            r#"{"pullRequest":{"required":{"wiki":["a/../../b"]}}}"#,
            r#"{"pullRequest":{"required":{"wiki":["a,b"]}}}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_review_counts_for_its_own_commit_only() {
        let state = |json| reviewed(&review(json), "new", "b").state;
        let run = |status: &str, sha: &str| serde_json::json!({"runs":[{"status":status,"sha":sha,"note":"Codex is signed out"}]});
        assert_eq!(state(serde_json::json!({"head":"new"})), State::Passed);
        assert_eq!(state(serde_json::json!({"head":"old"})), State::Waiting);
        assert_eq!(state(serde_json::json!({})), State::Waiting);
        assert_eq!(state(run("done", "new")), State::Passed);
        assert_eq!(state(run("done", "old")), State::Waiting);
        assert_eq!(state(run("running", "new")), State::Waiting);
        assert_eq!(state(run("failed", "new")), State::Failed);
        assert_eq!(state(run("skipped", "new")), State::Waiting);
        // A review reads its commit when it starts.
        let queued = reviewed(&review(run("queued", "")), "new", "b");
        assert!(queued.why.contains("queued") && queued.fix.is_empty());
        let failed = reviewed(&review(run("failed", "new")), "new", "b");
        assert!(failed.why.contains("Codex is signed out") && !failed.fix.is_empty());
        // Moved to another base, the same commit brings in more than was reviewed.
        for (base, expected) in [
            ("b", State::Passed),
            ("", State::Passed),
            ("c", State::Waiting),
        ] {
            let run = serde_json::json!({"head":"new","runs":[{"status":"done","sha":"new","base":base}]});
            assert_eq!(state(run), expected, "{base}");
        }
        // Findings are the owner's to weigh. They are counted, never a gate.
        let open = reviewed(
            &review(serde_json::json!({"head":"new","open":2,"file":"/f"})),
            "new",
            "b",
        );
        assert!(open.why.contains("2 open") && open.evidence == "/f");
    }

    #[test]
    fn required_tests_follow_their_results() {
        let cfg = qa::parse(
            r#"{"checks":[{"name":"unit","run":"x","required":true},{"name":"lint","run":"y"}]}"#,
        )
        .unwrap();
        let none = tests(Some(&cfg), None, "h");
        assert_eq!(none.len(), 1);
        assert_eq!(
            (none[0].state, none[0].fix.as_str()),
            (State::Waiting, "Run QA")
        );
        let busy = qa::Results {
            head: "h".into(),
            in_progress: true,
            ..Default::default()
        };
        assert_eq!(tests(Some(&cfg), Some(&busy), "h")[0].why, "QA is running");
        assert_eq!(tests(Some(&cfg), Some(&busy), "new")[0].why, "Not run yet");
        assert!(tests(None, None, "h").is_empty());
    }

    #[test]
    fn screenshots_need_a_picture_from_after_the_change() {
        let post = |at, body: &str, role: &str| Post {
            at,
            body: body.into(),
            author: "dev".into(),
            role: role.into(),
            url: format!("u{at}"),
        };
        let files = ["app.vue".to_string()];
        let picture = "| Before |\n![Before](https://x/1.png)";
        let state = |comments| {
            let text = Post {
                author: "author".into(),
                ..Default::default()
            };
            screenshots(&files, 100, &Talk { text, comments }).state
        };
        assert_eq!(state(vec![]), State::Failed);
        assert_eq!(state(vec![post(150, "Looks good", "OWNER")]), State::Failed);
        assert_eq!(state(vec![post(150, picture, "OWNER")]), State::Passed);
        assert_eq!(state(vec![post(99, picture, "OWNER")]), State::Waiting);
        assert_eq!(state(vec![post(150, picture, "NONE")]), State::Failed);
        assert_eq!(
            screenshots(&[], 0, &Talk::default()).state,
            State::Inapplicable
        );
        assert!(has_image("<img width=\"9\" src=\"https://x/1.png\">"));
        for not in [
            "<!-- ![Before](https://x/1.png) --> none",
            "![Before](./before.png)",
            "a ![b] c",
            "<img alt=\"x\">",
        ] {
            assert!(!has_image(not), "{not}");
        }
    }

    /// An origin whose pull request 7 is at `head`, its clone, and what `check` says of it.
    struct Project(tempfile::TempDir);
    impl Project {
        fn git(&self, args: &[&str]) -> String {
            let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
            git::run("git", &[&who, args].concat(), &self.0.path().join("origin")).unwrap()
        }
        fn commit(&self, files: &[(&str, &str)]) -> String {
            for (path, text) in files {
                let path = self.0.path().join("origin").join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            self.git(&["add", "-A"]);
            self.git(&["commit", "-qm", "x"]);
            self.git(&["rev-parse", "HEAD"])
        }
        fn new(config: &str) -> (Self, String) {
            let p = Self(tempfile::tempdir().unwrap());
            std::fs::create_dir(p.0.path().join("origin")).unwrap();
            p.git(&["init", "-qb", "main"]);
            let base = p.commit(&[(CONFIG, config), ("src/a.rs", "1"), ("docs/index.md", "1")]);
            git::run("git", &["clone", "-q", "origin", "clone"], p.0.path()).unwrap();
            p.git(&["checkout", "-qb", "work"]);
            (p, base)
        }
        fn check(&self, base: &str, head: &str) -> Result<Vec<Requirement>, String> {
            self.git(&["update-ref", "refs/pull/7/head", head]);
            self.git(&["checkout", "-q", "main"]);
            let pr = Pull {
                url: URL,
                head,
                base,
                base_name: "main",
            };
            let at = review(serde_json::json!({"head":base}));
            let all = check(
                &self.0.path().join("clone"),
                &pr,
                self.0.path(),
                None,
                &at,
                "docs",
            );
            self.git(&["checkout", "-q", "work"]);
            all
        }
    }

    #[test]
    fn the_default_branch_decides_and_a_new_commit_is_checked_again() {
        let config = r#"{"pullRequest":{"required":{"wiki":["src"],"screenshots":["ui"]}}}"#;
        let (p, base) = Project::new(config);
        let states = |head: &str| {
            let all = p.check(&base, head).unwrap();
            (all.iter().map(|r| r.state).collect::<Vec<_>>(), gate(&all))
        };
        // The pull request drops the requirement in its own copy. It still applies.
        let head = p.commit(&[(CONFIG, "{}"), ("src/a.rs", "2")]);
        let (all, merge) = states(&head);
        assert_eq!(all, [State::Inapplicable, State::Failed]);
        assert!(merge.unwrap_err().contains("src/a.rs changed"));
        // Removing a page isn't an update.
        p.git(&["rm", "-q", "docs/index.md"]);
        let head = p.commit(&[]);
        assert_eq!(states(&head).0[1], State::Failed);
        let head = p.commit(&[("docs/index.md", "2")]);
        let (all, merge) = states(&head);
        assert_eq!(all, [State::Inapplicable, State::Passed]);
        assert!(merge.is_ok());
    }

    #[test]
    fn the_last_change_is_dated_whatever_the_file_is_called() {
        let (p, base) = Project::new("{}");
        let head = p.commit(&[("ui/caf\u{e9}.vue", "2")]);
        let pr = Pull {
            url: URL,
            head: &head,
            base: &base,
            base_name: "main",
        };
        let ui = ["ui".to_string()];
        let origin = p.0.path().join("origin");
        assert_eq!(
            changed(&origin, &pr, &[], &ui).unwrap(),
            ["ui/caf\u{e9}.vue"]
        );
        assert!(last_change(&origin, &pr, &ui).unwrap() > 1_700_000_000);
        assert!(last_change(&origin, &pr, &["none".to_string()]).is_err());
    }

    #[test]
    fn nothing_required_blocks_nothing_and_a_broken_configuration_blocks() {
        let (p, base) = Project::new("{}");
        let head = p.commit(&[("src/a.rs", "2")]);
        assert!(p.check(&base, &head).unwrap().is_empty());
        let (p, base) = Project::new(r#"{"pullRequest":{"required":{"typo":true}}}"#);
        let head = p.commit(&[("src/a.rs", "2")]);
        assert!(p.check(&base, &head).unwrap_err().contains("typo"));
        // An earlier review does not cover a later commit.
        let (p, base) = Project::new(r#"{"pullRequest":{"required":{"review":true}}}"#);
        let head = p.commit(&[("src/a.rs", "2")]);
        let all = p.check(&base, &head).unwrap();
        assert_eq!(all[0].state, State::Waiting);
        assert!(gate(&all).is_err());
    }
}

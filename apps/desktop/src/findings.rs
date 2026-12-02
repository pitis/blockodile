//! Findings on a pull request for the Changes tab (#156): Claude's, from a Review now run
//! (`autopilot.sh findings`, which writes them beside Autopilot's state), and your own comments on
//! its lines. Each shows under the diff line it is about, to send back to the PR's run, post on the
//! PR as you, or dismiss. `findings/<repo>-<n>.json`, as `{"findings": [{path, line, text, by, state}]}`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub path: String,
    /// Its line on the new side of the diff.
    pub line: usize,
    pub text: String,
    /// "claude" or "you".
    pub by: String,
    /// "open", "sent" (to the PR's run), "posted" (on the PR) or "dismissed".
    pub state: String,
    #[serde(default)]
    pub at: String,
    /// The commit it was made on: its line is that commit's. Empty when that wasn't read.
    #[serde(default)]
    pub head: String,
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
}

impl Findings {
    pub fn open(&self) -> impl Iterator<Item = (usize, &Finding)> {
        (self.findings.iter().enumerate()).filter(|(_, f)| f.state == "open")
    }
}

/// Where a GitHub pull request's findings are kept: the name `autopilot.sh` gives them.
pub fn path(state: &Path, url: &str) -> Option<PathBuf> {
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

/// What Send to Claude to fix says to the PR's run: one message naming each place.
pub fn fix_message(fs: &[&Finding]) -> String {
    let mut m =
        String::from("Review findings on your pull request: please fix each one, then push.\n");
    for f in fs {
        let who = if f.by == "you" {
            "my comment"
        } else {
            "Claude's review"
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
        }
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

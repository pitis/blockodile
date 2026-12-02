//! The Review panel (#83; ThinkRail's, the owner's screenshot, 2026-11-02: "Select lines in a file
//! or diff and click the comment icon"): comments on lines of a file open in the Files panel,
//! kept per project, and sent to the session's agent together as one message. `review.json` beside
//! Autopilot's state, as `queue.json`: `{"version": 1, "comments": {"<project folder>": […]}}`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub path: String,
    /// The lines picked, 1-based, as the viewer numbers them: a file's lines, or a diff's rows.
    pub from: usize,
    pub to: usize,
    /// They were a diff's rows, not the file's lines.
    #[serde(default)]
    pub diff: bool,
    /// The lines themselves, quoted to the agent (a diff's rows have no file line numbers).
    pub excerpt: Vec<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reviews {
    pub version: u32,
    #[serde(default)]
    pub comments: BTreeMap<String, Vec<Comment>>,
}

impl Default for Reviews {
    fn default() -> Self {
        Reviews {
            version: 1,
            comments: BTreeMap::new(),
        }
    }
}

/// `review.json` in Autopilot's state dir `state`.
pub fn path(state: &Path) -> PathBuf {
    state.join("review.json")
}

/// The comments (none without the file), and what's wrong with the file: a broken one stays as it
/// is and isn't saved over.
pub fn read(path: &Path) -> (Reviews, Option<String>) {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Reviews::default(), None),
        Err(e) => e.to_string(),
        Ok(json) => match serde_json::from_str::<Reviews>(&json) {
            Ok(r) => return (r, None),
            Err(e) => format!("review.json isn't valid ({e})"),
        },
    };
    (Reviews::default(), Some(format!("Review: {why}")))
}

pub fn write(path: &Path, r: &Reviews) -> Result<(), String> {
    let json = serde_json::to_string_pretty(r).expect("reviews serialize") + "\n";
    crate::layouts::write(path, &json).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

/// Where a comment points, as the panel and the agent read it: `path:12`, `path:12-14`, or a
/// diff's rows.
pub fn place(c: &Comment) -> String {
    let lines = match c.from == c.to {
        true => format!("{}", c.from),
        false => format!("{}-{}", c.from, c.to),
    };
    match c.diff {
        true => format!("{} (diff rows {lines})", c.path),
        false => format!("{}:{lines}", c.path),
    }
}

/// The one message the agent gets: each comment's place, its lines quoted, then what was said.
pub fn message(comments: &[Comment]) -> String {
    let mut m = String::from("Review comments: please address each one.\n");
    for c in comments {
        m.push_str(&format!("\n{}\n", place(c)));
        for l in &c.excerpt {
            m.push_str(&format!("> {l}\n"));
        }
        let more = (c.to + 1)
            .saturating_sub(c.from)
            .saturating_sub(c.excerpt.len());
        if more > 0 {
            m.push_str(&format!("> … ({more} more lines)\n"));
        }
        m.push_str(&format!("{}\n", c.text));
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(from: usize, to: usize, diff: bool) -> Comment {
        Comment {
            path: "src/a.rs".into(),
            from,
            to,
            diff,
            excerpt: vec!["let x = 1;".into()],
            text: "name it".into(),
        }
    }

    #[test]
    fn the_agent_gets_each_place_its_lines_and_the_comment() {
        assert_eq!(place(&comment(12, 12, false)), "src/a.rs:12");
        assert_eq!(place(&comment(12, 14, false)), "src/a.rs:12-14");
        assert_eq!(place(&comment(3, 4, true)), "src/a.rs (diff rows 3-4)");
        let m = message(&[comment(12, 14, false), comment(3, 3, true)]);
        assert_eq!(
            m,
            "Review comments: please address each one.\n\nsrc/a.rs:12-14\n> let x = 1;\n> … (2 more lines)\nname it\n\nsrc/a.rs (diff rows 3)\n> let x = 1;\nname it\n"
        );
    }

    #[test]
    fn the_file_round_trips_and_a_broken_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("review-test-{}", std::process::id()));
        let p = path(&dir);
        assert_eq!(read(&p), (Reviews::default(), None));
        let mut r = Reviews::default();
        r.comments.insert("/r".into(), vec![comment(1, 2, false)]);
        write(&p, &r).unwrap();
        assert_eq!(read(&p), (r, None));
        std::fs::write(&p, "{").unwrap();
        assert!(
            read(&p)
                .1
                .unwrap()
                .starts_with("Review: review.json isn't valid")
        );
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

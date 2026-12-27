//! `blockodile readiness [<folder>] [--json] [--last]`: the folder's repository scored from its files
//! (`readiness.rs`), and the run kept in `~/.blockodile/readiness/` (`BLOCKODILE_HOME`), so its level has
//! a history. `--last` prints the kept report instead (the window's Readiness tab opens on it), reading
//! the files only when none is kept. What couldn't be read back or kept is said on stderr and in the
//! JSON's `note`: the report is printed either way.

use crate::js;
use crate::json::{Object, Shape, array_of, count_of, parse_json, str_of, stringify};
use crate::local::{make_private, state_dir};
use crate::places::{agent_state, set};
use crate::readiness::{PILLARS, errno, printable, repository_top, score_repository};
use crate::run::{Args, err, out, sha256};
use crate::time;
use serde_json::{Value, json};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const KEEP: usize = 200;
const USAGE: &str = "usage: blockodile readiness [<folder>] [--json] [--last]";
const DAY: i64 = 24 * 60 * 60 * 1000;

const COUNT: Shape = Shape::Whole(0, u64::MAX);
const LEVEL: Shape = Shape::Whole(1, 5);

/// `more`, after how many passed and of how many.
fn rate(more: Vec<(&'static str, bool, Shape)>) -> Shape {
    let mut fields = vec![("passed", true, COUNT), ("total", true, COUNT)];
    fields.extend(more);
    Shape::Fields(fields)
}

/// A kept report. Whole numbers in their ranges: the window reads it into unsigned integers.
fn report() -> Shape {
    let text = || Shape::list(Shape::Text);
    let criterion = Shape::Fields(vec![
        ("id", true, Shape::Text),
        ("name", true, Shape::Text),
        ("level", true, LEVEL),
        ("pillar", true, Shape::OneOf(&PILLARS)),
        ("result", true, Shape::OneOf(&["passed", "failed", "n/a"])),
        ("reason", true, Shape::Text),
        ("fix", false, Shape::Text),
        ("count", false, Shape::Tuple(vec![COUNT, COUNT])),
    ]);
    let next = Shape::Fields(vec![
        ("level", true, LEVEL),
        ("name", true, Shape::Text),
        ("need", true, COUNT),
        ("criteria", true, text()),
        ("why", false, Shape::Text),
    ]);
    rate(vec![
        ("level", true, LEVEL),
        ("name", true, Shape::Text),
        ("apps", true, text()),
        (
            "levels",
            true,
            Shape::list(rate(vec![
                ("level", true, LEVEL),
                ("name", true, Shape::Text),
            ])),
        ),
        (
            "pillars",
            true,
            Shape::list(rate(vec![("pillar", true, Shape::OneOf(&PILLARS))])),
        ),
        ("criteria", true, Shape::list(criterion)),
        ("next", true, next.or_null()),
        ("repo", true, Shape::Text),
        ("at", true, Shape::Text),
    ])
}

/// What is kept of a repository.
#[derive(Default)]
struct Kept {
    /// Its last report, when this build can read it (else it is scored again).
    last: Option<Value>,
    /// Each run it can read: when, its level and its progress.
    history: Vec<Value>,
    /// What was lost. Only a file that isn't there is silently nothing: a history never starts again
    /// without a word.
    note: Option<String>,
}

fn read(file: &Path, repo: &str) -> Kept {
    let lost = |why: &str| Kept {
        note: Some(format!(
            "blockodile: the kept readiness of {repo} couldn't be read ({why}): its history starts again"
        )),
        ..Kept::default()
    };
    let text = match fs::read(file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == ErrorKind::NotFound => return Kept::default(),
        Err(e) => return lost(&errno(&e)),
    };
    let Some(kept) = parse_json(&text) else {
        return lost("not JSON");
    };
    let Some(all) = kept.get("history").and_then(Value::as_array) else {
        return lost("no history in it");
    };
    let run = rate(vec![("at", true, Shape::Text), ("level", true, LEVEL)]);
    let history: Vec<Value> = all.iter().filter_map(|r| run.read(r).ok()).collect();
    let dropped = all.len() - history.len();
    Kept {
        last: kept.get("last").and_then(|l| report().read(l).ok()),
        history,
        note: (dropped > 0).then(|| {
            format!("blockodile: {dropped} of the kept runs of {repo} couldn't be read: its history has a gap")
        }),
    }
}

fn day(run: &Value) -> String {
    js::first(str_of(run, "at"), 10)
}

fn text(last: &Value, history: &[Value], stale: bool) -> String {
    let n = |v: &Value, key: &str| count_of(v, key);
    let criteria = array_of(last, "criteria");
    let (level, passed, total) = (n(last, "level"), n(last, "passed"), n(last, "total"));
    let na = (criteria.len() as u64).saturating_sub(total);
    let mut lines = vec![
        format!(
            "Readiness of {}: Level {level}, {}",
            printable(str_of(last, "repo")),
            str_of(last, "name")
        ),
        format!(
            "{passed} of {total} criteria pass ({}%){}",
            (passed as f64 / total as f64 * 100.0).round(),
            if na > 0 {
                format!(", {na} not applicable")
            } else {
                String::new()
            }
        ),
    ];
    if stale {
        lines.push(format!(
            "This report is over 30 days old: blockodile readiness reads the files again ({})",
            day(last)
        ));
    }
    lines.extend([String::new(), "Pillars".into()]);
    for p in array_of(last, "pillars") {
        let (pillar, passed, total) = (str_of(p, "pillar"), n(p, "passed"), n(p, "total"));
        lines.push(format!("  {pillar:<30}{passed} / {total}"));
    }
    lines.push(String::new());
    let failing: Vec<&Value> = criteria
        .iter()
        .filter(|c| str_of(c, "result") == "failed")
        .collect();
    if !failing.is_empty() {
        lines.push("Failing".into());
    }
    for c in failing {
        let count: Vec<String> = array_of(c, "count").iter().map(stringify).collect();
        lines.push(format!(
            "  L{}  {} ({}): {}\n      Fix: {}",
            n(c, "level"),
            str_of(c, "name"),
            count.join(" / "),
            str_of(c, "reason"),
            str_of(c, "fix")
        ));
    }
    lines.push(String::new());
    match last.get("next").filter(|n| !n.is_null()) {
        None => lines.push("Level 5 is the top.".into()),
        Some(next) => {
            let to = format!(
                "To reach Level {}, {}",
                n(next, "level"),
                str_of(next, "name")
            );
            if let Some(why) = next.get("why").and_then(Value::as_str) {
                lines.push(format!("{to}, {why}"));
            } else {
                let need = n(next, "need");
                lines.push(format!(
                    "{to}, pass {need} more of Level {level}'s criteria, such as:"
                ));
                for id in array_of(next, "criteria") {
                    // A kept report may name a criterion this build no longer has.
                    let known = criteria.iter().find(|c| c.get("id") == Some(id));
                    let name = known.map(|c| str_of(c, "name")).or(id.as_str());
                    lines.push(format!("  {}", name.unwrap_or_default()));
                }
            }
        }
    }
    let recent: Vec<String> = history[history.len().saturating_sub(5)..]
        .iter()
        .map(|h| format!("{} L{}", day(h), n(h, "level")))
        .collect();
    lines.extend([
        String::new(),
        format!("Level over time: {}", recent.join(", ")),
        String::new(),
    ]);
    lines.join("\n")
}

/// shortcut: two runs of one repository at once each write the history they read, so one of the two runs
/// is lost from it; lock the file if the history ever has to be complete.
fn keep(file: &Path, last: &Value, history: &[Value]) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("/"));
    make_private(folder.parent().unwrap_or(folder))?;
    fs::create_dir_all(folder)?;
    let half = file.with_extension(format!("json.{}", std::process::id()));
    let text = stringify(&json!({"last": last, "history": history}));
    let kept = fs::write(&half, text).and_then(|()| fs::rename(&half, file));
    if kept.is_err() {
        let _ = fs::remove_file(&half);
    }
    kept
}

pub fn readiness(argv: &[String]) -> i32 {
    // Every line for stderr, and so for the JSON's note, goes through here: a path, the repository's
    // folder and git's last line are the repository's to choose (`printable`).
    let say = |line: &str| {
        let line = printable(line);
        err(&format!("{line}\n"));
        line
    };
    let fail = |why: &str| {
        say(why);
        1
    };
    let args = match Args::read(argv, &["--json", "--last"], None) {
        Ok(args) if args.rest.len() <= 1 => args,
        _ => return fail(USAGE),
    };
    let asked = js::resolve(&[args.rest.first().map_or(".", String::as_str)]);
    if !Path::new(&asked).exists() {
        return fail(&format!("blockodile: no folder at {asked}"));
    }
    // The repository's top, by its real path: a folder inside it, a link to it and another letter case
    // are the same repository, with one history.
    let repo = match repository_top(&asked) {
        Ok(repo) => repo,
        Err(why) => return fail(&format!("blockodile: {why}")),
    };
    let Ok(dir) = state_dir() else {
        return fail("blockodile: this user has no home");
    };
    let name = &sha256(&repo)[..16];
    let file = dir.join("readiness").join(format!("{name}.json"));
    let kept = read(&file, &repo);
    let mut notes: Vec<String> = kept.note.into_iter().collect();
    let mut history = kept.history;
    let last = match kept.last.filter(|_| args.has("--last")) {
        Some(last) => last,
        None => {
            // The installed engine's record of its runs, as autopilot.sh finds its state.
            let state = set("AUTOPILOT_STATE").map_or_else(agent_state, PathBuf::from);
            let mut last = match score_repository(&repo, &state.join("usage.jsonl")) {
                Ok(last) => last,
                Err(why) => return fail(&format!("blockodile: {why}")),
            };
            last["repo"] = repo.as_str().into();
            last["at"] = time::now().into();
            let run: Object = ["at", "level", "passed", "total"]
                .map(|key| (key.to_string(), last[key].clone()))
                .into_iter()
                .collect();
            history.push(run.into());
            history.drain(..history.len().saturating_sub(KEEP));
            if let Err(e) = keep(&file, &last, &history) {
                notes.push(format!(
                    "blockodile: this run wasn't kept ({e}): its history has a gap"
                ));
            }
            last
        }
    };
    let notes: Vec<String> = notes.iter().map(|n| say(n)).collect();
    let stale =
        time::parse(str_of(&last, "at")).is_some_and(|at| at < time::now_millis() - 30 * DAY);
    if args.has("--json") {
        let mut whole = last;
        whole["stale"] = stale.into();
        whole["history"] = history.into();
        if !notes.is_empty() {
            whole["note"] = notes.join("\n").into();
        }
        out(&(stringify(&whole) + "\n"));
    } else {
        out(&text(&last, &history, stale));
    }
    0
}

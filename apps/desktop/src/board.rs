//! The docs' task board (blockodile.dev /docs/keyboard/shortcuts: "Open the board — mod+shift+b — the
//! kanban of agent tasks"). Its cards are the tasks you write and every agent session, in Todo (a
//! task not started), In progress (its agent working or asking), Review (it stopped) and Done (you
//! said so with mod+shift+d; "it leaves Done by itself when its agent starts working again"). Start
//! opens a task's agent in a git worktree and branch of its own, and the board opens and merges its
//! PR (owner, 2026-11-01). The store is `~/.config/blockodile/tasks.json` (or `BLOCKODILE_TASKS`),
//! a file of its own as launchers.json is: `{"version": 1, "tasks": [...], "done": [pane ids]}`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::herdr::Pane;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    /// What its agent is asked first, and the card's title.
    pub title: String,
    /// Its project's folder: the repository its worktree is made from.
    pub folder: String,
    /// The launcher that runs its agent (Settings → Agents), by name.
    pub agent: String,
    /// What Start made: its session (pane and tab: herdr hands a closed session's ids out again),
    /// the branch it was cut from (its PR's base), its branch and worktree; then its PR's link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<String>,
    /// Its session was seen gone: a pane with its ids now is someone else's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

impl Task {
    /// Its session among `panes`: its pane in its tab, until it was once seen gone.
    pub fn live<'a>(&self, panes: &[&'a Pane]) -> Option<&'a Pane> {
        let pane = self.pane.as_deref().filter(|_| !self.closed)?;
        let tab = |p: &Pane| self.tab.as_deref().is_none_or(|t| t == p.tab_id);
        panes.iter().copied().find(|p| p.pane_id == pane && tab(p))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tasks {
    pub version: u32,
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// The Done marks: a started task's id, or a session's pane id while it is there.
    #[serde(default)]
    pub done: Vec<String>,
}

impl Default for Tasks {
    fn default() -> Self {
        Tasks {
            version: 1,
            tasks: Vec::new(),
            done: Vec::new(),
        }
    }
}

static OPEN: AtomicBool = AtomicBool::new(false);

/// The board is open: its chords are the window's then, a focused terminal's otherwise.
pub fn set_open(on: bool) {
    OPEN.store(on, Ordering::Relaxed);
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// `BLOCKODILE_TASKS`, else `~/.config/blockodile/tasks.json`.
pub fn path() -> PathBuf {
    match std::env::var_os("BLOCKODILE_TASKS").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".config/blockodile/tasks.json"),
    }
}

/// The tasks (none without the file), and what's wrong with the file: a broken one shows no tasks
/// meanwhile and stays as it is (the board reads it on each opening, maybe mid hand-edit), and the
/// board won't save over it.
pub fn read(path: &Path) -> (Tasks, Option<String>) {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Tasks::default(), None),
        Err(e) => e.to_string(),
        Ok(json) => match serde_json::from_str::<Tasks>(&json) {
            Ok(t) => return (t, None),
            Err(e) => format!("tasks.json isn't valid ({e})"),
        },
    };
    (Tasks::default(), Some(format!("Board: {why}")))
}

/// Writes them whole (a quit mid-write can't leave half a file).
pub fn write(path: &Path, t: &Tasks) -> Result<(), String> {
    let json = serde_json::to_string_pretty(t).expect("tasks serialize") + "\n";
    crate::layouts::write(path, &json).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Column {
    Todo,
    Progress,
    Review,
    Done,
}

pub const COLUMNS: [Column; 4] = [Column::Todo, Column::Progress, Column::Review, Column::Done];

impl Column {
    pub fn name(self) -> &'static str {
        match self {
            Column::Todo => "Todo",
            Column::Progress => "In progress",
            Column::Review => "Review",
            Column::Done => "Done",
        }
    }
}

/// A card: a task by id (not started, or its session closed), or a live session by pane.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    Task(String),
    Session(String),
}

/// The board's columns, in `COLUMNS`' order: the tasks not started, in the file's order; then each
/// session with an agent (or that a task started), in the sidebar's order, by its agent's status; a
/// started task whose session closed stays in Review, or Done once marked.
pub fn columns(t: &Tasks, panes: &[&Pane]) -> [Vec<Card>; 4] {
    let mut cols: [Vec<Card>; 4] = Default::default();
    for task in &t.tasks {
        match (&task.pane, task.live(panes)) {
            (None, _) => cols[0].push(Card::Task(task.id.clone())),
            (Some(_), None) => {
                let i = if t.done.contains(&task.id) { 3 } else { 2 };
                cols[i].push(Card::Task(task.id.clone()));
            }
            (Some(_), Some(_)) => {}
        }
    }
    for p in panes {
        let ours = owner(&t.tasks, panes, &p.pane_id);
        if p.agent.is_none() && ours.is_none() {
            continue;
        }
        let i = if matches!(p.agent_status.as_str(), "working" | "blocked") {
            1
        } else if t.done.contains(ours.map_or(&p.pane_id, |x| &x.id)) {
            3
        } else {
            2
        };
        cols[i].push(Card::Session(p.pane_id.clone()));
    }
    cols
}

/// The task whose live session is pane `pane`.
pub fn owner<'a>(tasks: &'a [Task], panes: &[&Pane], pane: &str) -> Option<&'a Task> {
    tasks
        .iter()
        .find(|x| x.live(panes).is_some_and(|p| p.pane_id == pane))
}

/// A card's Done mark: its task's id, else its session's pane; none for a task not started.
pub fn mark(t: &Tasks, panes: &[&Pane], card: &Card) -> Option<String> {
    match card {
        Card::Task(id) => (t.tasks.iter())
            .find(|x| &x.id == id && x.pane.is_some())
            .map(|x| x.id.clone()),
        Card::Session(p) => {
            Some(owner(&t.tasks, panes, p).map_or_else(|| p.clone(), |x| x.id.clone()))
        }
    }
}

/// After a read: a started task whose session is gone is closed for good (herdr hands its ids out
/// again), a session's mark goes with its session, and a card working again leaves Done (the
/// docs). True when something changed.
pub fn seen(t: &mut Tasks, panes: &[&Pane]) -> bool {
    let before = t.clone();
    for x in &mut t.tasks {
        if x.pane.is_some() && x.live(panes).is_none() {
            x.closed = true;
        }
    }
    let working = |p: &Pane| p.agent_status == "working";
    let tasks = &t.tasks;
    t.done.retain(|d| match tasks.iter().find(|x| &x.id == d) {
        Some(x) => !x.live(panes).is_some_and(working),
        None => (panes.iter())
            .find(|p| &p.pane_id == d && owner(tasks, panes, d).is_none())
            .is_some_and(|p| !working(p)),
    });
    *t != before
}

/// The card ←→↑↓ moves to from `at` (none picked: the first card). Across, it keeps its row as far
/// as the next column with cards has one, skipping empty columns.
pub fn step(cols: &[Vec<Card>; 4], at: Option<&Card>, key: &str) -> Option<Card> {
    let found = at.and_then(|a| {
        (cols.iter().enumerate()).find_map(|(c, v)| v.iter().position(|x| x == a).map(|r| (c, r)))
    });
    let Some((c, r)) = found else {
        return cols.iter().flatten().next().cloned();
    };
    let to = match key {
        "up" => Some((c, r.saturating_sub(1))),
        "down" => Some((c, (r + 1).min(cols[c].len() - 1))),
        "left" => (0..c).rev().find(|&i| !cols[i].is_empty()).map(|i| (i, r)),
        "right" => (c + 1..4).find(|&i| !cols[i].is_empty()).map(|i| (i, r)),
        _ => None,
    };
    let (c, r) = to.unwrap_or((c, r));
    cols[c].get(r.min(cols[c].len() - 1)).cloned()
}

/// A task's next id: one more than the highest `t<n>`.
pub fn next_id(t: &Tasks) -> String {
    let n = (t.tasks.iter())
        .filter_map(|x| x.id.strip_prefix('t')?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("t{}", n + 1)
}

/// A branch and folder name from a task's title: lowercase letters and digits, the rest one `-`,
/// at most 40 long; `task` when nothing is left.
pub fn slug(title: &str) -> String {
    let mut s = String::new();
    for ch in title.chars().flat_map(char::to_lowercase) {
        if s.len() >= 40 {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            s.push(ch);
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    match s.trim_end_matches('-') {
        "" => "task".into(),
        s => s.into(),
    }
}

/// `slug`, else `slug-2`, `slug-3`…: the first one not `taken`.
pub fn unique(slug: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => slug.to_string(),
            n => format!("{slug}-{n}"),
        })
        .find(|s| !taken(s))
        .expect("an unbounded range has a free name")
}

/// Where a task's worktree goes: beside its repository, in `<repo>.tasks/<slug>` (inside it, it
/// would show in the repository's own status).
pub fn worktree(root: &Path, slug: &str) -> PathBuf {
    let name = root
        .file_name()
        .map_or("repo".into(), |n| n.to_string_lossy());
    root.with_file_name(format!("{name}.tasks")).join(slug)
}

/// Start's git half: a branch `task/<slug>` from what the repository `folder` is in has checked out,
/// and its worktree (`worktree`), each name the first one free. Its branch, its folder, and the
/// branch it was cut from (none when detached): its PR goes there, so it carries nothing unmerged
/// from elsewhere.
pub fn make_worktree(
    folder: &Path,
    title: &str,
) -> Result<(String, String, Option<String>), String> {
    let root = run("git", &["rev-parse", "--show-toplevel"], folder).map_err(|_| {
        format!(
            "Start needs a git repository: {} isn't in one",
            folder.display()
        )
    })?;
    let root = PathBuf::from(root);
    let branch_taken = |s: &str| {
        let r = format!("refs/heads/task/{s}");
        run("git", &["rev-parse", "--verify", "--quiet", &r], &root).is_ok()
    };
    let slug = unique(&slug(title), |s| {
        worktree(&root, s).exists() || branch_taken(s)
    });
    let branch = format!("task/{slug}");
    let path = worktree(&root, &slug).to_string_lossy().to_string();
    let base = run("git", &["rev-parse", "--abbrev-ref", "HEAD"], &root).ok();
    run("git", &["worktree", "add", "-b", &branch, &path], &root)?;
    Ok((branch, path, base.filter(|b| b != "HEAD")))
}

/// A PR link the board opens or merges: https only, one word (anything can write tasks.json, and
/// `open` runs a file:// app).
pub fn pr_url(s: &str) -> Option<&str> {
    let s = s.trim();
    (s.starts_with("https://") && !s.contains(char::is_whitespace)).then_some(s)
}

/// Open PR: the PR gh finds for the branch `dir` has checked out (an agent may have opened it),
/// else that branch pushed and `gh pr create --fill` onto `base` (none: the repository's default).
/// Its link.
pub fn open_pr(dir: &Path, base: Option<&str>) -> Result<String, String> {
    let found = run("gh", &["pr", "view", "--json", "url", "-q", ".url"], dir);
    let out = match found.ok().filter(|u| pr_url(u).is_some()) {
        Some(url) => url,
        None => {
            // Pushed first, gh would refuse it after: an empty branch would stay on origin.
            let from = base.map_or("origin/HEAD".to_string(), |b| b.to_string());
            let ahead = run(
                "git",
                &["rev-list", "--count", &format!("{from}..HEAD")],
                dir,
            );
            if ahead.as_deref() == Ok("0") {
                return Err(format!("No commits since {from} yet: nothing for a PR"));
            }
            run("git", &["push", "-u", "origin", "HEAD"], dir)?;
            let mut args = vec!["pr", "create", "--fill"];
            args.extend(base.into_iter().flat_map(|b| ["--base", b]));
            run("gh", &args, dir)?
        }
    };
    let url = crate::cli::last_line(&out).unwrap_or(out);
    (pr_url(&url).map(String::from)).ok_or(format!("gh gave no PR link: {url}"))
}

/// What Start types in the task's terminal: its launcher's command with the task as the first
/// prompt, read from the pane's environment (`BLOCKODILE_TASK`), so no shell has to quote it (fish
/// quotes differently). Gemini CLI runs a bare prompt once and exits; `-i` keeps it open.
pub fn typed(command: &str) -> String {
    let i = match command.split_whitespace().next() {
        Some("gemini") => "-i ",
        _ => "",
    };
    format!("{command} {i}\"$BLOCKODILE_TASK\"")
}

/// `gh pr merge`'s method from `gh repo view --json mergeCommitAllowed,squashMergeAllowed,
/// rebaseMergeAllowed`: a merge commit where the repository allows one, else squash, else rebase.
pub fn merge_flag(repo: &serde_json::Value) -> Option<&'static str> {
    [
        ("mergeCommitAllowed", "--merge"),
        ("squashMergeAllowed", "--squash"),
        ("rebaseMergeAllowed", "--rebase"),
    ]
    .into_iter()
    .find(|(k, _)| repo[k] == true)
    .map(|(_, f)| f)
}

/// Runs `program` (argv, never a shell string) in `dir`: its output, else its last error line.
pub fn run(program: &str, args: &[&str], dir: &Path) -> Result<String, String> {
    run_by(program, args, dir, crate::cli::last_line)
}

/// As `run`, with its first error line: what `gh pr diff` says first is why (a diff GitHub
/// refuses), the rest how to fetch it some other way.
pub fn run_first(program: &str, args: &[&str], dir: &Path) -> Result<String, String> {
    run_by(program, args, dir, crate::cli::first_line)
}

fn run_by(
    program: &str,
    args: &[&str],
    dir: &Path,
    line: fn(&str) -> Option<String>,
) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    // The end only: `git status --porcelain` starts with a meaningful space.
    let stdout = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
    if out.status.success() {
        return Ok(stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let why =
        (line(&err).or_else(|| line(&stdout))).unwrap_or_else(|| format!("exit {}", out.status));
    Err(format!("{program} {}: {why}", args.first().unwrap_or(&"")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_run_says_its_last_error_line_or_its_first() {
        let sh = ["-c", "echo why >&2; echo hint >&2; exit 1"];
        let dir = std::env::temp_dir();
        assert_eq!(run("sh", &sh, &dir), Err("sh -c: hint".into()));
        assert_eq!(run_first("sh", &sh, &dir), Err("sh -c: why".into()));
    }

    fn pane(id: &str, status: &str, agent: Option<&str>) -> Pane {
        in_tab(id, "t", status, agent)
    }

    fn in_tab(id: &str, tab: &str, status: &str, agent: Option<&str>) -> Pane {
        serde_json::from_value(serde_json::json!({
            "pane_id": id, "workspace_id": "w", "tab_id": tab, "agent_status": status,
            "agent": agent, "display_agent": null, "label": null,
            "terminal_title_stripped": null, "cwd": null,
        }))
        .unwrap()
    }

    fn task(id: &str, pane: Option<&str>) -> Task {
        Task {
            id: id.into(),
            title: format!("do {id}"),
            folder: "/r".into(),
            agent: "Claude".into(),
            pane: pane.map(String::from),
            ..Default::default()
        }
    }

    fn ids(col: &[Card]) -> Vec<String> {
        (col.iter())
            .map(|c| match c {
                Card::Task(t) => format!("task {t}"),
                Card::Session(p) => format!("session {p}"),
            })
            .collect()
    }

    #[test]
    fn open_pr_pushes_nothing_without_commits() {
        let tmp = std::env::temp_dir().join(format!("open-pr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let git = |dir: &Path, args: &[&str]| run("git", args, dir).unwrap();
        let id = [
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.co",
            "-c",
            "commit.gpgsign=false",
        ];
        let (origin, work) = (tmp.join("origin"), tmp.join("work"));
        git(
            &tmp,
            &["init", "-q", "-b", "main", origin.to_str().unwrap()],
        );
        git(
            &origin,
            &[&id[..], &["commit", "-q", "--allow-empty", "-m", "one"]].concat(),
        );
        git(
            &tmp,
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                work.to_str().unwrap(),
            ],
        );
        git(&work, &["switch", "-q", "-c", "feat/x"]);
        let why = open_pr(&work, None).unwrap_err();
        assert!(why.contains("No commits since origin/HEAD"), "{why}");
        let pushed = git(&origin, &["branch", "--list", "feat/x"]);
        assert_eq!(pushed, "", "the empty branch wasn't pushed");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn cards_sit_in_the_column_their_agent_says() {
        let t = Tasks {
            tasks: vec![
                task("t1", None),
                task("t2", Some("p2")),
                task("t3", Some("gone")),
            ],
            done: vec!["p4".into()],
            ..Default::default()
        };
        let panes = [
            pane("p1", "working", Some("claude")),
            pane("p2", "unknown", None),
            pane("p3", "idle", Some("codex")),
            pane("p4", "done", Some("claude")),
            pane("p5", "unknown", None),
            pane("p6", "blocked", Some("claude")),
        ];
        let panes: Vec<&Pane> = panes.iter().collect();
        let cols = columns(&t, &panes);
        assert_eq!(ids(&cols[0]), ["task t1"], "not started");
        assert_eq!(
            ids(&cols[1]),
            ["session p1", "session p6"],
            "working or asking"
        );
        assert_eq!(
            ids(&cols[2]),
            ["task t3", "session p2", "session p3"],
            "stopped: a started task's agent not seen yet, or its session closed"
        );
        assert_eq!(
            ids(&cols[3]),
            ["session p4"],
            "marked done; a plain shell isn't a card"
        );
    }

    #[test]
    fn a_closed_session_marked_done_stays_done_and_working_beats_done() {
        let t = Tasks {
            tasks: vec![task("t1", Some("gone"))],
            done: vec!["t1".into(), "p1".into()],
            ..Default::default()
        };
        let panes = [pane("p1", "working", Some("claude"))];
        let cols = columns(&t, &panes.iter().collect::<Vec<_>>());
        assert_eq!(ids(&cols[3]), ["task t1"]);
        assert_eq!(ids(&cols[1]), ["session p1"]);
    }

    #[test]
    fn a_task_owns_only_its_own_session_even_when_herdr_reuses_the_ids() {
        let mut fix = task("t1", Some("p1"));
        fix.tab = Some("tab-a".into());
        let mut t = Tasks {
            tasks: vec![fix],
            done: vec!["t1".into()],
            ..Default::default()
        };
        let other_tab = [in_tab("p1", "tab-b", "idle", Some("claude"))];
        let panes: Vec<&Pane> = other_tab.iter().collect();
        assert!(
            t.tasks[0].live(&panes).is_none(),
            "same pane id, another tab"
        );
        let cols = columns(&t, &panes);
        assert_eq!(ids(&cols[3]), ["task t1"], "its card: closed, still Done");
        assert_eq!(
            ids(&cols[2]),
            ["session p1"],
            "the stranger: its own card, not Done"
        );
        assert!(seen(&mut t, &panes), "seen gone: closed");
        assert!(t.tasks[0].closed);
        assert_eq!(t.done, ["t1"], "a task's mark stays with the task");
        let same_tab = [in_tab("p1", "tab-a", "idle", Some("claude"))];
        let panes: Vec<&Pane> = same_tab.iter().collect();
        assert!(
            t.tasks[0].live(&panes).is_none(),
            "closed for good, even in its old tab"
        );
        assert!(!seen(&mut t, &panes));
    }

    #[test]
    fn a_read_takes_working_cards_out_of_done_and_drops_gone_sessions_marks() {
        let mut started = task("t1", Some("p1"));
        started.tab = Some("t".into());
        let mut t = Tasks {
            tasks: vec![started],
            done: vec!["t1".into(), "p2".into(), "p3".into(), "gone".into()],
            ..Default::default()
        };
        let panes = [
            pane("p1", "working", Some("claude")),
            pane("p2", "working", Some("claude")),
            pane("p3", "idle", Some("claude")),
        ];
        let panes: Vec<&Pane> = panes.iter().collect();
        assert!(seen(&mut t, &panes));
        assert_eq!(
            t.done,
            ["p3"],
            "working again: out; a session gone: its mark too"
        );
        assert!(!t.tasks[0].closed, "its session is there");
        assert!(!seen(&mut t, &panes), "nothing more to change");
        assert_eq!(
            mark(&t, &panes, &Card::Session("p1".into())),
            Some("t1".into())
        );
        assert_eq!(
            mark(&t, &panes, &Card::Session("p3".into())),
            Some("p3".into())
        );
        let todo = Tasks {
            tasks: vec![task("t2", None)],
            ..Default::default()
        };
        assert_eq!(
            mark(&todo, &panes, &Card::Task("t2".into())),
            None,
            "not started"
        );
    }

    #[test]
    fn arrows_walk_the_cards() {
        let s = |p: &str| Card::Session(p.into());
        let cols = [
            vec![Card::Task("t1".into())],
            vec![],
            vec![s("a"), s("b"), s("c")],
            vec![s("d")],
        ];
        assert_eq!(
            step(&cols, None, "down"),
            Some(Card::Task("t1".into())),
            "first card"
        );
        let gone = s("gone");
        assert_eq!(
            step(&cols, Some(&gone), "up"),
            Some(Card::Task("t1".into()))
        );
        assert_eq!(step(&cols, Some(&s("b")), "down"), Some(s("c")));
        assert_eq!(
            step(&cols, Some(&s("c")), "down"),
            Some(s("c")),
            "stays at the end"
        );
        assert_eq!(step(&cols, Some(&s("a")), "up"), Some(s("a")));
        assert_eq!(
            step(&cols, Some(&Card::Task("t1".into())), "right"),
            Some(s("a")),
            "skips the empty column"
        );
        assert_eq!(
            step(&cols, Some(&s("c")), "right"),
            Some(s("d")),
            "its row as far as there is one"
        );
        assert_eq!(
            step(&cols, Some(&s("d")), "right"),
            Some(s("d")),
            "no column further"
        );
        assert_eq!(
            step(&cols, Some(&s("b")), "left"),
            Some(Card::Task("t1".into()))
        );
        assert_eq!(step(&[vec![], vec![], vec![], vec![]], None, "down"), None);
    }

    #[test]
    fn names_from_titles() {
        assert_eq!(slug("Fix the login bug!"), "fix-the-login-bug");
        assert_eq!(slug("  Ünïcode  & spaces "), "n-code-spaces");
        assert_eq!(slug("!!!"), "task");
        assert_eq!(slug(&"a".repeat(80)).len(), 40);
        assert_eq!(
            slug("a b c d e f g h i j k l m n o p q r s t u v w"),
            "a-b-c-d-e-f-g-h-i-j-k-l-m-n-o-p-q-r-s-t"
        );
        assert_eq!(unique("x", |s| s == "x" || s == "x-2"), "x-3");
        assert_eq!(unique("x", |_| false), "x");
        assert_eq!(
            worktree(Path::new("/src/app"), "fix"),
            Path::new("/src/app.tasks/fix")
        );
        let t = Tasks {
            tasks: vec![task("t2", None), task("t9", None), task("other", None)],
            ..Default::default()
        };
        assert_eq!(next_id(&t), "t10");
        assert_eq!(next_id(&Tasks::default()), "t1");
    }

    #[test]
    fn start_types_the_task_from_the_environment() {
        assert_eq!(typed("claude"), r#"claude "$BLOCKODILE_TASK""#);
        assert_eq!(
            typed("codex --full-auto"),
            r#"codex --full-auto "$BLOCKODILE_TASK""#
        );
        assert_eq!(
            typed("gemini"),
            r#"gemini -i "$BLOCKODILE_TASK""#,
            "kept open"
        );
    }

    #[test]
    fn merge_takes_what_the_repository_allows() {
        let r = |m, s, b| serde_json::json!({"mergeCommitAllowed": m, "squashMergeAllowed": s, "rebaseMergeAllowed": b});
        assert_eq!(merge_flag(&r(true, true, true)), Some("--merge"));
        assert_eq!(merge_flag(&r(false, true, true)), Some("--squash"));
        assert_eq!(merge_flag(&r(false, false, true)), Some("--rebase"));
        assert_eq!(merge_flag(&r(false, false, false)), None);
    }

    #[test]
    fn the_file_round_trips_and_a_broken_one_is_said_and_kept() {
        let dir = std::env::temp_dir().join(format!("board-test-{}", std::process::id()));
        let p = dir.join("tasks.json");
        assert_eq!(read(&p), (Tasks::default(), None), "no file yet");
        let t = Tasks {
            tasks: vec![task("t1", Some("p1"))],
            done: vec!["p1".into()],
            ..Default::default()
        };
        write(&p, &t).unwrap();
        assert_eq!(read(&p), (t, None));
        std::fs::write(&p, "{").unwrap();
        let (got, why) = read(&p);
        assert_eq!(got, Tasks::default());
        assert!(why.unwrap().starts_with("Board: tasks.json isn't valid"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{", "left as it is");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn start_makes_a_branch_and_worktree_of_its_own() {
        let dir = std::env::temp_dir().join(format!("board-git-{}", std::process::id()));
        let repo = dir.join("app");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        let git = |args: &[&str]| run("git", args, &repo).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.co",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "first",
        ]);
        // From a subfolder too: the worktree is the repository's.
        let (b1, p1, base) = make_worktree(&repo.join("src"), "Fix login").unwrap();
        assert_eq!(b1, "task/fix-login");
        assert_eq!(
            base.as_deref(),
            Some("main"),
            "what the repository had checked out"
        );
        assert!(p1.ends_with("app.tasks/fix-login"), "{p1}");
        assert_eq!(
            run("git", &["branch", "--show-current"], Path::new(&p1)),
            Ok(b1)
        );
        let (b2, p2, _) = make_worktree(&repo, "Fix login").unwrap();
        assert_eq!(b2, "task/fix-login-2", "the same title again");
        assert!(p2.ends_with("app.tasks/fix-login-2"), "{p2}");
        let none = make_worktree(&dir, "x").unwrap_err();
        assert!(none.starts_with("Start needs a git repository"), "{none}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_an_https_link_is_a_pr() {
        assert_eq!(
            pr_url(" https://github.com/o/r/pull/1\n"),
            Some("https://github.com/o/r/pull/1")
        );
        assert_eq!(pr_url("file:///tmp/x.command"), None);
        assert_eq!(pr_url("--admin"), None);
        assert_eq!(pr_url("https://a b"), None);
    }

    #[test]
    fn run_says_why_it_failed() {
        let here = Path::new(".");
        assert_eq!(run("sh", &["-c", "echo ok"], here), Ok("ok".into()));
        assert_eq!(
            run("sh", &["-c", "echo bad >&2; exit 3"], here),
            Err("sh -c: bad".into())
        );
        assert!(
            run("no-such-program-here", &[], here)
                .unwrap_err()
                .starts_with("no-such-program-here:")
        );
    }
}

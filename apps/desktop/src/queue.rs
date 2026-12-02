//! The TODO queue (#76; ThinkRail's TODO list, the owner's 2026-11-02): tasks queued for a
//! session's agent and sent one at a time, each when the agent is ready again. Queues are kept by
//! herdr's `terminal_id`, which herdr never hands out again (pane ids it does), so a task only ever
//! reaches the terminal it was queued for. `queue.json` beside Autopilot's state for its herdr
//! session, as `layouts.json` (terminal ids are that session's):
//! `{"version": 1, "queues": {"<terminal_id>": ["task", …]}}`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::herdr::Pane;

/// How long a sent task may go unseen (its agent never shown working) before the next may go.
pub const WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Queues {
    pub version: u32,
    #[serde(default)]
    pub queues: BTreeMap<String, Vec<String>>,
}

impl Default for Queues {
    fn default() -> Self {
        Queues {
            version: 1,
            queues: BTreeMap::new(),
        }
    }
}

/// `queue.json` in Autopilot's state dir `state`.
pub fn path(state: &Path) -> PathBuf {
    state.join("queue.json")
}

/// The queues (none without the file), and what's wrong with the file: a broken one stays as it is
/// and isn't saved over (said instead).
pub fn read(path: &Path) -> (Queues, Option<String>) {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Queues::default(), None),
        Err(e) => e.to_string(),
        Ok(json) => match serde_json::from_str::<Queues>(&json) {
            Ok(q) => return (q, None),
            Err(e) => format!("queue.json isn't valid ({e})"),
        },
    };
    (Queues::default(), Some(format!("TODO list: {why}")))
}

pub fn write(path: &Path, q: &Queues) -> Result<(), String> {
    let json = serde_json::to_string_pretty(q).expect("queues serialize") + "\n";
    crate::layouts::write(path, &json).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

/// Forgets the queues of terminals no longer there (their agents went with them); true when one
/// went. Not on a snapshot that names no terminal at all (a herdr without `terminal_id`).
pub fn prune(q: &mut Queues, panes: &[&Pane]) -> bool {
    if panes.iter().all(|p| p.terminal_id.is_none()) {
        return false;
    }
    let before = q.queues.len();
    q.queues.retain(|t, tasks| {
        !tasks.is_empty()
            && panes
                .iter()
                .any(|p| p.terminal_id.as_deref() == Some(t.as_str()))
    });
    q.queues.len() < before
}

/// Forgets the sends whose agent has been seen working since (it took them), or that waited past
/// `WAIT` (it never did: the next may go).
pub fn settle(waiting: &mut HashMap<String, Instant>, panes: &[&Pane], now: Instant) {
    let working = |t: &str| {
        (panes.iter()).any(|p| {
            p.terminal_id.as_deref() == Some(t)
                && matches!(p.agent_status.as_str(), "working" | "blocked")
        })
    };
    waiting.retain(|t, sent| !working(t) && now.duration_since(*sent) < WAIT);
}

/// Takes terminal `term`'s first task off, if it is still `task` (true): the one sent.
pub fn take(q: &mut Queues, term: &str, task: &str) -> bool {
    let first = q
        .queues
        .get_mut(term)
        .filter(|v| v.first().is_some_and(|t| t == task));
    first.map(|v| v.remove(0)).is_some()
}

/// Moves terminal `term`'s task at `at` one place up, if it is still `task` there.
pub fn raise(q: &mut Queues, term: &str, at: usize, task: &str) {
    if let Some(v) = q
        .queues
        .get_mut(term)
        .filter(|v| at > 0 && v.get(at).is_some_and(|t| t == task))
    {
        v.swap(at - 1, at);
    }
}

/// Removes terminal `term`'s task at `at`, if it is still `task` there.
pub fn remove(q: &mut Queues, term: &str, at: usize, task: &str) {
    if let Some(v) = q
        .queues
        .get_mut(term)
        .filter(|v| v.get(at).is_some_and(|t| t == task))
    {
        v.remove(at);
    }
}

/// The tasks to send now: each terminal's first, where its agent is ready (`idle` or `done`) and
/// no task sent to it is still unseen. As (terminal, pane, task).
pub fn due(
    q: &Queues,
    panes: &[&Pane],
    waiting: &HashMap<String, Instant>,
) -> Vec<(String, String, String)> {
    (panes.iter())
        .filter(|p| p.agent.is_some() && matches!(p.agent_status.as_str(), "idle" | "done"))
        .filter_map(|p| {
            let t = p.terminal_id.as_deref()?;
            let first = q.queues.get(t)?.first()?;
            (!waiting.contains_key(t)).then(|| (t.into(), p.pane_id.clone(), first.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(id: &str, term: &str, status: &str, agent: Option<&str>) -> Pane {
        serde_json::from_value(serde_json::json!({
            "pane_id": id, "workspace_id": "w", "tab_id": "t", "agent_status": status,
            "agent": agent, "display_agent": null, "label": null,
            "terminal_title_stripped": null, "cwd": null, "terminal_id": term,
        }))
        .unwrap()
    }

    fn queues(of: &[(&str, &[&str])]) -> Queues {
        Queues {
            queues: (of.iter())
                .map(|(t, tasks)| (t.to_string(), tasks.iter().map(|s| s.to_string()).collect()))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_ready_agent_gets_its_terminals_first_task_once() {
        let q = queues(&[
            ("term_a", &["one", "two"]),
            ("term_b", &["b1"]),
            ("term_c", &["c1"]),
        ]);
        let panes = [
            pane("p1", "term_a", "idle", Some("claude")),
            pane("p2", "term_b", "working", Some("claude")),
            pane("p3", "term_c", "done", None),
        ];
        let panes: Vec<&Pane> = panes.iter().collect();
        let mut waiting = HashMap::new();
        let due = due(&q, &panes, &waiting);
        assert_eq!(
            due,
            [("term_a".into(), "p1".into(), "one".into())],
            "b works; c has no agent"
        );
        waiting.insert("term_a".to_string(), Instant::now());
        assert!(
            super::due(&q, &panes, &waiting).is_empty(),
            "sent, not yet seen working"
        );
    }

    #[test]
    fn a_send_settles_once_its_agent_works_or_after_the_wait() {
        let t0 = Instant::now();
        let mut waiting = HashMap::from([("term_a".to_string(), t0), ("term_b".to_string(), t0)]);
        let idle = [
            pane("p1", "term_a", "idle", Some("claude")),
            pane("p2", "term_b", "working", Some("claude")),
        ];
        let panes: Vec<&Pane> = idle.iter().collect();
        settle(&mut waiting, &panes, t0 + Duration::from_secs(1));
        assert_eq!(waiting.keys().collect::<Vec<_>>(), ["term_a"], "b took it");
        settle(&mut waiting, &panes, t0 + WAIT);
        assert!(waiting.is_empty(), "a never started it: the next may go");
    }

    #[test]
    fn a_reused_pane_id_never_gets_another_terminals_tasks() {
        let mut q = queues(&[("term_old", &["fix it"]), ("term_new", &[])]);
        let panes = [pane("p1", "term_new", "idle", Some("claude"))];
        let panes: Vec<&Pane> = panes.iter().collect();
        assert!(
            due(&q, &panes, &HashMap::new()).is_empty(),
            "same pane id, another terminal"
        );
        assert!(prune(&mut q, &panes));
        assert!(
            q.queues.is_empty(),
            "a gone terminal's queue and an empty one go"
        );
    }

    #[test]
    fn a_send_takes_only_the_task_it_names() {
        let mut q = queues(&[("t", &["one", "two"])]);
        assert!(
            !take(&mut q, "t", "two"),
            "not first: another took it meanwhile"
        );
        assert!(take(&mut q, "t", "one"));
        assert_eq!(q.queues["t"], ["two"]);
        assert!(!take(&mut q, "none", "x"));
        let mut bare = pane("p1", "x", "idle", Some("claude"));
        bare.terminal_id = None;
        assert!(
            !prune(&mut q, &[&bare]),
            "a herdr without terminal ids prunes nothing"
        );
        assert_eq!(q.queues["t"], ["two"]);
    }

    #[test]
    fn a_click_acts_only_on_the_task_it_was_drawn_with() {
        let mut q = queues(&[("t", &["b", "c"])]);
        remove(&mut q, "t", 1, "b");
        assert_eq!(
            q.queues["t"],
            ["b", "c"],
            "drawn as [a, b, c]: b moved up meanwhile"
        );
        raise(&mut q, "t", 1, "c");
        assert_eq!(q.queues["t"], ["c", "b"]);
        remove(&mut q, "t", 1, "b");
        assert_eq!(q.queues["t"], ["c"]);
        raise(&mut q, "t", 0, "c");
        assert_eq!(q.queues["t"], ["c"], "the first can't go higher");
    }

    #[test]
    fn the_file_round_trips_and_a_broken_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("queue-test-{}", std::process::id()));
        let p = path(&dir);
        assert_eq!(read(&p), (Queues::default(), None));
        let q = queues(&[("term_a", &["one"])]);
        write(&p, &q).unwrap();
        assert_eq!(read(&p), (q, None));
        std::fs::write(&p, "{").unwrap();
        assert!(
            read(&p)
                .1
                .unwrap()
                .starts_with("TODO list: queue.json isn't valid")
        );
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

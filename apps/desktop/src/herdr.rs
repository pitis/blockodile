//! Herdr's side: the session snapshot (workspaces and panes) and the `terminal session control` stream.
//! Field names come from `herdr api schema --json` (protocol 22) and were checked against herdr 0.9.5.

use std::collections::{HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::Mark;

/// The label of the tabs the window opens for its grid's shell blocks, so one left by an earlier window
/// is recognisable (it shows in the sidebar like any session).
pub const BLOCK_TAB: &str = "block";

/// Where autopilot.sh opens its runs: a tab per run, named after its item id (and short-lived `ctl` tabs).
pub const AUTOPILOT_WORKSPACE: &str = "Autopilot";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Snapshot {
    pub workspaces: Vec<Workspace>,
    pub tabs: Vec<Tab>,
    pub panes: Vec<Pane>,
    /// Where herdr's own focus is: a finish in this tab reads `idle` (seen), not `done`.
    #[serde(default)]
    pub focused_tab_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Workspace {
    pub workspace_id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Tab {
    pub tab_id: String,
    pub workspace_id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pane {
    pub pane_id: String,
    pub workspace_id: String,
    pub tab_id: String,
    /// idle, working, blocked, done or unknown (a plain shell is unknown).
    pub agent_status: String,
    pub agent: Option<String>,
    pub display_agent: Option<String>,
    pub label: Option<String>,
    pub terminal_title_stripped: Option<String>,
    /// Its shell's current folder (it follows a `cd`); a module starts in its session's.
    pub cwd: Option<String>,
    /// The agent's own session, as herdr's integration for it reported (Claude Code: its id).
    #[serde(default)]
    pub agent_session: Option<AgentSession>,
    /// Its terminal: herdr never hands one out again (pane ids it does).
    #[serde(default)]
    pub terminal_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentSession {
    pub agent: String,
    /// `id` for Claude Code.
    pub kind: String,
    pub value: String,
}

/// A herdr error: its `code` when the answer was an error response, and the message to show.
#[derive(Debug)]
pub struct Error {
    pub code: Option<String>,
    pub message: String,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Error {
            code: None,
            message: message.into(),
        }
    }

    /// The session has no server yet. The code is what 0.9.5 sends; the wording covers an answer without one.
    pub fn server_not_running(&self) -> bool {
        self.code.as_deref() == Some("server_not_running")
            || self.message.starts_with("no herdr server is running")
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<Error> for String {
    fn from(e: Error) -> String {
        e.message
    }
}

/// A herdr command's `result`, or its error. Herdr prints a response on stdout, an error response
/// on stderr (exit 1), plain text on stderr when it can't answer at all, and nothing when `pane run`
/// worked.
pub fn response(ok: bool, stdout: &[u8], stderr: &[u8]) -> Result<Value, Error> {
    if ok && stdout.trim_ascii().is_empty() && stderr.trim_ascii().is_empty() {
        return Ok(Value::Null);
    }
    let parse = |b: &[u8]| serde_json::from_slice::<Value>(b).ok();
    let Some(v) = parse(stdout).or_else(|| parse(stderr)) else {
        let err = String::from_utf8_lossy(stderr);
        return Err(Error::new(
            crate::cli::first_line(&err).unwrap_or_else(|| "herdr gave no answer".into()),
        ));
    };
    match (v.get("result"), v["error"]["message"].as_str()) {
        (Some(r), _) => Ok(r.clone()),
        (None, Some(m)) => Err(Error {
            code: v["error"]["code"].as_str().map(String::from),
            message: m.to_string(),
        }),
        (None, None) => Ok(v),
    }
}

/// Where a session goes in the sidebar (`Snapshot::session_move`, `session_drop`).
#[derive(Debug, PartialEq)]
pub enum SessionMove {
    /// herdr's `tab.move` within its project: the tab and its insert index.
    Tab(String, usize),
    /// Into another project: `pane.move` makes it a new tab there, last, then `tab.move` puts it at
    /// this index (counted before the new tab, which is last, so before the tab there now).
    Project(String, Option<usize>),
    /// It shares its herdr tab with another pane (a split made in herdr): `tab.move` would take
    /// both, so it isn't moved.
    SharesTab,
}

/// What a sidebar drag is dropped on: a session's row or a project's header.
#[derive(Clone, Copy, Debug)]
pub enum Onto<'a> {
    Session(&'a str),
    Project(&'a str),
}

/// Whether `pane.process_info`'s answer has the pane's shell in front, no program of its own running:
/// herdr names the shell's pid as the foreground group at a prompt, the program's while it runs (tried
/// on a scratch session). Unknown is no.
pub fn shell_in_front(info: &Value) -> bool {
    let i = &info["process_info"];
    (i["shell_pid"].as_u64()).is_some_and(|s| i["foreground_process_group_id"].as_u64() == Some(s))
}

/// The `result` of `herdr api snapshot`.
pub fn parse_snapshot(result: &Value) -> Result<Snapshot, Error> {
    Snapshot::deserialize(&result["snapshot"])
        .map_err(|e| Error::new(format!("herdr snapshot: {e}")))
}

impl Pane {
    pub fn name(&self) -> String {
        [&self.label, &self.display_agent, &self.agent]
            .into_iter()
            .flatten()
            .find(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "shell".into())
    }

    /// What the terminal says it is showing (user@host:dir for a shell), else the pane id.
    pub fn detail(&self) -> String {
        self.terminal_title_stripped
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.pane_id.clone())
    }

    pub fn mark(&self) -> Mark {
        match self.agent_status.as_str() {
            "working" => Mark::Working,
            "blocked" => Mark::Waiting,
            "done" => Mark::Done,
            _ => Mark::Idle,
        }
    }
}

/// The panes whose agent finished while the window showed another, kept until shown or busy again:
/// the docs' blue dot ("it answered while you were on another terminal"). herdr reads such a finish
/// `done`, but `idle` in the tab its focus is on (the last one clicked, `mark_seen`), seen to it
/// though the window may show something else since. `before` is each pane's status at the last
/// read: on the first read nothing is known, so nothing is marked.
pub fn answered(
    unseen: &HashSet<String>,
    before: &HashMap<String, String>,
    now: &[Pane],
    focused_tab: Option<&str>,
    shown: Option<&str>,
) -> HashSet<String> {
    (now.iter())
        .filter(|p| shown != Some(p.pane_id.as_str()))
        .filter(|p| {
            let was = before.get(&p.pane_id).map(String::as_str);
            let went_done = p.agent_status == "done" && was.is_some_and(|s| s != "done");
            let busy = matches!(was, Some("working" | "blocked"));
            let went_idle_focused =
                p.agent_status == "idle" && busy && focused_tab == Some(p.tab_id.as_str());
            let finished = matches!(p.agent_status.as_str(), "done" | "idle");
            went_done || went_idle_focused || (finished && unseen.contains(&p.pane_id))
        })
        .map(|p| p.pane_id.clone())
        .collect()
}

impl Snapshot {
    /// Project workspaces with their panes, in Herdr's order, without the tabs in `hidden` (the grid's
    /// shell blocks); the Autopilot workspace shows as Autopilot items.
    pub fn projects(&self, hidden: &[&str]) -> Vec<(&Workspace, Vec<&Pane>)> {
        self.workspaces
            .iter()
            .filter(|w| w.label != AUTOPILOT_WORKSPACE)
            .map(|w| {
                (
                    w,
                    self.panes
                        .iter()
                        .filter(|p| {
                            p.workspace_id == w.workspace_id && !hidden.contains(&p.tab_id.as_str())
                        })
                        .collect(),
                )
            })
            .collect()
    }

    /// Where the session `pane` goes one place up or down the sidebar, the `hidden` tabs (the grids'
    /// shells) stepped over: within its project with `tab.move`, whose index herdr counts within the
    /// project and before the tab is taken out, so one down is the next one's index + 1 (tried on a
    /// scratch herdr 0.9.5 session); at the project's top or bottom, into the next project (the docs).
    /// None at the sidebar's top or bottom.
    pub fn session_move(&self, pane: &str, up: bool, hidden: &[&str]) -> Option<SessionMove> {
        let p = self.panes.iter().find(|p| p.pane_id == pane)?;
        if self.shares_tab(p) {
            return Some(SessionMove::SharesTab);
        }
        let tabs: Vec<&str> = (self.tabs.iter())
            .filter(|t| t.workspace_id == p.workspace_id)
            .map(|t| t.tab_id.as_str())
            .collect();
        let at = tabs.iter().position(|t| *t == p.tab_id)?;
        let shown = |i: &usize| !hidden.contains(&tabs[*i]);
        let to = if up {
            (0..at).rev().find(shown)
        } else {
            (at + 1..tabs.len()).find(shown).map(|k| k + 1)
        };
        Some(match to {
            Some(to) => SessionMove::Tab(p.tab_id.clone(), to),
            None => {
                // Going down it lands at the next project's top, going up at the bottom of the one above.
                let k = self.neighbour_project(&p.workspace_id, up, hidden)?;
                SessionMove::Project(self.workspaces[k].workspace_id.clone(), (!up).then_some(0))
            }
        })
    }

    /// Where dropping session `pane` puts it (the docs: "drag in the sidebar"): onto a session, in its
    /// place, as a list's drag does (after it when it was above in the same project, else before it);
    /// onto a project's header, last in that project. None where it already is.
    pub fn session_drop(&self, pane: &str, onto: Onto) -> Option<SessionMove> {
        // Onto itself (a click that slipped past the drag threshold): nothing, split or not.
        if matches!(onto, Onto::Session(t) if t == pane) {
            return None;
        }
        let p = self.panes.iter().find(|x| x.pane_id == pane)?;
        if self.shares_tab(p) {
            return Some(SessionMove::SharesTab);
        }
        let tabs = |ws: &str| -> Vec<&str> {
            (self.tabs.iter())
                .filter(|t| t.workspace_id == ws)
                .map(|t| t.tab_id.as_str())
                .collect()
        };
        let (ws, at) = match onto {
            Onto::Session(t) => {
                let t = self.panes.iter().find(|x| x.pane_id == t)?;
                let at = tabs(&t.workspace_id).iter().position(|x| *x == t.tab_id)?;
                (t.workspace_id.as_str(), Some(at))
            }
            Onto::Project(w) => (w, None),
        };
        if ws != p.workspace_id {
            return Some(SessionMove::Project(ws.to_string(), at));
        }
        let own = tabs(ws);
        let from = own.iter().position(|x| *x == p.tab_id)?;
        let to = match at {
            Some(at) if at > from => at + 1,
            Some(at) => at,
            None => own.len(),
        };
        // Before itself or before the tab after it: where it is.
        (to != from && to != from + 1).then(|| SessionMove::Tab(p.tab_id.clone(), to))
    }

    /// Where dropping project `ws` on project `onto`'s header puts it: in its place, as
    /// `session_drop`'s; the insert index for `workspace.move`.
    pub fn project_drop(&self, ws: &str, onto: &str) -> Option<usize> {
        let at = |w: &str| self.workspaces.iter().position(|x| x.workspace_id == w);
        let (from, to) = (at(ws)?, at(onto)?);
        (from != to).then_some(if to > from { to + 1 } else { to })
    }

    /// Another pane is in `p`'s tab (a split made in herdr): `tab.move` would take both.
    fn shares_tab(&self, p: &Pane) -> bool {
        (self.panes.iter()).any(|x| x.tab_id == p.tab_id && x.pane_id != p.pane_id)
    }

    /// Where `workspace.move` puts a project one place up or down the sidebar, counted as
    /// `session_move`'s. None at the top or bottom.
    pub fn workspace_move(&self, workspace: &str, up: bool, hidden: &[&str]) -> Option<usize> {
        let k = self.neighbour_project(workspace, up, hidden)?;
        Some(if up { k } else { k + 1 })
    }

    /// The index of the project above or below `workspace` in the sidebar: Autopilot's workspace and
    /// one with only `hidden` tabs have no session's row there.
    fn neighbour_project(&self, workspace: &str, up: bool, hidden: &[&str]) -> Option<usize> {
        let ws = &self.workspaces;
        let at = ws.iter().position(|w| w.workspace_id == workspace)?;
        let row = |i: &usize| {
            ws[*i].label != AUTOPILOT_WORKSPACE
                && (self.panes.iter()).any(|p| {
                    p.workspace_id == ws[*i].workspace_id && !hidden.contains(&p.tab_id.as_str())
                })
        };
        if up {
            (0..at).rev().find(row)
        } else {
            (at + 1..ws.len()).find(row)
        }
    }

    /// Agents waiting on an approval, a question or a decision, outside the tabs in `hidden` (Open would
    /// point the terminal block at a grid shell's pane, and two streams would take it from each other).
    pub fn blocked(&self, hidden: &[&str]) -> Vec<&Pane> {
        self.projects(hidden)
            .into_iter()
            .flat_map(|(_, panes)| panes)
            .filter(|p| p.agent_status == "blocked")
            .collect()
    }

    /// Whether Herdr lists a shell's tab under another label, or its pane in another tab: its ids
    /// were handed out again (Herdr reuses a closed workspace's after a restart, and a session made
    /// anew starts over), so they are someone else's now. One not listed may just be newer than this
    /// snapshot.
    pub fn foreign(&self, pane: &str, tab: &str) -> bool {
        self.tabs
            .iter()
            .any(|t| t.tab_id == tab && t.label != BLOCK_TAB)
            || self
                .panes
                .iter()
                .any(|p| p.pane_id == pane && p.tab_id != tab)
    }

    /// Whether Herdr lists `pane` in `tab`, a block's shell: the very shell a grid named, safe to
    /// close for it. (Not `!foreign`: one not listed at all isn't known to be it.)
    pub fn own_shell(&self, pane: &str, tab: &str) -> bool {
        (self.tabs.iter()).any(|t| t.tab_id == tab && t.label == BLOCK_TAB)
            && (self.panes.iter()).any(|p| p.pane_id == pane && p.tab_id == tab)
    }

    /// The tabs of every workspace labelled Autopilot as (item id, tab id, its first pane id), so a
    /// second such workspace can't hide a run's tab.
    pub fn autopilot_panes(&self) -> Vec<(&str, &str, &str)> {
        let autopilot = |w: &str| {
            self.workspaces
                .iter()
                .any(|x| x.workspace_id == w && x.label == AUTOPILOT_WORKSPACE)
        };
        self.tabs
            .iter()
            .filter(|t| autopilot(&t.workspace_id))
            .filter_map(|t| {
                let pane = self.panes.iter().find(|p| p.tab_id == t.tab_id)?;
                Some((t.label.as_str(), t.tab_id.as_str(), pane.pane_id.as_str()))
            })
            .collect()
    }
}

/// One NDJSON record printed by `herdr terminal session control|observe`.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum Record {
    /// ANSI bytes that redraw the pane (all of it when `full`) at `width` × `height`.
    #[serde(rename = "terminal.frame")]
    Frame {
        width: u16,
        height: u16,
        bytes: String,
    },
    #[serde(rename = "terminal.closed")]
    Closed { reason: Option<String> },
}

/// A stream line: `None` for a record type this build doesn't know (skipped), an error for a line
/// that isn't JSON or a known record that doesn't parse (the stream is then treated as broken).
pub fn parse_record(line: &str) -> Result<Option<Record>, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| format!("unreadable record: {e}"))?;
    match v["type"].as_str() {
        Some(t @ ("terminal.frame" | "terminal.closed")) => Record::deserialize(&v)
            .map(Some)
            .map_err(|e| format!("bad {t} record: {e}")),
        _ => Ok(None),
    }
}

pub fn decode(bytes: &str) -> Result<Vec<u8>, String> {
    B64.decode(bytes).map_err(|e| e.to_string())
}

/// The lines written to `terminal session control`'s stdin.
pub fn input_line(bytes: &[u8]) -> String {
    json!({"type": "terminal.input", "bytes": B64.encode(bytes)}).to_string()
}

pub fn resize_line(cols: u16, rows: u16) -> String {
    json!({"type": "terminal.resize", "cols": cols, "rows": rows}).to_string()
}

pub fn scroll_line(up: bool, lines: u32) -> String {
    json!({"type": "terminal.scroll", "direction": if up { "up" } else { "down" }, "lines": lines})
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> Snapshot {
        let v: Value = serde_json::from_str(include_str!("../demo/herdr-snapshot.json")).unwrap();
        parse_snapshot(&v["result"]).expect("the demo's herdr snapshot parses")
    }

    #[test]
    fn reads_responses_and_errors() {
        let ok =
            br#"{"id":"cli:workspace:list","result":{"type":"workspace_list","workspaces":[]}}"#;
        assert_eq!(response(true, ok, b"").unwrap()["type"], "workspace_list");
        // `pane run` answers nothing at all when it worked.
        assert_eq!(response(true, b"", b"").unwrap(), Value::Null);
        // herdr 0.9.5 with no server for the session: the error response on stderr, exit 1.
        let down = br#"{"id":"cli:api:snapshot","error":{"code":"server_not_running","message":"no herdr server is running at /x/herdr.sock; run `herdr session attach x` to start or attach it"}}"#;
        let err = response(false, b"", down).unwrap_err();
        assert_eq!(err.code.as_deref(), Some("server_not_running"));
        assert!(err.server_not_running());
        assert!(err.message.starts_with("no herdr server is running"));
        let worded = br#"{"error":{"message":"no herdr server is running at /x"}}"#;
        assert!(
            response(false, b"", worded)
                .unwrap_err()
                .server_not_running(),
            "no code: the wording"
        );
        let other = br#"{"error":{"code":"not_found","message":"pane not found"}}"#;
        assert!(
            !response(false, b"", other)
                .unwrap_err()
                .server_not_running()
        );
        assert_eq!(
            response(false, b"", b"error: unexpected argument\n")
                .unwrap_err()
                .to_string(),
            "error: unexpected argument"
        );
        assert_eq!(
            response(false, b"", b"").unwrap_err().to_string(),
            "herdr gave no answer"
        );
    }

    #[test]
    fn parses_a_session_snapshot() {
        let s = demo();
        let projects = s.projects(&[]);
        assert_eq!(
            projects.len(),
            1,
            "the Autopilot workspace is not a project"
        );
        let (w, panes) = &projects[0];
        assert_eq!(w.label, "blockodile");
        assert_eq!(panes.len(), 3);
        assert_eq!(
            s.autopilot_panes().iter().map(|p| p.0).collect::<Vec<_>>(),
            ["BLK-142"]
        );
    }

    #[test]
    fn a_grid_shell_is_not_a_session_but_a_leftover_one_is() {
        let mut s = demo();
        let mut pane = s.projects(&[])[0].1[0].clone();
        (pane.pane_id, pane.tab_id) = ("w9:p1".into(), "w9:t1".into());
        s.tabs.push(Tab {
            tab_id: "w9:t1".into(),
            workspace_id: pane.workspace_id.clone(),
            label: BLOCK_TAB.into(),
        });
        s.panes.push(pane);
        assert_eq!(s.projects(&["w9:t1"])[0].1.len(), 3);
        assert_eq!(
            s.projects(&[])[0].1.len(),
            4,
            "a block tab no grid holds can be found and closed"
        );
    }

    #[test]
    fn a_shell_whose_ids_were_handed_out_again_is_someone_elses() {
        let mut s = demo();
        let mut pane = s.projects(&[])[0].1[0].clone();
        (pane.pane_id, pane.tab_id) = ("w9:p1".into(), "w9:t1".into());
        assert!(
            !s.foreign("w9:p1", "w9:t1"),
            "not listed: maybe just opened"
        );
        assert!(!s.own_shell("w9:p1", "w9:t1"), "nor known to be it");
        s.tabs.push(Tab {
            tab_id: "w9:t1".into(),
            workspace_id: pane.workspace_id.clone(),
            label: BLOCK_TAB.into(),
        });
        s.panes.push(pane);
        assert!(!s.foreign("w9:p1", "w9:t1"));
        assert!(s.own_shell("w9:p1", "w9:t1"));
        assert!(s.foreign("w9:p1", "w9:t2"), "its pane is in another tab");
        assert!(!s.own_shell("w9:p1", "w9:t2") && !s.own_shell("w9:p2", "w9:t1"));
        s.tabs.last_mut().unwrap().label = "1".into();
        assert!(s.foreign("w9:p1", "w9:t1"), "its tab is no shell");
        assert!(!s.own_shell("w9:p1", "w9:t1"));
    }

    #[test]
    fn autopilot_tabs_come_from_every_autopilot_workspace() {
        let ws = |id: &str, label: &str| Workspace {
            workspace_id: id.into(),
            label: label.into(),
        };
        let tab = |id: &str, w: &str, label: &str| Tab {
            tab_id: id.into(),
            workspace_id: w.into(),
            label: label.into(),
        };
        let pane = |id: &str, tab: &str| Pane {
            pane_id: id.into(),
            workspace_id: id[..2].into(),
            tab_id: tab.into(),
            agent_status: "unknown".into(),
            agent: None,
            display_agent: None,
            label: None,
            terminal_title_stripped: None,
            cwd: None,
            agent_session: None,
            terminal_id: None,
        };
        let s = Snapshot {
            workspaces: vec![
                ws("w1", "api"),
                ws("w2", "Autopilot"),
                ws("w3", "Autopilot"),
            ],
            tabs: vec![
                tab("w1:t1", "w1", "BLK-9"),
                tab("w2:t1", "w2", "BLK-1"),
                tab("w3:t1", "w3", "BLK-2"),
                tab("w3:t2", "w3", "BLK-1"),
                tab("w3:t3", "w3", "1"),
            ],
            panes: vec![
                pane("w1:p1", "w1:t1"),
                pane("w2:p1", "w2:t1"),
                pane("w3:p1", "w3:t1"),
                pane("w3:p2", "w3:t2"),
                pane("w3:p3", "w3:t3"),
            ],
            focused_tab_id: None,
        };
        let ids: Vec<&str> = s.autopilot_panes().iter().map(|p| p.0).collect();
        assert_eq!(
            ids,
            ["BLK-1", "BLK-2", "BLK-1", "1"],
            "a second workspace can't hide a tab"
        );
    }

    #[test]
    fn an_agent_that_finished_while_another_was_shown_stays_marked_until_shown() {
        let pane = |id: &str, status: &str| Pane {
            pane_id: id.into(),
            workspace_id: "w1".into(),
            tab_id: "w1:t1".into(),
            agent_status: status.into(),
            agent: Some("claude".into()),
            display_agent: None,
            label: None,
            terminal_title_stripped: None,
            cwd: None,
            agent_session: None,
            terminal_id: None,
        };
        let status = |ps: &[Pane]| -> HashMap<String, String> {
            ps.iter()
                .map(|p| (p.pane_id.clone(), p.agent_status.clone()))
                .collect()
        };
        let first = [
            pane("a", "done"),
            pane("b", "working"),
            pane("c", "working"),
        ];
        let none = answered(&HashSet::new(), &HashMap::new(), &first, None, Some("b"));
        assert!(none.is_empty(), "the first read can't tell what was seen");
        let now = [pane("a", "done"), pane("b", "done"), pane("c", "done")];
        let seen = answered(&none, &status(&first), &now, None, Some("b"));
        assert_eq!(
            seen,
            HashSet::from(["c".to_string()]),
            "b finished on screen, a was done already"
        );
        let later = answered(&seen, &status(&now), &now, None, Some("b"));
        assert_eq!(later, seen, "it stays while done");
        assert!(
            answered(&seen, &status(&now), &now, None, Some("c")).is_empty(),
            "shown: seen"
        );
        let again = [pane("a", "done"), pane("b", "done"), pane("c", "working")];
        assert!(
            answered(&seen, &status(&now), &again, None, Some("b")).is_empty(),
            "working again"
        );
        // herdr's focus stays on the last tab clicked: a pane there reads `idle` when it finishes,
        // seen to herdr, though the window shows something else.
        let busy = [pane("a", "working")];
        let quiet = [pane("a", "idle")];
        let blue = answered(&HashSet::new(), &status(&busy), &quiet, Some("w1:t1"), None);
        assert_eq!(blue, HashSet::from(["a".to_string()]));
        assert_eq!(
            answered(&blue, &status(&quiet), &quiet, Some("w1:t1"), None),
            blue,
            "kept while idle"
        );
        assert!(
            answered(&blue, &status(&quiet), &quiet, Some("w1:t1"), Some("a")).is_empty(),
            "shown"
        );
        assert!(
            answered(
                &HashSet::new(),
                &status(&busy),
                &quiet,
                Some("w1:t1"),
                Some("a")
            )
            .is_empty(),
            "on screen: seen"
        );
        assert!(
            answered(&HashSet::new(), &status(&busy), &quiet, Some("w9:t9"), None).is_empty(),
            "idle elsewhere is a plain idle: herdr says done for an unseen finish there"
        );
    }

    #[test]
    fn a_move_lands_next_to_the_neighbouring_session_else_in_the_next_project() {
        let tab = |id: &str, ws: &str| Tab {
            tab_id: id.into(),
            workspace_id: ws.into(),
            label: id.into(),
        };
        let pane = |id: &str, tab: &str, ws: &str| Pane {
            pane_id: id.into(),
            workspace_id: ws.into(),
            tab_id: tab.into(),
            agent_status: "idle".into(),
            agent: None,
            display_agent: None,
            label: None,
            terminal_title_stripped: None,
            cwd: None,
            agent_session: None,
            terminal_id: None,
        };
        let ws = |id: &str, label: &str| Workspace {
            workspace_id: id.into(),
            label: label.into(),
        };
        let mut s = Snapshot {
            workspaces: vec![
                ws("w1", "api"),
                ws("w2", "Autopilot"),
                ws("w3", "web"),
                ws("w5", "shells only"),
                ws("w4", "docs"),
            ],
            tabs: vec![
                tab("w1:t1", "w1"),
                tab("w1:t2", "w1"),
                tab("w1:t3", "w1"),
                tab("w3:t1", "w3"),
                tab("w5:t1", "w5"),
                tab("w4:t1", "w4"),
            ],
            panes: vec![
                pane("p1", "w1:t1", "w1"),
                pane("p2", "w1:t2", "w1"),
                pane("p3", "w1:t3", "w1"),
                pane("q1", "w3:t1", "w3"),
                pane("s1", "w5:t1", "w5"),
                pane("d1", "w4:t1", "w4"),
            ],
            focused_tab_id: None,
        };
        let within = |tab: &str, at| Some(SessionMove::Tab(tab.into(), at));
        let into = |ws: &str, at| Some(SessionMove::Project(ws.into(), at));
        let shells = &["w5:t1"];
        assert_eq!(
            s.session_move("p3", true, &[]),
            within("w1:t3", 1),
            "up: before the one above"
        );
        assert_eq!(
            s.session_move("p1", false, &[]),
            within("w1:t1", 2),
            "down: after the one below"
        );
        assert_eq!(
            s.session_move("p1", false, &["w1:t2"]),
            within("w1:t1", 3),
            "a grid shell's tab is stepped over"
        );
        assert_eq!(
            s.session_move("p3", false, &[]),
            into("w3", Some(0)),
            "out of the bottom, over Autopilot's, to the next one's top"
        );
        assert_eq!(
            s.session_move("q1", true, &[]),
            into("w1", None),
            "out of the top, to the one above's bottom"
        );
        assert_eq!(
            s.session_move("q1", false, shells),
            into("w4", Some(0)),
            "a project of shells has no row"
        );
        assert_eq!(s.session_move("p1", true, &[]), None, "the sidebar's top");
        assert_eq!(s.session_move("d1", false, &[]), None, "its bottom");
        assert_eq!(
            s.workspace_move("w3", true, &[]),
            Some(0),
            "over Autopilot's workspace"
        );
        assert_eq!(s.workspace_move("w1", false, &[]), Some(3), "after web");
        assert_eq!(
            s.workspace_move("w3", false, shells),
            Some(5),
            "after docs, the shells skipped"
        );
        assert_eq!(s.workspace_move("w4", false, &[]), None);
        assert_eq!(s.workspace_move("w1", true, &[]), None);
        // Dropped on a row: in its place, as a list's drag does; on a header: last in that project.
        let drop = |pane, onto| s.session_drop(pane, onto);
        assert_eq!(
            drop("p1", Onto::Session("p3")),
            within("w1:t1", 3),
            "down: after it"
        );
        assert_eq!(
            drop("p3", Onto::Session("p1")),
            within("w1:t3", 0),
            "up: before it"
        );
        assert_eq!(drop("p2", Onto::Session("p2")), None, "onto itself");
        assert_eq!(
            drop("p1", Onto::Session("p2")),
            within("w1:t1", 2),
            "one down"
        );
        assert_eq!(
            drop("p2", Onto::Session("p1")),
            within("w1:t2", 0),
            "one up"
        );
        assert_eq!(
            drop("p1", Onto::Project("w1")),
            within("w1:t1", 3),
            "last in its own"
        );
        assert_eq!(drop("p3", Onto::Project("w1")), None, "already last");
        assert_eq!(
            drop("p2", Onto::Session("q1")),
            into("w3", Some(0)),
            "before a row elsewhere"
        );
        assert_eq!(
            drop("p2", Onto::Project("w4")),
            into("w4", None),
            "last in another project"
        );
        assert_eq!(s.project_drop("w1", "w3"), Some(3), "down: after it");
        assert_eq!(s.project_drop("w4", "w1"), Some(0), "up: before it");
        assert_eq!(s.project_drop("w3", "w3"), None);
        s.panes.push(pane("q2", "w3:t1", "w3"));
        assert_eq!(
            s.session_move("q1", true, &[]),
            Some(SessionMove::SharesTab),
            "a split tab"
        );
        assert_eq!(
            s.session_drop("q1", Onto::Project("w1")),
            Some(SessionMove::SharesTab)
        );
        assert_eq!(
            s.session_drop("q1", Onto::Session("q1")),
            None,
            "a split row onto itself"
        );
    }

    #[test]
    fn a_shell_in_front_means_its_program_exited() {
        let info = |shell: u64, group: u64| {
            serde_json::json!({"type": "pane_process_info", "process_info": {
                "pane_id": "w1:p1", "shell_pid": shell, "foreground_process_group_id": group,
                "foreground_processes": [{"pid": group, "name": "sleep"}]}})
        };
        assert!(shell_in_front(&info(25827, 25827)), "at the prompt (tried)");
        assert!(
            !shell_in_front(&info(25827, 26698)),
            "while sleep runs (tried)"
        );
        assert!(
            !shell_in_front(&serde_json::json!({"process_info": {"pane_id": "w1:p1"}})),
            "unknown"
        );
    }

    #[test]
    fn pane_names_and_marks() {
        let pane = |status: &str, agent: Option<&str>| Pane {
            pane_id: "w1:p2".into(),
            workspace_id: "w1".into(),
            tab_id: "w1:t1".into(),
            agent_status: status.into(),
            agent: agent.map(String::from),
            display_agent: None,
            label: None,
            terminal_title_stripped: Some("me@host:~/acme".into()),
            cwd: None,
            agent_session: None,
            terminal_id: None,
        };
        assert_eq!(pane("working", Some("claude")).name(), "claude");
        assert_eq!(pane("unknown", None).name(), "shell");
        assert_eq!(pane("unknown", None).detail(), "me@host:~/acme");
        for (status, mark) in [
            ("working", Mark::Working),
            ("blocked", Mark::Waiting),
            ("done", Mark::Done),
            ("idle", Mark::Idle),
            ("unknown", Mark::Idle),
        ] {
            assert_eq!(pane(status, None).mark(), mark);
        }
        let s = Snapshot {
            workspaces: vec![Workspace {
                workspace_id: "w1".into(),
                label: "api".into(),
            }],
            tabs: vec![],
            panes: vec![
                pane("blocked", Some("claude")),
                Pane {
                    pane_id: "w1:p3".into(),
                    ..pane("idle", None)
                },
            ],
            focused_tab_id: None,
        };
        assert_eq!(
            s.blocked(&[])
                .iter()
                .map(|p| p.pane_id.as_str())
                .collect::<Vec<_>>(),
            ["w1:p2"]
        );
    }

    #[test]
    fn parses_frames_and_close() {
        let frame = include_str!("../demo/herdr-frame.ndjson")
            .lines()
            .next()
            .unwrap();
        let Record::Frame {
            width,
            height,
            bytes,
        } = parse_record(frame).unwrap().unwrap()
        else {
            panic!("a frame")
        };
        assert_eq!((width, height), (60, 10));
        assert!(
            String::from_utf8(decode(&bytes).unwrap())
                .unwrap()
                .contains("hello from herdr")
        );
        assert_eq!(
            parse_record(r#"{"reason":"detached","type":"terminal.closed"}"#).unwrap(),
            Some(Record::Closed {
                reason: Some("detached".into())
            })
        );
        assert_eq!(
            parse_record(r#"{"type":"terminal.other","x":1}"#),
            Ok(None),
            "an unknown type is skipped"
        );
        assert_eq!(parse_record(r#"{"seq":1}"#), Ok(None));
        let bad = parse_record(r#"{"type":"terminal.frame","height":10,"bytes":""}"#).unwrap_err();
        assert!(
            bad.contains("terminal.frame") && bad.contains("width"),
            "{bad}"
        );
        assert!(
            parse_record("not json")
                .unwrap_err()
                .starts_with("unreadable record")
        );
    }

    #[test]
    fn writes_the_control_lines() {
        let line = |s: String| -> Value { serde_json::from_str(&s).unwrap() };
        assert_eq!(
            line(input_line(b"ls\r")),
            json!({"type": "terminal.input", "bytes": "bHMN"})
        );
        assert_eq!(
            line(resize_line(120, 40)),
            json!({"type": "terminal.resize", "cols": 120, "rows": 40})
        );
        assert_eq!(
            line(scroll_line(true, 3)),
            json!({"type": "terminal.scroll", "direction": "up", "lines": 3})
        );
        assert_eq!(
            line(scroll_line(false, 1)),
            json!({"type": "terminal.scroll", "direction": "down", "lines": 1})
        );
        assert!(!input_line(&[0; 300]).contains('\n'), "one record per line");
    }
}

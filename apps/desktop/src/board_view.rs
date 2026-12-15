//! The task board on screen (`board.rs` keeps its store and rules): while it is open it takes the
//! place of the sidebar and the blocks, and the window takes the keys, as in Settings. ←→↑↓ pick a
//! card; typing writes feedback for the picked session. Its chords are the docs'
//! (/docs/keyboard/shortcuts), and those marked "only while the board is open" are a terminal's
//! keys otherwise (`settings::Key::board_only`).

use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{
    ClickEvent, Context, Div, InteractiveElement, Keystroke, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::board::{self, COLUMNS, Card, Column, Task, Tasks};
use crate::herdr::Pane;
use crate::settings::{BoardKey, Key};
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, LIME, LINE, LINE2, Mark, SEL, Sel, block, button, c, empty,
    launchers, mark,
};

/// The open board.
#[derive(Default)]
pub struct Shown {
    pub picked: Option<Card>,
    /// New board task (mod+shift+t): what is typed, and which launcher runs it.
    pub form: Option<(String, usize)>,
    /// Feedback typed for the picked card's session (mod+shift+enter sends it).
    pub feedback: String,
    /// This session is shown over the board (mod+o).
    pub peek: Option<String>,
    /// Merge, Delete or a Start of a launcher not the defaults' pressed once on this card: the next
    /// press runs it.
    pub armed: Option<(BoardKey, Card)>,
}

impl Desktop {
    /// The sessions the board shows: the sidebar's.
    fn board_panes(&self) -> Vec<&Pane> {
        let hidden = self.shell_tabs();
        (self.herdr.projects(&hidden).into_iter())
            .flat_map(|(_, p)| p)
            .collect()
    }

    pub(crate) fn board_columns(&self) -> [Vec<Card>; 4] {
        board::columns(&self.tasks, &self.board_panes())
    }

    /// Opens the board (with the New task form): tasks.json as it is now, and the launchers.
    pub(crate) fn open_board(&mut self, form: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (tasks, why) = board::read(&board::path());
        self.tasks = tasks;
        if let Some(why) = why {
            self.show(why, true, cx);
        }
        self.launchers_read(cx);
        let b = self.task_board.get_or_insert_with(Shown::default);
        if form {
            b.form = Some((String::new(), 0));
        }
        board::set_open(true);
        self.focus_view(window, cx);
        cx.notify();
    }

    pub(crate) fn close_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.task_board = None;
        board::set_open(false);
        self.focus_view(window, cx);
        cx.notify();
    }

    /// tasks.json after a herdr read (`board::seen`): a task whose session went is closed, and a
    /// card working again leaves Done. A broken file waits: the board says so when it opens.
    pub(crate) fn tasks_seen(&mut self, cx: &mut Context<Self>) {
        let panes: Vec<Pane> = self.board_panes().into_iter().cloned().collect();
        let panes: Vec<&Pane> = panes.iter().collect();
        let (mut t, why) = board::read(&board::path());
        if why.is_some() {
            return;
        }
        if board::seen(&mut t, &panes) {
            self.change_tasks(|t| _ = board::seen(t, &panes), cx);
        } else {
            self.tasks = t;
        }
    }

    /// Changes tasks.json as it is now (a hand edit since the board opened counts), never over a
    /// file with a problem; false when nothing was saved (said).
    pub(crate) fn change_tasks(
        &mut self,
        f: impl FnOnce(&mut Tasks),
        cx: &mut Context<Self>,
    ) -> bool {
        let path = board::path();
        let (mut t, why) = board::read(&path);
        if let Some(why) = why {
            self.show(
                format!("{why}: fix it before the board changes it"),
                true,
                cx,
            );
            return false;
        }
        f(&mut t);
        match board::write(&path, &t) {
            Ok(()) => {
                self.tasks = t;
                cx.notify();
                true
            }
            Err(e) => {
                self.show(e, true, cx);
                false
            }
        }
    }

    fn card_task(&self, card: &Card) -> Option<&Task> {
        let tasks = &self.tasks.tasks;
        match card {
            Card::Task(id) => tasks.iter().find(|t| &t.id == id),
            Card::Session(p) => board::owner(tasks, &self.board_panes(), p),
        }
    }

    /// The session shown over the board (mod+o), while it is still there and the selected one.
    pub(crate) fn peeked(&self) -> Option<&str> {
        let p = self.task_board.as_ref()?.peek.as_deref()?;
        let selected = matches!(&self.selected, Some(Sel::Pane(s)) if s == p);
        (selected && self.herdr.panes.iter().any(|x| x.pane_id == p)).then_some(p)
    }

    /// The picked card, while it is still on the board (a read can take it away).
    fn picked(&self) -> Option<Card> {
        let picked = self.task_board.as_ref()?.picked.clone()?;
        let cols = self.board_columns();
        cols.iter()
            .flatten()
            .any(|c| *c == picked)
            .then_some(picked)
    }

    fn chord(&self, k: BoardKey) -> String {
        self.keys
            .shown(Key::Tasks(k))
            .unwrap_or_else(|| "⌘K".into())
    }

    /// The first press of a risky key on `card` arms it and says `what` (a ⌘K row too: the PR's
    /// link shows); the next one runs it (true).
    fn arm(&mut self, key: BoardKey, card: &Card, what: String, cx: &mut Context<Self>) -> bool {
        let again = match key {
            BoardKey::Delete => "Delete".to_string(),
            k => self.chord(k),
        };
        let Some(b) = self.task_board.as_mut() else {
            return false;
        };
        if b.armed.as_ref() == Some(&(key, card.clone())) {
            b.armed = None;
            return true;
        }
        b.armed = Some((key, card.clone()));
        self.show(format!("{what}: press {again} again"), false, cx);
        false
    }

    /// The window's keys while the board is open.
    pub(crate) fn board_key(
        &mut self,
        e: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        match self.keys.get(k) {
            Some(Key::Tasks(key)) => return self.board_action(key, window, cx),
            Some(Key::Palette) => return self.open_palette(window, cx),
            Some(Key::Settings) => return self.open_settings(window, cx),
            _ => {}
        }
        // Over the board, the session's terminal has the keys (Escape too: the agent's).
        let peeking = self.peeked().is_some();
        let Some(b) = self.task_board.as_mut() else {
            return;
        };
        if b.form.is_some() {
            return self.form_key(k, cx);
        }
        if peeking {
            return;
        }
        let plain = !k.modifiers.platform && !k.modifiers.control && !k.modifiers.alt;
        match k.key.as_str() {
            "up" | "down" | "left" | "right" if plain => {
                let cols = self.board_columns();
                let Some(b) = self.task_board.as_mut() else {
                    return;
                };
                let to = board::step(&cols, b.picked.as_ref(), &k.key);
                if to != b.picked {
                    (b.picked, b.armed) = (to, None);
                    b.feedback.clear();
                }
            }
            "escape" if b.feedback.is_empty() => return self.close_board(window, cx),
            "escape" => b.feedback.clear(),
            "backspace" => _ = b.feedback.pop(),
            "v" if k.modifiers.platform => {
                let text = cx.read_from_clipboard().and_then(|c| c.text());
                if let Some((b, t)) = self.task_board.as_mut().zip(text) {
                    b.feedback.push_str(t.lines().next().unwrap_or_default());
                }
            }
            // gpui gives Tab a "\t" to type: not feedback's.
            "tab" | "enter" => {}
            // Feedback goes to a session: a Todo card has none yet.
            _ if !k.modifiers.platform && !k.modifiers.control => {
                if let Some(ch) =
                    (k.key_char.as_ref()).filter(|_| matches!(b.picked, Some(Card::Session(_))))
                {
                    b.feedback.push_str(ch);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// The New task form's keys: Tab picks the launcher, ↵ adds, Escape drops it (mod+enter, the
    /// docs' "add and start", comes as Start).
    fn form_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        let n = self.launchers.len().max(1);
        let paste = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let Some(b) = self.task_board.as_mut() else {
            return;
        };
        let Some((text, agent)) = b.form.as_mut() else {
            return;
        };
        match k.key.as_str() {
            "escape" => b.form = None,
            "tab" => *agent = (*agent + 1) % n,
            "enter" => return self.add_task(false, cx),
            "backspace" => _ = text.pop(),
            "v" if k.modifiers.platform => {
                text.push_str(
                    paste
                        .as_deref()
                        .and_then(|p| p.lines().next())
                        .unwrap_or(""),
                );
            }
            _ if !k.modifiers.platform && !k.modifiers.control => {
                if let Some(ch) = &k.key_char {
                    text.push_str(ch);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// A board command: a chord, a ⌘K row or a click. Off the board, only opening it.
    pub(crate) fn board_action(
        &mut self,
        key: BoardKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(b) = self.task_board.as_mut() else {
            return match key {
                BoardKey::Open => self.open_board(false, window, cx),
                BoardKey::New => self.open_board(true, window, cx),
                _ => {}
            };
        };
        if key == BoardKey::Open {
            return self.close_board(window, cx);
        }
        if key == BoardKey::New {
            // The form takes the keys: a session shown over the board would keep them.
            (b.form, b.peek) = (Some((String::new(), 0)), None);
            self.focus_view(window, cx);
            return cx.notify();
        }
        if key == BoardKey::Start && b.form.is_some() {
            return self.add_task(true, cx);
        }
        if key == BoardKey::Peek && b.peek.is_some() {
            b.peek = None;
            self.focus_view(window, cx);
            return cx.notify();
        }
        let Some(card) = self.picked() else {
            return self.show("Pick a card first (←→↑↓)".into(), true, cx);
        };
        let task = self.card_task(&card).cloned();
        if task
            .as_ref()
            .is_some_and(|t| self.task_busy.contains(&t.id))
        {
            return self.show("It's still on the last one".into(), true, cx);
        }
        let pane = match &card {
            Card::Session(p) => Some(p.clone()),
            Card::Task(_) => None,
        };
        match key {
            BoardKey::Start => match task.filter(|t| t.pane.is_none()) {
                Some(t) => self.start_task(t, cx),
                None => self.show("Only a Todo card starts".into(), true, cx),
            },
            BoardKey::Pr => self.open_pr(task, cx),
            BoardKey::Merge => self.merge(card, task, cx),
            BoardKey::Feedback => self.send_feedback(pane, cx),
            BoardKey::Peek | BoardKey::Full => {
                let Some(pane) = pane else {
                    return self.show(
                        "No session to open: start it, or it closed".into(),
                        true,
                        cx,
                    );
                };
                if key == BoardKey::Full {
                    self.close_board(window, cx);
                } else if let Some(b) = self.task_board.as_mut() {
                    b.peek = Some(pane.clone());
                }
                self.select(Sel::Pane(pane), window, cx);
            }
            BoardKey::Done => self.toggle_done(card, cx),
            BoardKey::Delete => self.delete_card(card, task, window, cx),
            BoardKey::Open | BoardKey::New => {}
        }
    }

    /// The form's task into Todo, in the selected session's project; `start`: started at once.
    fn add_task(&mut self, start: bool, cx: &mut Context<Self>) {
        let Some((title, agent)) = (self.task_board.as_ref()).and_then(|b| b.form.clone()) else {
            return;
        };
        let title = title.trim().to_string();
        if title.is_empty() {
            return self.show("Write the task first".into(), true, cx);
        }
        let Some((_, folder)) = self.selected_project() else {
            let why = "Pick a project's session first: the task works in its project";
            return self.show(why.into(), true, cx);
        };
        let Some(l) = self.launchers.get(agent).cloned() else {
            return self.show(
                "No agent to start: add one in Settings → Agents".into(),
                true,
                cx,
            );
        };
        let mut id = String::new();
        let task = |t: &mut Tasks| {
            id = board::next_id(t);
            t.tasks.push(Task {
                id: id.clone(),
                title,
                folder,
                agent: l.name,
                ..Default::default()
            });
        };
        if !self.change_tasks(task, cx) {
            return;
        }
        if let Some(b) = self.task_board.as_mut() {
            (b.form, b.picked) = (None, Some(Card::Task(id.clone())));
        }
        if start {
            let t = self.tasks.tasks.iter().find(|t| t.id == id).cloned();
            if let Some(t) = t {
                self.start_task(t, cx);
            }
        }
    }

    /// A task's start, PR or merge in flight (kept on the window: closing the board mid-start must
    /// not allow a second).
    fn busy(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if on {
            self.task_busy.insert(id.to_string());
        } else {
            self.task_busy.remove(id);
        }
        cx.notify();
    }

    /// Start: a worktree and branch `task/<slug>` beside the repository, a terminal there in the
    /// task's project running its launcher with the task as the first prompt (owner, 2026-11-01).
    fn start_task(&mut self, task: Task, cx: &mut Context<Self>) {
        self.launchers_read(cx);
        let Some(l) = self
            .launchers
            .iter()
            .find(|l| l.name == task.agent)
            .cloned()
        else {
            let why = format!("No agent named {}: Settings → Agents", task.agent);
            return self.show(why, true, cx);
        };
        // Anything can write ~/.config: a command not the defaults' shows itself first, as in ⌘K.
        let card = Card::Task(task.id.clone());
        let what = format!("Start runs {}", l.command);
        if !launchers::trusted(&l) && !self.arm(BoardKey::Start, &card, what, cx) {
            return;
        }
        let ws = (self.projects.folders.iter())
            .filter(|(_, p)| p.folder == task.folder)
            .map(|(w, _)| w.clone())
            .find(|w| self.herdr.workspaces.iter().any(|x| &x.workspace_id == w));
        let Some(ws) = ws else {
            let why = format!(
                "Open {} as a project first: its terminal goes there",
                task.folder
            );
            return self.show(why, true, cx);
        };
        self.busy(&task.id, true, cx);
        let cli = self.cli.clone();
        let (id, title) = (task.id.clone(), task.title.clone());
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move {
                    let (branch, path, base) =
                        board::make_worktree(Path::new(&task.folder), &task.title)?;
                    // The task goes in the pane's environment, as herdr takes it (tried on a scratch
                    // session: quotes, $ and a leading -- arrive as written).
                    let env = format!("BLOCKODILE_TASK={}", task.title);
                    let args = [
                        "tab",
                        "create",
                        "--workspace",
                        &ws,
                        "--cwd",
                        &path,
                        "--env",
                        &env,
                        "--no-focus",
                    ];
                    let made = (cli.herdr(&args)).map_err(|e| {
                        format!("Couldn't open its terminal: {e} (its worktree is {path})")
                    })?;
                    let id = |at: &str| made.pointer(at).and_then(|v| v.as_str()).map(String::from);
                    let (Some(pane), tab) = (id("/root_pane/pane_id"), id("/tab/tab_id")) else {
                        return Err(format!("Herdr gave no pane id (its worktree is {path})"));
                    };
                    let ran = cli
                        .herdr(&["pane", "run", &pane, &board::typed(&l.command)])
                        .err();
                    // Its row names the task (best effort: the agent's name shows otherwise).
                    let label = serde_json::json!({"pane_id": pane, "label": task.title});
                    let _ = cli.herdr_request("pane.rename", label);
                    let ran = ran.map(|e| format!("Couldn't start {}: {e}", l.command));
                    Ok::<_, String>(((pane, tab), (branch, path, base), ran))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy(&id, false, cx);
                match r {
                    Ok(((pane, tab), (branch, path, base), ran)) => {
                        // Its launcher runs there: never Claude typed in too (`start_claude_once`).
                        this.shown_once.insert(pane.clone());
                        // The read in flight may predate the tab: it would close the task at once.
                        this.tasks_from = this.reads + 1;
                        let set = |t: &mut Tasks| {
                            if let Some(t) = t.tasks.iter_mut().find(|t| t.id == id) {
                                (t.pane, t.tab, t.base) = (Some(pane), tab, base);
                                (t.branch, t.worktree) = (Some(branch.clone()), Some(path));
                            }
                        };
                        if this.change_tasks(set, cx) {
                            match ran {
                                Some(why) => this.show(why, true, cx),
                                None => {
                                    this.show(format!("Started {title} on {branch}"), false, cx)
                                }
                            }
                        }
                    }
                    Err(e) => this.show(e, true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Open PR (`board::open_pr`) onto the branch it was cut from; once known, the PR in the browser.
    fn open_pr(&mut self, task: Option<Task>, cx: &mut Context<Self>) {
        let Some((t, wt)) = task.and_then(|t| Some((t.clone(), t.worktree?))) else {
            let why = "Only a task started on the board has a branch to open a PR from";
            return self.show(why.into(), true, cx);
        };
        if let Some(pr) = &t.pr {
            return match board::pr_url(pr) {
                Some(url) => cx.open_url(url),
                None => self.show(format!("Its PR link isn't an https one: {pr}"), true, cx),
            };
        }
        self.busy(&t.id, true, cx);
        let (id, base) = (t.id.clone(), t.base.clone());
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { board::open_pr(Path::new(&wt), base.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy(&id, false, cx);
                match r {
                    Ok(url) => {
                        let set = |t: &mut Tasks| {
                            if let Some(t) = t.tasks.iter_mut().find(|t| t.id == id) {
                                t.pr = Some(url.clone());
                            }
                        };
                        if this.change_tasks(set, cx) {
                            this.show(format!("PR: {url}"), false, cx);
                        }
                    }
                    Err(e) => this.show(e, true, cx),
                }
            });
        })
        .detach();
    }

    /// Merge (asked twice): `gh pr merge` with a method the repository allows; the card goes to Done.
    fn merge(&mut self, card: Card, task: Option<Task>, cx: &mut Context<Self>) {
        let pr = |t: &Task| t.pr.as_deref().and_then(board::pr_url).map(String::from);
        let Some((t, pr)) = task.and_then(|t| Some((t.clone(), pr(&t)?))) else {
            let why = format!("Open its PR first ({})", self.chord(BoardKey::Pr));
            return self.show(why, true, cx);
        };
        if !self.arm(BoardKey::Merge, &card, format!("Merge {pr}"), cx) {
            return;
        }
        self.busy(&t.id, true, cx);
        let dir = t.worktree.clone().unwrap_or(t.folder.clone());
        let (id, merged, state) = (t.id.clone(), pr.clone(), self.cli.state.clone());
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move {
                    let dir = Path::new(&dir);
                    // QA its project requires (#73), on the head merged.
                    let head = crate::qa::merge_check(dir, &pr, &state)?;
                    let matched = head.map(|h| format!("--match-head-commit={h}"));
                    let allowed = "mergeCommitAllowed,squashMergeAllowed,rebaseMergeAllowed";
                    let repo = board::run("gh", &["repo", "view", "--json", allowed], dir)?;
                    let repo =
                        serde_json::from_str(&repo).map_err(|e| format!("gh repo view: {e}"))?;
                    let flag = board::merge_flag(&repo).ok_or("The repository allows no merge")?;
                    let mut args = vec!["pr", "merge", flag];
                    args.extend(matched.as_deref());
                    board::run("gh", &[args, vec!["--", &pr]].concat(), dir)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy(&id, false, cx);
                match r {
                    Ok(_) => {
                        this.show(format!("Merged {merged}"), false, cx);
                        // After: a save that fails says so over "Merged".
                        this.change_tasks(
                            |t| t.done.extend((!t.done.contains(&id)).then(|| id.clone())),
                            cx,
                        );
                    }
                    Err(e) => this.show(e, true, cx),
                }
            });
        })
        .detach();
    }

    /// Send feedback: what's typed, to the card's agent, on herdr's socket (`agent.prompt`, which
    /// refuses unless the agent is in front, and sends it as a paste and Enter; a JSON string, so no
    /// argv parsing touches it). The field empties at once (a second press sends nothing twice) and
    /// gets the text back if it fails.
    fn send_feedback(&mut self, pane: Option<String>, cx: &mut Context<Self>) {
        let Some(pane) = pane else {
            return self.show("No session to send it to".into(), true, cx);
        };
        let typed = self
            .task_board
            .as_mut()
            .map(|b| std::mem::take(&mut b.feedback));
        let text = typed.unwrap_or_default().trim().to_string();
        if text.is_empty() {
            let why = format!("Type the feedback, then {}", self.chord(BoardKey::Feedback));
            return self.show(why, true, cx);
        }
        let (cli, sent) = (self.cli.clone(), text.clone());
        cx.spawn(async move |this, cx| {
            let params = serde_json::json!({"target": pane, "text": sent});
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr_request("agent.prompt", params) })
                .await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(_) => this.show("Sent".into(), false, cx),
                Err(e) => {
                    if let Some(b) = this.task_board.as_mut().filter(|b| b.feedback.is_empty()) {
                        b.feedback = text;
                    }
                    this.show(format!("Couldn't send it: {e}"), true, cx);
                }
            });
        })
        .detach();
    }

    /// Mark the session done: to Done, or back to Review; not while its agent works (it would leave
    /// Done at once).
    fn toggle_done(&mut self, card: Card, cx: &mut Context<Self>) {
        let panes = self.board_panes();
        let Some(key) = board::mark(&self.tasks, &panes, &card) else {
            let why = "A task not started isn't done: delete it instead";
            return self.show(why.into(), true, cx);
        };
        let working = matches!(&card, Card::Session(p) if (panes.iter())
            .any(|x| &x.pane_id == p && matches!(x.agent_status.as_str(), "working" | "blocked")));
        if working {
            let why = "Its agent is still at it: mark it done once it stops";
            return self.show(why.into(), true, cx);
        }
        self.change_tasks(
            |t| match t.done.iter().position(|d| *d == key) {
                Some(i) => _ = t.done.remove(i),
                None => t.done.push(key),
            },
            cx,
        );
    }

    /// Delete the card (asked twice): a task's session is closed and its worktree removed, and the
    /// task forgotten; if git refuses (changes in the worktree), the task stays, its session closed,
    /// and says where. Its branch stays. A session not a task's is closed.
    fn delete_card(
        &mut self,
        card: Card,
        task: Option<Task>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let what = match (&task, &card) {
            (Some(t), _) if t.pane.is_some() => format!(
                "Delete {}: closes its session, removes its worktree if it has no changes",
                t.title
            ),
            (Some(t), _) => format!("Delete {}", t.title),
            (None, _) => "Delete the card: closes its session".to_string(),
        };
        if !self.arm(BoardKey::Delete, &card, what, cx) {
            return;
        }
        let Some(t) = task else {
            if let Card::Session(p) = card {
                self.close_session(p, window, cx);
            }
            return;
        };
        let live = matches!(card, Card::Session(_))
            .then(|| t.pane.clone())
            .flatten();
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let (folder, worktree) = (t.folder.clone(), t.worktree.clone());
            let r = (cx.background_executor())
                .spawn(async move {
                    if let Some(p) = &live {
                        cli.herdr(&["pane", "close", p])
                            .map_err(|e| format!("Couldn't close its session: {e}"))?;
                    }
                    // No --force: git keeps a worktree with changes.
                    let kept = worktree.and_then(|w| {
                        board::run("git", &["worktree", "remove", &w], Path::new(&folder))
                            .err()
                            .map(|e| format!("Kept its worktree {w}: {e}"))
                    });
                    Ok::<_, String>(kept)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Its closed session was the selected one: the next read picks another.
                if t.pane
                    .as_ref()
                    .is_some_and(|p| this.selected == Some(Sel::Pane(p.clone())))
                {
                    this.selected = None;
                }
                match r {
                    Ok(kept) => {
                        let gone = |x: &mut Tasks| match &kept {
                            None => {
                                x.tasks.retain(|x| x.id != t.id);
                                x.done.retain(|d| *d != t.id);
                            }
                            Some(_) => (x.tasks.iter_mut().filter(|x| x.id == t.id))
                                .for_each(|x| x.closed = true),
                        };
                        if this.change_tasks(gone, cx) {
                            match kept {
                                Some(why) => this.show(why, true, cx),
                                None => this.show(format!("Deleted {}", t.title), false, cx),
                            }
                        }
                    }
                    Err(e) => this.show(e, true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// The board: its four columns, then the picked card's line (or the New task form), and the
    /// picked session over it all while it's opened (mod+o).
    pub(crate) fn board_view(&self, b: &Shown, cx: &mut Context<Self>) -> Div {
        let cols = self.board_columns();
        let picked = self.picked();
        let hint = format!(
            "{} new task · {} start · {} session · {} PR · {} merge · {} done · Esc closes",
            self.chord(BoardKey::New),
            self.chord(BoardKey::Start),
            self.chord(BoardKey::Peek),
            self.chord(BoardKey::Pr),
            self.chord(BoardKey::Merge),
            self.chord(BoardKey::Done),
        );
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .py(px(6.))
            .border_b_1()
            .border_color(c(LINE))
            .child(div().text_color(c(BRIGHT)).child("Board"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(hint),
            );
        let columns = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(px(6.))
            .p(px(6.))
            .children(
                COLUMNS
                    .into_iter()
                    .zip(cols)
                    .map(|(col, cards)| self.board_column(col, cards, picked.as_ref(), cx)),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .child(header)
            .child(columns)
            .child(self.board_detail(b, picked.as_ref(), cx))
            .when(self.peeked().is_some(), |d| d.child(self.board_peek()))
    }

    fn board_column(
        &self,
        col: Column,
        cards: Vec<Card>,
        picked: Option<&Card>,
        cx: &mut Context<Self>,
    ) -> Div {
        let header = div()
            .flex()
            .gap(px(6.))
            .child(div().text_color(c(FG)).child(col.name()))
            .child(div().text_color(c(DIM)).child(cards.len().to_string()));
        let list = div()
            .id(SharedString::from(format!("board-{}", col.name())))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(5.))
            .gap(px(5.))
            .when(cards.is_empty(), |d| d.child(empty("—")))
            .children(
                cards
                    .into_iter()
                    .map(|card| self.board_card(card, picked, cx)),
            );
        block(header, list).flex_1().min_w_0()
    }

    fn board_card(
        &self,
        card: Card,
        picked: Option<&Card>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let task = self.card_task(&card);
        let pane = match &card {
            Card::Session(p) => self.herdr.panes.iter().find(|x| &x.pane_id == p),
            Card::Task(_) => None,
        };
        let title = task.map_or_else(
            || pane.map(|p| p.name()).unwrap_or_default(),
            |t| t.title.clone(),
        );
        let project = pane
            .and_then(|p| {
                self.herdr
                    .workspaces
                    .iter()
                    .find(|w| w.workspace_id == p.workspace_id)
            })
            .map(|w| w.label.clone())
            .or_else(|| {
                task.and_then(|t| Path::new(&t.folder).file_name())
                    .map(|n| n.to_string_lossy().into())
            });
        let mut meta: Vec<String> = project.into_iter().collect();
        match (task, pane) {
            (Some(t), _) if t.pane.is_none() => meta.push(t.agent.clone()),
            (Some(t), None) => {
                meta.extend(t.branch.clone());
                meta.push("session closed".into());
            }
            (Some(t), Some(_)) => meta.extend(t.branch.clone()),
            (None, Some(p)) => meta.push(p.agent.clone().unwrap_or_default()),
            (None, None) => {}
        }
        if task.is_some_and(|t| t.pr.is_some()) {
            meta.push("PR".into());
        }
        if task.is_some_and(|t| self.task_busy.contains(&t.id)) {
            meta.push("…".into());
        }
        let m = match pane.map(|p| p.mark()) {
            Some(Mark::Waiting) => Mark::Waiting,
            Some(Mark::Working) => Mark::Working,
            _ => Mark::Idle,
        };
        let on = picked == Some(&card);
        let key = match &card {
            Card::Task(id) => format!("card-task-{id}"),
            Card::Session(p) => format!("card-session-{p}"),
        };
        div()
            .id(SharedString::from(key))
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(7.))
            .py(px(5.))
            .rounded(px(2.))
            .border_1()
            .border_color(c(if on { LIME } else { LINE2 }))
            .when(on, |d| d.bg(c(SEL)))
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(mark(m, self.frame))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(BRIGHT))
                            .child(title),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(meta.join(" · ")),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(b) = this.task_board.as_mut()
                    && b.picked.as_ref() != Some(&card)
                {
                    (b.picked, b.armed) = (Some(card.clone()), None);
                    b.feedback.clear();
                }
                cx.notify();
            }))
    }

    /// The board's last line: the New task form, else the picked card (its feedback field and
    /// Delete: the docs' Review screen, in one line).
    fn board_detail(&self, b: &Shown, picked: Option<&Card>, cx: &mut Context<Self>) -> Div {
        let line = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .border_t_1()
            .border_color(c(LINE));
        if let Some((text, agent)) = &b.form {
            let project = self
                .selected_project()
                .map_or("no project picked".into(), |(n, _)| n);
            let agent = self
                .launchers
                .get(*agent)
                .map_or("no launcher", |l| l.name.as_str());
            return line
                .child(
                    div()
                        .text_color(c(LIME))
                        .child(format!("New task in {project}")),
                )
                .child(field(text, "what should the agent do?"))
                .child(div().text_color(c(FG)).child(format!("{agent} (Tab)")))
                .child(div().text_size(px(11.)).text_color(c(DIM)).child(format!(
                    "↵ adds · {} adds and starts · Esc",
                    self.chord(BoardKey::Start)
                )));
        }
        let Some(card) = picked else {
            return line
                .text_color(c(DIM))
                .child(if self.tasks.tasks.is_empty() {
                    format!("No tasks yet: {} writes one", self.chord(BoardKey::New))
                } else {
                    "←→↑↓ pick a card".to_string()
                });
        };
        let task = self.card_task(card);
        let delete = button("board-delete", "Delete", false, true).on_click(cx.listener(
            |this, _: &ClickEvent, window, cx| this.board_action(BoardKey::Delete, window, cx),
        ));
        let line = line.children(
            task.and_then(|t| t.pr.clone())
                .map(|pr| div().flex_none().text_color(c(AMBER)).child(pr)),
        );
        match card {
            Card::Task(_) if task.is_some_and(|t| t.pane.is_none()) => line
                .child(div().flex_1().text_color(c(DIM)).child(format!(
                    "{} starts it in a worktree of its own",
                    self.chord(BoardKey::Start)
                )))
                .child(delete),
            Card::Task(_) => line
                .child(
                    div()
                        .flex_1()
                        .text_color(c(DIM))
                        .child("Its session closed"),
                )
                .child(delete),
            Card::Session(_) => line
                .child(field(&b.feedback, "type feedback for the agent"))
                .child(div().text_size(px(11.)).text_color(c(DIM)).child(format!(
                    "{} sends · {} full view",
                    self.chord(BoardKey::Feedback),
                    self.chord(BoardKey::Full)
                )))
                .child(delete),
        }
    }

    /// The picked session's terminal over the board (mod+o again closes it).
    fn board_peek(&self) -> Div {
        let name = (self.selected_pane())
            .and_then(|p| self.herdr.panes.iter().find(|x| x.pane_id == p))
            .map(|p| p.name())
            .unwrap_or_default();
        let header = div()
            .flex()
            .gap(px(8.))
            .child(div().text_color(c(FG)).child(name))
            .child(
                div()
                    .text_color(c(DIM))
                    .child(format!("{} closes", self.chord(BoardKey::Peek))),
            );
        let body = match (&self.terminal, self.target()) {
            (Some(t), _) => div().flex_1().min_h_0().child(t.clone()),
            (None, Some(_)) => empty("Connecting…"),
            (None, None) => empty(&format!(
                "Its layout has no terminal block: {} opens the session",
                self.chord(BoardKey::Full)
            )),
        };
        div()
            .absolute()
            .top(px(36.))
            .left(px(24.))
            .right(px(24.))
            .bottom(px(24.))
            .flex()
            .child(block(header, body).flex_1().shadow_lg())
    }

    fn selected_pane(&self) -> Option<String> {
        match &self.selected {
            Some(Sel::Pane(p)) => Some(p.clone()),
            _ => None,
        }
    }
}

/// A one-line field: its text and a caret, or the placeholder.
fn field(text: &str, placeholder: &str) -> Div {
    let d = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .px(px(6.))
        .border_1()
        .border_color(c(LINE2))
        .rounded(px(2.));
    if text.is_empty() {
        d.text_color(c(DIM)).child(format!("▏{placeholder}"))
    } else {
        d.text_color(c(BRIGHT)).child(format!("{text}▏"))
    }
}

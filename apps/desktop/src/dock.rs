//! The right-hand dock and its rail, as ThinkRail has them (the owner's screenshot, 2026-11-02):
//! icons at the window's right edge open panels in a column beside the blocks. The TODO list first
//! (#76: tasks queued for the selected session's agent, `queue.rs`), Specs (#75: the project's
//! `SPEC.md` files, `specs.rs`), Files (#82: the project's tree and git's marks, `files.rs`);
//! Review (#83: comments on lines of a file or diff, sent to the agent together, `review.rs`). Icons are Lucide's (ISC, `assets/icons/LICENSE`).

use std::borrow::Cow;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, ClickEvent, Context, Div, InteractiveElement, IntoElement, Keystroke,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px, svg,
};

use crate::herdr::Pane;
use crate::queue::{self, Queues};
use crate::{BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, LINE2, PANEL, SEL, SIDE, c, empty};
use crate::{spec_edit, specs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// The queue as one line (#31): what ran, what runs, what's next (`queue_page.rs`).
    Queue,
    Specs,
    Files,
    Todo,
    Review,
    Rules,
}

/// How often the Specs panel looks for specs again while it's open.
const SPECS_EVERY: Duration = Duration::from_secs(10);

/// The rail's order: the queue first (#31); then ThinkRail's, what you read on top, what you hand
/// the agent below; then ours, what the hook enforces and decided (#59).
pub const PANELS: [Panel; 6] = [
    Panel::Queue,
    Panel::Specs,
    Panel::Files,
    Panel::Todo,
    Panel::Review,
    Panel::Rules,
];

impl Panel {
    pub fn name(self) -> &'static str {
        match self {
            Panel::Queue => "Queue",
            Panel::Specs => "Specs",
            Panel::Files => "Files",
            Panel::Todo => "TODO list",
            Panel::Review => "Review",
            Panel::Rules => "Rules",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Panel::Queue => "icons/list-todo.svg",
            Panel::Specs => "icons/book-open.svg",
            Panel::Files => "icons/file.svg",
            Panel::Todo => "icons/square-check.svg",
            Panel::Review => "icons/messages-square.svg",
            Panel::Rules => "icons/shield.svg",
        }
    }
}

const ICONS: [(&str, &[u8]); 33] = [
    (
        "icons/grip-vertical.svg",
        include_bytes!("../assets/icons/grip-vertical.svg"),
    ),
    (
        "icons/list-todo.svg",
        include_bytes!("../assets/icons/list-todo.svg"),
    ),
    (
        "icons/square-kanban.svg",
        include_bytes!("../assets/icons/square-kanban.svg"),
    ),
    (
        "icons/circle-alert.svg",
        include_bytes!("../assets/icons/circle-alert.svg"),
    ),
    (
        "icons/circle-check.svg",
        include_bytes!("../assets/icons/circle-check.svg"),
    ),
    (
        "icons/circle-dashed.svg",
        include_bytes!("../assets/icons/circle-dashed.svg"),
    ),
    (
        "icons/circle-x.svg",
        include_bytes!("../assets/icons/circle-x.svg"),
    ),
    (
        "icons/clock.svg",
        include_bytes!("../assets/icons/clock.svg"),
    ),
    (
        "icons/message-square.svg",
        include_bytes!("../assets/icons/message-square.svg"),
    ),
    (
        "icons/triangle-alert.svg",
        include_bytes!("../assets/icons/triangle-alert.svg"),
    ),
    (
        "icons/agents/claude.svg",
        include_bytes!("../assets/icons/agents/claude.svg"),
    ),
    (
        "icons/agents/codex.svg",
        include_bytes!("../assets/icons/agents/codex.svg"),
    ),
    (
        "icons/agents/gemini.svg",
        include_bytes!("../assets/icons/agents/gemini.svg"),
    ),
    (
        "icons/agents/cursor.svg",
        include_bytes!("../assets/icons/agents/cursor.svg"),
    ),
    ("icons/bot.svg", include_bytes!("../assets/icons/bot.svg")),
    (
        "icons/square-terminal.svg",
        include_bytes!("../assets/icons/square-terminal.svg"),
    ),
    (
        "icons/shield.svg",
        include_bytes!("../assets/icons/shield.svg"),
    ),
    (
        "icons/messages-square.svg",
        include_bytes!("../assets/icons/messages-square.svg"),
    ),
    ("icons/file.svg", include_bytes!("../assets/icons/file.svg")),
    (
        "icons/book-open.svg",
        include_bytes!("../assets/icons/book-open.svg"),
    ),
    (
        "icons/square-check.svg",
        include_bytes!("../assets/icons/square-check.svg"),
    ),
    ("icons/plus.svg", include_bytes!("../assets/icons/plus.svg")),
    ("icons/x.svg", include_bytes!("../assets/icons/x.svg")),
    (
        "icons/search.svg",
        include_bytes!("../assets/icons/search.svg"),
    ),
    (
        "icons/settings.svg",
        include_bytes!("../assets/icons/settings.svg"),
    ),
    (
        "icons/git-branch.svg",
        include_bytes!("../assets/icons/git-branch.svg"),
    ),
    (
        "icons/git-pull-request.svg",
        include_bytes!("../assets/icons/git-pull-request.svg"),
    ),
    (
        "icons/folder.svg",
        include_bytes!("../assets/icons/folder.svg"),
    ),
    (
        "icons/check.svg",
        include_bytes!("../assets/icons/check.svg"),
    ),
    (
        "icons/folder-fill.svg",
        include_bytes!("../assets/icons/folder-fill.svg"),
    ),
    (
        "icons/chevron-down.svg",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    (
        "icons/chevron-right.svg",
        include_bytes!("../assets/icons/chevron-right.svg"),
    ),
    (
        "icons/pencil.svg",
        include_bytes!("../assets/icons/pencil.svg"),
    ),
];

/// A session row's icon (ThinkRail's sidebar): its agent's logo (LobeHub's, MIT:
/// `assets/icons/agents/LICENSE`), another agent's robot, or a plain shell's terminal.
pub fn agent_icon(agent: Option<&str>) -> &'static str {
    match agent {
        None => "icons/square-terminal.svg",
        Some("claude") => "icons/agents/claude.svg",
        Some("codex") => "icons/agents/codex.svg",
        Some("gemini") => "icons/agents/gemini.svg",
        Some("cursor" | "cursor-agent") => "icons/agents/cursor.svg",
        Some(_) => "icons/bot.svg",
    }
}

/// The icons, built in (gpui's `svg()` draws them in the text colour).
pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, b)| Cow::Borrowed(*b)))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(p, _)| SharedString::from(*p)).collect())
    }
}

/// A rail icon's name on hover (a title bar chip's what-a-click-does too).
pub(crate) struct Tip(pub SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(320.)) // wraps a long one rather than running off a small window
            .px(px(8.))
            .py(px(4.))
            .bg(c(0x141414))
            .border_1()
            .border_color(c(LINE2))
            .rounded(px(4.))
            .text_size(px(11.5))
            .text_color(c(FG))
            .child(self.0.clone())
    }
}

pub(crate) fn icon(path: &'static str, size: f32, color: u32) -> gpui::Svg {
    svg().path(path).size(px(size)).text_color(c(color))
}

impl Desktop {
    /// Opens a panel, or closes it.
    pub(crate) fn toggle_panel(&mut self, p: Panel, cx: &mut Context<Self>) {
        match self.dock.iter().position(|x| *x == p) {
            Some(i) => {
                self.dock.remove(i);
                // Its line goes with it: keys must not go on into a line no longer drawn.
                if p == Panel::Todo {
                    self.queue_typing = None;
                }
            }
            // First in the column, as on the rail.
            None if p == Panel::Queue => self.dock.insert(0, p),
            None if p == Panel::Specs => {
                self.dock.push(p);
                self.sync_specs(true, cx);
                self.sync_ticket_spec(false, cx);
            }
            None if p == Panel::Files => {
                self.dock.push(p);
                self.sync_files(true, cx);
            }
            None if p == Panel::Review => {
                self.dock.push(p);
                self.read_reviews(cx);
            }
            None if p == Panel::Rules => {
                self.dock.push(p);
                self.sync_rules(true, cx);
            }
            None => {
                self.dock.push(p);
                let (q, why) = queue::read(&queue::path(&self.cli.state));
                self.queue = q;
                if let Some(why) = why.clone() {
                    self.show(why, true, cx);
                }
                self.queue_problem = why;
            }
        }
        cx.notify();
    }

    /// Queue a task for the agent: the TODO list, its line ready for typing for the selected
    /// session's terminal (a draft for it kept). The window takes the keys, from a web view too.
    pub(crate) fn start_queueing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task_board.is_some() {
            let why = "Close the board first: the TODO list is beside the blocks";
            return self.show(why.into(), true, cx);
        }
        if !self.dock.contains(&Panel::Todo) {
            self.toggle_panel(Panel::Todo, cx);
        }
        let Some(term) = self.queue_pane().and_then(|p| p.terminal_id.clone()) else {
            return self.show(self.queue_why().into(), true, cx);
        };
        if self.queue_typing.as_ref().is_none_or(|(t, _)| *t != term) {
            self.queue_typing = Some((term, String::new()));
        }
        // One line types at a time: the comment one closes.
        self.review_typing = None;
        if let Some(w) = self.webs.values().flatten().next() {
            w.release_keys();
        }
        self.focus.focus(window);
        cx.notify();
    }

    /// Why the TODO list has no terminal to queue for.
    fn queue_why(&self) -> &'static str {
        match self.session_pane() {
            None => "Pick a session: its agent gets these tasks one at a time",
            Some(_) => {
                "Herdr doesn't name this session's terminal (terminal_id): a newer herdr does"
            }
        }
    }

    /// The selected session's pane, if it has a terminal herdr named (the queue's key).
    fn queue_pane(&self) -> Option<&Pane> {
        let p = self.session_pane()?;
        (self.herdr.panes.iter()).find(|x| x.pane_id == p && x.terminal_id.is_some())
    }

    /// Changes queue.json as it is now, never over a file with a problem; false when nothing was
    /// saved (said).
    pub(crate) fn change_queue(
        &mut self,
        f: impl FnOnce(&mut Queues),
        cx: &mut Context<Self>,
    ) -> bool {
        let path = queue::path(&self.cli.state);
        let (mut q, why) = queue::read(&path);
        if let Some(why) = why {
            self.show(format!("{why}: fix it first"), true, cx);
            return false;
        }
        f(&mut q);
        match queue::write(&path, &q) {
            Ok(()) => {
                self.queue = q;
                cx.notify();
                true
            }
            Err(e) => {
                self.show(e, true, cx);
                false
            }
        }
    }

    /// The TODO line's keys: typing, ↵ queues it for the terminal it was opened for, Escape drops
    /// it.
    pub(crate) fn queue_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let paste = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let Some((term, text)) = self.queue_typing.as_mut() else {
            return;
        };
        match k.key.as_str() {
            "escape" => {
                self.queue_typing = None;
                self.focus_view(window, cx);
            }
            "enter" => {
                let (term, task) = (term.clone(), text.trim().to_string());
                let queued = |q: &mut Queues| q.queues.entry(term).or_default().push(task.clone());
                if !task.is_empty() && self.change_queue(queued, cx) {
                    self.queue_typing = None;
                    self.focus_view(window, cx);
                }
            }
            "backspace" => _ = text.pop(),
            "v" if k.modifiers.platform => text.push_str(paste.as_deref().unwrap_or_default()),
            // gpui gives Tab a "\t" to type.
            "tab" => {}
            _ if !k.modifiers.platform && !k.modifiers.control => {
                if let Some(ch) = &k.key_char {
                    text.push_str(ch);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// After a herdr read: queues of gone terminals forgotten, sends their agents took settled, and
    /// each ready agent's next task sent, taken off first. Herdr refusing it (the agent not in front
    /// or asking something) puts it back, to try again after `WAIT`; any other failure may have
    /// come after herdr delivered it, so it isn't put back (said).
    pub(crate) fn queue_seen(&mut self, cx: &mut Context<Self>) {
        let (q, why) = queue::read(&queue::path(&self.cli.state));
        // A broken file waits, nothing sent: the panel says so.
        self.queue_problem = why;
        if self.queue_problem.is_some() {
            return cx.notify();
        }
        self.queue = q;
        let panes: Vec<Pane> = self.herdr.panes.clone();
        let panes: Vec<&Pane> = panes.iter().collect();
        queue::settle(&mut self.queue_waiting, &panes, Instant::now());
        if queue::prune(&mut self.queue.clone(), &panes) {
            self.change_queue(|q| _ = queue::prune(q, &panes), cx);
        }
        for (term, pane, task) in queue::due(&self.queue, &panes, &self.queue_waiting) {
            let mut taken = false;
            if !self.change_queue(|q| taken = queue::take(q, &term, &task), cx) || !taken {
                continue;
            }
            self.queue_waiting.insert(term.clone(), Instant::now());
            let cli = self.cli.clone();
            let params = serde_json::json!({"target": pane, "text": task});
            cx.spawn(async move |this, cx| {
                let r = (cx.background_executor())
                    .spawn(async move { cli.herdr_request("agent.prompt", params) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let Err(e) = r else { return };
                    let refused =
                        matches!(e.code.as_deref(), Some("agent_not_ready" | "agent_blocked"));
                    if !refused {
                        let why = format!(
                            "The next task may not have reached the agent ({e}): it's off the list"
                        );
                        return this.show(why, true, cx);
                    }
                    // Said first: a put-back that fails says so over it.
                    let why =
                        format!("The agent didn't take the next task yet ({e}): it's back on top");
                    this.show(why, true, cx);
                    this.change_queue(|q| q.queues.entry(term).or_default().insert(0, task), cx);
                });
            })
            .detach();
        }
    }

    /// The folder a panel reads: the shown session's project (its folder as `projects.json` has
    /// it, else its terminal's), an Autopilot run's included, as the TODO list follows it.
    pub(crate) fn panel_root(&self) -> Option<String> {
        let p = self.session_pane()?;
        let pane = self.herdr.panes.iter().find(|x| x.pane_id == p)?;
        (self.projects.folder(&pane.workspace_id).map(String::from)).or_else(|| pane.cwd.clone())
    }

    /// Finds the shown project's specs again, off the UI thread, with the open one read again: when
    /// the panel opens (`force`), when the project changes, and every 10 s while it's open (an
    /// agent may write or edit one). A result for a project no longer shown is dropped.
    pub(crate) fn sync_specs(&mut self, force: bool, cx: &mut Context<Self>) {
        // A picked ticket's spec shows in the list's place (`ticket_spec.rs`): nothing to list.
        if !self.dock.contains(&Panel::Specs) || self.spec_ticket().is_some() {
            return;
        }
        let Some(root) = self.panel_root() else {
            self.specs = None;
            return cx.notify();
        };
        let same = self.specs.as_ref().is_some_and(|s| s.root == root);
        let fresh = self.specs_at.is_some_and(|at| at.elapsed() < SPECS_EVERY);
        if self.specs_reading || (same && fresh && !force) {
            return;
        }
        self.specs_reading = true;
        let open = (self.specs.as_ref())
            .filter(|s| s.root == root)
            .and_then(|s| s.open.as_ref().map(|(p, _)| p.clone()));
        let folder = root.clone();
        cx.spawn(async move |this, cx| {
            let (found, open) = (cx.background_executor())
                .spawn(async move {
                    let at = std::path::Path::new(&folder);
                    (
                        specs::find(at),
                        open.map(|p| (p.clone(), specs::open(at, &p))),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.specs_reading = false;
                if this.panel_root().as_ref() != Some(&root) {
                    return this.sync_specs(true, cx);
                }
                this.specs_at = Some(Instant::now());
                // A spec opened (or ← pressed) meanwhile stays as it is now.
                let now = (this.specs.take())
                    .filter(|s| s.root == root)
                    .and_then(|s| s.open);
                let open = match now {
                    Some(n) if open.as_ref().is_some_and(|(p, _)| *p == n.0) => open,
                    now => now,
                };
                this.specs = Some(specs::Shown { root, found, open });
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens spec `path` of the shown project, or (none) goes back to the list.
    pub(crate) fn open_spec(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        if let Some(s) = self.specs.as_mut() {
            let root = std::path::PathBuf::from(&s.root);
            s.open = path.map(|p| (p.clone(), specs::open(&root, &p)));
        }
        cx.notify();
    }

    /// The specs listed while the panel shows them (⌘K's Spec rows), and the one open.
    pub(crate) fn specs_shown(&self) -> Option<(&[String], Option<&str>)> {
        // Not while a ticket's own spec shows in their place.
        let open = self.dock.contains(&Panel::Specs) && self.spec_ticket().is_none();
        let s = (self.specs.as_ref())
            .filter(|s| open && self.panel_root().as_ref() == Some(&s.root))?;
        let found = s.found.as_deref().unwrap_or_default();
        Some((found, s.open.as_ref().map(|(p, _)| p.as_str())))
    }

    /// The Specs panel: the project's specs by folder, or the one picked (Edit: `spec_edit.rs`).
    fn specs_panel(&self, cx: &mut Context<Self>) -> Div {
        // A picked ticket is its own spec (`ticket_spec.rs`).
        if let Some(item) = self.spec_ticket() {
            return self.ticket_spec_panel(item, cx);
        }
        let panel =
            (div().flex().flex_col().flex_1().min_h_0()).child(self.panel_header(Panel::Specs, cx));
        let root = self.panel_root();
        let Some(s) = self
            .specs
            .as_ref()
            .filter(|s| root.as_ref() == Some(&s.root))
        else {
            let why = match root {
                None => "Pick a session: its project's specs show here",
                Some(_) => "Reading…",
            };
            return panel.child(empty(why));
        };
        if let Some((path, lines)) = &s.open {
            let target = spec_edit::Target::File(s.root.clone(), path.clone());
            let editing = self.editing(&target);
            let back = div()
                .id("spec-back")
                .flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .cursor_pointer()
                .hover(|d| d.text_color(c(BRIGHT)))
                .text_color(c(FG))
                .child("←")
                .child(specs::label(path).to_string())
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_spec(None, cx)));
            // ← and, while it isn't edited, Edit (`spec_edit.rs`, #158).
            let back = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .border_b_1()
                .border_color(c(LINE))
                .child(back)
                .children(self.edit_button(target, cx));
            if editing {
                return panel.child(back).children(self.spec_editor(cx));
            }
            let body = match lines {
                Err(e) => empty(e).into_any_element(),
                Ok(lines) => div()
                    .id("spec-text")
                    .font_family(self.font.clone())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(10.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .children(lines.iter().map(|(style, line)| {
                        let d = div().min_h(px(16.)).child(line.clone());
                        match style {
                            specs::Style::Heading => d.text_color(c(BRIGHT)),
                            specs::Style::Code => d.text_color(c(DIM)),
                            specs::Style::Text => d.text_color(c(FG)),
                        }
                    }))
                    .into_any_element(),
            };
            return panel.child(back).child(body);
        }
        let list = match &s.found {
            Err(e) => return panel.child(empty(e)),
            Ok(found) if found.is_empty() => {
                return panel.child(empty("No specs: a SPEC.md in a folder describes it"));
            }
            Ok(found) => found.clone(),
        };
        panel.child(
            div()
                .id("specs")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .py(px(4.))
                .children(list.into_iter().map(|path| {
                    div()
                        .id(SharedString::from(format!("spec-{path}")))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(5.))
                        .cursor_pointer()
                        .hover(|d| d.bg(c(HOVER)))
                        .child(icon("icons/book-open.svg", 13., DIM))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(c(FG))
                                .child(specs::label(&path).to_string()),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_spec(Some(path.clone()), cx)
                        }))
                })),
        )
    }

    /// The rail: an icon per panel at the window's right edge, lit while its panel is open.
    pub(crate) fn rail(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .w(px(40.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .pt(px(8.))
            .border_l_1()
            .border_color(c(LINE))
            .children(PANELS.into_iter().map(|p| {
                let on = self.dock.contains(&p);
                div()
                    .id(SharedString::from(format!("rail-{p:?}")))
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(c(SEL)))
                    .hover(|d| d.bg(c(HOVER)))
                    .child(icon(p.icon(), 16., if on { BRIGHT } else { DIM }))
                    .tooltip(move |_, cx| cx.new(|_| Tip(p.name().into())).into())
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_panel(p, cx)),
                    )
            }))
    }

    /// The open panels, stacked in one column; none open, no column. Each is a block like the
    /// grid's, 6 px apart as the grid's are (the grid's own 6 px is on their left), so where one
    /// panel ends and the next starts shows (the owner: "i cant distinct well between those blocks").
    pub(crate) fn dock_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        (!self.dock.is_empty()).then(|| {
            let panels = self.dock.iter().map(|p| match p {
                Panel::Queue => self.queue_panel(cx),
                Panel::Specs => self.specs_panel(cx),
                Panel::Files => self.files_panel(cx),
                Panel::Todo => self.todo_panel(cx),
                Panel::Review => self.review_panel(cx),
                Panel::Rules => self.rules_panel(cx),
            });
            div()
                .flex_none()
                .w(px(320.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .py(px(6.))
                .pr(px(6.))
                .children(panels.map(|panel| {
                    (panel.border_1().border_color(c(LINE)).rounded(px(8.)))
                        .bg(c(PANEL))
                        .overflow_hidden()
                }))
        })
    }

    pub(crate) fn panel_header(&self, p: Panel, cx: &mut Context<Self>) -> Div {
        let button = |id: &str, path: &'static str| {
            div()
                .id(SharedString::from(format!("{id}-{p:?}")))
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .cursor_pointer()
                .hover(|d| d.bg(c(HOVER)))
                .child(icon(path, 13., DIM))
        };
        // A grid block's header (`block` in main.rs): its own strip at the panel's top.
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h(px(32.))
            .px(px(10.))
            .rounded_t(px(8.))
            .border_b_1()
            .border_color(c(LINE))
            .bg(c(SIDE))
            .text_size(px(12.5))
            .child(div().flex_1().text_color(c(BRIGHT)).child(p.name()))
            .when(p == Panel::Queue, |d| {
                d.child(
                    (self.action_button(
                        "Check GitHub",
                        false,
                        crate::model::Action::Refresh,
                        None,
                        cx,
                    ))
                    .py(px(1.))
                    .mr(px(4.)),
                )
            })
            .when(p == Panel::Todo, |d| {
                d.child(button("add", "icons/plus.svg").on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.start_queueing(window, cx)),
                ))
            })
            .child(
                button("close", "icons/x.svg").on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_panel(p, cx)),
                ),
            )
    }

    /// The TODO list: the selected session's queue, its next task first.
    fn todo_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.panel_header(Panel::Todo, cx));
        let Some(pane) = self.queue_pane() else {
            return panel.child(empty(self.queue_why()));
        };
        let term = pane.terminal_id.clone().unwrap_or_default();
        let tasks = self.queue.queues.get(&term).cloned().unwrap_or_default();
        let add = match self.queue_typing.as_ref().filter(|(t, _)| *t == term) {
            Some((_, text)) => div()
                .mx(px(10.))
                .my(px(8.))
                .px(px(8.))
                .py(px(5.))
                .border_1()
                .border_color(c(LIME))
                .rounded(px(3.))
                .text_color(c(if text.is_empty() { DIM } else { BRIGHT }))
                .child(if text.is_empty() {
                    "▏A task for the agent: ↵ queues it".to_string()
                } else {
                    format!("{text}▏")
                })
                .into_any_element(),
            None => div()
                .id("queue-add")
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(8.))
                .border_b_1()
                .border_color(c(LINE))
                .cursor_pointer()
                .hover(|d| d.bg(c(HOVER)))
                .text_color(c(FG))
                .child(icon("icons/plus.svg", 13., DIM))
                .child("Queue a task for the agent")
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.start_queueing(window, cx)),
                )
                .into_any_element(),
        };
        let waiting = self.queue_waiting.contains_key(&term);
        let agentless = pane.agent.is_none();
        let rows = tasks.iter().enumerate().map(|(i, t)| {
            // The task with its place: a send meanwhile shifts the list, and a click then acts on
            // nothing rather than on the task after it.
            let at = (term.clone(), i, t.clone());
            let (up, out) = (at.clone(), at);
            div()
                .id(SharedString::from(format!("queued-{i}")))
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .hover(|d| d.bg(c(HOVER)))
                .child(div().text_color(c(DIM)).child("○"))
                .child(div().flex_1().min_w_0().text_color(c(FG)).child(t.clone()))
                .when(i > 0, |d| {
                    d.child(
                        div()
                            .id(SharedString::from(format!("queued-up-{i}")))
                            .cursor_pointer()
                            .text_color(c(DIM))
                            .hover(|d| d.text_color(c(BRIGHT)))
                            .child("↑")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                let up = up.clone();
                                this.change_queue(|q| queue::raise(q, &up.0, up.1, &up.2), cx);
                            })),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("queued-x-{i}")))
                        .cursor_pointer()
                        .child(icon("icons/x.svg", 12., DIM))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let out = out.clone();
                            this.change_queue(|q| queue::remove(q, &out.0, out.1, &out.2), cx);
                        })),
                )
        });
        let note = if let Some(why) = &self.queue_problem {
            Some(why.clone())
        } else if agentless {
            Some("No agent in this session: they wait until one runs".into())
        } else if waiting {
            Some("Sent: waiting for the agent to start it".into())
        } else {
            None
        };
        panel
            .child(add)
            .child(
                div()
                    .px(px(10.))
                    .pt(px(8.))
                    .pb(px(2.))
                    .text_size(px(10.5))
                    .text_color(c(DIM))
                    .child("UP NEXT"),
            )
            .child(
                div()
                    .id("queued")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(tasks.is_empty(), |d| d.child(empty("Nothing queued")))
                    .children(rows),
            )
            .children(note.map(|n| {
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(n)
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource;

    #[test]
    fn every_panel_and_button_has_its_icon_built_in() {
        let agents = [
            None,
            Some("claude"),
            Some("codex"),
            Some("gemini"),
            Some("cursor"),
            Some("pi"),
        ];
        let paths = PANELS
            .map(Panel::icon)
            .into_iter()
            .chain(["icons/plus.svg", "icons/x.svg", "icons/folder.svg"])
            .chain(["icons/folder-fill.svg", "icons/file.svg"])
            .chain(["icons/chevron-down.svg", "icons/chevron-right.svg"])
            .chain(["icons/pencil.svg", "icons/list-todo.svg"])
            .chain(["icons/square-kanban.svg"])
            .chain(agents.map(agent_icon));
        for p in paths {
            let svg = Assets.load(p).unwrap().unwrap_or_else(|| panic!("{p}"));
            assert!(svg.starts_with(b"<svg"), "{p}");
        }
        assert!(Assets.load("icons/none.svg").unwrap().is_none());
    }
}

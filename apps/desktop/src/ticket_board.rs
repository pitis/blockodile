//! The chat block's Board tab: the selected project's tickets from the tracker, in the tracker's
//! columns (`autopilot.sh board all`, `model::board_lanes`). A card shows what Autopilot is doing with
//! it; ▶ starts one, a click reads it, a drag moves it. Not the task board (`board_view.rs`), which
//! holds the tasks you write here. The owner's mockup, 2026-11-07.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, InteractiveElement, IntoElement, Keystroke,
    MouseButton, MouseDownEvent, ParentElement, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgba,
};

use crate::bar_panel::{CARD, LIME_EDGE, RADIUS};
use crate::model::{self, Action, BoardTicket, Lane};
use crate::project_settings::Check;
use crate::{
    AMBER, BG, BRIGHT, Cmd, DIM, DIM_ON_SEL, Desktop, FG, FOCUS, Ghost, GridKey, HOVER, LIME, LINE,
    LINE2, PANEL, RED, SIDE, Sel, branch, button, c, empty, mark, settings,
};

/// The narrowest a column gets: past that the row scrolls sideways, as a Jira board does.
const LANE_WIDTH: f32 = 280.;

/// A card being dragged, with its title for the ghost.
#[derive(Clone)]
struct TicketDrag {
    key: String,
    title: SharedString,
}

/// Scrolls only along its own axis: gpui otherwise turns a gesture along the other one into this one,
/// and the board's columns and their row would each take the other's.
fn own_axis<E: Styled>(mut e: E) -> E {
    e.style().restrict_scroll_to_axis = Some(true);
    e
}

/// A block header's tabs that show (`tab_shown`), in order, each with what `show_tab` takes: the
/// Board's while it's shown, the session's own terminal, the chat view. A Claude's own screen is
/// the chat (the owner, 2026-12-07: "instead of Claude it should be the chat"); beside the chat
/// view's own tab it's the terminal, as another agent's or a shell's always is.
fn header_tabs(
    claude: bool,
    terminal: bool,
    beside: bool,
    board: bool,
) -> Vec<(&'static str, Option<bool>)> {
    let shown = |tab| crate::tab_shown(tab, terminal, beside, board);
    let name = if claude && !shown(Some(false)) {
        "Chat"
    } else {
        "Terminal"
    };
    [("Board", Some(true)), (name, None), ("Chat", Some(false))]
        .into_iter()
        .filter(|&(_, tab)| shown(tab))
        .collect()
}

/// Where the Wiki tab goes among the header's tabs: before Chat (the owner's mock-up: Board, Wiki,
/// Chat), last without it.
fn wiki_at(shown: &[(&str, Option<bool>)], project: bool) -> Option<usize> {
    project.then(|| {
        shown
            .iter()
            .position(|&(_, b)| b == Some(false))
            .unwrap_or(shown.len())
    })
}

/// A header tab: lit with a lime line under it while it's the one shown, a count in lime after it.
pub(crate) fn tab(label: &'static str, count: Option<usize>, on: bool) -> gpui::Stateful<Div> {
    div()
        .id(label)
        .flex()
        .gap(px(4.))
        .px(px(6.))
        .border_b_1()
        .cursor_pointer()
        .border_color(c(if on { LIME } else { PANEL }))
        .text_color(c(if on { BRIGHT } else { DIM }))
        .child(label)
        .children(count.map(|n| div().text_color(c(LIME)).child(n.to_string())))
}

/// A project's Board shows Mine, as each starts: what Autopilot works by itself is yours. With no
/// project there is no switch, so Everyone.
fn mine_of(folder: Option<&String>, everyone: &HashSet<String>) -> bool {
    folder.is_some_and(|f| !everyone.contains(f))
}

/// Where a project's tickets come from, as `trackerByRepo` says it (github, off, jira:ABC), in words.
pub(crate) fn from_words(choice: &str) -> String {
    match choice.split_once(':') {
        Some(("jira", key)) => format!("Jira's {key}"),
        Some((_, key)) => format!("Linear's {key}"),
        None if choice == "github" => "GitHub".into(),
        None => "nowhere".into(),
    }
}

/// A folder's repository and whether it's on GitHub, or why git couldn't say (`branch::read_repo`).
pub(crate) type Repo = Result<(String, bool), String>;

#[derive(Default)]
pub struct TicketBoard {
    /// The Board tab is picked, not Chat.
    pub shown: bool,
    /// The Board's project's folder: a shown page's project's, else the selected session's or a
    /// picked ticket's project's; kept while a ticket of no project here is selected.
    pub(crate) folder: Option<String>,
    /// Each folder's repository and whether it's on GitHub: none while it's read, then what git said,
    /// kept until Refresh (`reread_repos`). An error is why its tickets aren't under its project.
    repos: HashMap<String, Option<Repo>>,
    /// Show GitHub issues is asking GitHub and Autopilot before it writes.
    turning_on: bool,
    /// The projects' folders whose Board shows Everyone's tickets; the others', Mine.
    everyone: HashSet<String>,
    /// What a new project's sheet wrote, nothing else waiting then: approved once a snapshot shows
    /// it waiting and still the file's (`approve_own`, `model::approvable`).
    pub(crate) approve_own: Option<serde_json::Value>,
    picked: Option<String>,
    /// The ticket whose details show.
    open: Option<String>,
    /// Its text, once read: which ticket's, and what came.
    text: Option<(String, Result<String, String>)>,
    find: String,
    /// The Find field has the keys.
    pub(crate) finding: bool,
    /// The row of columns' scroll, and each column's, so an arrow key keeps the picked card in view.
    row: ScrollHandle,
    columns: RefCell<HashMap<String, ScrollHandle>>,
}

impl TicketBoard {
    fn column(&self, name: &str) -> ScrollHandle {
        let mut columns = self.columns.borrow_mut();
        columns.entry(name.to_string()).or_default().clone()
    }
}

impl Desktop {
    /// Reads the board the first time, so it's there before it's opened (the menu bar panel's To Do
    /// count, a project's page), then follows the selection's project (`follow_project`).
    pub(crate) fn sync_board_repo(&mut self, cx: &mut Context<Self>) {
        if self.board.is_none() && !self.board_reads.reading() {
            self.read_board(cx);
        }
        self.follow_project(cx);
    }

    /// The Board's project is the shown page's (`project_page.rs`), else the selection's: a session's,
    /// or a picked ticket's, the one whose repository it is in (`item_project`). A ticket of no
    /// project here leaves it where it was. On a change, what's picked on the board starts over.
    pub(crate) fn follow_project(&mut self, cx: &mut Context<Self>) {
        let of_page = || {
            Some((
                String::new(),
                self.project_folder(self.page_project()?)?.into(),
            ))
        };
        let of_item = || self.item_project(self.selected_item()?);
        // A page's own project or none: never the selection's board under another project's name.
        let project = match self.page_project().is_some() {
            true => of_page(),
            false => self.selected_project().or_else(of_item),
        };
        let Some((_, folder)) = project else {
            if self.page_project().is_some() {
                self.tickets.folder = None;
            }
            return;
        };
        if self.tickets.folder.as_deref() == Some(folder.as_str()) {
            return;
        }
        let t = &mut self.tickets;
        t.folder = Some(folder.clone());
        (t.picked, t.open, t.text) = (None, None, None);
        t.find.clear();
        t.finding = false;
        self.read_repo_once(folder, cx);
    }

    /// Reads a folder's repository once, in the background: which tickets are a project's. The Board
    /// follows what lands: a ticket picked before its project's repository was known has it now.
    // shortcut: read once and kept while the window runs, so a remote added or renamed later shows
    // only after Refresh (a failed read) or a restart (a changed one). Read again on a timer if
    // projects start changing remotes under an open window.
    pub(crate) fn read_repo_once(&mut self, folder: String, cx: &mut Context<Self>) {
        if self.tickets.repos.contains_key(&folder) {
            return;
        }
        self.tickets.repos.insert(folder.clone(), None);
        cx.spawn(async move |this, cx| {
            let dir = folder.clone();
            let repo = cx
                .background_executor()
                .spawn(async move { branch::read_repo(Path::new(&dir)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.tickets.repos.insert(folder, Some(repo));
                this.follow_project(cx);
                cx.notify()
            });
        })
        .detach();
    }

    /// What git said of a folder's repository: none while it's read.
    pub(crate) fn repo_read(&self, folder: &str) -> Option<&Repo> {
        self.tickets.repos.get(folder)?.as_ref()
    }

    /// Every project's own tracker, as Autopilot sourced it (`model::own_tracker`).
    pub(crate) fn trackers(&self) -> &str {
        (self.autopilot.as_ref())
            .and_then(|s| s.tracker_by_repo.as_deref())
            .unwrap_or("")
    }

    /// Where `repo`'s tickets come from: its own tracker, else the Mac's.
    pub(crate) fn tracker_of(&self, repo: &str) -> &str {
        let tracker = (self.autopilot.as_ref()).map_or("", |s| s.tracker.as_str());
        model::project_tracker(tracker, self.trackers(), repo)
    }

    /// Show GitHub issues, or a project's Tickets from, is asking GitHub and Autopilot before it
    /// writes.
    pub(crate) fn tickets_turning_on(&self) -> bool {
        self.tickets.turning_on
    }

    /// A folder's repository, once read (`read_repo_once`): none while it's read or when git couldn't
    /// say.
    /// Whether a folder's repository has been read, whatever git said.
    pub(crate) fn repo_known(&self, folder: &str) -> bool {
        self.tickets.repos.get(folder).is_some_and(Option::is_some)
    }

    pub(crate) fn repo_of(&self, folder: &str) -> Option<&(String, bool)> {
        self.tickets.repos.get(folder)?.as_ref()?.as_ref().ok()
    }

    /// The repository of a project's folder.
    pub(crate) fn project_repo(&self, workspace: &str) -> Option<&str> {
        Some(self.repo_of(self.project_folder(workspace)?)?.0.as_str())
    }

    /// A project's repository on GitHub, as (its name, its page), when that is where its remote is.
    // shortcut: github.com for any remote `branch::on_github` takes, a GitHub Enterprise host too,
    // whose page this isn't; keep the remote's own host when someone works on one.
    pub(crate) fn project_web(&self, workspace: &str) -> Option<(String, String)> {
        let (repo, github) = self.repo_of(self.project_folder(workspace)?)?;
        github.then(|| (repo.clone(), format!("https://github.com/{repo}")))
    }

    fn board_repo(&self) -> Option<&str> {
        Some(self.repo_of(self.tickets.folder.as_ref()?)?.0.as_str())
    }

    /// Refresh: the folders whose repository couldn't be read are read again, with the projects'
    /// (a remote added since, a drive that's back).
    fn reread_repos(&mut self, cx: &mut Context<Self>) {
        self.tickets.repos.retain(|_, r| !matches!(r, Some(Err(_))));
        self.read_project_repos(cx);
        if let Some(folder) = self.tickets.folder.clone() {
            self.read_repo_once(folder, cx);
        }
    }

    /// The project's repository when the Board shows Show GitHub issues for it (`model::issues_offered`).
    fn issues_offer(&self) -> Option<&str> {
        let (repo, github) = self.repo_of(self.tickets.folder.as_ref()?)?;
        let s = self.autopilot.as_ref()?;
        let waiting = self.approval().is_some() || self.board_reads.reading();
        let tracker = self.tracker_of(repo);
        model::issues_offered(
            &self.board,
            repo,
            *github,
            waiting,
            tracker,
            &s.repos,
            self.trackers(),
        )
        .then_some(repo.as_str())
    }

    /// A project's tickets from `choice` (github, off, jira:KEY or linear:KEY): asks GitHub for the
    /// repo's own name, which Autopilot matches a GitHub issue's against, and Autopilot for what it
    /// reads now, then writes `model::tracker_on`'s object into settings.json at once, from the
    /// trackers and repos in force (settings.json's, approved or still waiting, else config.env's).
    /// A guard (#38): Autopilot stops until the Approve strip, and the board is read once that's
    /// approved.
    pub(crate) fn set_tracker(
        &mut self,
        repo: String,
        folder: String,
        choice: String,
        approve: bool,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.tickets.turning_on, true) {
            return;
        }
        let asked = (repo.clone(), choice.clone());
        let cli = self.cli.clone();
        let dir = folder.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let name = branch::github_name(&repo, Path::new(&dir))?;
                    Ok::<_, String>((name, cli.autopilot_snapshot()?))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.tickets.turning_on = false;
                if let Ok((name, ..)) = &read {
                    // GitHub's name from now on: a renamed repo's tickets carry it, not the remote's.
                    this.tickets
                        .repos
                        .insert(folder, Some(Ok((name.clone(), true))));
                }
                let done = read.and_then(|(repo, s)| {
                    let now = crate::settings_view::read_autopilot()?;
                    // Approved with it only where nothing waited before: else what waits would be
                    // written on, and approved unseen.
                    let alone = !s.guards.waiting();
                    // Bash applies none of a settings.json awaiting approval: what waits there is
                    // written on, else what Autopilot read from config.env.
                    let n = crate::project_settings::in_force(&now, &s)?;
                    let (trackers, repos) = (n.trackers, n.repos);
                    let from = from_words(&choice);
                    let Some(auto) = model::tracker_on(&now, &trackers, &repos, &repo, &choice)?
                    else {
                        return Ok((format!("{repo}'s tickets come from {from} already"), None));
                    };
                    settings::set(&settings::path(), &["autopilot"], auto.clone())?;
                    let said = format!(
                        "{repo}'s tickets come from {from} now, the other projects' as before. \
                         Autopilot stops until you approve the change"
                    );
                    Ok((said, Some((auto, alone))))
                });
                // A project's Settings page, open on it: Tickets from shows what was written, and
                // the sheet's check line that it was saved, if it still waits for this one.
                if let Some(p) = this.settings.as_mut() {
                    p.autopilot = crate::settings_view::read_autopilot();
                    if let Some(Check::Busy { repo, choice, says }) = &p.check
                        && (repo, choice) == (&asked.0, &asked.1)
                    {
                        p.check = Some(match &done {
                            Ok(_) => Check::Saved(says.clone()),
                            Err(why) => Check::Failed(why.clone()),
                        });
                    }
                }
                match done {
                    Ok((said, wrote)) => {
                        this.tickets.approve_own = (wrote.as_ref())
                            .filter(|(_, alone)| approve && *alone)
                            .map(|(auto, _)| auto.clone());
                        // Not approved with it: something else waited before it was written.
                        let said = match approve && wrote.as_ref().is_some_and(|(_, a)| !a) {
                            true => format!("{said}, with what already waits there"),
                            false => said,
                        };
                        let wrote = wrote.is_some();
                        this.show(said, false, cx);
                        // The snapshot brings the approval; with nothing written, the board is due.
                        this.refresh(cx);
                        if !wrote {
                            this.read_board(cx);
                        }
                    }
                    Err(why) => this.show(why, true, cx),
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// In place of a board with nothing of the project's: one button that sets its GitHub issues up.
    fn issues_card(&self, repo: &str, cx: &mut Context<Self>) -> AnyElement {
        let tracker = self.tracker_of(repo);
        let repos = (self.autopilot.as_ref()).map_or("", |s| s.repos.as_str());
        let mut note = Vec::new();
        if tracker.is_empty() {
            note.push("Sets this project's tickets to come from GitHub: Autopilot then starts its issues assigned to you.".to_string());
        }
        if !model::listed(repos, repo) {
            note.push(format!(
                "Adds {repo} to Autopilot's repos, so ▶ can start its issues."
            ));
        }
        if repos.trim().is_empty() {
            note.push(
                "Autopilot then reviews and works only in the repos listed, not in every repo."
                    .into(),
            );
        } else if !model::listed(repos, repo) {
            note.push(
                "From then on its repos are kept in Settings → Tracker, not config.env.".into(),
            );
        }
        let busy = self.tickets.turning_on;
        let on = repo.to_string();
        let label = if busy {
            "Setting up…"
        } else {
            "Show GitHub issues"
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .py(px(14.))
            .px(px(12.))
            .text_center()
            .child(
                div()
                    .text_color(c(FG))
                    .child(format!("{repo}'s GitHub issues aren't on yet.")),
            )
            .child(
                button("board-issues-on", label, true, !busy).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        let folder = this.tickets.folder.clone().unwrap_or_default();
                        this.set_tracker(on.clone(), folder, "github".into(), false, cx)
                    },
                )),
            )
            .child(
                div()
                    .max_w(px(440.))
                    .text_color(c(DIM))
                    .child(note.join(" ")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .text_color(c(DIM))
                    .child("Jira or Linear?")
                    .child(
                        div()
                            .id("board-trackers")
                            .text_color(c(LIME))
                            .cursor_pointer()
                            .hover(|d| d.underline())
                            .child("Settings → Tracker")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_setting("tickets", window, cx);
                                cx.notify()
                            })),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn lanes(&self) -> Vec<Lane> {
        self.lanes_of(self.mine_shown(), &self.tickets.find)
    }

    /// The columns, of your tickets only with `mine` (`model::yours`).
    fn lanes_of(&self, mine: bool, find: &str) -> Vec<Lane> {
        let Some(Ok(t)) = &self.board else {
            return Vec::new();
        };
        let items = self.items();
        let t: Vec<_> = (t.iter().filter(|t| !mine || model::yours(t, items)))
            .cloned()
            .collect();
        model::board_lanes(&t, items, self.board_repo(), find, self.trackers())
    }

    fn mine_shown(&self) -> bool {
        mine_of(self.tickets.folder.as_ref(), &self.tickets.everyone)
    }

    /// Mine | Everyone, on the Board's header, for its project.
    fn mine_switch(&self, cx: &mut Context<Self>) -> Div {
        let mine = self.mine_shown();
        let side = |id: &'static str, label: &'static str, to_mine: bool| {
            button(id, label, mine == to_mine, true).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    if let Some(f) = this.tickets.folder.clone() {
                        match to_mine {
                            true => this.tickets.everyone.remove(&f),
                            false => this.tickets.everyone.insert(f),
                        };
                    }
                    cx.notify()
                },
            ))
        };
        div()
            .flex()
            .flex_none()
            .gap(px(2.))
            .child(side("board-mine", "Mine", true))
            .child(side("board-everyone", "Everyone", false))
    }

    /// The header tabs, as the Queue's (Pane's), in `header_tabs`' order: the Board's while it's
    /// shown, its count the project's open tickets, then the session's own terminal (Chat for a
    /// Claude, its menus and prompts there; Terminal for another agent or a shell) (`show_tab`).
    /// `terminal`: in the terminal's header; in the chat's, the terminal's tab only while the
    /// terminal isn't on the grid.
    pub(crate) fn chat_tabs(&self, terminal: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let beside = (self.grid.blocks.iter()).any(|(b, _)| *b == crate::Block::Session);
        // The Changes tab is the chat block's, in the chat's place: Chat isn't lit under it.
        let changes = self.changes.shown && !self.tickets.shown;
        let wiki = self.wiki.shown && self.has_wiki_tab() && !self.tickets.shown && !changes;
        let board = self.tickets.shown || (wiki && self.wiki.from_board);
        let shown = header_tabs(self.claude_shown(), terminal, beside, board);
        let wiki_at = wiki_at(&shown, self.has_wiki_tab());
        let mut tabs: Vec<AnyElement> = (shown.into_iter())
            .map(|(label, board)| {
                let on = match board {
                    None => terminal && !wiki,
                    Some(b) => !terminal && self.tickets.shown == b && !((changes || wiki) && !b),
                };
                let tab = match board {
                    Some(true) => self.board_tab(on),
                    _ => tab(label, None, on),
                };
                tab.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.show_tab(board, window, cx)
                }))
                .into_any_element()
            })
            .collect();
        if let Some(at) = wiki_at {
            let on_click =
                cx.listener(|this, _: &ClickEvent, window, cx| this.show_wiki(window, cx));
            let wiki_tab = tab("Wiki", None, wiki).on_click(on_click);
            tabs.insert(at, wiki_tab.into_any_element());
        }
        // For a ticket with a pull request on GitHub, and a review of one: its files its count.
        if !terminal && self.changes_url().is_some() {
            let on_click =
                cx.listener(|this, _: &ClickEvent, window, cx| this.show_changes(window, cx));
            tabs.push(
                tab("Changes", self.changes_count(), changes)
                    .on_click(on_click)
                    .into_any_element(),
            );
        }
        tabs
    }

    /// The Board's tab with its count: the project's open tickets, once the board is read.
    pub(crate) fn board_tab(&self, on: bool) -> gpui::Stateful<Div> {
        let count = match &self.board {
            Some(Ok(t)) => Some(model::board_open_count(
                t,
                self.board_repo(),
                self.trackers(),
            )),
            _ => None,
        };
        tab("Board", count, on)
    }

    /// Picks the tab and focuses the block, whose keys are then the board's; the board is read again.
    pub(crate) fn show_ticket_board(
        &mut self,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tickets.shown = on;
        // Board or Chat picked: the Changes and Wiki tabs are left (`show_changes` and `show_wiki`
        // pick theirs after this).
        self.changes.shown = false;
        self.wiki.shown = false;
        self.wiki.finding = false;
        self.tickets.finding = false;
        if let Some(i) = (self.grid.blocks.iter()).position(|(b, _)| *b == crate::Block::Chat) {
            self.grid.focus_at(i);
        }
        self.focus_block(window, cx);
        if on {
            self.read_board(cx);
        }
        cx.notify();
    }

    /// A ticket's session, on its terminal's tab, where its conversation carries on: one no run is
    /// driving is resumed there (`takeover`), Claude's own screen.
    fn open_session(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Sel::Item(id.clone()), window, cx);
        self.show_tab(None, window, cx);
        let in_tab = self.session_pane().is_some();
        if self.item(&id).is_some_and(|i| model::takes_over(i, in_tab)) {
            self.act(Action::OpenSession, Some(id), cx);
        }
    }

    /// The header's right side on the Board tab and on a project's page: the repository, the search,
    /// Refresh, and Full (the grid's, so only with `full`).
    pub(crate) fn board_tools(&self, full: bool, cx: &mut Context<Self>) -> Div {
        let t = &self.tickets;
        let says = match (t.find.is_empty(), t.finding) {
            (true, false) => div().text_color(c(DIM)).child("Find a ticket"),
            (_, finding) => div().text_color(c(BRIGHT)).child(format!(
                "{}{}",
                t.find,
                if finding { "▏" } else { "" }
            )),
        };
        let find = div()
            .id("board-find")
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(180.))
            .px(px(8.))
            .border_1()
            .border_color(if t.finding { rgba(FOCUS) } else { c(LINE) })
            .rounded(px(RADIUS))
            .cursor_pointer()
            .child(crate::dock::icon("icons/search.svg", 12., DIM).flex_none())
            .child(div().min_w_0().truncate().child(says))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.tickets.finding = true;
                match this.page.is_some() {
                    true => this.focus.focus(window),
                    false => this.focus_block(window, cx),
                }
                cx.notify()
            }));
        let label = if self.grid.full { "Exit full" } else { "Full" };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(self.board_repo().map(|r| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(c(DIM))
                    .child(r.to_string())
            }))
            .when(self.tickets.folder.is_some(), |d| {
                d.child(self.mine_switch(cx))
            })
            .child(find)
            .child(
                // Not greyed while it reads: it's still Refresh, and a click then reads once more after.
                button(
                    "board-refresh",
                    &model::refresh_label(self.board_reads.reading(), self.frame),
                    false,
                    self.approval().is_none(),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if this.approval().is_none() {
                        this.reread_repos(cx);
                        this.read_board(cx);
                        cx.notify()
                    }
                })),
            )
            .when(full, |d| {
                d.child(
                    button("board-full", label, false, true).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            if this.grid_action(GridKey::Full, cx) {
                                this.focus_block(window, cx);
                            }
                            cx.notify()
                        },
                    )),
                )
            })
    }

    /// The tab's body: the columns, and a ticket's details over their right side.
    pub(crate) fn ticket_board(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(repo) = self.issues_offer() {
            return self.issues_card(repo, cx);
        }
        let says = model::board_says(
            &self.board,
            self.board_reads.reading(),
            self.approval().is_some(),
        );
        if let Some((text, failed)) = says {
            return empty(&text)
                .when(failed, |d| d.text_color(c(RED)))
                .into_any_element();
        }
        let lanes = self.lanes();
        let none = lanes.iter().all(|l| l.tickets.is_empty()) && self.tickets.find.is_empty();
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .when(none, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(12.))
                        .pt(px(8.))
                        .text_color(c(DIM))
                        .child(match (&self.tickets.folder, self.board_repo()) {
                            (None, _) => {
                                "Pick a project's session or ticket to see its tickets.".to_string()
                            }
                            // Setup missing where the card isn't offered: a host that doesn't say github.
                            (_, Some(r)) if self.approval().is_none() && !self.board_reads.reading() && self.autopilot.as_ref().is_some_and(|s| model::issues_off(self.tracker_of(r), &s.repos, r)) => format!(
                                "No tickets from {r}. If it's on GitHub, add it to repos in Settings → Tracker."
                            ),
                            (_, Some(r)) if self.mine_shown() && self.lanes_of(false, "").iter().any(|l| !l.tickets.is_empty()) => format!(
                                "None of {r}'s tickets is assigned to you: Everyone shows them all."
                            ),
                            (_, Some(r)) => format!("No tickets from {r}."),
                            // What git said, not a guess: no origin, not a repository, a folder away.
                            (Some(f), None) => match self.tickets.repos.get(f) {
                                Some(Some(Err(why))) => format!(
                                    "This project's repository couldn't be read ({why}). Refresh reads it again."
                                ),
                                _ => "Reading this project's repository…".into(),
                            },
                        }),
                )
            })
            .child(
                own_axis(
                    div()
                        .id("board-lanes")
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .gap(px(8.))
                        .p(px(8.))
                        .overflow_x_scroll()
                        .track_scroll(&self.tickets.row),
                )
                .children(lanes.iter().map(|l| self.ticket_lane(l, cx))),
            )
            .children(self.ticket_details(cx))
            .into_any_element()
    }

    fn ticket_lane(&self, lane: &Lane, cx: &mut Context<Self>) -> AnyElement {
        let total = lane.tickets.len();
        let name = lane.name.clone();
        let to = lane.clone();
        let drop_here = cx.listener(move |this, d: &TicketDrag, _, cx| {
            this.move_ticket(d.key.clone(), &to, cx);
        });
        let frame = div()
            .id(SharedString::from(format!("lane-{name}")))
            .flex()
            .flex_col()
            .min_h_0()
            .bg(c(BG))
            .border_1()
            .border_color(c(LINE))
            .rounded(px(RADIUS))
            .drag_over::<TicketDrag>(|s, _, _, _| s.border_color(rgba(LIME_EDGE)))
            .on_drop(drop_here);
        let decide = lane.name.eq_ignore_ascii_case("Needs decision");
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .px(px(12.))
            .pt(px(10.))
            .pb(px(8.))
            .child(div().text_color(c(BRIGHT)).child(name))
            .child(
                div()
                    .text_color(c(if decide { AMBER } else { DIM }))
                    .child(total.to_string()),
            );
        let list = own_axis(
            div()
                .id(SharedString::from(format!("lane-list-{}", lane.name)))
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(px(6.))
                .px(px(8.))
                .pb(px(8.))
                .overflow_y_scroll()
                .track_scroll(&self.tickets.column(&lane.name)),
        )
        .when(lane.tickets.is_empty(), |d| {
            let says = if self.tickets.find.is_empty() {
                "No tickets"
            } else {
                "No match"
            };
            d.child(div().px(px(4.)).text_color(c(DIM)).child(says))
        })
        .children(lane.tickets.iter().map(|t| self.ticket_card(t, cx)));
        frame
            .flex_1()
            .min_w(px(LANE_WIDTH))
            .child(header)
            .child(list)
            .into_any_element()
    }

    fn ticket_card(&self, t: &BoardTicket, cx: &mut Context<Self>) -> AnyElement {
        let picked = self.tickets.picked.as_deref() == Some(t.key.as_str());
        let held = model::holding(self.items(), &t.key);
        let group = SharedString::from(format!("card-{}", t.key));
        let start = (t.ready && held.is_none()).then(|| {
            self.start_button(t, cx)
                .opacity(if picked { 1. } else { 0. })
                .group_hover(group.clone(), |s| s.opacity(1.))
        });
        let top = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(20.))
            .child(
                div()
                    .font_family(self.font.clone())
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(model::ticket_short(&t.key)),
            )
            .when(!t.assignee.is_empty(), |d| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(DIM_ON_SEL))
                        .child(t.assignee.clone()),
                )
            })
            .child(div().flex_1())
            .children(
                // The details list them all: more don't fit on a card's line.
                model::ticket_prs(t, held)
                    .into_iter()
                    .take(2)
                    .map(|url| self.pr_link(&t.key, url, cx)),
            )
            .children(start);
        let under = match held {
            Some(i) => Some(self.held_line(i)),
            None if t.labels.is_empty() => None,
            None => Some(
                div()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(t.labels.clone())
                    .into_any_element(),
            ),
        };
        let key = t.key.clone();
        let drag = TicketDrag {
            key: t.key.clone(),
            title: t.title.clone().into(),
        };
        div()
            .group(group)
            .id(SharedString::from(format!("ticket-{}", t.key)))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(3.))
            .px(px(10.))
            .py(px(8.))
            .bg(c(CARD))
            .border_1()
            .border_color(if picked { rgba(LIME_EDGE) } else { c(LINE) })
            .rounded(px(RADIUS))
            .cursor_pointer()
            .hover(|d| d.bg(c(HOVER)).border_color(c(LINE2)))
            .child(top)
            .child(
                div()
                    .text_color(c(if t.done { DIM_ON_SEL } else { BRIGHT }))
                    .line_clamp(3)
                    .child(t.title.clone()),
            )
            .children(under)
            .on_drag(drag, |d, _, _, cx| cx.new(|_| Ghost(d.title.clone())))
            // Its menu (#151): picked first, so ⌘K's rows for the picked card are its own.
            .on_mouse_down(MouseButton::Right, {
                let key = key.clone();
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    // Its own menu, not also its block's: the Chat block around the Board tab has
                    // a right-click too, which would open over this one.
                    cx.stop_propagation();
                    this.tickets.picked = Some(key.clone());
                    this.open_menu(crate::menu::On::Card, e.position, window, cx)
                })
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.tickets.finding = false;
                this.focus_block(window, cx);
                this.open_ticket(key.clone(), cx)
            }))
            .into_any_element()
    }

    /// ⌘K's rows for the Board's picked card while the Board shows (a project's page, or the chat
    /// block's Board tab, focused or not: a right-click picks a card without focusing its block),
    /// and its right-click menu (#151): what its buttons and keys do, its link, and where its card
    /// can go.
    pub(crate) fn card_palette(&self) -> Vec<(String, Cmd)> {
        // Not the Board tab of the grid the Queue hides: its card isn't on screen.
        let chat = (self.grid.blocks.iter()).any(|(b, _)| *b == crate::Block::Chat);
        let tab = self.tickets.shown && self.page.is_none() && chat;
        let shown = crate::project_page::board_has_keys(self.page.as_ref(), tab, self.start.tab);
        // The card on screen: not one a Find hides (`picked_on_screen`).
        let Some(t) = self.picked_on_screen().filter(|_| shown) else {
            return Vec::new();
        };
        let t = &t;
        let held = model::holding(self.items(), &t.key);
        // A card Blockodile is on has nowhere to go: it moves its card itself.
        let lanes = match held.is_some_and(model::run_going) {
            true => Vec::new(),
            false => self.lanes(),
        };
        // A card whose ticket Blockodile holds, with a pull request on GitHub: its Changes tab.
        let review = held
            .filter(|i| crate::pr::of(i).is_some())
            .map(|i| ("Review changes".to_string(), Cmd::Review(i.id.clone())));
        (review.into_iter())
            .chain(
                model::card_rows(t, held.is_some(), &lanes)
                    .into_iter()
                    .map(|(label, row)| {
                        let cmd = match row {
                            model::CardRow::Start => Cmd::Item(Action::Run, t.url.clone()),
                            model::CardRow::Details => Cmd::TicketDetails(t.key.clone()),
                            model::CardRow::Open => Cmd::OpenLink(t.url.clone()),
                            model::CardRow::Copy => Cmd::CopyPath(t.url.clone()),
                            model::CardRow::Move(column) => Cmd::MoveTicket(t.key.clone(), column),
                        };
                        (label, cmd)
                    }),
            )
            .collect()
    }

    /// Move to <column>: the card of ticket `key` goes to the column named `column`, as a drop there
    /// (`move_ticket`, with its refusals).
    pub(crate) fn move_ticket_to(&mut self, key: String, column: &str, cx: &mut Context<Self>) {
        match self.lanes().into_iter().find(|l| l.name == column) {
            Some(lane) => self.move_ticket(key, &lane, cx),
            None => self.show(format!("The board has no {column} column now"), true, cx),
        }
    }

    /// What Blockodile is doing with a ticket: its run's mark and `run_line`, or why it waits.
    fn held_line(&self, i: &model::Item) -> AnyElement {
        let says = match i.status.as_str() {
            "running" => model::run_line(i, model::now()),
            "behind" => "Main moved: needs you".into(),
            status => (self.autopilot.as_ref()).map_or_else(
                || format!("Blockodile: {status}"),
                |s| model::held_says(i, s),
            ),
        };
        let live = i.status == "running";
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(c(if live { LIME } else { DIM_ON_SEL }))
            .child(mark(i.mark(), self.frame))
            .child(div().min_w_0().truncate().child(says))
            .into_any_element()
    }

    /// A PR's link on a card. Its click doesn't open the card's details.
    fn pr_link(&self, key: &str, url: String, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        div()
            .id(SharedString::from(format!("ticket-pr-{key}-{url}")))
            .flex_none()
            .text_size(px(11.))
            .text_color(c(LIME))
            .cursor_pointer()
            .hover(|d| d.underline())
            .child(model::pr_label(&url))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_web(&url, cx)
            }))
    }

    /// A ticket's or a pull request's link, in the browser: a web link only (a run can write the
    /// record it comes from).
    pub(crate) fn open_web(&mut self, url: &str, cx: &mut Context<Self>) {
        if url.starts_with("https://") {
            cx.open_url(url);
        } else {
            self.show(format!("Not a web link: {url}"), true, cx);
        }
    }

    /// ▶ Start on a card: `autopilot.sh run <its link>`, a run like any other. Its click doesn't open
    /// the card's details.
    fn start_button(&self, t: &BoardTicket, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let busy = self.pending.contains(Action::Run, Some(&t.url));
        let url = t.url.clone();
        div()
            .id(SharedString::from(format!("ticket-start-{}", t.key)))
            .flex_none()
            .px(px(8.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(rgba(LIME_EDGE))
            .text_size(px(11.))
            .text_color(c(LIME))
            .child("▶ Start")
            .when(busy, |d| d.opacity(0.5))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if !busy {
                    this.act(Action::Run, Some(url.clone()), cx)
                }
            }))
    }

    /// The picked ticket's details, over the columns' right side.
    fn ticket_details(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = self.tickets.open.as_ref()?;
        let Some(Ok(all)) = &self.board else {
            return None;
        };
        let t = all.iter().find(|t| &t.key == key)?;
        let held = model::holding(self.items(), &t.key);
        let text = match &self.tickets.text {
            Some((k, Ok(text))) if k == key && !text.trim().is_empty() => {
                div().text_color(c(FG)).child(text.clone())
            }
            Some((k, Ok(_))) if k == key => div().text_color(c(DIM)).child("No description."),
            Some((k, Err(e))) if k == key => div().text_color(c(RED)).child(e.clone()),
            _ => div().text_color(c(DIM)).child("Reading the ticket…"),
        };
        let mut meta = vec![t.status.clone()];
        meta.push(if t.assignee.is_empty() {
            "Unassigned".to_string()
        } else {
            t.assignee.clone()
        });
        if !t.labels.is_empty() {
            meta.push(t.labels.clone());
        }
        let url = t.url.clone();
        let open = button("ticket-open", "Open ticket", false, true)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_web(&url, cx)));
        let prs: Vec<_> = model::ticket_prs(t, held)
            .into_iter()
            .map(|url| {
                let id = SharedString::from(format!("ticket-pr-{url}"));
                button(id, &model::pr_label(&url), false, true).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.open_web(&url, cx)),
                )
            })
            .collect();
        let session = held.filter(|i| i.session.is_some()).map(|i| {
            let id = i.id.clone();
            button("ticket-session", "Open session", true, true).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| this.open_session(id.clone(), window, cx),
            ))
        });
        let start = (t.ready && held.is_none())
            .then(|| self.action_button("▶ Start", true, Action::Run, Some(t.url.clone()), cx));
        Some(
            div()
                .id("ticket-details")
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(400.))
                .flex()
                .flex_col()
                .bg(c(SIDE))
                .border_l_1()
                .border_color(c(LINE2))
                .occlude()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .px(px(14.))
                        .pt(px(12.))
                        .child(
                            div()
                                .font_family(self.font.clone())
                                .text_size(px(11.))
                                .text_color(c(DIM))
                                .child(t.key.clone()),
                        )
                        .child(div().flex_1())
                        .child(
                            button("ticket-close", "Close", false, true).on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.tickets.open = None;
                                    cx.notify()
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .px(px(14.))
                        .pt(px(8.))
                        .text_size(px(15.))
                        .text_color(c(BRIGHT))
                        .child(t.title.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .px(px(14.))
                        .pt(px(4.))
                        .pb(px(12.))
                        .text_size(px(12.))
                        .text_color(c(DIM_ON_SEL))
                        .child(meta.join(" · ")),
                )
                .child(
                    div()
                        .id("ticket-text")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(14.))
                        .py(px(12.))
                        .border_t_1()
                        .border_color(c(LINE))
                        .child(text),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .flex_none()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(12.))
                        .border_t_1()
                        .border_color(c(LINE))
                        .children(start)
                        .children(session)
                        .children(prs)
                        .child(open),
                )
                .into_any_element(),
        )
    }

    /// Shows a ticket's details, reading its text (`autopilot.sh ticket-text`) unless it's already in.
    pub(crate) fn open_ticket(&mut self, key: String, cx: &mut Context<Self>) {
        let reading =
            self.tickets.open.as_deref() == Some(key.as_str()) && self.tickets.text.is_none();
        let read = matches!(&self.tickets.text, Some((k, Ok(_))) if *k == key);
        self.tickets.picked = Some(key.clone());
        self.tickets.open = Some(key.clone());
        cx.notify();
        // A failed read goes again: that's what a second click is for.
        if reading || read {
            return;
        }
        // Not while Autopilot's files wait for an approval: autopilot.sh would refuse the read, and
        // switch itself off.
        if self.approval().is_some() {
            let why = "Approve Autopilot's changes to read this ticket".to_string();
            self.tickets.text = Some((key, Err(why)));
            return;
        }
        self.tickets.text = None;
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let asked = key.clone();
            let r = cx
                .background_executor()
                .spawn(async move { cli.autopilot(&["ticket-text".into(), asked]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Another ticket opened since: this one's text isn't what shows.
                if this.tickets.open.as_deref() == Some(key.as_str()) {
                    this.tickets.text = Some((key, r));
                    cx.notify()
                }
            });
        })
        .detach();
    }

    /// A card dropped on a column: shown there at once, moved on the tracker, then read again, so a
    /// refusal (said in the footer) puts it back.
    fn move_ticket(&mut self, key: String, to: &Lane, cx: &mut Context<Self>) {
        if to.tickets.iter().any(|t| t.key == key) {
            return;
        }
        // Its run moves the card itself, so a move here would only be undone later.
        if model::holding(self.items(), &key).is_some_and(model::run_going) {
            let why = format!("Blockodile is on {key}, and moves its card itself");
            return self.show(why, true, cx);
        }
        if to.status.is_empty() {
            let why = format!(
                "{} holds several statuses: move {key} in the tracker",
                to.name
            );
            return self.show(why, true, cx);
        }
        // A read under way started before this move, so its answer would put the card back.
        self.board_reads.again();
        let was = model::place_ticket(
            &mut self.board,
            &key,
            (to.status.clone(), to.ready, to.done),
        );
        self.tickets.picked = Some(key.clone());
        cx.notify();
        let (cli, status, moved) = (self.cli.clone(), to.status.clone(), key.clone());
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move { cli.autopilot(&["move".into(), moved, status]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = r {
                    // The read below can fail for the same reason, and would leave the card here.
                    if let Some(was) = was {
                        model::place_ticket(&mut this.board, &key, was);
                    }
                    this.show(e, true, cx);
                }
                this.read_board(cx);
            });
        })
        .detach();
    }

    /// Scrolls the picked card and its column into view.
    fn reveal_ticket(&self, lanes: &[Lane], key: &str) {
        let at = lanes
            .iter()
            .enumerate()
            .find_map(|(x, l)| Some((x, &l.name, l.tickets.iter().position(|t| t.key == key)?)));
        if let Some((x, name, y)) = at {
            self.tickets.row.scroll_to_item(x);
            self.tickets.column(name).scroll_to_item(y);
        }
    }

    /// The picked ticket, if it shows: a search can hide it, and a key mustn't act on a card that isn't
    /// there.
    fn picked_on_screen(&self) -> Option<BoardTicket> {
        let key = self.tickets.picked.as_ref()?;
        (self.lanes().into_iter())
            .flat_map(|l| l.tickets)
            .find(|t| &t.key == key)
    }

    /// Whether the keys are the board's (`project_page::board_has_keys`).
    pub(crate) fn board_keys(&self) -> bool {
        let tab = self.tickets.shown && self.chat_focused();
        crate::project_page::board_has_keys(self.page.as_ref(), tab, self.start.tab)
    }

    /// The board's keys, on the Board tab while its block is focused and on a project's page
    /// (`board_keys`): ←→↑↓ pick, ↵ reads, ⌘↵ starts, / finds, Esc
    /// closes. Whatever else is pressed goes on, except that a search takes what's typed.
    pub(crate) fn ticket_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        if !self.board_keys() {
            return false;
        }
        let m = &k.modifiers;
        let plain = !m.platform && !m.control && !m.alt;
        if self.tickets.finding {
            match k.key.as_str() {
                "escape" => {
                    self.tickets.find.clear();
                    self.tickets.finding = false;
                }
                "enter" => self.tickets.finding = false,
                "backspace" => _ = self.tickets.find.pop(),
                _ if plain => {
                    let Some(ch) = k
                        .key_char
                        .as_ref()
                        .filter(|c| !c.chars().any(char::is_control))
                    else {
                        return true;
                    };
                    self.tickets.find.push_str(ch);
                }
                _ => return false,
            }
            cx.notify();
            return true;
        }
        let step = match k.key.as_str() {
            "left" if plain => Some((-1, 0)),
            "right" if plain => Some((1, 0)),
            "up" if plain => Some((0, -1)),
            "down" if plain => Some((0, 1)),
            _ => None,
        };
        if let Some((dx, dy)) = step {
            let lanes = self.lanes();
            let to = model::board_step(&lanes, self.tickets.picked.as_deref(), dx, dy);
            if let Some(key) = &to {
                self.reveal_ticket(&lanes, key);
            }
            let open = self.tickets.open.is_some();
            match to {
                Some(key) if open => self.open_ticket(key, cx),
                Some(key) => self.tickets.picked = Some(key),
                None => {}
            }
            cx.notify();
            return true;
        }
        match k.key.as_str() {
            "escape" if self.tickets.open.is_some() => self.tickets.open = None,
            "/" if plain => self.tickets.finding = true,
            "enter" if m.platform => {
                let url = (self.picked_on_screen())
                    .filter(|t| t.ready && model::holding(self.items(), &t.key).is_none())
                    .map(|t| t.url);
                if url.is_some() {
                    self.act(Action::Run, url, cx);
                }
            }
            "enter" if plain => {
                if let Some(t) = self.picked_on_screen() {
                    self.open_ticket(t.key, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_s_board_starts_on_mine_and_no_project_s_shows_everyone() {
        let everyone: HashSet<String> = ["/b".to_string()].into();
        assert!(mine_of(Some(&"/a".to_string()), &everyone));
        assert!(!mine_of(Some(&"/b".to_string()), &everyone));
        assert!(!mine_of(None, &everyone), "no switch to turn it back");
    }

    #[test]
    fn a_claude_s_header_reads_chat_with_no_board_until_the_board_is_shown() {
        // (in the terminal's header, the terminal beside the chat block, the board shown)
        let reads = |terminal, beside, board| -> Vec<&str> {
            (header_tabs(true, terminal, beside, board).into_iter())
                .map(|(label, _)| label)
                .collect()
        };
        assert_eq!(reads(true, true, false), ["Chat"], "the terminal's header");
        assert_eq!(
            reads(false, false, true),
            ["Board", "Chat"],
            "the board in the terminal's place (⌘K Team board)"
        );
        assert_eq!(
            reads(false, false, false),
            ["Terminal", "Chat"],
            "the chat view in the terminal's place: one Chat tab, its own"
        );
        assert_eq!(
            reads(false, true, false),
            ["Chat"],
            "a chat laid out beside the terminal"
        );
        assert_eq!(reads(false, true, true), ["Board", "Chat"], "and its board");
    }

    #[test]
    fn wiki_keeps_the_standalone_session_tab_and_never_adds_a_chat_tab() {
        for (claude, label) in [(true, "Chat"), (false, "Terminal")] {
            let tabs = header_tabs(claude, true, true, false);
            assert_eq!(tabs, [(label, None)]);
            assert_eq!(wiki_at(&tabs, true), Some(1));
        }
    }

    #[test]
    fn a_project_wiki_is_reachable_in_the_default_terminal_and_in_chat() {
        for terminal in [true, false] {
            let tabs = header_tabs(true, terminal, true, false);
            assert!(wiki_at(&tabs, true).is_some());
            assert!(wiki_at(&tabs, false).is_none());
        }
    }

    #[test]
    fn the_wiki_tab_goes_before_chat_else_last() {
        let at = |claude, beside, board| {
            wiki_at(&header_tabs(claude, false, beside, board), true).unwrap()
        };
        assert_eq!(at(true, true, true), 1, "Board, Wiki, Chat");
        assert_eq!(at(true, false, false), 1, "Terminal, Wiki, Chat");
        assert_eq!(at(true, true, false), 0, "Wiki, Chat");
        assert_eq!(at(false, false, true), 2, "Board, Terminal, Wiki");
    }

    #[test]
    fn another_agent_s_or_a_shell_s_is_a_terminal_and_each_tab_asks_for_its_own() {
        assert_eq!(header_tabs(false, true, true, false), [("Terminal", None)]);
        // What each tab asks `show_tab` for: the board, the terminal, the chat view.
        assert_eq!(
            header_tabs(false, false, false, true),
            [("Board", Some(true)), ("Terminal", None)]
        );
        assert_eq!(
            header_tabs(true, false, true, true),
            [("Board", Some(true)), ("Chat", Some(false))]
        );
    }
}

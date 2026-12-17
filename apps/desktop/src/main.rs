//! The Blockodile window: Herdr's projects and panes and Autopilot's runs in one place.
//! A sidebar of projects, each with its tickets and sessions, the selected one's terminal, what needs
//! you, and Autopilot's queue.

mod automations;
mod bar_panel;
mod board;
mod board_view;
mod branch;
mod branch_view;
mod chat;
mod chat_view;
mod cli;
mod cost;
mod dock;
mod files;
mod files_view;
mod findings;
mod grid;
mod herdr;
mod install;
mod instance;
mod launchers;
mod layouts;
mod login;
mod menu;
mod model;
mod modules;
mod palette;
mod pr;
mod pr_view;
mod processes;
mod project_page;
mod project_settings;
mod projects;
mod qa;
mod queue;
mod queue_page;
mod readiness;
mod reply;
mod review;
mod review_view;
mod rules;
mod rules_view;
mod settings;
mod settings_view;
mod setup;
mod skills;
mod spec_edit;
mod specs;
mod status_bar;
mod terminal;
mod ticket_board;
mod ticket_spec;
mod usage;
mod web;
mod welcome;
mod wiki;
mod wiki_view;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Application, Bounds, ClickEvent, Context, Div,
    DragMoveEvent, ElementId, EmptyView, Entity, FocusHandle, FontWeight, Image, ImageFormat,
    KeyDownEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent, PathPromptOptions, Rgba,
    ScrollHandle, SharedString, Stateful, Subscription, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions, canvas, div, ease_out_quint, img, point, prelude::*, px, relative,
    rgb, rgba, size, svg,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use cli::Cli;
use grid::{Dir, Grid};
use layouts::Layouts;
use model::{Action, Item, Mark};
use terminal::TerminalView;

const POLL: Duration = Duration::from_secs(2);
/// How often the modules dir is read again (the docs: an edit "shows up in about a second").
const MODULES_EVERY: Duration = Duration::from_secs(1);
const FLASH: Duration = Duration::from_secs(5);
/// How often the window asks which finished items' PRs ended (`mark_ended_if_due`).
const ENDED_EVERY: Duration = Duration::from_secs(60);
/// Monospace fonts in order of preference; the Nerd Font ones draw prompt icons.
const FONTS: [&str; 4] = [
    "JetBrainsMono Nerd Font Mono",
    "JetBrains Mono",
    "MesloLGLDZ Nerd Font Mono",
    "Menlo",
];
/// Rows and blocks whose source failed its last read.
const STALE: f32 = 0.45;

// blockodile.dev's palette: neutral near-black greys and one lime accent.
const BG: u32 = 0x0a0a0a;
const SIDE: u32 = 0x121212;
const PANEL: u32 = 0x0e0e0e;
const LINE: u32 = 0x232323;
const LINE2: u32 = 0x303030;
const FG: u32 = 0xd0d0d0;
const BRIGHT: u32 = 0xf2f2f2;
// The picture's dim grey is #666666; at the window's 11–12 px it fails WCAG AA (3.3:1), so lighter.
const DIM: u32 = 0x808080;
/// Dim text on the selected row's lighter grey.
const DIM_ON_SEL: u32 = 0xa8a8a8;
const LIME: u32 = 0xb4ee35;
const OLIVE: u32 = 0x34440f;
const AMBER: u32 = 0xf2c14e;
const RED: u32 = 0xff6b5e;
/// The docs' blue dot: an agent answered while another terminal was shown.
const BLUE: u32 = 0x5ea8ff;
const SEL: u32 = 0x232323;
const HOVER: u32 = 0x1b1b1b;
const INK: u32 = 0x0a0a0a;
const DROPPED: u32 = 0x7a3a33;
/// The focused block's border: the lime, quieter than a full stroke around a whole block.
const FOCUS: u32 = 0xb4ee3570;
/// The sidebar's tree columns, after a header's or row's 6 px padding: a project's chevron over its
/// sessions' marks (or numbers)…
const TREE_LEAD: f32 = 16.;
/// …its folder over their agent icons…
const TREE_ICON: f32 = 15.;
/// …and the gap between columns, so its name sits over theirs.
const TREE_GAP: f32 = 7.;
/// The sidebar's width: a ticket's row holds its name and what it needs from you at its end.
const SIDEBAR: f32 = 280.;
/// A folded block's bar height (`fold_room`): a block's header, its borders and the block's padding.
const TERMINAL_BAR: f32 = 40.;

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
enum Sel {
    Pane(String),
    Item(String),
}

/// What a block of the grid shows.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
enum Block {
    /// The selected session's terminal.
    Session,
    /// The selected session's agent as a chat (`chat_view.rs`): its conversation, and a line to it.
    Chat,
    /// A shell of its own, added from ⌘K (Add Shell command, or a module): a Herdr `block` tab in the selected session's workspace,
    /// in that session's grid. It keeps running while another session is shown.
    Shell {
        pane: String,
        tab: String,
        /// The module it runs (`modules.rs`), named in its header; none for a plain shell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        module: Option<String>,
        /// A command typed for it with Change command: run instead of its module's, restarts too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// A shell asked of Herdr and not there yet, by a number of this window's; in the start layout,
    /// a place a new session fills with a shell.
    Opening(u64),
    /// A web module (`web.rs`), by its id and a number of its own in its grid (a module can be
    /// added twice). Its page lives while its grid is shown.
    Web { module: String, n: u64 },
}

/// What a ⌘K palette entry does.
#[derive(Clone, PartialEq, Debug)]
enum Cmd {
    Select(Sel),
    Grid(GridKey),
    /// The terminal or the chat: focuses it, or brings it back by splitting the focused block.
    Show(Block),
    /// Layout: … applies `template` (the one shown: what was confirmed is what runs) to the shown
    /// grid; `closes`: how many of its shells have no slot in it (asked first).
    ApplyLayout {
        template: layouts::Template,
        closes: usize,
        /// The commands it runs that aren't built in (asked first: `layouts.json` can be planted).
        runs: Vec<String>,
    },
    PinLayout(String),
    /// move <block> <zone> [WxH]: the block to `to`, trading rects with the block there.
    Move {
        block: Block,
        to: grid::Rect,
    },
    /// Save layout as template: the palette asks for the name…
    NameLayout,
    /// …and the grid is saved under it.
    SaveLayout(String),
    /// Rename session / project: the palette asks for the name, starting from the one shown…
    Rename(Naming, String),
    /// …and herdr is told it (a block's command: it's kept and run).
    Renamed(Naming, String),
    /// Runs this command again in shell block `pane` (its program exited): the one shown whole when
    /// armed, not re-read.
    Restart(String, String),
    DeleteLayout(String),
    NewProject,
    /// Show in folder · <project>: its folder in Finder.
    RevealProject(String),
    /// Copy path · <project> (a session's folder, Copy branch · <branch> too).
    CopyPath(String),
    /// A link in the browser: a selected ticket's or its pull request's, a board card's, a
    /// project's repository.
    OpenLink(String),
    /// Remove from list · <ticket>: off the window's lists, kept on its tracker (`hide_item`).
    HideItem(String),
    /// Show hidden tickets: every ticket taken off the list is back.
    ShowHidden,
    /// Move to <column> · <ticket>: its card on the tracker's board, by its key and the column's
    /// name (`move_ticket_to`).
    MoveTicket(String, String),
    /// Open details · <ticket>: a board card's details (`open_ticket`).
    TicketDetails(String),
    /// Remove project: <name>, a project herdr dropped: its row goes for good.
    RemoveProject(projects::Project),
    /// Remove project: <name> (closes its sessions and shells), a project Herdr has, by workspace
    /// id and label (`close_project`).
    CloseProject(String, String),
    /// Remove project and delete its tickets: <name>: the Remove project it names (`CloseProject` or
    /// `RemoveProject`), then its repository's unfinished tickets deleted and it out of Autopilot's
    /// settings (`forget_project`).
    ForgetProject(String, Box<Cmd>),
    /// Adds a block running this module.
    AddModule(modules::Module),
    /// Opens Settings.
    Settings,
    /// New: <name>, a launcher: a terminal in the selected session's project, running its command.
    Launch(launchers::Launcher),
    /// Start <name> here: a launcher run in the chat's session, a plain shell's (its agent chip).
    StartAgent(launchers::Launcher),
    /// A model or effort for the `claude` the chat's plain shell starts (`--effort high`).
    StartFlag(String),
    Sidebar,
    /// The next (true) or previous project's first session.
    Project(bool),
    /// Closes this pane (herdr `pane close`), its agent with it: asked first.
    CloseSession(String),
    /// Moves the selected session (true: up) or its project one place in herdr's order.
    MoveSession(bool),
    MoveProject(bool),
    /// A new terminal in the selected session's project.
    NewTerminal,
    /// Re-runs Settings → General's Health checks and says what they found.
    Setup,
    /// Installs Blockodile for you, no password (`install_blockodile`).
    Install,
    /// The chat block's Board tab (`ticket_board.rs`).
    Board,
    /// A project's page, by its workspace: its board and the box where Claude adds or changes its
    /// tickets (`project_page.rs`).
    ProjectPage(String),
    /// A project's own page in Settings, by its workspace (`project_settings.rs`).
    ProjectSettings(String),
    /// The Queue page: every ticket Blockodile holds (`queue_page.rs`).
    QueuePage,
    /// The welcome guide (`welcome.rs`).
    Welcome,
    /// The Usage page (`usage.rs`).
    Usage,
    /// The Automations page (`automations.rs`).
    Automations,
    /// The Changes tab: the selected ticket's pull request, read in the window (`pr_view.rs`).
    Changes,
    /// Approves the pull request at this link, as the owner, of this head commit (the one on screen).
    PrApprove(String, String),
    /// Merges it, only at this head commit: the person's own click, asked first.
    PrMerge(String, String),
    /// Review: selects the ticket or review with this id and opens its Changes tab.
    Review(String),
    /// A task board command (`board_view.rs`).
    Tasks(settings::BoardKey),
    /// Opens or closes a dock panel (`dock.rs`)…
    Panel(dock::Panel),
    /// …and Queue a task for the agent: the TODO list's line.
    Queue,
    /// Opens a spec of the Specs panel, or (none) goes back to its list.
    Spec(Option<String>),
    /// Opens a file of the Files panel, or (none) goes back to its tree…
    File(Option<String>),
    /// …and shows the changed files only (true), or all.
    Changed(bool),
    /// Opens or closes a folder of the Files panel's tree.
    Dir(String),
    /// Comment on the lines picked in the Files panel's file…
    Comment,
    /// …and send the project's comments to its agent.
    SendReview,
    /// Types this into the chat's agent: its model chip's `/model <alias>` and `/effort <level>`.
    Prompt(String),
    /// A title bar chip's step: push, pull, open the PR… (`branch_view.rs`).
    Git(branch::Step),
    StartCopied,
    Autopilot(Action),
    /// The menu bar app's at-once limits: `model::LIMITS`' lane (tickets 0, reviews 1), and how many.
    AtOnce(usize, u32),
    /// Opens Autopilot's own log.
    AutopilotLog,
    /// An action on the selected item: `autopilot.sh <action> <id>`.
    Item(Action, String),
    Quit,
}

impl Cmd {
    /// Takes ↵ twice: ⌘K is a terminal's "clear", and a habitual ⌘K then `ls⏎` must not close a
    /// shell (its best match), stop Autopilot, quit, start a ticket or act on the selected one.
    /// A layout is asked first only when it closes a shell or runs a command not built in.
    fn risky(&self) -> bool {
        if let Cmd::ApplyLayout { closes, runs, .. } = self {
            return *closes > 0 || !runs.is_empty();
        }
        // A launcher of a command not the defaults' shows it first (anything can write ~/.config).
        if let Cmd::Launch(l) | Cmd::StartAgent(l) = self {
            return !launchers::trusted(l);
        }
        if let Cmd::Git(s) = self {
            return s.risky();
        }
        matches!(
            self,
            Cmd::Grid(GridKey::Close)
                | Cmd::Quit
                | Cmd::Autopilot(Action::Pause | Action::Next)
                | Cmd::AtOnce(_, 1..)
                | Cmd::StartCopied
                | Cmd::Item(..)
                | Cmd::PrMerge(..)
                // A review posted as the owner, from ⌘K or a right-click.
                | Cmd::PrApprove(..)
                | Cmd::HideItem(_)
                // It writes to the tracker, and "done" typed in ⌘K finds Move to Done.
                | Cmd::MoveTicket(..)
                | Cmd::AddModule(_)
                | Cmd::Restart(..)
                | Cmd::DeleteLayout(_)
                | Cmd::RemoveProject(_)
                | Cmd::CloseProject(..)
                | Cmd::ForgetProject(..)
                | Cmd::CloseSession(_)
        )
    }
}

/// A palette entry: what it says, its kind and key (dim, on the right), what it does.
#[derive(Clone, PartialEq, Debug)]
struct Entry {
    label: String,
    kind: &'static str,
    keys: Option<String>,
    cmd: Cmd,
}

impl Entry {
    fn new(label: impl Into<String>, kind: &'static str, keys: Option<&str>, cmd: Cmd) -> Self {
        let (label, keys) = (label.into(), keys.map(String::from));
        Entry {
            label,
            kind,
            keys,
            cmd,
        }
    }

    /// What a query is matched against: a row's number first (typing "4" finds ⌘4's row), then the
    /// label, then the kind (typing "ticket" lists them).
    fn haystack(&self) -> String {
        // A row's jump chord ends in its number (⌘4, or ⌃4 with Ctrl as mod).
        let n = (self.keys.as_deref())
            .map(|k| k.trim_start_matches(|c: char| !c.is_ascii_digit()))
            .filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_digit()));
        format!("{} {} {}", n.unwrap_or_default(), self.label, self.kind)
    }
}

/// The open ⌘K palette: what has been typed, the picked entry (an entry, not a place: a poll can
/// change the list), whether ↵ was pressed once on a risky one, and which opening this is (its
/// fade-in plays once per opening).
struct Palette {
    query: String,
    picked: Option<Cmd>,
    armed: bool,
    opened: u64,
    /// A name is being typed (Save layout as template, Rename): what is typed is the name.
    naming: Option<Naming>,
}

/// What the palette's typing names. The palette gives way to a field (the docs: "There is no second
/// prompt widget").
#[derive(Clone, Debug, PartialEq)]
enum Naming {
    /// Save layout as template: the titlebar's field.
    Layout,
    /// Rename session / project: the pane's or workspace's sidebar row becomes the field.
    Session(String),
    Project(String),
    /// Change command for shell block `pane`: the titlebar's field.
    Command(String),
    /// Request changes on the pull request at this link: what should change, in the titlebar's
    /// field (`pr_view.rs`).
    Changes(String),
    /// Your comment on a line of the pull request at this link (`findings.rs`, #156): its file and
    /// the line on the diff's new side.
    Comment(String, String, usize),
    /// What the reviews of the pull request at this link should look at (#16): kept with its
    /// findings, for the next review's prompt.
    Focus(String),
}

impl Palette {
    /// A click on `cmd`: a risky one not armed yet is armed, as the first ↵ arms it, so its
    /// confirmation (a module's whole command) shows before the second runs it.
    fn press(&mut self, cmd: Cmd) -> Option<Cmd> {
        let naming = match &cmd {
            Cmd::NameLayout => Some((Naming::Layout, String::new())),
            Cmd::Rename(n, shown) => Some((n.clone(), shown.clone())),
            _ => None,
        };
        if let Some((n, start)) = naming {
            (self.naming, self.picked, self.armed) = (Some(n), None, false);
            self.query = start;
            return None;
        }
        if cmd.risky() && !(self.armed && self.picked.as_ref() == Some(&cmd)) {
            (self.picked, self.armed) = (Some(cmd), true);
            return None;
        }
        Some(cmd)
    }
}

/// What a grid chord does (its chords: `settings::Keys`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum GridKey {
    Focus(Dir),
    Swap(Dir),
    Full,
    /// Zoom in (true) or out one level.
    Zoom(bool),
    NewShell,
    Reset,
    Close,
}

/// What the digits typed while the overlay modifier is held do (blockodile.dev's
/// /docs/keyboard/sessions): jump now, wait for a longer number, or nothing.
#[derive(Debug, PartialEq)]
enum Jump {
    Now(usize),
    Wait,
    Nothing,
}

/// A first digit that can't begin a longer number jumps at once; one that could (1 with 12
/// sessions) waits for the next digit, the modifier's release or a short pause.
fn jump_step(digits: &str, count: usize) -> Jump {
    let Ok(n) = digits.parse::<usize>() else {
        return Jump::Nothing;
    };
    if n == 0 || n > count {
        return Jump::Nothing;
    }
    if n * 10 <= count {
        Jump::Wait
    } else {
        Jump::Now(n)
    }
}

/// How long a number that could grow waits for its next digit.
const JUMP_PAUSE: Duration = Duration::from_millis(700);

/// A session's sidebar row being dragged, with its name for the ghost.
#[derive(Clone)]
struct SessionDrag {
    pane: String,
    name: SharedString,
}

/// A project being dragged by its sidebar header.
#[derive(Clone)]
struct ProjectDrag {
    workspace: String,
    name: SharedString,
}

/// What follows the pointer while a sidebar row or header is dragged: its name.
struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(3.))
            .rounded(px(3.))
            .bg(c(SEL))
            .border_1()
            .border_color(c(LIME))
            .text_color(c(BRIGHT))
            .text_size(px(12.))
            .child(self.0.clone())
    }
}

/// A corner grip being pulled: block `block`'s corner on sides `h` (left or right) and `v`.
#[derive(Clone)]
struct Corner {
    block: Block,
    h: Dir,
    v: Dir,
}

/// A block's name for element ids: the same wherever it moves in the grid.
fn block_key(b: &Block) -> SharedString {
    match b {
        Block::Session => "session".into(),
        Block::Chat => "chat".into(),
        Block::Shell { pane, .. } => format!("shell-{pane}").into(),
        Block::Opening(n) => format!("opening-{n}").into(),
        Block::Web { n, .. } => format!("web-{n}").into(),
    }
}

/// How long a block takes to glide to its new place.
const GLIDE: Duration = Duration::from_millis(170);
// A terminal gliding into a zoomed view passes through sizes that must not reach Herdr (`blocks`).
const _: () = assert!(GLIDE.as_millis() < terminal::SETTLE.as_millis());

/// The session on screen: the selected one while the grid shows its terminal block or its chat (with
/// neither, its agent finishing is answered unseen, as for any other).
fn on_screen<'a>(selected: Option<&'a Sel>, grid: &Grid<Block>) -> Option<&'a str> {
    let shows = |b: &Block| matches!(b, Block::Session | Block::Chat);
    match selected? {
        Sel::Pane(p) if grid.blocks.iter().any(|(b, _)| shows(b)) => Some(p),
        _ => None,
    }
}

/// Chat + terminal (`layouts::CHAT_TERMINAL`), ThinkRail's, the default until 2026-11-09: the chat
/// on top, the session's terminal under it, which has the keys.
fn chat_terminal_grid() -> Grid<Block> {
    let rect = |x, y, w, h| grid::Rect { x, y, w, h };
    Grid {
        blocks: vec![
            (Block::Chat, rect(0, 0, 12, 4)),
            (Block::Session, rect(0, 4, 12, 2)),
        ],
        focus: 1,
        full: false,
        zoom: 0,
    }
}

/// A sidebar row; its number is its place in the whole list.
struct Row {
    sel: Sel,
    mark: Mark,
    /// A session's agent icon (`dock::agent_icon`); a ticket's row has none.
    icon: Option<&'static str>,
    key: String,
    title: String,
    /// A ticket's, review's or fix round's sidebar row shows this instead of `key` over `title` (⌘K
    /// still lists it by those).
    item: Option<ItemRow>,
}

struct ItemRow {
    /// Its first line (`model::row_name`).
    name: String,
    /// What it is doing, in words (`model::row_says`).
    says: String,
    /// What it asks of you: the chip at the row's end.
    needs: Option<model::Needs>,
    /// The item the chip acts on: its conversation's active run (`model::thread_active`).
    active: String,
}

/// The sidebar's last group: the tickets, reviews and fix rounds of no project here.
const OTHER: &str = "other";

/// A sidebar line: a group's header with how many rows it holds, a project's Board, or a row with
/// its number.
enum Line {
    Header(String, usize),
    Board(String),
    Row(usize, Row),
}

/// The sidebar's lines (ThinkRail's tree): a header where each group starts, then a project's Board
/// and its rows unless it is folded. A row keeps its place in the whole list, so the numbers don't
/// move when one folds.
fn sidebar_lines(rows: Vec<(String, Row)>, folded: &HashSet<String>) -> Vec<Line> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (g, _) in &rows {
        *counts.entry(g.clone()).or_default() += 1;
    }
    let (mut lines, mut group) = (Vec::new(), None);
    for (n, (g, row)) in rows.into_iter().enumerate() {
        if group.as_ref() != Some(&g) {
            lines.push(Line::Header(g.clone(), counts[&g]));
            if g != OTHER && !folded.contains(&g) {
                lines.push(Line::Board(g.clone()));
            }
            group = Some(g.clone());
        }
        if !folded.contains(&g) {
            lines.push(Line::Row(n + 1, row));
        }
    }
    lines
}

/// What opening a project does once Herdr made it: shows its new session, asks where its tickets
/// are (New project), or shows its board (a kept project's Board row).
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Session,
    Tickets,
    Board,
}

/// A kept project's group (one Herdr dropped, `kept_project`): its name and folder, as a kept project
/// is (two can share a folder; a name has no line break), so it keeps its Board and its own tickets
/// with no session open (#35).
const KEPT: &str = "kept:";
fn kept_group(k: &projects::Project) -> String {
    format!("{KEPT}{}\n{}", k.label, k.folder)
}

/// Where the sidebar files an item (`model::item_project`): Herdr's projects first, then the kept ones.
fn homes<'a>(
    live: Vec<(&'a str, Option<&'a str>)>,
    kept: &'a [(String, Option<&'a str>)],
) -> Vec<(&'a str, Option<&'a str>)> {
    live.into_iter()
        .chain(kept.iter().map(|(g, r)| (g.as_str(), *r)))
        .collect()
}

/// The sidebar's rows as (group, row), from Herdr's projects, each with its sessions' rows, and
/// Autopilot's items, each with the project it is in: a project's items lead its group, in the order
/// given, then its sessions; the items of no project come last, under `OTHER`. A project with no
/// session to show still lists its items.
fn grouped(projects: Vec<(&str, Vec<Row>)>, items: Vec<(Option<&str>, Row)>) -> Vec<(String, Row)> {
    let mut rows = Vec::new();
    let mut rest = items;
    for (id, sessions) in projects {
        let (own, others): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|(home, _)| *home == Some(id));
        rest = others;
        let own = own.into_iter().map(|(_, row)| row);
        rows.extend(own.chain(sessions).map(|row| (id.to_string(), row)));
    }
    rows.extend(rest.into_iter().map(|(_, row)| (OTHER.to_string(), row)));
    rows
}

/// A project's first session in the sidebar's rows, past the tickets that lead its group.
fn first_session<'a>(rows: &'a [(String, Row)], project: &str) -> Option<&'a Sel> {
    (rows.iter())
        .find(|(g, r)| g == project && matches!(r.sel, Sel::Pane(_)))
        .map(|(_, r)| &r.sel)
}

/// A plain shell's pane, folder and picked model: what its start chip was read for.
type StartKey = (String, Option<String>, Option<String>);

struct Desktop {
    cli: Arc<Cli>,
    autopilot: Option<model::Snapshot>,
    herdr: herdr::Snapshot,
    autopilot_error: Option<String>,
    herdr_error: Option<String>,
    /// The Herdr server this window started (kept to reap it and to read why it stopped), how many
    /// starts were tried, when the next may be, and why the last one stopped.
    herdr_server: Option<(Child, PathBuf)>,
    herdr_attempts: u32,
    herdr_next_start: Option<Instant>,
    herdr_exit: Option<String>,
    /// One read at a time, as in the menu bar app: a slow `json` must not stack up behind the timer.
    /// A refresh asked for meanwhile (after an action) runs once the read in flight lands.
    loading: bool,
    stale: bool,
    /// The number of the last read started: an action's button stays disabled until a read made
    /// after it finished has landed.
    reads: u64,
    pending: model::Pending,
    /// A sidebar move: in flight (`u64::MAX`), else the read that must land before the next, as
    /// `pending`'s. A move is worked out from the last read, which still shows the order before it.
    moving: Option<u64>,
    selected: Option<Sel>,
    /// The item picked to select a conversation (a Queue row's run), kept as `select` gives the
    /// conversation's head to `selected`: Alt+↑/↓ moves the run that was picked.
    picked: Option<String>,
    /// The shown grid, `grid_of`'s: the selected session's once it has been read. The other
    /// sessions' grids and the start layout are in `layouts`, saved each poll they changed (`saved`
    /// is what was last written), on Save layout and when the window goes.
    grid: Grid<Block>,
    grid_of: Option<Sel>,
    layouts: Layouts,
    saved: String,
    /// New: <name> in ⌘K (`launchers.rs`), and what was last said about their file.
    launchers: Vec<launchers::Launcher>,
    launchers_said: Option<String>,
    /// The projects' folders, and the ones herdr dropped (`projects.rs`), with what was last written.
    projects: projects::Projects,
    /// The projects whose folder is gone, by folder, worked out at each Herdr read (`projects_seen`).
    gone: BTreeMap<String, projects::Gone>,
    projects_saved: String,
    /// The projects being opened (a second + on one while it opens does nothing)…
    opening: HashSet<projects::Project>,
    /// …and the first poll whose snapshot can have the last one opened: an earlier one would drop it.
    projects_from: u64,
    /// The projects whose rows (tickets and sessions) the sidebar hides (their header's chevron), for
    /// this run only.
    folded: HashSet<String>,
    /// Whether the sidebar lists Autopilot's finished items whose PR is over, for this run only.
    show_over: bool,
    /// The streams of the grid's shell blocks, by pane.
    shells: HashMap<String, (Entity<TerminalView>, Subscription)>,
    /// The pages of the grid's web blocks, by number, or why one couldn't open (said in its block).
    webs: HashMap<u64, Result<web::Web, String>>,
    /// The ticket or SPEC.md being edited in the Specs panel (#158).
    spec_edit: Option<spec_edit::Edit>,
    /// A view the keyboard was on was replaced or went (in a poll, which has no window): the next frame
    /// gives the focused block the keyboard again.
    refocus: bool,
    palette: Option<Palette>,
    /// Settings, while it is open (`settings_view.rs`).
    settings: Option<settings_view::Page>,
    /// Panes whose agent answered while another was shown (`herdr::answered`), and each pane's
    /// status at the last read it is worked out from.
    answered: HashSet<String>,
    /// Each session's terminal, folded to a bar under the block above it or opened, as last set by
    /// hand; none set: open (`folded_in`).
    folds: HashMap<Sel, bool>,
    /// The panes this window typed `claude` into (New: Claude, or the chat's start of a launcher
    /// running it), an agent's before Herdr names it.
    started_claude: HashSet<String>,
    /// The panes shown once this run (`start_claude_once`): a session's terminal gets Claude Code
    /// started at its first show only, so one /exit'ed to use its shell isn't started again.
    shown_once: HashSet<String>,
    /// The PATH of the user's login shell (`launchers::login_path`, the window's own if it can't
    /// say), read once at start as a session's shell has it: the chat's agent chip offers the
    /// launchers on it. None until it's read.
    agent_path: Option<String>,
    /// The panes the chat started an agent in (↵, Send or Start <name> here): its name, and when.
    starting: HashMap<String, (String, Instant)>,
    /// What `claude` would start on in the chat's plain shell, with that shell's pane, folder and
    /// picked model: its agent chip draws it as the model chip (`chat::start_status`).
    start_status: Option<(StartKey, chat::Status)>,
    /// The flags picked on a plain shell's Claude chip, by pane (`--model opus`, `--effort high`):
    /// what ↵ starts it with.
    start_flags: HashMap<String, Vec<String>>,
    /// Autopilot in the macOS menu bar (`status_bar`), and its panel's tab (`bar_panel`: tickets 0,
    /// reviews 1, done 2).
    bar: Option<status_bar::Bar>,
    bar_tab: usize,
    /// The repos folded shut in the panel's My open PRs.
    bar_folded: HashSet<String>,
    /// This window, which the panel's Open selects in.
    main_window: gpui::AnyWindowHandle,
    /// The binary Blockodile's login item starts (`login::starts`): this one when Settings →
    /// General's Open at login is on.
    start_at_login: Option<String>,
    /// The shown grid's command blocks whose program exited (their shell is in front again), from the
    /// last read: their slim bar offers restart / change command (the docs).
    exited: HashSet<String>,
    /// What this window last typed into each shell block, and the read from which its exit may show
    /// (`u64::MAX` while it's typed in; see `exit_shows`). Restart runs that command in one click.
    runs: HashMap<String, (String, u64)>,
    statuses: HashMap<String, String>,
    /// The sidebar is hidden (mod+b).
    sidebar_hidden: bool,
    /// Setup's herdr row: its version, or what's wrong (none until checked).
    setup_herdr: Option<Result<String, String>>,
    /// Health's Policy hook row (`install::health`); None: still checking.
    setup_policy: Option<Result<String, String>>,
    /// Install, the Lock or Unlock was clicked and hasn't finished.
    installing: bool,
    /// What the installed CLI said of the Lock (`install::lock`): Safety's button says what it does.
    setup_lock: install::Lock,
    /// Where the blocks are placed and where the running glide started, and when it started. The
    /// window drives it (block ids stay the same, so lists keep their scroll as blocks move).
    glide: grid::Glide<Block>,
    moved_at: Instant,
    /// How many times the palette was opened.
    palettes: u64,
    /// The tracker's tickets for the chat block's Board tab and the panel's Tickets tab
    /// (`ticket_board.rs`), read when either opens, on Refresh and when tickets may have moved
    /// (`autopilot.sh board all` asks the tracker, so it isn't polled): None while a read runs.
    board: Option<Result<Vec<model::BoardTicket>, String>>,
    board_reads: model::BoardReads,
    /// When this window's binary was written as it started (`install::newer_app`).
    app_written: Option<std::time::SystemTime>,
    /// Tickets may have moved since the last read, which started then (`read_board_if_due`).
    board_stale: bool,
    board_read_at: Option<Instant>,
    /// When the last `autopilot.sh ended` started, and whether it still runs.
    ended_at: Option<Instant>,
    ending: bool,
    /// The failed read the footer says, so a good one can take it away.
    board_said: Option<String>,
    /// The last failure of `autopilot.sh ended` the footer said (`mark_ended_if_due`).
    ended_said: Option<String>,
    window_active: bool,
    /// The sum the approval first showed (`model::approving`).
    approving: Option<String>,
    tickets: ticket_board::TicketBoard,
    /// The Changes tab: the selected ticket's pull request (`pr_view.rs`).
    changes: pr_view::Changes,
    wiki: wiki_view::WikiTab,
    /// Each ticket's text as its tracker gave it, by its key, for the Specs panel
    /// (`ticket_spec.rs`). And whether the panel was opened for a ticket once this run.
    ticket_specs: HashMap<String, model::SpecRead>,
    spec_offered: bool,
    /// What each ticket's pull request costs at API prices (`cost.rs`), by its id: what it was read
    /// for (its runs' statuses and its branches) and the cost, None before the first read lands
    /// and when no transcript has a message of it.
    pr_costs: HashMap<String, (String, Option<cost::Cost>)>,
    /// The selected running ticket's worktrees with their branches, by its id (`refresh`): its page,
    /// which has them once it stops, isn't read while its log grows.
    run_trees: Option<(String, model::Worktrees)>,
    /// A project's page in place of the blocks, and its box (`project_page.rs`).
    page: Option<project_page::Page>,
    /// The Usage page's period and its last read (`usage.rs`).
    usage: usage::State,
    /// The Automations page: the engine's list, and the view shown (`automations.rs`).
    automations: automations::State,
    readiness: readiness::State,
    processes: processes::State,
    start: project_page::Start,
    /// The chat block's Claude session and its transcript as read so far, each session's draft (by
    /// pane), and its scroll (kept at the newest line as lines come).
    chat: Option<(String, chat::Reader)>,
    /// The chat's lines with what the rules said of its calls (#157, `chat::with_rules`), made again
    /// when its lines or the hook's log change.
    chat_shown: Vec<chat::Line>,
    /// The selected conversation's other runs' transcripts by session (`read_rounds`), and each
    /// run's session with its header, in the conversation's order (#68).
    chat_rounds: HashMap<String, chat::Reader>,
    chat_heads: Vec<(String, String)>,
    chat_drafts: HashMap<String, String>,
    chat_scroll: ScrollHandle,
    /// The right-hand dock's open panels (`dock.rs`), the TODO queues as last read, the task being
    /// typed for one, and the sends not yet seen taken (by terminal).
    dock: Vec<dock::Panel>,
    /// The Queue panel's Earlier shows all, not only the newest few (`queue_page.rs`).
    queue_all_earlier: bool,
    queue: queue::Queues,
    queue_typing: Option<(String, String)>,
    queue_waiting: HashMap<String, Instant>,
    /// The Specs panel's project, its specs and the one open; when they were last looked for, and
    /// whether a look is running.
    specs: Option<specs::Shown>,
    specs_at: Option<Instant>,
    specs_reading: bool,
    /// The Files panel's project, marks, folders and open file; when they were last read, and
    /// whether a read is running.
    files: Option<files::Shown>,
    files_at: Option<Instant>,
    files_reading: bool,
    /// The review comments as last read (`review_view.rs`), and the one being typed with its
    /// project.
    reviews: review::Reviews,
    review_typing: Option<(String, review::Comment)>,
    /// A review send is out: a second press waits for it.
    review_sending: bool,
    /// What's wrong with queue.json, while it is: nothing is sent meanwhile.
    queue_problem: Option<String>,
    /// The TODO line closes when the window's keys go elsewhere (a terminal, a sidebar pick).
    _blur: Subscription,
    /// The title bar's branch, remote and PR of the selected session (`branch_view.rs`); whether
    /// git's read and gh's are running, and a forced one asked meanwhile; the step running (one at
    /// a time) and its folder.
    branch: Option<branch::Shown>,
    branch_reading: bool,
    pr_reading: bool,
    branch_again: bool,
    branch_busy: Option<(String, branch::Step)>,
    /// The right-click menu open (`menu.rs`).
    menu: Option<menu::Menu>,
    /// The Rules panel's feed (`rules_view.rs`), when it was last read, and whether a read runs.
    rules: Option<rules::Feed>,
    rules_at: Option<Instant>,
    rules_reading: bool,
    /// The docs' task board while it is open (`board_view.rs`), and tasks.json as last read.
    task_board: Option<board_view::Shown>,
    tasks: board::Tasks,
    /// Tasks with a start, PR or merge in flight, and the first read that can list a session just
    /// started (as `projects_from`: an earlier one would close its task).
    task_busy: HashSet<String>,
    tasks_from: u64,
    /// The folder panel of + New project is open: gpui's panel is modeless, so a second click would
    /// open a second one and make the project twice.
    picking: bool,
    /// The overlay modifier is held alone: the sidebar shows every row's number. `digits` is
    /// the number typed so far, `jumps` counts them (a pause's timer jumps only if none came since).
    numbering: bool,
    digits: String,
    jumps: u64,
    /// The modules dir's modules, read at launch, each second and when ⌘K opens, and why its other
    /// folders aren't ones.
    modules: Vec<modules::Module>,
    module_wrong: Vec<String>,
    /// The chords: the docs' defaults, remapped by settings.json (read when the window opens).
    keys: settings::Keys,
    /// (text, is an error, when): a success shows for a few seconds, an error until the next action.
    flash: Option<(String, bool, Instant)>,
    terminal: Option<Entity<TerminalView>>,
    _terminal_watch: Option<Subscription>,
    /// The pane whose stream dropped, and why: shown until the new stream draws.
    disconnected: Option<(String, String)>,
    /// The selected run's page (`model::run_page`), by its id.
    log: Option<(String, model::RunPage)>,
    font: SharedString,
    focus: FocusHandle,
    /// The spinners' frame: a 10 Hz tick, so a working session doesn't redraw the window every frame.
    frame: usize,
    _poll: Task<()>,
    _spin: Task<()>,
    /// The modules dir read again each second (the docs: "a new module or an edit shows up in about
    /// a second, no restart needed"): block names, the restart bar and ⌘K follow it.
    _modules: Task<()>,
}

impl Desktop {
    fn new(font: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            let typing = this.queue_typing.take().is_some() | this.review_typing.take().is_some();
            if typing {
                cx.notify();
            }
        });
        let poll = cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        });
        let watch = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MODULES_EVERY).await;
                let read = (cx.background_executor())
                    .spawn(async { modules::read(&modules::dir()) })
                    .await;
                if this
                    .update(cx, |this, cx| this.modules_read(read, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let spin = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let turned = this.update(cx, |this, cx| {
                    let working = this.rows().iter().any(|(_, r)| r.mark == Mark::Working);
                    if working || this.board_reads.reading() {
                        this.frame += 1;
                        cx.notify();
                    }
                });
                if turned.is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let path = (cx.background_executor())
                .spawn(async { launchers::login_path() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if path.is_none() {
                    eprintln!(
                        "launchers: the login shell didn't say its PATH; the window's is used"
                    );
                    // Nothing shows the stderr of a window launchd started, and its PATH may be a
                    // guess (`startup_path`).
                    if std::os::unix::process::parent_id() == 1 {
                        let why = "Your login shell didn't say its PATH: what it adds (claude, node) may not be found";
                        this.show(why.into(), true, cx);
                    }
                }
                this.agent_path = path.or_else(|| std::env::var("PATH").ok());
                cx.notify();
            });
        })
        .detach();
        let cli = Arc::new(Cli::from_env());
        // A click on the menu bar icon opens its panel (`bar_panel`) under it. AppKit runs it outside
        // any gpui update; one that finds gpui busy (`update_window`'s `Err`) is dropped.
        status_bar::set_main(window);
        let (weak, mut app, win) = (cx.weak_entity(), cx.to_async(), window.window_handle());
        let bar = status_bar::Bar::new(move || {
            let ran = app.update_window(win, |_, _, cx| {
                let Some(desktop) = weak.upgrade() else {
                    return;
                };
                let at = desktop.read(cx).bar.as_ref().and_then(|b| b.anchor());
                bar_panel::toggle(desktop, at, cx);
            });
            if let Err(e) = ran {
                eprintln!("a menu bar click was dropped: {e}");
            }
        });
        // Read now: ⌘K's Send row counts the comments before the Review panel ever opens.
        let reviews = review::read(&review::path(&cli.state)).0;
        let (layouts, why) = layouts::read(&cli.layouts());
        let (projects, projects_why) = projects::read(&cli.projects());
        let (launchers, launchers_said) = launchers::read(&launchers::path());
        let (keys, wrong) = settings::Keys::read(&settings::path());
        // Switching away with ⌘ held (⌘Tab) sends its release to another app: the numbers would
        // stay. Leaving clears them; coming back reads the modifiers as they are.
        cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            this.digits.clear();
            this.numbering = window.is_window_active() && this.keys.mod_held(&window.modifiers());
            this.window_active = window.is_window_active();
            // Back from merging something in the browser, say, or installing herdr in a terminal.
            if this.window_active {
                // Each time you come back, until it's restarted, but never over an error line (a
                // Board failure's, say): that's what's wrong now, and this comes back. Not an error
                // itself: it fades, and a Board failure takes its place.
                let newer = install::newer_app(this.app_written, install::written());
                if let Some(says) = newer.filter(|_| !this.flash.as_ref().is_some_and(|f| f.1)) {
                    this.show(says.into(), false, cx);
                }
                this.board_stale = true;
                this.read_board_if_due(cx);
                this.welcome_back(cx);
            }
            cx.notify();
        })
        .detach();
        // Terminals read it: a bound chord goes to the window even while a terminal has the keys.
        cx.set_global(keys.clone());
        let refused = wrong.first().map(|w| {
            let more = if wrong.len() > 1 { " (and more)" } else { "" };
            format!("{w}{more}")
        });
        // The modules dir's refusals are kept, so the first read each second finds nothing new and
        // leaves the footer to what launch said (a layouts warning above all).
        let (modules_found, modules_wrong) = modules::read(&modules::dir());
        let broken: Vec<String> = (why.into_iter().chain(projects_why))
            .chain(launchers_said.clone())
            .collect();
        let said = (!broken.is_empty()).then(|| broken.join("; ")).or(refused);
        let flash =
            (said.or_else(|| module_said(&modules_wrong))).map(|why| (why, true, Instant::now()));
        // Runs on quitting (⌘Q, the Dock's Quit, logging out), which drops the view; closing the
        // window only takes it off screen (#109).
        cx.on_release(|this: &mut Self, _| {
            if let Err(why) = this.write_layouts() {
                eprintln!("{why}");
            }
        })
        .detach();
        let mut this = Desktop {
            cli,
            autopilot: None,
            herdr: herdr::Snapshot::default(),
            autopilot_error: None,
            herdr_error: None,
            herdr_server: None,
            herdr_attempts: 0,
            herdr_next_start: None,
            herdr_exit: None,
            loading: false,
            stale: false,
            reads: 0,
            pending: model::Pending::default(),
            moving: None,
            selected: None,
            picked: None,
            // Before a session is picked: its terminal, which says to pick one (no shell to open yet).
            grid: Grid {
                blocks: vec![(
                    Block::Session,
                    grid::Rect {
                        x: 0,
                        y: 0,
                        w: grid::COLS,
                        h: grid::ROWS,
                    },
                )],
                focus: 0,
                full: false,
                zoom: 0,
            },
            grid_of: None,
            layouts,
            saved: String::new(),
            projects_saved: projects.to_json(),
            projects,
            gone: BTreeMap::new(),
            opening: HashSet::new(),
            folded: HashSet::new(),
            show_over: false,
            launchers,
            launchers_said,
            projects_from: 0,
            shells: HashMap::new(),
            webs: HashMap::new(),
            spec_edit: None,
            refocus: false,
            palette: None,
            settings: None,
            setup_herdr: None,
            setup_policy: None,
            installing: false,
            setup_lock: install::Lock::Off,
            sidebar_hidden: false,
            answered: HashSet::new(),
            folds: HashMap::new(),
            started_claude: HashSet::new(),
            shown_once: HashSet::new(),
            agent_path: None,
            starting: HashMap::new(),
            start_status: None,
            start_flags: HashMap::new(),
            bar,
            bar_tab: 0,
            bar_folded: HashSet::new(),
            main_window: window.window_handle(),
            start_at_login: login::starts(),
            exited: HashSet::new(),
            runs: HashMap::new(),
            statuses: HashMap::new(),
            glide: grid::Glide::default(),
            moved_at: Instant::now(),
            palettes: 0,
            board: None,
            board_reads: model::BoardReads::default(),
            app_written: install::written(),
            ticket_specs: HashMap::new(),
            spec_offered: false,
            pr_costs: HashMap::new(),
            run_trees: None,
            page: None,
            usage: Default::default(),
            automations: Default::default(),
            readiness: Default::default(),
            processes: Default::default(),
            start: Default::default(),
            board_stale: false,
            board_read_at: None,
            ended_at: None,
            ending: false,
            board_said: None,
            ended_said: None,
            window_active: true,
            approving: None,
            tickets: ticket_board::TicketBoard::default(),
            changes: pr_view::Changes::default(),
            wiki: wiki_view::WikiTab::default(),
            chat: None,
            chat_shown: Vec::new(),
            chat_rounds: HashMap::new(),
            chat_heads: Vec::new(),
            chat_drafts: HashMap::new(),
            chat_scroll: ScrollHandle::new(),
            dock: Vec::new(),
            queue_all_earlier: false,
            queue: queue::Queues::default(),
            queue_typing: None,
            queue_waiting: HashMap::new(),
            queue_problem: None,
            reviews,
            review_typing: None,
            review_sending: false,
            specs: None,
            specs_at: None,
            specs_reading: false,
            files: None,
            files_at: None,
            files_reading: false,
            _blur: blur,
            branch: None,
            branch_reading: false,
            pr_reading: false,
            branch_again: false,
            branch_busy: None,
            menu: None,
            rules: None,
            rules_at: None,
            rules_reading: false,
            task_board: None,
            tasks: board::read(&board::path()).0,
            task_busy: HashSet::new(),
            tasks_from: 0,
            picking: false,
            numbering: false,
            digits: String::new(),
            jumps: 0,
            modules: modules_found,
            module_wrong: modules_wrong,
            keys,
            flash,
            terminal: None,
            _terminal_watch: None,
            disconnected: None,
            log: None,
            font,
            focus,
            frame: 0,
            _poll: poll,
            _spin: spin,
            _modules: watch,
        };
        // Its "Loading…" icon now, not once the first read lands (one that hangs never would).
        this.sync_bar();
        if welcome::first_run() {
            this.page = Some(project_page::Page::Welcome);
            this.check_setup(false, cx);
        }
        this
    }

    /// Reads both states off the UI thread; a failed read keeps the last good state and shows the error.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.stale = true;
            return;
        }
        self.loading = true;
        self.reads += 1;
        let read = self.reads;
        let cli = self.cli.clone();
        let log_path = self
            .selected_item()
            .filter(|i| i.status != "running")
            .and_then(|i| Some((i.id.clone(), i.log.clone()?)))
            // A finished run's log doesn't change: read again only another one, or one that grew.
            .filter(|(id, path)| {
                !self.log.as_ref().is_some_and(|(at, p)| {
                    at == id
                        && p.log == *path
                        && std::fs::metadata(path).is_ok_and(|m| m.len() == p.len)
                })
            });
        // A project may live outside the managed clone workspace.
        let folders: Vec<_> = self
            .projects
            .folders
            .values()
            .chain(&self.projects.kept)
            .map(|project| project.folder.clone())
            .collect();
        let trees_in = (self.selected_item())
            .filter(|i| i.status == "running" && !i.is_review())
            .and_then(|i| {
                let pane = self.session_pane()?;
                let tab = self.herdr.panes.iter().find(|p| p.pane_id == pane)?;
                Some((i.id.clone(), tab.cwd.clone()?))
            });
        // The repositories runs may work in, by name: a run's worktrees are `<id>-<name>`.
        let repos: Vec<String> = (self.autopilot.as_ref())
            .map(|s| {
                s.repos
                    .split_whitespace()
                    .map(|r| r.rsplit('/').next().unwrap_or(r).to_string())
                    .collect()
            })
            .unwrap_or_default();
        // The shown grid's command blocks: is each one's program still running?
        let watch: Vec<String> = (self.grid.blocks.iter())
            .filter(|(b, _)| self.block_command(b).is_some())
            .filter_map(|(b, _)| match b {
                Block::Shell { pane, .. } => Some(pane.clone()),
                _ => None,
            })
            .collect();
        cx.spawn(async move |this, cx| {
            let (ap, hd, log, exited, trees) = cx
                .background_executor()
                .spawn(async move {
                    // The socket found once for the read, not once per block.
                    let sock = (!watch.is_empty())
                        .then(|| cli.herdr_socket().ok())
                        .flatten();
                    let exited: HashSet<String> = (watch.into_iter())
                        .filter(|p| {
                            let info = serde_json::json!({"pane_id": p});
                            sock.as_deref().is_some_and(|s| {
                                (Cli::herdr_request_at(s, "pane.process_info", info))
                                    .is_ok_and(|v| herdr::shell_in_front(&v))
                            })
                        })
                        .collect();
                    let hd = cli
                        .herdr(&["api", "snapshot"])
                        .and_then(|r| herdr::parse_snapshot(&r));
                    let names: Vec<&str> = repos.iter().map(String::as_str).collect();
                    let log = log_path.map(|(id, path)| {
                        let page = model::run_page(&id, &path, &names, &folders);
                        (id, page)
                    });
                    let trees = trees_in.map(|(id, workspace)| {
                        let trees = model::worktrees(&workspace, &id, &names, &folders);
                        (id, trees)
                    });
                    (cli.autopilot_snapshot(), hd, log, exited, trees)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.exited = (exited.into_iter())
                    .filter(|p| exit_shows(&this.runs, p, read))
                    .collect();
                // A run going: its last run's page (its model, its worktrees) isn't this one's.
                if trees.is_some() {
                    this.log = None;
                }
                this.run_trees = trees;
                this.apply(read, ap, hd, log, cx);
                if std::mem::take(&mut this.stale) {
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn apply(
        &mut self,
        read: u64,
        ap: Result<model::Snapshot, String>,
        hd: Result<herdr::Snapshot, herdr::Error>,
        log: Option<(String, model::RunPage)>,
        cx: &mut Context<Self>,
    ) {
        self.pending.landed(read);
        self.moving = self.moving.filter(|n| *n > read);
        match ap {
            Ok(s) => {
                self.approving = model::approving(self.approving.take(), &s.guards);
                self.board_stale |= model::tickets_moved(self.items(), &s.items);
                let autos_moved = model::runs_moved("automation", self.items(), &s.items);
                // A ticket taken off the list that has news is on it again, for good (`model::back`).
                let back = model::back(&s.items, &self.projects.hidden);
                for id in &back {
                    self.projects.hidden.remove(id);
                }
                (self.autopilot, self.autopilot_error) = (Some(s), None);
                // A round picked before its ticket's PR was known (or before a restart) is its ticket's.
                self.selected = self.selected.take().map(|sel| self.thread_sel(sel));
                // "running now", the last run and the next are the engine's list's: read again.
                if autos_moved && matches!(self.page, Some(project_page::Page::Automations)) {
                    self.read_automations(cx);
                }
                self.approve_own(cx);
                // Saved now, not at Herdr's next read: a restart meanwhile would hide it again.
                if !back.is_empty() {
                    self.save_projects(cx);
                }
            }
            Err(e) => self.autopilot_error = Some(format!("Autopilot: {e}")),
        }
        self.follow_started(cx);
        self.read_board_if_due(cx);
        self.mark_ended_if_due(cx);
        self.sync_bar();
        self.reap_herdr_server();
        match hd {
            Ok(s) => {
                let shown = on_screen(self.selected.as_ref(), &self.grid);
                self.answered = herdr::answered(
                    &self.answered,
                    &self.statuses,
                    &s.panes,
                    s.focused_tab_id.as_deref(),
                    shown,
                );
                self.statuses = (s.panes.iter())
                    .map(|p| (p.pane_id.clone(), p.agent_status.clone()))
                    .collect();
                (self.herdr, self.herdr_error) = (s, None);
                // Herdr names an agent there now: its word from here on (a Claude quit is a shell again).
                (self.started_claude).retain(|p| {
                    !(self.herdr.panes.iter()).any(|x| &x.pane_id == p && x.agent.is_some())
                });
                if read >= self.projects_from {
                    self.projects_seen(cx);
                }
                if read >= self.tasks_from {
                    self.tasks_seen(cx);
                }
                self.queue_seen(cx);
                self.page_seen(cx);
                self.sync_specs(false, cx);
                self.sync_files(false, cx);
                self.sync_branch(false, cx);
                (self.herdr_attempts, self.herdr_next_start, self.herdr_exit) = (0, None, None);
            }
            Err(e) if e.server_not_running() => {
                self.start_herdr_server();
                let why = self.herdr_exit.clone();
                self.herdr_error = Some(why.unwrap_or_else(|| format!("Herdr: {e} (starting it)")));
            }
            Err(e) => self.herdr_error = Some(format!("Herdr: {e}")),
        }
        if log.is_some() {
            self.log = log;
        }
        if self.selected.is_none() {
            self.selected = self.default_selection();
        }
        self.sync_chat(cx);
        // Herdr or not: the hook's files are this Mac's.
        self.sync_rules(false, cx);
        let (herdr, items) = (&self.herdr, self.autopilot.as_ref().map(|s| &s.items));
        let (herdr_ok, autopilot_ok) = (self.herdr_error.is_none(), self.autopilot_error.is_none());
        if herdr_ok {
            // A saved shell whose ids are someone else's now leaves its grid, unclosed and unhidden.
            let foreign =
                |b: &Block| matches!(b, Block::Shell { pane, tab, .. } if herdr.foreign(pane, tab));
            layouts::drop_blocks(&mut self.grid, foreign);
            for (_, g) in &mut self.layouts.grids {
                layouts::drop_blocks(g, foreign);
            }
            let grid = &self.grid;
            self.shells.retain(|p, _| {
                (grid.blocks.iter())
                    .any(|(b, _)| matches!(b, Block::Shell { pane, .. } if pane == p))
            });
        }
        // A session gone from a read that worked takes its grid with it.
        self.layouts.prune(|s| match s {
            Sel::Pane(p) => !herdr_ok || herdr.panes.iter().any(|x| &x.pane_id == p),
            Sel::Item(id) => !autopilot_ok || items.is_some_and(|i| i.iter().any(|x| &x.id == id)),
        });
        if herdr_ok {
            self.close_shell_bars(cx);
        }
        self.sync_grid(cx);
        self.sync_terminal(cx);
        self.sync_shells(cx);
        self.start_claude_once(cx);
        // A ticket selected without a click (the one running at launch, one started from a page).
        self.offer_spec(cx);
        self.save_layouts(cx);
        cx.notify();
    }

    /// Reaps the Herdr server this window started once it stops, and keeps why when it failed.
    fn reap_herdr_server(&mut self) {
        let Some((child, log)) = self.herdr_server.as_mut() else {
            return;
        };
        let exited = match child.try_wait() {
            Ok(None) => return,
            Ok(Some(status)) => {
                cli::server_exited(status, &std::fs::read_to_string(log).unwrap_or_default())
            }
            Err(e) => Some(format!("herdr server: {e}")),
        };
        self.herdr_server = None;
        if exited.is_some() {
            self.herdr_exit = exited;
        }
    }

    /// Starts Autopilot's Herdr server when none runs, backing off 10 s, 30 s, then a minute.
    fn start_herdr_server(&mut self) {
        let due = self.herdr_next_start.is_none_or(|t| Instant::now() >= t);
        if self.herdr_server.is_some() || !due {
            return;
        }
        self.herdr_attempts += 1;
        self.herdr_next_start = Some(Instant::now() + cli::server_backoff(self.herdr_attempts));
        match self.cli.start_herdr_server() {
            Ok(server) => self.herdr_server = Some(server),
            Err(e) => self.herdr_exit = Some(e),
        }
    }

    fn items(&self) -> &[Item] {
        self.autopilot
            .as_ref()
            .map(|s| s.items.as_slice())
            .unwrap_or_default()
    }

    fn item(&self, id: &str) -> Option<&Item> {
        self.items().iter().find(|i| i.id == id)
    }

    /// The selected conversation's item it is about now (`model::thread_active`): its run going, a
    /// round that stopped for you, else its ticket. Its chat, page, actions and replies go to it.
    fn selected_item(&self) -> Option<&Item> {
        match &self.selected {
            Some(Sel::Item(id)) => model::thread_of(self.items(), id)
                .map(|t| model::thread_active(&t))
                .or_else(|| self.item(id)),
            _ => None,
        }
    }

    /// An item's selection as its conversation's (`model::threads`): a review or fix round on a
    /// ticket's pull request selects the ticket's row, from the Queue or a Board as from the sidebar.
    fn thread_sel(&self, sel: Sel) -> Sel {
        match &sel {
            Sel::Item(id) => match model::thread_of(self.items(), id) {
                Some(t) => Sel::Item(t[0].id.clone()),
                None => sel,
            },
            Sel::Pane(_) => sel,
        }
    }

    fn default_selection(&self) -> Option<Sel> {
        let running = self.items().iter().find(|i| i.status == "running");
        // Else the first session, as before tickets led their project's rows; with none, the first row.
        let rows = self.rows();
        let session = (rows.iter()).find(|(_, r)| matches!(r.sel, Sel::Pane(_)));
        (running.map(|i| Sel::Item(i.id.clone())))
            .or_else(|| session.or(rows.first()).map(|(_, r)| r.sel.clone()))
    }

    /// The sidebar's rows as (group, row), `grouped`: Herdr's projects with their sessions, and
    /// Autopilot's items, each under the project whose folder's repository it is in
    /// (`model::item_project`).
    fn rows(&self) -> Vec<(String, Row)> {
        let hidden = self.shell_tabs();
        let kept: Vec<(String, Option<&str>)> = (self.projects.kept.iter())
            .map(|k| (kept_group(k), self.repo_of(&k.folder).map(|r| r.0.as_str())))
            .collect();
        let (repos, now) = (homes(self.project_repos(), &kept), model::now());
        let threads = model::sidebar(self.items(), self.show_over).into_iter();
        // Removed from the list as its active run was (⌘K's row is that run's): a new round is news.
        let threads =
            threads.filter(|t| !model::hidden(model::thread_active(t), &self.projects.hidden));
        // One row per conversation: its ticket's name and place, what its active run says.
        let items = threads.map(|t| {
            let (head, i) = (t[0], model::thread_active(&t));
            let home = model::item_project(head, &repos);
            let row = Row {
                sel: Sel::Item(head.id.clone()),
                mark: model::row_mark(i),
                icon: None,
                key: head.label(),
                title: head.title.clone().unwrap_or_default(),
                item: Some(ItemRow {
                    name: model::thread_name(&t, home.is_some()),
                    says: model::row_says(i, now),
                    needs: model::row_needs(i),
                    active: i.id.clone(),
                }),
            };
            (home, row)
        });
        let session = |p: &herdr::Pane| Row {
            sel: Sel::Pane(p.pane_id.clone()),
            mark: if self.answered.contains(&p.pane_id) {
                Mark::Answered
            } else {
                p.mark()
            },
            icon: Some(dock::agent_icon(p.agent.as_deref())),
            key: p.name(),
            title: p.detail(),
            item: None,
        };
        let mut projects: Vec<(&str, Vec<Row>)> = (self.herdr.projects(&hidden).into_iter())
            .map(|(w, panes)| {
                let sessions = panes.into_iter().map(session).collect();
                (w.workspace_id.as_str(), sessions)
            })
            .collect();
        projects.extend(kept.iter().map(|(g, _)| (g.as_str(), Vec::new())));
        grouped(projects, items.collect())
    }

    /// Herdr's projects with their folders' repositories, as `model::item_project` takes them.
    fn project_repos(&self) -> Vec<(&str, Option<&str>)> {
        (self.herdr.projects(&[]).into_iter())
            .map(|(w, _)| (w.workspace_id.as_str(), self.project_repo(&w.workspace_id)))
            .collect()
    }

    /// Each project's repository, read once per folder: which tickets show under it (`rows`).
    pub(crate) fn read_project_repos(&mut self, cx: &mut Context<Self>) {
        let folders: Vec<String> = (self.herdr.projects(&[]).iter())
            .filter_map(|(w, _)| self.project_folder(&w.workspace_id).map(String::from))
            .chain(self.projects.kept.iter().map(|k| k.folder.clone()))
            .collect();
        for folder in folders {
            self.read_repo_once(folder, cx);
        }
    }

    /// A project's folder: the one it was opened in or first seen in, else its first session's.
    fn project_folder(&self, workspace: &str) -> Option<&str> {
        self.projects.folder(workspace).or_else(|| {
            let pane = (self.herdr.panes.iter()).find(|p| p.workspace_id == workspace)?;
            pane.cwd.as_deref()
        })
    }

    /// The project a ticket, review or fix round shows under, if any: its name and folder.
    fn item_project(&self, item: &Item) -> Option<(String, String)> {
        let id = model::item_project(item, &self.project_repos())?;
        let w = (self.herdr.workspaces.iter()).find(|w| w.workspace_id == id)?;
        Some((w.label.clone(), self.project_folder(id)?.to_string()))
    }

    /// The Herdr pane the terminal block shows for the selection, if it has one and the shown grid
    /// has the block (the docs' Empty layout has none: nothing streams).
    fn target(&self) -> Option<String> {
        (self.grid.blocks.iter()).find(|(b, _)| *b == Block::Session)?;
        self.session_pane()
    }

    /// The Herdr pane of the selection: a session's, or an item's Autopilot tab while it has one.
    fn session_pane(&self) -> Option<String> {
        match self.selected.as_ref()? {
            Sel::Pane(p) => self
                .herdr
                .panes
                .iter()
                .any(|x| &x.pane_id == p)
                .then(|| p.clone()),
            // A conversation's active run's tab: Autopilot names each run's tab by its own id.
            Sel::Item(_) => {
                let run = self.selected_item().filter(|i| i.shows_tab())?;
                let pane = (self.herdr.autopilot_panes().into_iter())
                    .find(|(label, _, _)| *label == run.id);
                pane.map(|(_, _, p)| p.to_string())
            }
        }
    }

    fn sync_terminal(&mut self, cx: &mut Context<Self>) {
        // A dropped stream: keep why, drop the view, and connect again below while its pane exists.
        let dropped = self.terminal.as_ref().and_then(|t| {
            let t = t.read(cx);
            Some((t.target.clone(), t.closed.clone()?))
        });
        if dropped.is_some() {
            (self.disconnected, self.terminal, self._terminal_watch) = (dropped, None, None);
        }
        let target = self.target();
        if self
            .disconnected
            .as_ref()
            .is_some_and(|(t, _)| Some(t) != target.as_ref())
        {
            self.disconnected = None;
        }
        if self.terminal.as_ref().map(|t| t.read(cx).target.clone()) == target {
            return;
        }
        let (cli, font) = (self.cli.clone(), self.font.clone());
        self.terminal = target.map(|t| cx.new(|cx| TerminalView::new(&cli, &t, font, cx)));
        self.refocus = true;
        self._terminal_watch = self
            .terminal
            .as_ref()
            .map(|t| cx.observe(t, |_, _, cx| cx.notify()));
    }

    fn select(&mut self, sel: Sel, window: &mut Window, cx: &mut Context<Self>) {
        self.picked = match &sel {
            Sel::Item(id) => Some(id.clone()),
            Sel::Pane(_) => None,
        };
        let sel = self.thread_sel(sel);
        self.leave_page(cx);
        self.wiki.shown = false;
        self.wiki.finding = false;
        if let Sel::Pane(p) = &sel {
            self.answered.remove(p);
            let pane = (self.herdr.panes.iter()).find(|x| &x.pane_id == p);
            // Selecting a session unfolds its project, so its row shows (`select_in` folds a header's
            // own back).
            if let Some(w) = pane.map(|x| x.workspace_id.clone()) {
                self.folded.remove(&w);
            }
            if let Some(tab) = pane.map(|x| x.tab_id.clone()) {
                self.mark_seen(tab, cx);
            }
        }
        if let Sel::Item(_) = &sel {
            // As a session's: a picked ticket's project unfolds, so its row shows.
            let group = (self.rows().into_iter()).find(|(_, r)| r.sel == sel);
            if let Some((g, _)) = group {
                self.folded.remove(&g);
            }
        }
        if self.selected.as_ref() != Some(&sel) {
            // The pane left was on screen until now: one that finished there before the next read
            // was seen, not answered unseen (its status is read afresh by the refresh below).
            if let Some(left) = on_screen(self.selected.as_ref(), &self.grid) {
                self.statuses.remove(left);
            }
            self.selected = Some(sel);
            self.log = None;
            self.sync_grid(cx);
            self.sync_terminal(cx);
            // Its own conversation at once, not the last one's until the next read.
            self.sync_chat(cx);
            self.sync_specs(false, cx);
            self.sync_files(false, cx);
            self.sync_branch(false, cx);
            self.refresh(cx);
        }
        if let Some(i) = self
            .grid
            .blocks
            .iter()
            .position(|(b, _)| *b == Block::Session)
        {
            self.grid.focus_at(i);
        }
        self.keys_off_fold();
        self.focus_block(window, cx);
        self.offer_spec(cx);
    }

    /// Keyboard focus follows the grid's: the focused block's terminal view (the session's or a
    /// shell's), else the window.
    fn focus_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A shell Herdr opens (or a session selected) while the palette, Settings or a menu is open
        // would take its keys: wait until they close.
        if self.palette.is_some() || self.settings.is_some() || self.menu.is_some() {
            self.refocus = true;
        } else {
            // An explicit move: the Specs panel's text box gives the keys up too (`spec_edit.rs`).
            self.release_spec_keys();
            self.focus_view(window, cx);
        }
        cx.notify();
    }

    fn focus_view(&self, window: &mut Window, cx: &App) {
        // The board takes the keys; the session opened over it (mod+o) takes them while it shows.
        if self.task_board.is_some() {
            if let Some(w) = self.webs.values().flatten().next() {
                w.release_keys();
            }
            match self.terminal.as_ref().filter(|_| self.peeked().is_some()) {
                Some(t) => t.read(cx).focus.focus(window),
                None => self.focus.focus(window),
            }
            return;
        }
        // A project's page is the window's own: no terminal shows under it.
        if self.page.is_some() {
            if let Some(w) = self.webs.values().flatten().next() {
                w.release_keys();
            }
            return self.focus.focus(window);
        }
        // A web view takes the keys natively, over the window's: it gives them back for any other block.
        let page = |n: &u64| self.webs.get(n).and_then(|w| w.as_ref().ok());
        if let Some(Block::Web { n, .. }) = self.grid.blocks.get(self.grid.focus).map(|b| &b.0) {
            self.focus.focus(window);
            if let Some(w) = page(n) {
                let _ = w.view.focus();
            }
            return;
        }
        if let Some(w) = self.webs.keys().find_map(page) {
            w.release_keys();
        }
        let view = match self.grid.blocks.get(self.grid.focus).map(|b| &b.0) {
            Some(Block::Session) if self.terminal_wiki() => None,
            Some(Block::Session) => self.terminal.as_ref(),
            Some(Block::Shell { pane, .. }) => self.shells.get(pane).map(|(v, _)| v),
            Some(Block::Chat | Block::Opening(_) | Block::Web { .. }) | None => None,
        };
        match view {
            Some(v) => v.read(cx).focus.focus(window),
            None => self.focus.focus(window),
        }
    }

    /// The tabs of every grid's shell blocks: not sessions of the sidebar or the Queue.
    fn shell_tabs(&self) -> Vec<&str> {
        (self.grid.blocks.iter())
            .filter_map(|(b, _)| match b {
                Block::Shell { tab, .. } => Some(tab.as_str()),
                _ => None,
            })
            .chain(self.layouts.shell_tabs())
            .collect()
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_hidden = !self.sidebar_hidden;
        cx.notify();
    }

    /// mod+↓ / mod+↑: the next or previous project's first session (`next_project`).
    fn walk_projects(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        match next_project(&self.rows(), self.selected.as_ref(), forward) {
            Some(sel) => self.select(sel, window, cx),
            None => self.show("No project has a session yet".into(), true, cx),
        }
    }

    /// mod+shift+↑ / ↓: the selected session one place up or down the sidebar, in herdr's order (the
    /// docs: "stored in herdr", so every client sees it); past its project's top or bottom it goes into
    /// the next project.
    fn move_session(&mut self, up: bool, cx: &mut Context<Self>) {
        // A press (or a held chord's repeat) before the last move shows would start from the old order.
        if self.moving.is_some() {
            return;
        }
        let Some(Sel::Pane(p)) = &self.selected else {
            return self.show("Pick a session first".into(), true, cx);
        };
        match self.herdr.session_move(p, up, &self.shell_tabs()) {
            Some(m) => self.send_move(p.clone(), m, cx),
            None => {
                let end = if up { "first" } else { "last" };
                self.show(format!("That session is {end}"), false, cx);
            }
        }
    }

    /// Sends session `pane`'s move to herdr: within its project, or into another one.
    fn send_move(&mut self, pane: String, m: herdr::SessionMove, cx: &mut Context<Self>) {
        match m {
            herdr::SessionMove::Tab(tab, at) => {
                let params = serde_json::json!({"tab_id": tab, "insert_index": at});
                self.herdr_move("tab.move", params, cx);
            }
            herdr::SessionMove::Project(ws, at) => {
                // Moved (or dropped) into a folded project, it shows there.
                self.folded.remove(&ws);
                self.move_across(pane, ws, at, cx)
            }
            herdr::SessionMove::SharesTab => {
                let why = "It shares a herdr tab with another pane: moving the tab would move both";
                self.show(why.into(), true, cx);
            }
        }
    }

    /// A session's row dropped on a row or a project's header (the docs: "drag in the sidebar").
    fn drop_session(&mut self, pane: String, onto: herdr::Onto, cx: &mut Context<Self>) {
        if self.moving.is_some() {
            return self.show(
                "The last move is still landing: drop it again".into(),
                false,
                cx,
            );
        }
        if let Some(m) = self.herdr.session_drop(&pane, onto) {
            self.send_move(pane, m, cx);
        }
    }

    /// A project's header dropped on another's: it takes that one's place.
    fn drop_project(&mut self, ws: String, onto: String, cx: &mut Context<Self>) {
        if self.moving.is_some() {
            return self.show(
                "The last move is still landing: drop it again".into(),
                false,
                cx,
            );
        }
        if let Some(at) = self.herdr.project_drop(&ws, &onto) {
            let params = serde_json::json!({"workspace_id": ws, "insert_index": at});
            self.herdr_move("workspace.move", params, cx);
        }
    }

    /// Moves session `from` into project `workspace`, at insert index `at` there, else last: herdr's
    /// `pane.move` makes it a new tab there (last) with a new pane id, which its grid and the selection
    /// follow. The pane keeps its label and a project left with no tab closes (tried on a scratch
    /// session); herdr's focus, the shown session's since `mark_seen`, goes to another tab of the old
    /// project, so it is given back (`pane_moved`). The grid's shells stay in the old project.
    fn move_across(
        &mut self,
        from: String,
        workspace: String,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let (cli, pane) = (self.cli.clone(), from.clone());
        self.moving = Some(u64::MAX);
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move {
                    let to = serde_json::json!({"type": "new_tab", "workspace_id": workspace});
                    let params =
                        serde_json::json!({"pane_id": pane, "destination": to, "focus": false});
                    let v = cli.herdr_request("pane.move", params)?;
                    let m = &v["move_result"];
                    let (Some(pane), Some(tab)) = (
                        m["pane"]["pane_id"].as_str(),
                        m["created_tab"]["tab_id"].as_str(),
                    ) else {
                        return Err(herdr::Error::new("herdr moved it but named no new pane"));
                    };
                    let placed = at.and_then(|i| {
                        let params = serde_json::json!({"tab_id": tab, "insert_index": i});
                        cli.herdr_request("tab.move", params).err()
                    });
                    Ok((pane.to_string(), tab.to_string(), placed))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.moving = Some(this.reads + 1);
                match r {
                    Ok((to, tab, placed)) => {
                        this.pane_moved(&from, to, tab, cx);
                        if let Some(e) = placed {
                            this.show(format!("It moved, but not to its place: {e}"), true, cx);
                        }
                    }
                    Err(e) => this.show(format!("Couldn't move it: {e}"), true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Pane `from` is `to` now, in `tab` of another project: its grid, shown or stashed, and the
    /// selection follow it, and a shown one gets herdr's focus back (it finishes seen, `mark_seen`).
    fn pane_moved(&mut self, from: &str, to: String, tab: String, cx: &mut Context<Self>) {
        // Its dot and status (a dragged one needn't be the one shown), and a rename being typed for
        // it (a drag can move it mid-rename), follow it too.
        if self.answered.remove(from) {
            self.answered.insert(to.clone());
        }
        if let Some(st) = self.statuses.remove(from) {
            self.statuses.insert(to.clone(), st);
        }
        // Its first show was decided under its old id: a new one would start Claude in it again.
        if self.shown_once.remove(from) {
            self.shown_once.insert(to.clone());
        }
        let renaming = Some(Naming::Session(from.into()));
        if let Some(p) = self.palette.as_mut().filter(|p| p.naming == renaming) {
            p.naming = Some(Naming::Session(to.clone()));
        }
        let (from, to) = (Sel::Pane(from.into()), Sel::Pane(to));
        if self.grid_of.as_ref() == Some(&from) {
            self.grid_of = Some(to.clone());
        }
        for (s, _) in &mut self.layouts.grids {
            if *s == from {
                *s = to.clone();
            }
        }
        if self.selected.as_ref() == Some(&from) {
            self.selected = Some(to);
            self.sync_terminal(cx);
            self.mark_seen(tab, cx);
        }
    }

    /// mod+shift+PageUp / PageDown: the selected session's project one place up or down.
    fn move_project(&mut self, up: bool, cx: &mut Context<Self>) {
        if self.moving.is_some() {
            return;
        }
        let ws = match &self.selected {
            Some(Sel::Pane(p)) => (self.herdr.panes.iter()).find(|x| &x.pane_id == p),
            _ => None,
        };
        let Some(ws) = ws.map(|x| x.workspace_id.clone()) else {
            return self.show("Pick a project's session first".into(), true, cx);
        };
        match self.herdr.workspace_move(&ws, up, &self.shell_tabs()) {
            Some(at) => {
                let params = serde_json::json!({"workspace_id": ws, "insert_index": at});
                self.herdr_move("workspace.move", params, cx);
            }
            None => {
                let end = if up { "first" } else { "last" };
                self.show(format!("That project is {end}"), false, cx);
            }
        }
    }

    /// Sends a move to Herdr off the UI thread, then reads again: the sidebar shows herdr's order.
    fn herdr_move(
        &mut self,
        method: &'static str,
        params: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        self.moving = Some(u64::MAX);
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr_request(method, params) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.moving = Some(this.reads + 1);
                if let Err(e) = r {
                    this.show(format!("Couldn't move it: {e}"), true, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// What shell block `b` runs: the command typed for it, else its module's; none for a plain shell.
    fn block_command(&self, b: &Block) -> Option<String> {
        let Block::Shell {
            module, command, ..
        } = b
        else {
            return None;
        };
        command.clone().or_else(|| {
            let id = module.as_deref()?;
            (self.modules.iter().find(|m| m.id == id))
                .map(|m| m.command.clone())
                .filter(|c| !c.is_empty())
        })
    }

    /// The bar's Restart: shell block `pane`'s command again, at once when it's the one this window
    /// ran there (shown whole when it was added, or typed in Change command). Any other (a run can
    /// rewrite a module's folder or `layouts.json`, and the bar cuts a long command) opens ⌘K armed
    /// on it, its whole command shown, as an `add:<id>` chord does: ↵ runs it.
    fn restart_block(&mut self, pane: String, window: &mut Window, cx: &mut Context<Self>) {
        let entry = (self.restart_entries().into_iter())
            .find(|e| matches!(&e.cmd, Cmd::Restart(p, _) if *p == pane));
        let Some(e) = entry else { return };
        let Cmd::Restart(_, command) = &e.cmd else {
            return;
        };
        if self.runs.get(&pane).is_some_and(|(ran, _)| ran == command) {
            return self.run_restart(pane, command.clone(), cx);
        }
        self.open_palette(window, cx);
        if let Some(p) = self.palette.as_mut() {
            p.query = e.label.clone();
            (p.picked, p.armed) = (Some(e.cmd), true);
        }
    }

    fn run_restart(&mut self, pane: String, command: String, cx: &mut Context<Self>) {
        self.exited.remove(&pane);
        self.run_command(pane, command, cx);
        cx.notify();
    }

    /// Change command's answer: shell block `pane` keeps `command` (restarts run it too) and runs it.
    /// Its grid may have been stashed meanwhile (another session clicked while the field was open).
    fn set_command(&mut self, pane: String, command: String, cx: &mut Context<Self>) {
        let stashed = self
            .layouts
            .grids
            .iter_mut()
            .flat_map(|(_, g)| g.blocks.iter_mut());
        for (b, _) in self.grid.blocks.iter_mut().chain(stashed) {
            if let Block::Shell {
                pane: p,
                command: c,
                ..
            } = b
                && *p == pane
            {
                *c = Some(command.clone());
            }
        }
        self.exited.remove(&pane);
        self.run_command(pane, command, cx);
    }

    /// Restart and Change command for each command block of the shown grid whose program exited
    /// (the docs give every action a keyboard path). Restart is risky: ↵ twice, its whole command
    /// shown first.
    fn restart_entries(&self) -> Vec<Entry> {
        let mut e = Vec::new();
        for (b, _) in &self.grid.blocks {
            let (Block::Shell { pane, .. }, Some(command)) = (b, self.block_command(b)) else {
                continue;
            };
            if !self.exited.contains(pane) {
                continue;
            }
            let name = self.block_name(b);
            let ask = Cmd::Rename(Naming::Command(pane.clone()), command.clone());
            let restart = Cmd::Restart(pane.clone(), command);
            e.push(Entry::new(
                format!("Restart {name}"),
                "Blocks",
                None,
                restart,
            ));
            e.push(Entry::new(
                format!("Change command · {name}"),
                "Blocks",
                None,
                ask,
            ));
        }
        e
    }

    /// Rename session and Rename project (the docs' Session and Workspace groups) for the selected
    /// session. A session's field starts from its label, empty when it has none, so an unchanged ↵
    /// doesn't pin its agent's name; that name shows dim meanwhile (`naming_placeholder`).
    fn rename_entries(&self) -> Vec<Entry> {
        let Some(Sel::Pane(p)) = &self.selected else {
            return Vec::new();
        };
        let Some(pane) = self.herdr.panes.iter().find(|x| &x.pane_id == p) else {
            return Vec::new();
        };
        let chord = self.keys.shown(settings::Key::Rename);
        let name = pane.name();
        let mut e = vec![Entry::new(
            format!("Rename session · {name}"),
            "Session",
            chord.as_deref(),
            Cmd::Rename(
                Naming::Session(p.clone()),
                pane.label.clone().unwrap_or_default(),
            ),
        )];
        let ws = (self.herdr.workspaces.iter()).find(|w| w.workspace_id == pane.workspace_id);
        if let Some(w) = ws {
            let n = Naming::Project(w.workspace_id.clone());
            let label = format!("Rename project · {}", w.label);
            e.push(Entry::new(
                label,
                "Workspace",
                None,
                Cmd::Rename(n, w.label.clone()),
            ));
        }
        e
    }

    /// pane.rename (the docs' id, unbound), a row's pencil, or a double-click on a session's row or a
    /// project's name: the palette opens on the selected session's (or its project's) field at once.
    fn start_rename(&mut self, project: bool, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = |c: &Cmd| matches!(c, Cmd::Rename(Naming::Project(_), _)) == project;
        match self.rename_entries().into_iter().find(|e| wanted(&e.cmd)) {
            Some(e) => {
                self.open_palette(window, cx);
                if let Some(p) = self.palette.as_mut() {
                    p.press(e.cmd);
                }
            }
            None => self.show("Pick a session first".into(), true, cx),
        }
    }

    /// The selected session's project (Open board, Show in folder, Copy path, Open on GitHub, Remove
    /// project with what it closes), then Remove project: … for each one herdr dropped. The docs
    /// offer Remove project "only for projects with zero terminals"; the owner's #151 asks for it
    /// on a project with sessions too, asked first.
    fn project_entries(&self) -> Vec<Entry> {
        let mut e = Vec::new();
        // The selected session's project's board: what its + and its name show.
        let ws = self.selected.as_ref().and_then(|s| self.workspace(s));
        if let (Some(w), Some((label, _))) = (ws.clone(), self.selected_project()) {
            let name = format!("Open board · {label}");
            e.push(Entry::new(
                name,
                "Workspace",
                None,
                Cmd::ProjectPage(w.clone()),
            ));
            let name = format!("Project settings · {label}");
            e.push(Entry::new(name, "Workspace", None, Cmd::ProjectSettings(w)));
        }
        if let Some((label, folder)) = self.selected_project() {
            for (name, key, cmd) in [
                (
                    "Show in folder",
                    settings::Key::RevealProject,
                    Cmd::RevealProject(folder.clone()),
                ),
                ("Copy path", settings::Key::CopyPath, Cmd::CopyPath(folder)),
            ] {
                let chord = self.keys.shown(key);
                e.push(Entry::new(
                    format!("{name} · {label}"),
                    "Workspace",
                    chord.as_deref(),
                    cmd,
                ));
            }
        }
        // Its repository on GitHub, when that is where its remote is.
        if let Some((repo, url)) = ws.as_ref().and_then(|w| self.project_web(w)) {
            let name = format!("Open on GitHub · {repo}");
            e.push(Entry::new(name, "Workspace", None, Cmd::OpenLink(url)));
        }
        // A repository another project in the sidebar has too: its tickets are that one's as well, so
        // they aren't offered for deleting.
        let shared = |repo: &str| {
            let same = |r: Option<&str>| r.is_some_and(|r| r.eq_ignore_ascii_case(repo));
            let live = (self.project_repos().into_iter()).filter(|(_, r)| same(*r));
            let kept = (self.projects.kept.iter())
                .filter(|k| same(self.repo_of(&k.folder).map(|(r, _)| r.as_str())));
            live.count() + kept.count() > 1
        };
        // The selected session's project, and any Herdr has whose folder is in the Trash or deleted:
        // its sessions close with it, and its row says how many.
        let sessions = self.herdr.projects(&self.shell_tabs());
        for (w, p) in &self.projects.folders {
            let gone = matches!(
                self.gone.get(&p.folder),
                Some(projects::Gone::Trash | projects::Gone::Deleted)
            );
            if gone || ws.as_ref() == Some(w) {
                let n = (sessions.iter())
                    .find(|(x, _)| x.workspace_id == *w)
                    .map_or(0, |(_, panes)| panes.len());
                // The rest of its workspace closes too: the shells of its sessions' blocks.
                let all = (self.herdr.panes.iter()).filter(|x| x.workspace_id == *w);
                let shells = all.count().saturating_sub(n);
                let close = Cmd::CloseProject(w.clone(), p.label.clone());
                e.push(Entry::new(
                    model::remove_project_says(&p.label, n, shells),
                    "Workspace",
                    None,
                    close.clone(),
                ));
                if let Some(repo) = self.project_repo(w).filter(|r| !shared(r)) {
                    let name = format!("Remove project and delete its tickets: {}", p.label);
                    let forget = Cmd::ForgetProject(repo.into(), Box::new(close));
                    e.push(Entry::new(name, "Workspace", None, forget));
                }
            }
        }
        let kept = &self.projects.kept;
        for k in kept {
            // Two of one name: the folder tells them apart.
            let twin = kept.iter().any(|o| o != k && o.label == k.label);
            let label = match twin {
                true => format!("Remove project: {} · {}", k.label, k.folder),
                false => format!("Remove project: {}", k.label),
            };
            if let Some((repo, _)) = self.repo_of(&k.folder).filter(|(r, _)| !shared(r)) {
                let name =
                    label.replacen("Remove project", "Remove project and delete its tickets", 1);
                let forget =
                    Cmd::ForgetProject(repo.clone(), Box::new(Cmd::RemoveProject(k.clone())));
                e.push(Entry::new(name, "Workspace", None, forget));
            }
            e.push(Entry::new(
                label,
                "Workspace",
                None,
                Cmd::RemoveProject(k.clone()),
            ));
        }
        e
    }

    /// Selects project `w`'s first session, unless the selected one is already in it: whether one
    /// of its sessions is selected now (a poll may have taken its last). Its header did it, so a
    /// folded project stays folded.
    fn select_in(&mut self, w: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let folded = self.folded.contains(w);
        let here = |this: &Self| {
            let Some(Sel::Pane(p)) = &this.selected else {
                return false;
            };
            (this.herdr.panes.iter()).any(|x| &x.pane_id == p && x.workspace_id == w)
        };
        if !here(self)
            && let Some(first) = first_session(&self.rows(), w).cloned()
        {
            self.select(first, window, cx);
        }
        if folded {
            self.folded.insert(w.to_string());
        }
        here(self)
    }

    /// The selected session's project name and folder: the one it was opened in or first seen in,
    /// else its session's.
    fn selected_project(&self) -> Option<(String, String)> {
        let Some(Sel::Pane(p)) = &self.selected else {
            return None;
        };
        let pane = self.herdr.panes.iter().find(|x| &x.pane_id == p)?;
        let ws = (self.herdr.workspaces.iter()).find(|w| w.workspace_id == pane.workspace_id)?;
        let folder = (self.projects.folder(&ws.workspace_id).map(String::from))
            .or_else(|| pane.cwd.clone())?;
        Some((ws.label.clone(), folder))
    }

    /// The launchers as their file has them now (⌘K reads it each opening, as the modules): a hand
    /// edit shows at once; what's wrong with the file is said once.
    pub(crate) fn launchers_read(&mut self, cx: &mut Context<Self>) {
        let (found, why) = launchers::read(&launchers::path());
        self.launchers = found;
        if why != self.launchers_said {
            match &why {
                Some(w) => self.show(w.clone(), true, cx),
                // Fixed: its own message goes from the footer, as a module's does.
                None if self.flash.as_ref().map(|f| &f.0) == self.launchers_said.as_ref() => {
                    self.flash = None;
                }
                None => {}
            }
            self.launchers_said = why;
        }
    }

    /// Finder shows `folder`; one that's gone is said (Finder would show nothing).
    fn reveal(&mut self, folder: String, cx: &mut Context<Self>) {
        match std::path::Path::new(&folder).is_dir() {
            true => cx.reveal_path(std::path::Path::new(&folder)),
            false => self.show(format!("{folder} isn't there anymore"), true, cx),
        }
    }

    fn copy_path(&mut self, folder: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(folder.clone()));
        self.show(format!("Copied {folder}"), false, cx);
    }

    /// The projects herdr dropped, before "Other tickets" (the docs): no sessions, and + opens one in
    /// the project's folder again.
    /// `alone`: none of its tickets show, so its Board row and "No sessions" are here; else they come
    /// from its group's lines (`kept_group`).
    fn kept_project(
        &self,
        i: usize,
        k: &projects::Project,
        alone: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Some((i, k))
            .map(|(i, k)| {
                let (folder, label) = (k.folder.clone(), k.label.clone());
                let open = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_project(folder.clone(), label.clone(), Then::Session, cx)
                });
                let on = menu::On::Kept(k.clone());
                div()
                    .id(SharedString::from(format!("kept-{i}")))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            this.open_menu(on.clone(), e.position, window, cx)
                        }),
                    )
                    .mt(px(10.))
                    .mb(px(4.))
                    // Its header as a project's, with nothing to fold.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(TREE_GAP))
                            .h(px(28.))
                            .px(px(6.))
                            .text_color(c(BRIGHT))
                            .child(div().w(px(TREE_LEAD)).flex_none())
                            .child(folder_label(
                                k.label.clone(),
                                self.gone.contains_key(&k.folder),
                            ))
                            .child(
                                icon_button(
                                    SharedString::from(format!("kept-new-{i}")),
                                    "icons/plus.svg",
                                )
                                .on_click(open),
                            ),
                    )
                    .when(alone, |d| d.child(self.board_row(kept_group(k), cx)))
                    .children(self.gone_note(k.clone(), None, cx).or_else(|| {
                        alone.then(|| {
                            div()
                                .pl(px(6. + TREE_LEAD + TREE_GAP + TREE_ICON + TREE_GAP))
                                .py(px(4.))
                                .text_size(px(11.5))
                                .text_color(c(DIM))
                                .child("No sessions")
                        })
                    }))
                    .into_any_element()
            })
            .unwrap()
    }

    /// What is typed for `n`, while it is being named.
    fn typed_name(&self, n: &Naming) -> Option<&str> {
        (self.palette.as_ref())
            .filter(|p| p.naming.as_ref() == Some(n))
            .map(|p| p.query.as_str())
    }

    /// What `n`'s empty field shows: a session's name as its row shows it (an empty ↵ keeps it).
    fn naming_placeholder(&self, n: &Naming) -> String {
        match n {
            Naming::Layout => "Layout name".into(),
            Naming::Session(p) => (self.herdr.panes.iter().find(|x| &x.pane_id == p))
                .map_or_else(|| "Session name".into(), |x| x.name()),
            Naming::Project(_) => "Project name".into(),
            Naming::Command(_) => "Command".into(),
            Naming::Changes(_) => "What should change?".into(),
            Naming::Comment(..) => "Your comment on this line".into(),
            Naming::Focus(_) => "What should this PR's reviews look at?".into(),
        }
    }

    /// Whether `n`'s field is in the sidebar: not when it's hidden (mod+b), its row went (a poll) or
    /// its project is folded, and never for a layout, whose field is the titlebar's.
    fn naming_in_sidebar(&self, n: &Naming) -> bool {
        !self.sidebar_hidden
            && match n {
                Naming::Layout
                | Naming::Command(_)
                | Naming::Changes(_)
                | Naming::Comment(..)
                | Naming::Focus(_) => false,
                Naming::Session(p) => (self.rows().iter())
                    .any(|(g, r)| r.sel == Sel::Pane(p.clone()) && !self.folded.contains(g)),
                Naming::Project(w) => (self.rows().iter()).any(|(g, _)| g == w),
            }
    }

    /// Tells herdr a session's or project's new name on its socket, where the name is a JSON string:
    /// the CLI keeps a `--` in the label, so no argv can mark where it starts (tried on a scratch
    /// session). An empty session name clears its label, so its row names its agent again.
    fn rename(&mut self, n: Naming, name: String, cx: &mut Context<Self>) {
        let (method, params) = match n {
            Naming::Session(p) => (
                "pane.rename",
                serde_json::json!({"pane_id": p, "label": name}),
            ),
            Naming::Project(w) => (
                "workspace.rename",
                serde_json::json!({"workspace_id": w, "label": name}),
            ),
            Naming::Command(p) => return self.set_command(p, name, cx),
            Naming::Changes(url) => return self.pr_review(url, None, Some(name), cx),
            Naming::Comment(url, path, line) => return self.add_comment(url, path, line, name, cx),
            Naming::Focus(url) => return self.set_focus(url, name, cx),
            Naming::Layout => return,
        };
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr_request(method, params) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = r {
                    this.show(format!("Couldn't rename it: {e}"), true, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Close session (the docs' Session group) for the selected pane: risky, so ↵ twice.
    fn close_entry(&self) -> Option<Entry> {
        let Some(Sel::Pane(p)) = &self.selected else {
            return None;
        };
        let name = (self.herdr.panes.iter())
            .find(|x| &x.pane_id == p)
            .map(|x| x.name())?;
        let chord = self.keys.shown(settings::Key::CloseSession);
        let label = format!("Close session · {name}");
        Some(Entry::new(
            label,
            "Session",
            chord.as_deref(),
            Cmd::CloseSession(p.clone()),
        ))
    }

    /// Closes a pane in Herdr, its agent or shell with it; the sidebar drops it at the next read.
    /// The selection moves to a neighbouring session (`after_close`), worked out before the close.
    fn close_session(&mut self, pane: String, window: &mut Window, cx: &mut Context<Self>) {
        let (cli, closed) = (self.cli.clone(), Sel::Pane(pane.clone()));
        let then = after_close(&self.rows(), &closed);
        cx.spawn_in(window, async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr(&["pane", "close", &pane]) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match r {
                    Ok(_) => {
                        this.show("Session closed".into(), false, cx);
                        this.close_plain_shells(&closed, cx);
                        if this.selected.as_ref() == Some(&closed) {
                            match then {
                                Some(sel) => this.select(sel, window, cx),
                                None => this.selected = None,
                            }
                        }
                    }
                    Err(e) => this.show(format!("Couldn't close the session: {e}"), true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// A closed session's plain shells (Terminal + shell's, under its terminal, among them) close with it: left, each would
    /// come back as a sidebar row once its grid is pruned. A module's shell stays, as for a session
    /// gone any other way.
    fn close_plain_shells(&mut self, closed: &Sel, cx: &mut Context<Self>) {
        let plain = |b: &Block| matches!(b, Block::Shell { module: None, .. });
        let grid = match self.grid_of.as_ref() == Some(closed) {
            true => Some(&mut self.grid),
            false => self.layouts.grid_mut(closed),
        };
        let mut gone = Vec::new();
        if let Some(g) = grid {
            while let Some(i) = g.blocks.iter().position(|(b, _)| plain(b))
                && let Some(b) = g.remove_at(i)
            {
                gone.push(b);
            }
        }
        for b in gone {
            self.drop_block(b, cx);
        }
    }

    /// Once, after a `layouts.json` from before Terminal only is read (`Layouts::bars`): each
    /// session still on Terminal + shell loses its shell, the bar. Closed in Herdr only while
    /// Herdr lists it as that very shell (`Snapshot::own_shell`: ids are handed out again, and one
    /// that went may be someone else's now) and no other grid holds its tab.
    fn close_shell_bars(&mut self, cx: &mut Context<Self>) {
        for sel in std::mem::take(&mut self.layouts.bars) {
            let grid = match self.grid_of.as_ref() == Some(&sel) {
                true => Some(&mut self.grid),
                false => self.layouts.grid_mut(&sel),
            };
            let shell = grid.and_then(|g| {
                let i = (g.blocks.iter())
                    .position(|(b, _)| matches!(b, Block::Shell { module: None, .. }))?;
                g.remove_at(i)
            });
            let Some(Block::Shell { pane, tab, .. }) = &shell else {
                continue;
            };
            let ours =
                self.herdr.own_shell(pane, tab) && !self.shell_tabs().contains(&tab.as_str());
            if let (true, Some(b)) = (ours, shell) {
                self.drop_block(b, cx);
            }
        }
    }

    /// New terminal (mod+n, ⌘K): a shell in the selected session's project.
    fn new_terminal(&mut self, cx: &mut Context<Self>) {
        match self.new_in() {
            Some(ws) => self.new_pane(ws, None, cx),
            None => self.show(
                "Pick a project's session first: the terminal opens in its project".into(),
                true,
                cx,
            ),
        }
    }

    /// The project a new terminal or launcher opens in: the one whose page shows, else the selected
    /// session's.
    fn new_in(&self) -> Option<String> {
        (self.page_project().map(String::from))
            .or_else(|| self.selected.as_ref().and_then(|s| self.workspace(s)))
    }

    /// Applies a grid chord; true when the focused block may have changed.
    fn grid_action(&mut self, key: GridKey, cx: &mut Context<Self>) -> bool {
        // Under a project's page the grid isn't drawn: a chord there (⌘⌫ is Remove focused block)
        // would close or move a block of the hidden session unseen.
        if self.page.is_some() {
            let why = "That's for a session's blocks: Esc leaves this page first";
            self.show(why.into(), false, cx);
            return false;
        }
        let changed = match key {
            GridKey::Focus(d) => self.grid.focus(d),
            GridKey::Swap(d) => self.grid.swap(d),
            GridKey::Full => {
                self.grid.toggle_full();
                true
            }
            GridKey::Zoom(inwards) => self.grid.zoom_step(inwards),
            GridKey::NewShell => self.add_shell(None, cx),
            GridKey::Reset => {
                self.reset_grid(cx);
                true
            }
            GridKey::Close => self.close_block(cx),
        };
        // The fold's bar focused, by any chord (focus, or fullscreen or zoom left with it focused),
        // opens and stays open, so what's typed there shows (Pane's).
        if fold_room(&self.grid).is_some_and(|(bar, _)| bar == self.grid.focus) {
            self.set_folded(false);
            return true;
        }
        changed
    }

    /// Remove block (mod+backspace): closes the focused block, a shell's Herdr tab with it. The
    /// terminal block's session keeps running: Add Terminal (⌘K) brings it back.
    fn close_block(&mut self, cx: &mut Context<Self>) -> bool {
        match self.grid.remove() {
            Some(b) => {
                self.drop_block(b, cx);
                self.sync_terminal(cx);
                true
            }
            None => false,
        }
    }

    /// Reset layout (⌘K): the default layout (`layouts::DEFAULT`, not the pin; a chat goes), the
    /// open shells (and those opening) split back into it; one that finds no room closes.
    fn reset_grid(&mut self, cx: &mut Context<Self>) {
        let old: Vec<Block> = (std::mem::take(&mut self.grid.blocks).into_iter())
            .map(|(b, _)| b)
            .collect();
        let t = (self.layouts.find(layouts::DEFAULT))
            .expect("built in")
            .grid;
        let (grid, left, open) = layouts::fit(&t, old, &mut || self.layouts.slot());
        self.grid = grid;
        for b in left {
            if !matches!(
                b,
                Block::Shell { .. } | Block::Opening(_) | Block::Web { .. }
            ) {
                continue;
            }
            if self.grid.can_split() {
                self.grid.split(b);
            } else {
                self.drop_block(b, cx);
            }
        }
        self.open_slots(open, cx);
        // The terminal has the keys.
        let terminal = (self.grid.blocks.iter()).position(|(b, _)| *b == Block::Session);
        self.grid.focus_at(terminal.unwrap_or(0));
        self.sync_terminal(cx);
    }

    /// The Herdr workspace of a project's session, where its shells open. A ticket has none.
    fn workspace(&self, sel: &Sel) -> Option<String> {
        match sel {
            Sel::Pane(p) => (self.herdr.panes.iter())
                .find(|x| &x.pane_id == p)
                .map(|x| x.workspace_id.clone()),
            Sel::Item(_) => None,
        }
    }

    /// A Claude session (the one agent the chat can show): Herdr names it, or the window started
    /// Claude in it (Herdr names it a moment later).
    pub(crate) fn is_agent(&self, sel: &Sel) -> bool {
        if matches!(sel, Sel::Pane(p) if self.started_claude.contains(p)) {
            return true;
        }
        matches!(sel, Sel::Pane(p) if (self.herdr.panes.iter()).any(|x| &x.pane_id == p && x.agent.as_deref() == Some("claude")))
    }

    /// The grid follows the selection: the one left goes to `layouts`, the selected session's comes
    /// back, and one seen for the first time starts from the start layout, its slots asking Herdr
    /// for shells in the session's workspace (a ticket has none: its slots close). Only the shown
    /// grid's shells stream; the others' keep running in Herdr.
    fn sync_grid(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = (self.selected.clone()).filter(|s| self.grid_of.as_ref() != Some(s)) else {
            return;
        };
        let ws = self.workspace(&sel);
        // A session just made with + may land in a read taken before it: wait for one that lists it.
        if matches!(sel, Sel::Pane(_)) && ws.is_none() {
            return;
        }
        let (grid, open) = self.layouts.take(&sel);
        let left = std::mem::replace(&mut self.grid, grid);
        if let Some(of) = self.grid_of.replace(sel.clone()) {
            self.layouts.put(of, left);
        }
        self.keys_off_fold();
        self.shells.clear();
        self.webs.clear();
        for (b, _) in self.grid.blocks.clone() {
            match (b, &ws) {
                (Block::Shell { pane, .. }, _) => self.connect_shell(&pane, cx),
                (Block::Opening(id), None) => self.remove_slot(id),
                _ => {}
            }
        }
        if ws.is_some() {
            // Only a grid just made from the start template (`Layouts::start`) has slots to open.
            let held = if open.is_empty() {
                Vec::new()
            } else {
                self.layouts.held()
            };
            if !held.is_empty() {
                let name = self.layouts.start().name;
                let why = format!(
                    "A new session doesn't run {name}'s saved commands ({}): Layout: {name} runs them, asked first",
                    held.join("; ")
                );
                self.show(why, true, cx);
            }
            self.open_slots(open, cx);
        }
        self.refocus = true;
    }

    /// Add Shell command or a module (⌘K, or an add:<id> chord through it): splits the focused block for a shell in the selected session's
    /// workspace, which shows once Herdr has opened it; true when it split. A module's shell starts
    /// in the session's folder with it in its environment, and its command is typed into it.
    fn add_shell(&mut self, module: Option<modules::Module>, cx: &mut Context<Self>) -> bool {
        let Some(ws) = self.selected.as_ref().and_then(|s| self.workspace(s)) else {
            self.show(
                "Pick a project's session in the sidebar first: the shell opens in its Herdr workspace".into(),
                true,
                cx,
            );
            return false;
        };
        if !self.grid.can_split() {
            self.show("No room: a one-cell block can't be split".into(), true, cx);
            return false;
        }
        let args = self.shell_args(ws, module.is_some());
        let id = self.layouts.slot();
        let size = module.as_ref().map(|m| (m.w, m.h));
        self.grid.split_sized(Block::Opening(id), size);
        self.open_shell(args, id, module, cx);
        true
    }

    /// Add <a web module> (⌘K): splits the focused block for it; its page opens once it's drawn.
    fn add_web(&mut self, m: modules::Module, cx: &mut Context<Self>) -> bool {
        if !self.grid.can_split() {
            self.show("No room: a one-cell block can't be split".into(), true, cx);
            return false;
        }
        let n = self.layouts.slot();
        let size = Some((m.w, m.h));
        self.grid.split_sized(Block::Web { module: m.id, n }, size);
        true
    }

    /// `tab create`'s arguments for a shell in workspace `ws`, started in the selected session's
    /// folder (a module's also told it and the pane).
    fn shell_args(&self, ws: String, module: bool) -> Vec<String> {
        let Some(Sel::Pane(p)) = &self.selected else {
            return vec!["--workspace".into(), ws];
        };
        let cwd =
            (self.herdr.panes.iter().find(|x| &x.pane_id == p)).and_then(|x| x.cwd.as_deref());
        match (module, cwd) {
            (true, _) => module_args(&ws, p, cwd),
            // A plain shell opens in the session's folder too (an agent's shell, under its chat);
            // one gone (a removed worktree) would fail the open: Herdr's default then.
            (false, Some(f)) if std::path::Path::new(f).is_dir() => {
                vec!["--workspace".into(), ws, "--cwd".into(), f.into()]
            }
            (false, _) => vec!["--workspace".into(), ws],
        }
    }

    /// Asks Herdr for a shell for each slot, running its module, in the selected session's
    /// workspace; without one (a ticket), the slots close.
    fn open_slots(&mut self, open: layouts::Slots, cx: &mut Context<Self>) {
        let ws = self.selected.as_ref().and_then(|s| self.workspace(s));
        for (id, m) in open {
            match &ws {
                Some(ws) => {
                    let args = self.shell_args(ws.clone(), m.is_some());
                    self.open_shell(args, id, m, cx);
                }
                None => self.remove_slot(id),
            }
        }
    }

    /// Layout: … — template `t` over the shown grid: the shells it has a slot for move into it,
    /// the rest close, and its slots left open shells.
    fn apply_layout(&mut self, t: layouts::Template, cx: &mut Context<Self>) {
        let old = std::mem::take(&mut self.grid.blocks)
            .into_iter()
            .map(|(b, _)| b)
            .collect();
        let (grid, closed, open) = layouts::fit(&t.grid, old, &mut || self.layouts.slot());
        self.grid = grid;
        for b in closed {
            self.drop_block(b, cx);
        }
        if !open.is_empty()
            && self
                .selected
                .as_ref()
                .and_then(|s| self.workspace(s))
                .is_none()
        {
            let why = "A ticket has no Herdr workspace: the layout's shells can't open here";
            self.show(why.into(), true, cx);
        }
        self.open_slots(open, cx);
        self.sync_terminal(cx);
    }

    /// A module by id: the modules dir's, else the built-in monitor (Terminal + monitor's).
    fn module(&self, id: &str) -> Option<modules::Module> {
        (self.modules.iter().find(|m| m.id == id).cloned())
            .or_else(|| Some(layouts::monitor_module()).filter(|m| m.id == id))
    }

    /// What a block is called (its header; `move` finds it by this): the docs' Terminal, a module's
    /// name (its id until it's read), else Shell.
    fn block_name(&self, b: &Block) -> String {
        match b {
            Block::Session => "Terminal".into(),
            Block::Chat => "Chat".into(),
            Block::Shell {
                module: Some(id), ..
            } => self.module(id).map_or_else(|| id.clone(), |m| m.name),
            Block::Shell { .. } | Block::Opening(_) => "Shell".into(),
            Block::Web { module, .. } => self
                .module(module)
                .map_or_else(|| module.clone(), |m| m.name),
        }
    }

    /// Writes the layouts after a template changed, saying `done` (or why it couldn't).
    fn layouts_saved(&mut self, done: String, cx: &mut Context<Self>) {
        match self.write_layouts() {
            Ok(()) => self.show(done, false, cx),
            Err(why) => self.show(why, true, cx),
        }
    }

    /// Asks Herdr for a shell (`tab create` with `args`, a workspace's at least) to fill slot `id`,
    /// running `module` once it's there.
    fn open_shell(
        &mut self,
        args: Vec<String>,
        id: u64,
        module: Option<modules::Module>,
        cx: &mut Context<Self>,
    ) {
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let mut argv = vec!["tab", "create", "--label", herdr::BLOCK_TAB, "--no-focus"];
                    argv.extend(args.iter().map(String::as_str));
                    cli.herdr(&argv)
                })
                .await;
            let _ = this.update(cx, |this, cx| this.shell_opened(id, r, module, cx));
        })
        .detach();
    }

    /// Herdr's answer for slot `id`: the shell takes the slot in whichever grid holds it now. A slot
    /// closed meanwhile (or gone with its session) has its shell closed; a failure closes the slot.
    fn shell_opened(
        &mut self,
        id: u64,
        r: Result<Value, herdr::Error>,
        module: Option<modules::Module>,
        cx: &mut Context<Self>,
    ) {
        let ids = r.map(|v| {
            let id = |p: &str| v.pointer(p).and_then(|x| x.as_str()).map(String::from);
            (id("/root_pane/pane_id"), id("/tab/tab_id"))
        });
        let (pane, tab) = match ids {
            Ok((Some(pane), Some(tab))) => (pane, tab),
            Ok((_, tab)) => {
                if let Some(tab) = tab {
                    self.close_tab(tab, cx);
                }
                self.remove_slot(id);
                let why = "Herdr's answer named no pane for the shell";
                return self.show(why.into(), true, cx);
            }
            Err(e) => {
                self.remove_slot(id);
                return self.show(format!("Couldn't open a shell: {e}"), true, cx);
            }
        };
        let shown = self
            .grid
            .blocks
            .iter()
            .any(|(b, _)| *b == Block::Opening(id));
        match self.slot_at(id) {
            Some((g, i)) => {
                g.blocks[i].0 = Block::Shell {
                    pane: pane.clone(),
                    tab,
                    module: module.as_ref().map(|m| m.id.clone()),
                    command: None,
                }
            }
            None => return self.close_tab(tab, cx),
        }
        // An empty command is a plain shell: nothing to type.
        if let Some(m) = module.filter(|m| !m.command.is_empty()) {
            self.run_command(pane.clone(), m.command, cx);
        }
        if shown {
            self.connect_shell(&pane, cx);
            self.refocus = true;
        }
        cx.notify();
    }

    /// Types a block's command into its shell (Herdr's `pane run`; a shell takes it before its first
    /// prompt). When the program exits the shell is in front again: the block's bar offers a restart.
    fn run_command(&mut self, pane: String, command: String, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        self.runs.insert(pane.clone(), (command.clone(), u64::MAX));
        cx.spawn(async move |this, cx| {
            let typed = pane.clone();
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr(&["pane", "run", &typed, &command]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The next read may still find the shell starting up, in front: the one after won't.
                if let Some(run) = this.runs.get_mut(&pane) {
                    run.1 = this.reads + 2;
                }
                if let Err(e) = r {
                    this.show(format!("Couldn't start the command: {e}"), true, cx);
                }
            });
        })
        .detach();
    }

    /// The grid holding slot `id`, the shown one or another session's, and its place there.
    fn slot_at(&mut self, id: u64) -> Option<(&mut Grid<Block>, usize)> {
        let at = |g: &Grid<Block>| g.blocks.iter().position(|(b, _)| *b == Block::Opening(id));
        match at(&self.grid) {
            Some(i) => Some((&mut self.grid, i)),
            None => (self.layouts.grids.iter_mut()).find_map(|(_, g)| at(g).map(|i| (g, i))),
        }
    }

    fn remove_slot(&mut self, id: u64) {
        if let Some((g, i)) = self.slot_at(id) {
            g.remove_at(i);
        }
    }

    /// Writes the layouts when they changed since the last write that worked; a failure is tried
    /// again each poll, and said once while it shows.
    fn save_layouts(&mut self, cx: &mut Context<Self>) {
        if let Err(why) = self.write_layouts()
            && self.flash.as_ref().is_none_or(|(shown, ..)| *shown != why)
        {
            self.show(why, true, cx);
        }
    }

    /// Herdr's projects as its last snapshot has them, each with its first session's folder: one gone
    /// since is kept (`projects.rs`).
    fn projects_seen(&mut self, cx: &mut Context<Self>) {
        let live: Vec<projects::Live> = (self.herdr.projects(&[]).into_iter())
            .map(|(w, panes)| projects::Live {
                id: &w.workspace_id,
                label: &w.label,
                cwd: panes.first().and_then(|p| p.cwd.as_deref()),
            })
            .collect();
        self.projects.seen(&live);
        self.read_project_repos(cx);
        // Each project's folder still there, or where it went (`projects::gone`): its shells' folders
        // say. Only "not found" is gone: a folder that can't be read (permissions, a share not
        // answering) is there.
        let home = std::env::var("HOME").unwrap_or_default();
        let there = |p: &std::path::Path| {
            std::fs::metadata(p)
                .map_or_else(|e| e.kind() != std::io::ErrorKind::NotFound, |m| m.is_dir())
        };
        let shells: Vec<(&str, Vec<&str>)> = (self.herdr.projects(&[]).into_iter())
            .map(|(w, panes)| {
                let cwds = panes.iter().filter_map(|p| p.cwd.as_deref()).collect();
                (w.workspace_id.as_str(), cwds)
            })
            .collect();
        self.gone = self.projects.gone_folders(&shells, &home, there);
        self.save_projects(cx);
    }

    /// Under a project whose folder is gone (`gone`): what happened and what to do, as the owner asked
    /// (2026-11-09: "we need some kind of indication that it was either moved, or deleted"). For a
    /// project Herdr still has, by workspace `w`; a kept one, by its folder.
    fn gone_note(
        &self,
        p: projects::Project,
        w: Option<String>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        use projects::Gone;
        let g = self.gone.get(&p.folder)?;
        let home = std::env::var("HOME").unwrap_or_default();
        let said = match g {
            Gone::Trash => "In the Trash".to_string(),
            Gone::Moved(to) => match std::path::Path::new(to).strip_prefix(&home) {
                Ok(rest) => format!("Moved to ~/{}", rest.display()),
                Err(_) => format!("Moved to {to}"),
            },
            Gone::Deleted => "Folder deleted".to_string(),
            Gone::NotFound => "Folder not found".to_string(),
            Gone::Unplugged => "Drive not connected".to_string(),
        };
        let link = |id: String, text: &'static str| {
            (div().id(SharedString::from(id)).child(text))
                .text_color(c(DIM))
                .cursor_pointer()
                .hover(|s| s.text_color(c(LIME)))
        };
        let action = match (g, w) {
            (Gone::Moved(to), Some(w)) => {
                let (label, folder) = (p.label.clone(), to.clone());
                Some(
                    link(format!("use-folder-{w}"), "Use new folder").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            let p = projects::Project {
                                label: label.clone(),
                                folder: folder.clone(),
                            };
                            this.projects.opened(&w, p);
                            this.projects_seen(cx);
                            cx.notify();
                        },
                    )),
                )
            }
            // Asked first, in ⌘K: its sessions close with it (`close_project`). Only when its folder
            // is surely gone: one not found or on a drive unplugged may come back.
            (Gone::Trash | Gone::Deleted, Some(w)) => {
                let cmd = Cmd::CloseProject(w.clone(), p.label.clone());
                Some(
                    link(format!("remove-{w}"), "Remove project").on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.arm_project(cmd.clone(), window, cx)
                        },
                    )),
                )
            }
            // A kept row has no sessions to lose.
            (_, None) => {
                let cmd = Cmd::RemoveProject(p.clone());
                Some(
                    link(format!("remove-kept-{}", p.folder), "Remove project").on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.arm_project(cmd.clone(), window, cx)
                        }),
                    ),
                )
            }
            _ => None,
        };
        Some(
            div()
                .flex()
                .gap(px(6.))
                .pl(px(6. + TREE_LEAD + TREE_GAP + TREE_ICON + TREE_GAP))
                .py(px(2.))
                .text_size(px(11.5))
                .child(div().text_color(c(AMBER)).child(said))
                .when_some(action, |d, a| {
                    d.child(div().text_color(c(DIM)).child("·")).child(a)
                }),
        )
    }

    /// ⌘K with `cmd`'s entry typed and armed: ↵ runs it (as `restart_block`'s). Not listed (a read
    /// took it away): nothing.
    fn arm_project(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.project_entries().into_iter().find(|e| e.cmd == cmd) else {
            return;
        };
        self.open_palette(window, cx);
        if let Some(p) = self.palette.as_mut() {
            p.query = e.label;
            (p.picked, p.armed) = (Some(e.cmd), true);
        }
    }

    /// How many of Autopilot's tickets are off the window's lists now (`model::hidden`), the Queue
    /// page's too (so one that never ran counts, though the sidebar wouldn't list it); a finished
    /// one whose PR is over (or its ticket closed) counts only while finished ones show.
    pub(crate) fn hidden_count(&self) -> usize {
        let off = &self.projects.hidden;
        (self.items().iter())
            .filter(|i| model::hidden(i, off) && (self.show_over || !i.is_over()))
            .count()
    }

    /// Autopilot's state as the menu bar shows it: without the tickets taken off the list (#151),
    /// which would keep its icon asking for you about a ticket you removed.
    pub(crate) fn listed(&self) -> Option<model::Snapshot> {
        let mut s = self.autopilot.clone()?;
        s.items.retain(|i| !model::hidden(i, &self.projects.hidden));
        Some(s)
    }

    /// Remove from list (#151): the ticket leaves the sidebar, the Queue and the menu bar, and
    /// stays on its tracker and in Autopilot's state. Not one a run is on or about to be, nor one
    /// with a command in flight: either would go on unseen. It comes back by itself when it has
    /// news (`model::hidden`), or with Show hidden.
    fn hide_item(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.item(&id) else {
            return self.show("That ticket isn't listed anymore".into(), true, cx);
        };
        if let Some(why) = model::hide_refused(item) {
            return self.show(why.into(), true, cx);
        }
        if self.pending.busy(&id) {
            let why = "Something is on its way for this ticket: remove it once that lands";
            return self.show(why.into(), true, cx);
        }
        let (stamp, label) = (model::hide_stamp(item), item.label());
        self.projects.hidden.insert(id.clone(), stamp);
        self.save_projects(cx);
        let saved = self.projects.to_json() == self.projects_saved;
        if self.selected == Some(Sel::Item(id)) {
            match self.default_selection() {
                Some(sel) => self.select(sel, window, cx),
                None => {
                    self.selected = None;
                    self.refresh(cx)
                }
            }
        }
        // A save that failed said so: not written over (the removal holds until the window quits).
        if saved {
            let says = format!(
                "{label} is off the list until it has news. Show hidden, under the sidebar, brings it back"
            );
            self.show(says, false, cx);
        }
    }

    /// Show hidden: every ticket taken off the list is on it again, for good.
    fn show_hidden(&mut self, cx: &mut Context<Self>) {
        let n = self.projects.hidden.len();
        self.projects.hidden.clear();
        self.save_projects(cx);
        if self.projects.to_json() == self.projects_saved {
            self.show(format!("{n} back on the list"), false, cx);
        }
    }

    /// Remove project: … (closes its N sessions), asked first: workspace `w` closes with its
    /// sessions (`herdr workspace close`), and the project is forgotten, not kept. Only while Herdr
    /// still has it under `label` (an id handed out again is another project). Since #151 any
    /// project, not only one whose folder is gone: its row says how many sessions close with it.
    /// `forget`: Remove project and delete its tickets, the repository whose tickets go once it's
    /// closed (`forget_project`), never when it isn't.
    fn close_project(
        &mut self,
        w: String,
        label: String,
        forget: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let named = (self.herdr.workspaces.iter()).any(|x| x.workspace_id == w && x.label == label);
        let saved = self.projects.folders.get(&w).cloned();
        if !named {
            return self.show(format!("{label} is no longer one to remove"), true, cx);
        }
        let (cli, close) = (self.cli.clone(), w.clone());
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr(&["workspace", "close", &close]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(_) => {
                        // Forgotten, not kept: a read in flight still has it, and one taken just
                        // after the close may have kept it already.
                        this.projects.folders.remove(&w);
                        if let Some(p) = &saved {
                            this.projects.remove(p);
                        }
                        this.projects_from = this.reads + 1;
                        this.save_projects(cx);
                        // A session of it shown is gone: the next read picks another.
                        let mine = |s: &Sel| matches!(s, Sel::Pane(x) if this.herdr.panes.iter().any(|y| &y.pane_id == x && y.workspace_id == w));
                        if this.selected.as_ref().is_some_and(mine) {
                            this.selected = None;
                        }
                        match forget {
                            Some(repo) => this.forget_project(repo, label, cx),
                            None => this.show(format!("Removed {label}"), false, cx),
                        }
                    }
                    Err(e) => this.show(format!("Couldn't close {label}: {e}"), true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Writes `projects.json` when it changed since the last write that worked; a failure is tried
    /// again each poll, and said once while it shows.
    fn save_projects(&mut self, cx: &mut Context<Self>) {
        let json = self.projects.to_json();
        if json == self.projects_saved {
            return;
        }
        let path = self.cli.projects();
        match layouts::write(&path, &json) {
            Ok(()) => self.projects_saved = json,
            Err(e) => {
                let why = format!("Couldn't save the projects to {}: {e}", path.display());
                if self.flash.as_ref().is_none_or(|(shown, ..)| *shown != why) {
                    self.show(why, true, cx);
                }
            }
        }
    }

    fn write_layouts(&mut self) -> Result<(), String> {
        let json = (self.layouts).to_json(self.grid_of.as_ref().map(|s| (s, &self.grid)));
        if json == self.saved {
            return Ok(());
        }
        let path = self.cli.layouts();
        layouts::write(&path, &json)
            .map_err(|e| format!("Couldn't save the layouts to {}: {e}", path.display()))?;
        self.saved = json;
        Ok(())
    }

    fn connect_shell(&mut self, pane: &str, cx: &mut Context<Self>) {
        let (cli, font) = (self.cli.clone(), self.font.clone());
        let view = cx.new(|cx| TerminalView::new(&cli, pane, font, cx));
        let watch = cx.observe(&view, |_, _, cx| cx.notify());
        self.shells.insert(pane.to_string(), (view, watch));
    }

    /// The shown grid's web blocks each get their page (opened once: a failure stays said in its
    /// block), the others' go, and each page hears its session's context when it changes
    /// (`onContext`: the docs' `ctx` without `home`).
    fn sync_webs(&mut self, window: &Window, cx: &mut Context<Self>) {
        let shown: Vec<(u64, String)> = (self.grid.blocks.iter())
            .filter_map(|(b, _)| match b {
                Block::Web { module, n } => Some((*n, module.clone())),
                _ => None,
            })
            .collect();
        let before = self.webs.len();
        self.webs.retain(|n, _| shown.iter().any(|(m, _)| m == n));
        // A page gone gave the keys to gpui's view (`Web`'s drop): the focused block takes them back.
        self.refocus |= self.webs.len() < before;
        if shown.is_empty() {
            return;
        }
        let ctx = self.web_ctx();
        let now =
            json!({"cwd": ctx["cwd"], "paneId": ctx["paneId"], "agentStatus": ctx["agentStatus"]});
        for (n, id) in shown {
            let file = (!self.webs.contains_key(&n))
                .then(|| self.module(&id))
                .flatten()
                .and_then(|m| modules::entry_file(&modules::dir(), &m));
            if let Some(file) = file {
                let theme = web::theme(&self.font);
                let (this, acx) = (cx.entity().downgrade(), window.to_async(cx));
                // Handled on the next turn, not inside WebKit's callback: it can close this very page.
                let sent = move |body: String| {
                    let this = this.clone();
                    (acx.spawn(async move |cx| {
                        this.update_in(cx, |this, window, cx| this.web_sent(n, &body, window, cx))
                    }))
                    .detach();
                };
                self.webs
                    .insert(n, web::Web::open(window, file, &theme, sent));
            }
            if let Some(Ok(w)) = self.webs.get_mut(&n)
                && w.sent != now
            {
                w.send(&json!({ "context": now }));
                w.sent = now.clone();
            }
        }
    }

    /// The SDK's `ctx` for the shown grid's session, the docs' `{cwd, home, paneId, agentStatus}`
    /// (Herdr's status names are the docs'); with none, home and `unknown`.
    fn web_ctx(&self) -> Value {
        let home = std::env::var("HOME").unwrap_or_default();
        let pane =
            (self.session_pane()).and_then(|p| self.herdr.panes.iter().find(|x| x.pane_id == p));
        json!({
            "cwd": pane.and_then(|p| p.cwd.clone()).unwrap_or_else(|| home.clone()),
            "home": home,
            "paneId": pane.map_or("", |p| p.pane_id.as_str()),
            "agentStatus": pane.map_or("unknown", |p| p.agent_status.as_str()),
        })
    }

    /// What web block `n`'s page posted (`web::sent`: anything without its nonce is dropped). A call
    /// is answered on a background thread; `run` runs a command id of the keyboard table's.
    fn web_sent(&mut self, n: u64, body: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ok(w)) = self.webs.get(&n) else {
            return;
        };
        match web::sent(body, w.nonce()) {
            None => {}
            Some(web::Sent::Focus) => {
                let at = (self.grid.blocks.iter())
                    .position(|(b, _)| matches!(b, Block::Web { n: m, .. } if *m == n));
                if at.is_some_and(|i| self.grid.focus_at(i)) {
                    self.focus_block(window, cx);
                }
            }
            Some(web::Sent::Key(k)) => {
                if let Some(bound) = self.keys.get(&k) {
                    self.run_key(bound, window, cx);
                }
            }
            Some(web::Sent::Call { id, method, params }) if method == "run" => {
                let cmd = params.get("id").and_then(Value::as_str).unwrap_or_default();
                // Answered first: the command can close this very block.
                match settings::command(cmd) {
                    Some(bound) => {
                        self.web_answer(n, id, Ok(Value::Null));
                        self.run_key(bound, window, cx);
                    }
                    None => self.web_answer(n, id, Err(format!("no command {cmd}"))),
                }
            }
            Some(web::Sent::Call { id, method, params }) => {
                let (ctx, page) = (self.web_ctx(), w.nonce().to_string());
                cx.spawn(async move |this, cx| {
                    let r = (cx.background_executor())
                        .spawn(async move { web::answer(&method, &params, &ctx) })
                        .await;
                    let _ = this.update(cx, |this, _| {
                        // Not to the page an edit loaded meanwhile: its calls count from 1 again.
                        let same = (this.webs.get(&n))
                            .is_some_and(|w| w.as_ref().is_ok_and(|w| w.nonce() == page));
                        if same {
                            this.web_answer(n, id, r)
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// Call `id`'s answer to web block `n`'s page, if it's still there.
    fn web_answer(&self, n: u64, id: u64, r: Result<Value, String>) {
        if let Some(Ok(w)) = self.webs.get(&n) {
            w.send(&web::reply(id, r));
        }
    }

    /// A block the user closed: a shell's stream stops and its Herdr tab closes.
    fn drop_block(&mut self, block: Block, cx: &mut Context<Self>) {
        match block {
            Block::Shell { pane, tab, .. } => {
                self.shells.remove(&pane);
                self.close_tab(tab, cx);
            }
            Block::Web { n, .. } => {
                self.webs.remove(&n);
            }
            _ => {}
        }
    }

    /// A session opened is seen, as in herdr: only an explicit focus marks a pane seen there, so a
    /// finished agent reads `idle` after it (its dot goes) and one that finishes on screen never
    /// reads `done` (tried: `tab focus` turns `done` into `idle`). Best effort: a Herdr that doesn't
    /// answer already shows in the footer, and the next click tries again.
    fn mark_seen(&mut self, tab: String, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        (cx.background_executor())
            .spawn(async move { cli.herdr(&["tab", "focus", &tab]) })
            .detach();
    }

    fn close_tab(&mut self, tab: String, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn({
                    let tab = tab.clone();
                    async move { cli.herdr(&["tab", "close", &tab]) }
                })
                .await;
            // A tab already gone (its shell exited) is closed; one that stays shows in the sidebar.
            if let Err(e) = r.as_ref()
                && e.code.as_deref() != Some("not_found")
            {
                let why = format!(
                    "Couldn't close the shell's Herdr tab {tab}: {e}; it's in the sidebar now"
                );
                let _ = this.update(cx, |this, cx| this.show(why, true, cx));
            }
        })
        .detach();
    }

    /// Shell blocks follow their panes: a dropped stream connects again while the pane is there, and
    /// a block whose pane is gone (its shell exited) leaves the grid.
    fn sync_shells(&mut self, cx: &mut Context<Self>) {
        let dropped: Vec<String> = (self.shells.iter())
            .filter(|(_, (v, _))| v.read(cx).closed.is_some())
            .map(|(p, _)| p.clone())
            .collect();
        for pane in dropped {
            self.refocus = true;
            if self.herdr.panes.iter().any(|p| p.pane_id == pane) {
                self.connect_shell(&pane, cx);
                continue;
            }
            let at = (self.grid.blocks.iter())
                .position(|(b, _)| matches!(b, Block::Shell { pane: p, .. } if *p == pane));
            if let Some(i) = at
                && self.grid.remove_at(i).is_some()
            {
                self.shells.remove(&pane);
            }
        }
    }

    /// Runs `autopilot.sh <action> [<id>]` once: a second click while it runs does nothing.
    fn act(&mut self, action: Action, id: Option<String>, cx: &mut Context<Self>) {
        if action.waits_for_approval() && self.approval().is_some() {
            return self.show("Approve Autopilot's changes first".into(), true, cx);
        }
        if !self.pending.start(action, id.as_deref()) {
            let command = action.argv(id.as_deref()).join(" ");
            return self.show(
                format!("autopilot.sh {command} is already running"),
                false,
                cx,
            );
        }
        if self.flash.as_ref().is_some_and(|(_, error, _)| *error) {
            self.flash = None;
        }
        self.started_from_page(action, id.as_deref());
        cx.notify();
        let cli = self.cli.clone();
        let argv = action.argv(id.as_deref());
        cx.spawn(async move |this, cx| {
            let ran = argv.clone();
            let r = cx
                .background_executor()
                .spawn(async move { cli.autopilot(&ran) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending.finish(action, id.as_deref(), this.reads + 1);
                let command = format!("autopilot.sh {}", argv.join(" "));
                match r {
                    Ok(_) if action == Action::TrustGuards => {
                        // Now, not at the next read: that may be seconds off, or never if `json`
                        // is failing, and until then ▶ Start would say to approve first.
                        if let Some(s) = this.autopilot.as_mut() {
                            s.guards = model::Guards::default();
                        }
                        (this.approving, this.tickets.approve_own) = (None, None);
                        // Reads were refused while this waited. Autopilot's switch stays as it is:
                        // turning it on starts work, which an approval didn't ask for. What you
                        // started yourself was held back by the approval, and goes now.
                        this.read_board(cx);
                        this.sync_ticket_spec(true, cx);
                        this.let_queue_go("Approved, but queued work didn't start", cx);
                        let off = this.autopilot.as_ref().is_some_and(|s| s.paused);
                        let says = if off {
                            "Approved. Starting by itself is still off: ▶ Start works, and the \
                             Queue's switch turns it on."
                        } else {
                            "Approved."
                        };
                        this.show(says.into(), false, cx)
                    }
                    Err(e) if action == Action::TrustGuards => {
                        this.approving = None;
                        this.show(e.to_string(), true, cx)
                    }
                    Ok(out) => {
                        let line = cli::last_line(&out).unwrap_or_else(|| "done".into());
                        this.show(format!("{command}: {line}"), false, cx)
                    }
                    Err(e) => {
                        this.start_failed(action);
                        this.show(format!("{command} failed: {e}"), true, cx)
                    }
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// What Autopilot waits on the owner to approve, if anything.
    fn approval(&self) -> Option<&model::Guards> {
        (self.autopilot.as_ref())
            .map(|s| &s.guards)
            .filter(|g| g.waiting())
    }

    /// Approve, sending the sum of what the approval first showed.
    fn approve_button(&self, g: &model::Guards, cx: &mut Context<Self>) -> Stateful<Div> {
        let sum = self.approving.clone().unwrap_or_else(|| g.sum.clone());
        self.action_button("Approve", true, Action::TrustGuards, Some(sum), cx)
    }

    /// The approval, under the title bar whatever the layout holds.
    fn approval_strip(&self, cx: &mut Context<Self>) -> Option<Div> {
        let g = self.approval()?;
        let approve = self.approve_button(g, cx);
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(8.))
                .bg(c(SIDE))
                .border_b_1()
                .border_color(c(AMBER))
                .child(div().text_color(c(AMBER)).child("■"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(c(BRIGHT))
                                .child("Autopilot needs your approval"),
                        )
                        .child(div().text_color(c(FG)).child(g.says())),
                )
                .child(approve),
        )
    }

    fn read_board(&mut self, cx: &mut Context<Self>) {
        // Asked for during a read: one more follows it.
        let Some(id) = self.board_reads.start() else {
            return;
        };
        // What's on screen stays until the new read lands.
        self.board_stale = false;
        self.board_read_at = Some(Instant::now());
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    cli.autopilot_within(&["board".into(), "all".into()], model::BOARD_LIMIT)
                })
                .await
                .and_then(|out| model::parse_board(&out));
            let _ = this.update(cx, |this, cx| this.board_answered(id, r, cx));
        })
        .detach();
        // Whatever became of it, the read ends (#19): past the engine's own stop, one whose answer
        // still hasn't come is given up.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(model::BOARD_GIVE_UP).await;
            let _ = this.update(cx, |this, cx| {
                this.board_answered(id, Err(model::board_given_up()), cx)
            });
        })
        .detach();
    }

    /// Read `id`'s answer, or its limit: the first of the two ends it, the other is dropped.
    fn board_answered(
        &mut self,
        id: u64,
        r: Result<Vec<model::BoardTicket>, String>,
        cx: &mut Context<Self>,
    ) {
        let again = match self.board_reads.ended(id) {
            model::Ended::Dropped => return,
            model::Ended::Again => true,
            model::Ended::Lands => false,
        };
        // Tried again when it's due: you came back for this. No tracker set won't change by itself.
        self.board_stale |= r.as_ref().is_err_and(|e| model::board_unset(e).is_none());
        let failed = model::board_ended(&mut self.board, r, again);
        let ours = self.flash.as_ref().map(|f| &f.0) == self.board_said.as_ref();
        match failed.filter(|_| self.approval().is_none()) {
            Some(said) => {
                // Another error up there is from something you did: it stays.
                if ours || !self.flash.as_ref().is_some_and(|f| f.1) {
                    self.show(said.clone(), true, cx);
                }
                self.board_said = Some(said);
            }
            None => {
                if ours {
                    self.flash = None;
                }
                self.board_said = None;
            }
        }
        if again {
            self.read_board(cx);
        }
        cx.notify()
    }

    /// Reads the board in front of you if tickets may have moved since the last read and it's been long
    /// enough: you came back to the window, or a ticket's run started or finished. With the window
    /// away, what moved waits for you to come back.
    fn read_board_if_due(&mut self, cx: &mut Context<Self>) {
        let since_last = self.board_read_at.map(|at| at.elapsed());
        let tab = self.tickets.shown && self.grid.blocks.iter().any(|(b, _)| *b == Block::Chat);
        if self.window_active
            // Not for the Board tab of the grid the Queue hides: each read spends GitHub's budget.
            && ((tab && self.page.is_none()) || self.page_project().is_some())
            && !self.board_reads.reading()
            && self.approval().is_none()
            && model::board_due(self.board_stale, since_last)
        {
            self.read_board(cx);
        }
    }

    /// Has Autopilot mark the finished items whose PR ended (`autopilot.sh ended`), so the sidebar hides
    /// them: once a minute while you're in the window, Autopilot on or off, as its own check doesn't run
    /// while it's off. Not while its files wait for your approval.
    fn mark_ended_if_due(&mut self, cx: &mut Context<Self>) {
        let due = self.ended_at.is_none_or(|at| at.elapsed() >= ENDED_EVERY);
        if !due || self.ending || !self.window_active || self.approval().is_some() {
            return;
        }
        (self.ending, self.ended_at) = (true, Some(Instant::now()));
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            // A PR it couldn't look up is marked nothing, named in what it answers, and tried next minute.
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot(&["ended".into()]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.ending = false;
                // A row's "PR … is ready for you" stands on this check: when it can't run, or a PR
                // couldn't be looked up, say so, unless another error is being read up there. Once
                // for each thing it says: a PR that never resolves (its repository gone) would
                // otherwise bring the footer back every minute.
                let said = r.err();
                if let Some(e) = (said.as_ref()).filter(|e| this.ended_said.as_ref() != Some(*e))
                    && !this.flash.as_ref().is_some_and(|f| f.1)
                {
                    this.show(format!("Couldn't check which PRs ended: {e}"), true, cx);
                    this.ended_said = said;
                } else if said.is_none() {
                    this.ended_said = None;
                }
            });
        })
        .detach();
    }

    /// The sidebar's "+ New project": a folder picked in the system's panel becomes a Herdr workspace,
    /// a project in the sidebar, and its first pane is selected.
    fn new_project(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.picking, true) {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open as a project".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            let _ = this.update(cx, |this, _| this.picking = false);
            let dir = match picked {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(e)) => {
                    let why = format!("Couldn't open the folder panel: {e}");
                    let _ = this.update(cx, |this, cx| this.show(why, true, cx));
                    return;
                }
                _ => None,
            };
            let Some(dir) = dir else { return };
            let Some(cwd) = dir.to_str().map(String::from) else {
                let why = format!("{} isn't a UTF-8 path", dir.display());
                let _ = this.update(cx, |this, cx| this.show(why, true, cx));
                return;
            };
            let label = project_label(&dir);
            let _ = this.update(cx, |this, cx| {
                this.open_project(cwd, label, Then::Tickets, cx)
            });
        })
        .detach();
    }

    /// A Herdr workspace in `folder` named `label` (New project, or a kept project's +): its first
    /// session is selected, and the folder is the project's from now on. `then`: New project's Settings
    /// page then asks where its tickets come from (#6); a kept project's Board row shows its board (#35).
    fn open_project(&mut self, folder: String, label: String, then: Then, cx: &mut Context<Self>) {
        // A name the window takes for Autopilot's runs (a planted projects.json could hold it) is
        // made a project's, as New project's `project_label` does.
        let label = match label == herdr::AUTOPILOT_WORKSPACE {
            true => format!("{label} project"),
            false => label,
        };
        let project = projects::Project { label, folder };
        if !self.opening.insert(project.clone()) {
            return;
        }
        let (folder, label) = (project.folder.clone(), project.label.clone());
        let (cli, main) = (self.cli.clone(), self.main_window);
        cx.spawn(async move |this, cx| {
            let (dir, name) = (folder.clone(), label.clone());
            let r = cx
                .background_executor()
                .spawn(async move {
                    let label = ["--label", &name, "--no-focus"];
                    cli.herdr(&[&["workspace", "create", "--cwd", &dir][..], &label].concat())
                })
                .await;
            let made = this.update(cx, |this, cx| {
                this.opening.remove(&project);
                let mut made = None;
                match r {
                    Ok(v) => match v["root_pane"]["pane_id"].as_str() {
                        Some(pane) => {
                            this.selected = Some(Sel::Pane(pane.into()));
                            if let Some(id) = v["workspace"]["workspace_id"].as_str() {
                                // Herdr hands ids out again: a folded one's is someone else's now.
                                this.folded.remove(id);
                                this.projects.opened(id, project);
                                this.projects_from = this.reads + 1;
                                this.save_projects(cx);
                                made = Some(id.to_string());
                            }
                        }
                        None => this.show("Herdr gave no pane id".into(), true, cx),
                    },
                    Err(e) => this.show(format!("Couldn't make the project: {e}"), true, cx),
                }
                this.refresh(cx);
                made
            });
            if let (Ok(Some(w)), false) = (made, then == Then::Session) {
                let _ = main.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| match then {
                        Then::Tickets => this.ask_tickets(w, window, cx),
                        _ => this.open_page(w, window, cx),
                    })
                });
            }
        })
        .detach();
    }

    /// A terminal in `workspace`, selected, `command` typed into its shell (a launcher's).
    fn new_pane(&mut self, workspace: String, command: Option<String>, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        let claude = command.as_deref().is_some_and(starts_claude);
        let unfold = workspace.clone();
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let args = ["tab", "create", "--workspace", &workspace, "--no-focus"];
                    let made = cli.herdr(&args);
                    let pane = made?["root_pane"]["pane_id"].as_str().map(String::from);
                    // Herdr's `pane run`: typed with its Enter; the shell takes it before its prompt.
                    let ran = match (&pane, &command) {
                        (Some(p), Some(c)) => cli
                            .herdr(&["pane", "run", p, c])
                            .err()
                            .map(|e| (c.clone(), e)),
                        _ => None,
                    };
                    Ok::<_, herdr::Error>((pane, ran))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok((Some(pane), ran)) => {
                        if claude && ran.is_none() {
                            this.started_claude.insert(pane.clone());
                        }
                        // What it was opened for runs there (a plain terminal is one on purpose).
                        this.shown_once.insert(pane.clone());
                        this.selected = Some(Sel::Pane(pane));
                        // What opens shows: a project's page gives way to it, in a folded project too.
                        this.leave_page(cx);
                        this.folded.remove(&unfold);
                        if let Some((c, e)) = ran {
                            this.show(format!("Couldn't start {c}: {e}"), true, cx);
                        }
                    }
                    Ok((None, _)) => this.show("Herdr gave no pane id".into(), true, cx),
                    Err(e) => this.show(format!("Couldn't open a pane: {e}"), true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// An action's output line in the footer: a success for a few seconds, an error until the next
    /// action or a click on it.
    fn show(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.flash = Some((text, error, Instant::now()));
        if !error {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FLASH).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        cx.notify();
    }

    /// A button that runs `action` on `id`, disabled while that action is in flight.
    fn action_button(
        &self,
        label: &str,
        primary: bool,
        action: Action,
        id: Option<String>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = SharedString::from(format!("{action:?}-{}", id.as_deref().unwrap_or("")));
        if self.pending.contains(action, id.as_deref()) {
            return button(key, label, primary, false);
        }
        button(key, label, primary, true).on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.act(action, id.clone(), cx)),
        )
    }

    /// Saves an at-once limit (`model::LIMITS[lane]`) to `limits.env`, which every autopilot.sh run
    /// reads, then lets queued work start (`_continue`), as the menu bar app's chips did: raising one
    /// starts work now while Autopilot is on; lowering lets running items finish.
    fn set_at_once(&mut self, lane: usize, n: u32, cx: &mut Context<Self>) {
        let (key, path) = (model::LIMITS[lane].0, self.cli.limits());
        let what = ["Tickets", "Reviews"][lane];
        // Here, not in the background: two quick clicks are written in the order they came. Written
        // whole, then moved over it (`layouts::write`): a run reading it never sees half a file.
        let saved = (self.cli.limits_text())
            .and_then(|old| layouts::write(&path, &model::set_limit(&old, key, n)));
        if let Err(e) = saved {
            let why = format!("Couldn't save {what} at once to {}: {e}", path.display());
            return self.show(why, true, cx);
        }
        let stopped = self.autopilot.as_ref().is_some_and(|s| s.paused);
        if let Some(s) = self.autopilot.as_mut() {
            s.at_once[lane] = n;
        }
        let then = if stopped {
            " (stopped: only what you started goes)"
        } else {
            ""
        };
        self.show(
            format!("{what} at once: {}{then}", at_once_label(n)),
            false,
            cx,
        );
        // Starting work is what an approval holds back.
        if self.approval().is_some() {
            return;
        }
        self.let_queue_go("Saved, but queued work didn't start", cx);
    }

    /// Lets queued work take free slots (`_continue`; with the switch off, only what you started),
    /// saying `failed` and why if it couldn't.
    fn let_queue_go(&mut self, failed: &'static str, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot(&["_continue".into()]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = r {
                    this.show(format!("{failed}: {e}"), true, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// The menu bar's icon, from the last read of Autopilot (its panel draws itself from the window).
    fn sync_bar(&mut self) {
        let (s, error) = (self.listed(), self.autopilot_error.is_some());
        let (icon, tint) = model::bar_icon(s.as_ref(), error);
        let tip = model::state_text(s.as_ref(), error);
        if let Some(bar) = self.bar.as_mut() {
            bar.show(icon, tint, &tip);
        }
    }

    /// Whether Blockodile's login item starts this binary.
    pub(crate) fn starts_at_login(&self) -> bool {
        let this = std::env::current_exe().ok();
        self.start_at_login.as_deref() == this.as_deref().and_then(|p| p.to_str())
    }

    /// Settings → General's Open at login: its LaunchAgent written for this binary (another
    /// build's is pointed here), with the PATH the agents are found on and this window's Autopilot,
    /// or removed.
    fn toggle_login(&mut self, cx: &mut Context<Self>) {
        let on = !self.starts_at_login();
        let autopilot = self
            .cli
            .autopilot
            .parent()
            .unwrap_or(std::path::Path::new("/"));
        match login::set(on, self.agent_path.as_deref(), autopilot) {
            Ok(()) => {
                self.start_at_login = login::starts();
                let says = match on {
                    true => "Blockodile starts at login, in the menu bar",
                    false => "Blockodile no longer starts at login",
                };
                self.show(says.into(), false, cx);
            }
            Err(e) => self.show(format!("Couldn't change starting at login: {e}"), true, cx),
        }
    }

    fn open_log(&mut self, cx: &mut Context<Self>) {
        let log = self.cli.log();
        // Not through a link a run planted in `.state`: `open` would open its target.
        match std::fs::symlink_metadata(&log).is_ok_and(|m| m.is_file()) {
            true => cx.open_with_system(&log),
            false => self.show(format!("No log yet at {}", log.display()), true, cx),
        }
    }

    /// The Queue's controls for a lane (the menu bar app's): its at-once chips, Off to 3 with the
    /// one in force lit, and on Up next Run now, dimmed unless autopilot.sh would start the next
    /// queued item (`model::next_fits`).
    fn at_once_row(
        &self,
        lane: usize,
        s: &model::Snapshot,
        run_now: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let chips = (0..=3)
            .map(|n| {
                let id = SharedString::from(format!("at-once-{lane}-{n}"));
                button(id, &at_once_label(n), s.at_once[lane] == n, true).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.set_at_once(lane, n, cx)),
                )
            })
            .collect::<Vec<_>>();
        let queued = s.items.iter().any(|i| i.status == "queued");
        let run = match model::next_fits(s) {
            true => self.action_button("▶ Run now", true, Action::Next, None, cx),
            false => button("run-now", "▶ Run now", false, false),
        };
        // Queued, but its lane runs as many as it may: autopilot.sh would leave it queued.
        let full = (queued && !model::next_fits(s)).then(|| {
            div()
                .text_size(px(11.))
                .text_color(c(DIM))
                .child("Its lane is full")
        });
        let what = ["Tickets at once", "Reviews at once"][lane];
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .py(px(6.))
            .child(div().pr(px(4.)).text_color(c(FG)).child(what))
            .children(chips)
            .child(div().flex_1())
            .when(run_now, |d| d.children(full).child(run))
    }

    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.platform && k.key == "q" {
            // Handled here, not by the Edit menu's Quit: an unsaved spec edit asks first.
            cx.stop_propagation();
            if !e.is_held {
                self.quit(cx);
            }
            return;
        }
        // A key closes the menu, and does nothing else (Esc, or a chord meant for the block).
        if self.menu.is_some() {
            return self.close_menu(window, cx);
        }
        if self.palette.is_some() {
            return self.palette_key(e, window, cx);
        }
        if self.settings.is_some() {
            return self.settings_key(e, window, cx);
        }
        if self.task_board.is_some() {
            return self.board_key(e, window, cx);
        }
        self.drop_stale_comment();
        if self.queue_typing.is_some() || self.review_typing.is_some() {
            if self.keys.get(k) == Some(settings::Key::Palette) {
                return self.open_palette(window, cx);
            }
            return match self.review_typing.is_some() {
                true => self.review_key(k, window, cx),
                false => self.queue_key(k, window, cx),
            };
        }
        if self.queue_move_key(k, cx)
            || self.wiki_key(k, cx)
            || self.page_key(k, cx)
            || self.ticket_key(k, cx)
        {
            return cx.stop_propagation();
        }
        if self.keys.is_mod_digit(k) {
            // A held digit auto-repeats: "1" would turn into 11.
            if !e.is_held {
                self.jump_digit(&k.key, window, cx);
            }
            return;
        }
        // Paste and copy are a focused terminal's, which stops them there: anywhere else they go on
        // (paste to a web module's Edit menu).
        if let Some(bound) = (self.keys.get(k)).filter(|b| !b.terminals() && !b.board_only()) {
            self.run_key(bound, window, cx);
            // Handled: a chord AppKit offered as a key equivalent doesn't go on to a focused web
            // view, whose SDK would send it back to run twice.
            cx.stop_propagation();
        } else if (self.page.is_none()
            && self.chat_focused()
            && !self.tickets.shown
            // Not into the chat's draft from under the Changes tab or the Wiki tab.
            && !self.changes.shown
            && !(self.wiki.shown && self.has_wiki_tab())
            && self.chat_key(k, cx))
            || self.reply_key(k, cx)
        {
            cx.stop_propagation();
        }
    }

    /// What a chord, or a web module's `run`, does.
    fn run_key(&mut self, bound: settings::Key, window: &mut Window, cx: &mut Context<Self>) {
        match bound {
            settings::Key::Palette => self.open_palette(window, cx),
            settings::Key::Settings => self.open_settings(window, cx),
            settings::Key::Grid(key) => {
                if self.grid_action(key, cx) {
                    self.focus_block(window, cx);
                }
            }
            settings::Key::NewTerminal => self.new_terminal(cx),
            settings::Key::Sidebar => self.toggle_sidebar(cx),
            settings::Key::MoveSession(up) => self.move_session(up, cx),
            settings::Key::MoveProject(up) => self.move_project(up, cx),
            settings::Key::Project(fwd) => self.walk_projects(fwd, window, cx),
            settings::Key::Rename => self.start_rename(false, window, cx),
            settings::Key::CloseSession => match self.close_entry() {
                Some(e) => {
                    self.open_palette(window, cx);
                    if let Some(p) = self.palette.as_mut() {
                        p.query = e.label.clone();
                        // Picked, not armed: ↵ twice closes, like ⌘K's other risky rows (a Ctrl+W
                        // that deletes a word, then ↵ to send, mustn't close the agent).
                        (p.picked, p.armed) = (Some(e.cmd), false);
                    }
                }
                None => self.show(
                    "Pick a session first: mod+w closes the one selected".into(),
                    true,
                    cx,
                ),
            },
            settings::Key::NewProject => self.new_project(cx),
            settings::Key::RevealProject | settings::Key::CopyPath => {
                match self.selected_project() {
                    Some((_, f)) if bound == settings::Key::CopyPath => self.copy_path(f, cx),
                    Some((_, f)) => self.reveal(f, cx),
                    None => self.show("Pick a session first".into(), true, cx),
                }
            }
            // A focused terminal answers these itself (`terminal.rs`); nothing else runs them.
            settings::Key::Paste | settings::Key::CopySelection => {}
            // A module's chord opens the palette on it, armed: its whole command shows, and ↵ runs it
            // (the folder could have changed since the chord was bound).
            settings::Key::Add(id) => {
                self.open_palette(window, cx);
                let found = self.modules.iter().find(|m| m.id == id).cloned();
                let prefix = format!("module {id}:");
                let why = self
                    .module_wrong
                    .iter()
                    .find(|w| w.starts_with(&prefix))
                    .cloned();
                match found {
                    Some(m) => {
                        if let Some(p) = self.palette.as_mut() {
                            p.query = m.name.clone();
                            (p.picked, p.armed) = (Some(Cmd::AddModule(m)), true);
                        }
                    }
                    None => {
                        self.close_palette(None, window, cx);
                        let dir = modules::dir();
                        let why =
                            why.unwrap_or_else(|| format!("No module {id} in {}", dir.display()));
                        self.show(why, true, cx);
                    }
                }
            }
            settings::Key::TeamBoard => self.close_palette(Some(Cmd::Board), window, cx),
            settings::Key::Panel(p) => self.toggle_panel(p, cx),
            settings::Key::Queue => self.start_queueing(window, cx),
            settings::Key::Tasks(k) => self.board_action(k, window, cx),
        }
    }
}

/// Everything the palette offers, in the order an empty query lists them: the grid's new shell,
/// Remove focused block and fullscreen (with a block to focus), reset, zoom in or out (the ways it
/// can still go), the terminal or the chat when one was closed, the selected item's actions
/// (`item_actions`), the modules, the Board, Settings, the copied ticket, Autopilot on or off (once
/// its state was read), quit, focus and swap toward each block that is there, then the sidebar's
/// rows as (kind, what they belong to, row), so a long sidebar can't hide the commands.
/// (`palette_shown` adds New terminal second and the Layout rows before the sidebar's.)
fn palette_entries(
    rows: Vec<(&'static str, String, Row)>,
    grid: &Grid<Block>,
    keys: &settings::Keys,
    modules: &[modules::Module],
    autopilot: Option<&model::Snapshot>,
    item: Option<&Item>,
) -> Vec<Entry> {
    let full = if grid.full {
        "Leave fullscreen"
    } else {
        "Fullscreen block"
    };
    let shown = |cmd: Cmd| match cmd {
        Cmd::Grid(k) => keys.shown(settings::Key::Grid(k)),
        _ => None,
    };
    let mut e = vec![
        Entry::new(
            "Add Shell command",
            "Blocks",
            shown(Cmd::Grid(GridKey::NewShell)).as_deref(),
            Cmd::Grid(GridKey::NewShell),
        ),
        Entry::new(
            "Reset layout",
            "Blocks",
            shown(Cmd::Grid(GridKey::Reset)).as_deref(),
            Cmd::Grid(GridKey::Reset),
        ),
    ];
    // An empty grid (the docs' Empty) has no block to remove or show alone.
    if !grid.blocks.is_empty() {
        let (close, full_cmd) = (Cmd::Grid(GridKey::Close), Cmd::Grid(GridKey::Full));
        e.splice(
            1..1,
            [
                Entry::new(
                    "Remove focused block",
                    "Blocks",
                    shown(close.clone()).as_deref(),
                    close,
                ),
                Entry::new(full, "Blocks", shown(full_cmd.clone()).as_deref(), full_cmd),
            ],
        );
    }
    // Only the ways the zoom can still go.
    for (inwards, name) in [(true, "Zoom in"), (false, "Zoom out")] {
        if grid.next_zoom(inwards).is_some() {
            let cmd = Cmd::Grid(GridKey::Zoom(inwards));
            e.push(Entry::new(
                name,
                "Blocks",
                shown(cmd.clone()).as_deref(),
                cmd,
            ));
        }
    }
    for (b, name) in [(Block::Session, "Add Terminal"), (Block::Chat, "Add Chat")] {
        if !grid.blocks.iter().any(|(x, _)| *x == b) {
            e.push(Entry::new(name, "Blocks", None, Cmd::Show(b)));
        }
    }
    // After the grid's commands: ⌘K ↵↵ with nothing typed (a terminal's "clear", then Enter) must
    // open a shell, not approve the ticket or stop its run.
    e.extend((item.into_iter()).flat_map(|i| {
        let kind = match i.kind.as_str() {
            "review" => "Review",
            "fix" => "Fix round",
            "mention" => "Mention",
            _ => "Ticket",
        };
        model::item_actions(i).into_iter().map(move |a| {
            let label = a.on_item();
            let cmd = Cmd::Item(a, i.id.clone());
            Entry::new(format!("{label} · {}", i.label()), kind, None, cmd)
        })
    }));
    // Off the window's lists, not off its tracker (#151). Not offered while it runs.
    e.extend(item.filter(|i| model::hide_refused(i).is_none()).map(|i| {
        let label = format!("Remove from list · {}", i.label());
        Entry::new(label, "Ticket", None, Cmd::HideItem(i.id.clone()))
    }));
    e.extend(modules.iter().map(|m| {
        let label = format!("Add {}", m.name);
        Entry::new(label, "Module", None, Cmd::AddModule(m.clone()))
    }));
    e.push(Entry::new("New project…", "Herdr", None, Cmd::NewProject));
    e.push(Entry::new("Team board", "Autopilot", None, Cmd::Board));
    for p in dock::PANELS {
        let chord = keys.shown(settings::Key::Panel(p));
        e.push(Entry::new(
            p.name(),
            "Panels",
            chord.as_deref(),
            Cmd::Panel(p),
        ));
    }
    let chord = keys.shown(settings::Key::Queue);
    e.push(Entry::new(
        "Queue a task for the agent",
        "Panels",
        chord.as_deref(),
        Cmd::Queue,
    ));
    for (label, k) in [
        ("Open the board", settings::BoardKey::Open),
        ("New board task", settings::BoardKey::New),
    ] {
        let chord = keys.shown(settings::Key::Tasks(k));
        e.push(Entry::new(label, "Board", chord.as_deref(), Cmd::Tasks(k)));
    }
    let settings = keys.shown(settings::Key::Settings);
    e.push(Entry::new(
        "Open settings",
        "App",
        settings.as_deref(),
        Cmd::Settings,
    ));
    e.push(Entry::new("Check health again", "App", None, Cmd::Setup));
    e.push(Entry::new("Install Blockodile", "App", None, Cmd::Install));
    e.push(Entry::new("Open queue", "Autopilot", None, Cmd::QueuePage));
    e.push(Entry::new("Welcome guide", "App", None, Cmd::Welcome));
    e.push(Entry::new("Usage", "Autopilot", None, Cmd::Usage));
    e.push(Entry::new(
        "Automations",
        "Autopilot",
        None,
        Cmd::Automations,
    ));
    e.push(Entry::new(
        "Start copied ticket",
        "Autopilot",
        None,
        Cmd::StartCopied,
    ));
    if let Some(s) = autopilot {
        let (label, a) = if s.paused {
            ("Start Autopilot", Action::Resume)
        } else {
            ("Stop Autopilot", Action::Pause)
        };
        e.push(Entry::new(label, "Autopilot", None, Cmd::Autopilot(a)));
        // The menu bar app's controls (#108).
        if model::next_fits(s) {
            let next = Cmd::Autopilot(Action::Next);
            e.push(Entry::new(
                "Run the next queued item now",
                "Autopilot",
                None,
                next,
            ));
        }
        for (lane, what) in ["Tickets", "Reviews"].into_iter().enumerate() {
            for n in 0..=3 {
                let now = if s.at_once[lane] == n {
                    " (current)"
                } else {
                    ""
                };
                let label = format!("{what} at once: {}{now}", at_once_label(n));
                e.push(Entry::new(label, "Autopilot", None, Cmd::AtOnce(lane, n)));
            }
        }
        let log = Cmd::AutopilotLog;
        e.push(Entry::new("Open Autopilot's log", "Autopilot", None, log));
    }
    e.push(Entry::new("Quit", "Window", Some("⌘Q"), Cmd::Quit));
    // Focus and swap by direction (the docs' Blocks group), toward a block that is there only; last
    // of the commands, so their eight rows don't push the rest out of an empty query.
    for (d, side) in [
        (Dir::Left, "left"),
        (Dir::Right, "right"),
        (Dir::Up, "up"),
        (Dir::Down, "down"),
    ] {
        if grid.neighbour(d).is_some() {
            for (k, verb) in [(GridKey::Focus(d), "Focus"), (GridKey::Swap(d), "Swap")] {
                let cmd = Cmd::Grid(k);
                let label = format!("{verb} block {side}");
                e.push(Entry::new(
                    label,
                    "Blocks",
                    shown(cmd.clone()).as_deref(),
                    cmd,
                ));
            }
        }
    }
    e.extend(rows.into_iter().enumerate().map(|(n, (kind, of, r))| {
        // Hold the overlay modifier and type the number (the docs): 10 and up too.
        let keys = Some(format!("{}{}", keys.mod_symbol(), n + 1));
        Entry::new(
            // The docs' "Jump to session N", with the session's name after it.
            format!("Jump to session {} · {} · {of}", n + 1, r.key),
            kind,
            keys.as_deref(),
            Cmd::Select(r.sel),
        )
    }));
    e
}

impl Desktop {
    /// The entries the palette's query matches, best first, at most 12; and how many more matched.
    fn palette_shown(&self) -> (Vec<Entry>, usize) {
        if self.palette.as_ref().is_some_and(|p| p.naming.is_some()) {
            return (Vec::new(), 0);
        }
        let query = self.palette.as_ref().map_or("", |p| p.query.as_str());
        // Each command once here (`model::once`). A menu takes its rows from the whole list: a
        // card's menu holds the card's rows, though the selected ticket's come first.
        let entries = model::once(self.palette_all(), |e| &e.cmd);
        let hay: Vec<String> = entries.iter().map(Entry::haystack).collect();
        let order = palette::rank(query, hay.iter().map(String::as_str));
        // A typed move is read, not fuzzy-matched ("4x3" against the row's "4×3"): its rows lead.
        let moves = move_entries(query, &self.grid, &|b| self.block_name(b));
        let more = (moves.len() + order.len()).saturating_sub(12);
        let mut all: Vec<Option<Entry>> = entries.into_iter().map(Some).collect();
        let shown = (moves.into_iter())
            .chain(order.into_iter().filter_map(|i| all[i].take()))
            .take(12)
            .collect();
        (shown, more)
    }

    /// Every ⌘K row, in order, before a query ranks them; right-click menus take theirs from it
    /// (`menu::holds`).
    fn palette_all(&self) -> Vec<Entry> {
        let rows = (self.rows().into_iter())
            .map(|(group, r)| match &r.sel {
                Sel::Item(id) if self.item(id).is_some_and(Item::is_review) => {
                    ("Review", r.title.clone(), r)
                }
                Sel::Item(_) => ("Ticket", r.title.clone(), r),
                Sel::Pane(_) => {
                    let ws = (self.herdr.workspaces.iter()).find(|x| x.workspace_id == group);
                    ("Session", ws.map_or(group, |x| x.label.clone()), r)
                }
            })
            .collect();
        let mut entries = palette_entries(
            rows,
            &self.grid,
            &self.keys,
            &self.modules,
            self.autopilot.as_ref(),
            self.selected_item(),
        );
        // New terminal (the docs' Session group) once a session says which project it opens in:
        // second, after Add Shell command, so an empty query shows it and ⌘K ↵↵ still opens a shell.
        // The launchers (New: Claude…) follow it, as the docs' "new terminal, launchers" go.
        let mut launched = 0;
        if (self.selected.as_ref())
            .and_then(|s| self.workspace(s))
            .is_some()
        {
            let chord = self.keys.shown(settings::Key::NewTerminal);
            let e = Entry::new(
                "New terminal",
                "Session",
                chord.as_deref(),
                Cmd::NewTerminal,
            );
            entries.insert(1, e);
            for (i, l) in self.launchers.iter().enumerate() {
                let new = Entry::new(
                    format!("New: {}", l.name),
                    "Session",
                    None,
                    Cmd::Launch(l.clone()),
                );
                entries.insert(2 + i, new);
            }
            launched = self.launchers.len();
        }
        if let Some(e) = self.close_entry() {
            entries.insert(2 + launched, e);
        }
        let at = entries.len().min(3 + launched);
        entries.splice(at..at, self.rename_entries());
        entries.extend(self.changes_entries());
        // The sidebar's own commands go late, before its rows: their chords are the quick way.
        let mut late = layout_entries(&self.layouts, &self.grid);
        late.extend(self.restart_entries());
        late.extend(self.project_entries());
        let session = matches!(self.selected, Some(Sel::Pane(_)));
        for (cmd, name, kind, key) in [
            (
                Cmd::Project(true),
                "Next project",
                "Workspace",
                settings::Key::Project(true),
            ),
            (
                Cmd::Project(false),
                "Previous project",
                "Workspace",
                settings::Key::Project(false),
            ),
            (
                Cmd::Sidebar,
                "Toggle sidebar",
                "App",
                settings::Key::Sidebar,
            ),
            (
                Cmd::MoveSession(true),
                "Move session up",
                "Session",
                settings::Key::MoveSession(true),
            ),
            (
                Cmd::MoveSession(false),
                "Move session down",
                "Session",
                settings::Key::MoveSession(false),
            ),
            (
                Cmd::MoveProject(true),
                "Move project up",
                "Workspace",
                settings::Key::MoveProject(true),
            ),
            (
                Cmd::MoveProject(false),
                "Move project down",
                "Workspace",
                settings::Key::MoveProject(false),
            ),
        ] {
            // The moves need a selected session: hidden without one, as the docs hide what can't run.
            if !session && matches!(cmd, Cmd::MoveSession(_) | Cmd::MoveProject(_)) {
                continue;
            }
            let chord = self.keys.shown(key);
            late.push(Entry::new(name, kind, chord.as_deref(), cmd));
        }
        // On the board, its commands come first (the docs: every action is in the palette), after
        // the rows put at fixed places above.
        if self.task_board.is_some() {
            let board = (self.keys.catalog().into_iter()).filter_map(|(id, name, chord)| {
                match settings::command(&id) {
                    Some(settings::Key::Tasks(k)) if settings::Key::Tasks(k).board_only() => {
                        Some(Entry::new(name, "Board", chord.as_deref(), Cmd::Tasks(k)))
                    }
                    _ => None,
                }
            });
            entries.splice(0..0, board);
        }
        // The Specs panel's list, from the keyboard too (the docs: every action has a keyboard path).
        if let Some((found, open)) = self.specs_shown() {
            let specs = found.iter().filter(|p| Some(p.as_str()) != open).map(|p| {
                let label = format!("Spec: {}", specs::label(p));
                Entry::new(label, "Specs", None, Cmd::Spec(Some(p.clone())))
            });
            entries.extend(specs);
            if open.is_some() {
                entries.push(Entry::new("Back to specs", "Specs", None, Cmd::Spec(None)));
            }
        }
        // Review: comment on the lines picked, send the project's comments.
        if let Some((_, draft)) = self.comment_draft() {
            let label = format!("Comment on {}", review::place(&draft));
            entries.push(Entry::new(label, "Review", None, Cmd::Comment));
        }
        if let Some((_, comments)) = self.project_comments().filter(|(_, c)| !c.is_empty()) {
            let label = format!("Send review to the agent ({})", comments.len());
            entries.push(Entry::new(label, "Review", None, Cmd::SendReview));
        }
        // The Files panel from the keyboard (`files_palette`).
        let files = self.files_palette().into_iter();
        entries.extend(files.map(|(label, cmd)| Entry::new(label, "Files", None, cmd)));
        // The chat's model and agent chips (`chat_palette`).
        let agent = self.chat_palette().into_iter();
        entries.extend(agent.map(|(label, cmd)| Entry::new(label, "Agent", None, cmd)));
        // The title bar's chips (`branch_palette`).
        let git = self.branch_palette().into_iter();
        entries.extend(git.map(|(label, cmd)| Entry::new(label, "Git", None, cmd)));
        // The Board's picked card (`card_palette`), and the tickets taken off the list.
        let card = self.card_palette().into_iter();
        entries.extend(card.map(|(label, cmd)| Entry::new(label, "Card", None, cmd)));
        let off = self.hidden_count();
        if off > 0 {
            let label = format!("Show hidden tickets ({off})");
            entries.push(Entry::new(label, "Autopilot", None, Cmd::ShowHidden));
        }
        before_rows(entries, late)
    }

    fn palette_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let (shown, _) = self.palette_shown();
        let cmds: Vec<Cmd> = shown.into_iter().map(|e| e.cmd).collect();
        let clipboard = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let Some(p) = self.palette.as_mut() else {
            return;
        };
        let typed = |p: &mut Palette, text: &str| {
            p.query.push_str(text);
            (p.picked, p.armed) = (None, false);
        };
        match k.key.as_str() {
            "escape" => return self.close_palette(None, window, cx),
            _ if self.keys.get(k) == Some(settings::Key::Palette) => {
                return self.close_palette(None, window, cx);
            }
            // A name it can't have keeps the field, its reason in the footer.
            "enter" if p.naming.is_some() => {
                let named = match p.naming.clone() {
                    Some(Naming::Layout) | None => layouts::name_ok(&p.query).map(Cmd::SaveLayout),
                    Some(n) => renamed(n, &p.query),
                };
                return match named {
                    Ok(cmd) => self.close_palette(Some(cmd), window, cx),
                    Err(why) => self.show(why, true, cx),
                };
            }
            "enter" => match palette::chosen(&cmds, p.picked.as_ref()) {
                Some(cmd) => {
                    if let Some(run) = p.press(cmd) {
                        return self.close_palette(Some(run), window, cx);
                    }
                }
                // The picked entry went (a poll changed the list), or nothing matches: run nothing.
                None => (p.picked, p.armed) = (None, false),
            },
            "up" | "down" | "tab" => {
                let by = if k.key == "up" || k.modifiers.shift {
                    -1
                } else {
                    1
                };
                (p.picked, p.armed) = (palette::step(&cmds, p.picked.as_ref(), by), false);
            }
            "backspace" => {
                p.query.pop();
                (p.picked, p.armed) = (None, false);
            }
            "v" if k.modifiers.platform => {
                if let Some(text) = clipboard {
                    typed(p, &pasted(p.naming.as_ref(), &text));
                }
            }
            _ if !k.modifiers.platform && !k.modifiers.control => {
                if let Some(ch) = &k.key_char {
                    typed(p, ch);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// A digit typed with the overlay modifier held: jump now, or wait for the next digit, the
    /// modifier's release or a pause.
    fn jump_digit(&mut self, digit: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.digits.push_str(digit);
        self.jumps += 1;
        match jump_step(&self.digits, self.rows().len()) {
            Jump::Now(_) => self.finish_jump(window, cx),
            Jump::Nothing => self.digits.clear(),
            Jump::Wait => {
                let at = self.jumps;
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(JUMP_PAUSE).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if this.jumps == at {
                            this.finish_jump(window, cx);
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Lands on the row whose number was typed, if there is one.
    fn finish_jump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = std::mem::take(&mut self.digits)
            .parse::<usize>()
            .unwrap_or(0);
        if let Some((_, row)) = (n > 0)
            .then(|| self.rows().into_iter().nth(n - 1))
            .flatten()
        {
            self.select(row.sel, window, cx);
        }
        cx.notify();
    }

    /// The overlay modifier pressed or released alone: numbers show while it is held, and its
    /// release lands on the number typed.
    fn modifiers_changed(
        &mut self,
        e: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = self.keys.mod_held(&e.modifiers);
        // gpui's mac layer can drop a press it thinks repeats the last event: land on any release.
        if !held && !self.digits.is_empty() {
            self.finish_jump(window, cx);
        }
        if held != self.numbering {
            self.numbering = held;
            cx.notify();
        }
    }

    /// The modules dir as just read: the list in force, and what it refused, said when that changes
    /// (not at each read: it would replace any other footer message).
    fn modules_read(
        &mut self,
        (found, wrong): (Vec<modules::Module>, Vec<String>),
        cx: &mut Context<Self>,
    ) {
        if found != self.modules {
            self.modules = found;
            cx.notify();
        }
        let theme = web::theme(&self.font);
        for w in self.webs.values_mut().flatten() {
            w.refresh(&theme);
        }
        let before = std::mem::replace(&mut self.module_wrong, wrong.clone());
        if wrong != before {
            match module_said(&wrong) {
                Some(why) => self.show(why, true, cx),
                // All fixed: its refusal goes from the footer too, if that's still what it says.
                None => {
                    if self.flash.as_ref().map(|f| &f.0) == module_said(&before).as_ref() {
                        self.flash = None;
                        cx.notify();
                    }
                }
            }
        }
    }

    /// ⌘K: the modules dir read again, then the palette, which takes the keys while it is open.
    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.digits.clear();
        self.modules_read(modules::read(&modules::dir()), cx);
        self.launchers_read(cx);
        self.palettes += 1;
        self.drop_palette();
        self.palette = Some(Palette {
            query: String::new(),
            picked: None,
            armed: false,
            opened: self.palettes,
            naming: None,
        });
        self.focus.focus(window);
        cx.notify();
    }

    /// The palette goes. Request changes' text is kept for its field, however it closed (Esc, ⌘K,
    /// a click outside): a post that goes through forgets it (`pr_view.rs`).
    fn drop_palette(&mut self) {
        if let Some(Palette {
            naming: Some(Naming::Changes(url)),
            query,
            ..
        }) = self.palette.take()
        {
            self.changes.keep(&url, &query);
        }
    }

    /// Closes the palette, giving the keyboard back to the focused block, then runs `cmd`.
    fn close_palette(&mut self, cmd: Option<Cmd>, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_palette();
        self.focus_block(window, cx);
        match cmd {
            Some(Cmd::Select(sel)) => self.select(sel, window, cx),
            Some(Cmd::Grid(k)) => {
                if self.grid_action(k, cx) {
                    self.focus_block(window, cx);
                }
            }
            Some(Cmd::Show(b)) => {
                self.tickets.shown &= b != Block::Chat;
                self.show_block(b, window, cx);
            }
            Some(Cmd::ApplyLayout { template, .. }) => {
                self.apply_layout(template, cx);
                self.focus_block(window, cx);
            }
            Some(Cmd::PinLayout(name)) => {
                self.layouts.pin(&name);
                self.layouts_saved(format!("New sessions start from {name}"), cx);
            }
            Some(Cmd::NameLayout | Cmd::Rename(..)) => {}
            Some(Cmd::Restart(pane, command)) => self.run_restart(pane, command, cx),
            Some(Cmd::Renamed(n, name)) => self.rename(n, name, cx),
            Some(Cmd::Move { block, to }) => {
                let i = self.grid.blocks.iter().position(|(b, _)| *b == block);
                match i.map(|i| self.grid.move_to(i, to)) {
                    Some(Ok(())) => self.focus_block(window, cx),
                    Some(Err(why)) => self.show(format!("Can't move it there: {why}"), true, cx),
                    None => self.show("That block went".into(), true, cx),
                }
            }
            Some(Cmd::SaveLayout(name)) => {
                let parts = layouts::parts(&self.grid, &|id| self.module(id));
                match self.layouts.save(&name, parts) {
                    Ok(name) => self.layouts_saved(format!("Saved layout {name}"), cx),
                    Err(why) => self.show(why, true, cx),
                }
            }
            Some(Cmd::DeleteLayout(name)) => {
                self.layouts.delete(&name);
                self.layouts_saved(format!("Deleted layout {name}"), cx);
            }
            Some(Cmd::NewProject) => self.new_project(cx),
            Some(Cmd::RevealProject(folder)) => self.reveal(folder, cx),
            Some(Cmd::CopyPath(folder)) => self.copy_path(folder, cx),
            Some(Cmd::OpenLink(url)) => self.open_web(&url, cx),
            Some(Cmd::HideItem(id)) => self.hide_item(id, window, cx),
            Some(Cmd::ShowHidden) => self.show_hidden(cx),
            Some(Cmd::MoveTicket(key, column)) => self.move_ticket_to(key, &column, cx),
            Some(Cmd::TicketDetails(key)) => self.open_ticket(key, cx),
            Some(Cmd::Git(step)) => self.git_step(step, cx),
            Some(Cmd::RemoveProject(p)) => {
                self.projects.remove(&p);
                self.save_projects(cx);
            }
            Some(Cmd::CloseProject(w, label)) => self.close_project(w, label, None, cx),
            Some(Cmd::ForgetProject(repo, then)) => match *then {
                Cmd::CloseProject(w, label) => self.close_project(w, label, Some(repo), cx),
                Cmd::RemoveProject(p) => {
                    self.projects.remove(&p);
                    self.save_projects(cx);
                    self.forget_project(repo, p.label, cx);
                }
                _ => {}
            },
            Some(Cmd::AddModule(m)) => {
                let added = if m.entry.is_some() {
                    self.add_web(m, cx)
                } else {
                    self.add_shell(Some(m), cx)
                };
                if added {
                    self.focus_block(window, cx);
                }
            }
            Some(Cmd::Settings) => self.open_settings(window, cx),
            Some(Cmd::StartAgent(l)) => self.start_agent(l, false, cx),
            Some(Cmd::StartFlag(f)) => self.pick_start_flag(f, cx),
            Some(Cmd::NewTerminal) => self.new_terminal(cx),
            Some(Cmd::Launch(l)) => match self.new_in() {
                Some(ws) => self.new_pane(ws, Some(l.command), cx),
                None => self.show("Pick a project's session first".into(), true, cx),
            },
            Some(Cmd::Sidebar) => self.toggle_sidebar(cx),
            Some(Cmd::MoveSession(up)) => self.move_session(up, cx),
            Some(Cmd::MoveProject(up)) => self.move_project(up, cx),
            Some(Cmd::Project(fwd)) => self.walk_projects(fwd, window, cx),
            Some(Cmd::CloseSession(pane)) => self.close_session(pane, window, cx),
            Some(Cmd::Setup) => self.check_setup(true, cx),
            Some(Cmd::Install) => self.install_blockodile(cx),
            Some(Cmd::Board) => self.show_tab(Some(true), window, cx),
            Some(Cmd::ProjectPage(w)) => self.open_page(w, window, cx),
            Some(Cmd::ProjectSettings(w)) => self.open_project_settings(w, window, cx),
            Some(Cmd::QueuePage) => self.open_queue(window, cx),
            Some(Cmd::Welcome) => self.open_welcome(window, cx),
            Some(Cmd::Usage) => self.open_usage(window, cx),
            Some(Cmd::Automations) => self.open_automations(window, cx),
            Some(Cmd::Changes) => self.show_changes(window, cx),
            Some(Cmd::PrApprove(url, head)) => self.pr_review(url, Some(head), None, cx),
            Some(Cmd::PrMerge(url, head)) => self.pr_merge(url, head, cx),
            Some(Cmd::Review(id)) => self.review_item(id, window, cx),
            // Merge and Delete ask on the board itself, where the PR's link shows.
            Some(Cmd::Tasks(k)) => self.board_action(k, window, cx),
            Some(Cmd::Panel(p)) => self.toggle_panel(p, cx),
            Some(Cmd::Queue) => self.start_queueing(window, cx),
            Some(Cmd::Spec(path)) => self.open_spec(path, cx),
            Some(Cmd::File(path)) => self.open_file(path, cx),
            Some(Cmd::Changed(on)) => self.show_changed(on, cx),
            Some(Cmd::Dir(dir)) => self.toggle_dir(dir, cx),
            Some(Cmd::Comment) => self.start_comment(window, cx),
            Some(Cmd::SendReview) => self.send_review(cx),
            Some(Cmd::Prompt(text)) => self.prompt_agent(text, cx),
            Some(Cmd::StartCopied) => self.start_copied(cx),
            Some(Cmd::Autopilot(a)) => self.act(a, None, cx),
            Some(Cmd::AtOnce(lane, n)) => self.set_at_once(lane, n, cx),
            Some(Cmd::AutopilotLog) => self.open_log(cx),
            Some(Cmd::Item(a, id)) => self.act(a, Some(id), cx),
            Some(Cmd::Quit) => self.quit(cx),
            None => {}
        }
    }

    /// A header tab (`chat_tabs`): the session's terminal (`board` none), Chat or Board, its block in
    /// the other's place (`swap`); already on the grid, or with the other off it, focused or split in
    /// (`show_block`).
    pub(crate) fn show_tab(
        &mut self,
        board: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wiki.shown = false;
        self.wiki.finding = false;
        let (from, to) = match board {
            None => (Block::Chat, Block::Session),
            Some(_) => (Block::Session, Block::Chat),
        };
        if let Some(i) = swap(&mut self.grid, &from, to.clone()) {
            self.grid.focus_at(i);
            self.sync_terminal(cx);
            self.sync_chat(cx);
            self.focus_block(window, cx);
        } else if !self.show_block(to, window, cx) {
            return;
        }
        // A terminal folded by hand under a chat, asked for: open.
        if fold_room(&self.grid).is_some_and(|(bar, _)| bar == self.grid.focus) {
            self.set_folded(false);
        }
        match board {
            Some(b) => self.show_ticket_board(b, window, cx),
            None => cx.notify(),
        }
    }

    /// Focuses block `b`, or brings it back by splitting the focused block; with no room, says so and
    /// returns false.
    fn show_block(&mut self, b: Block, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(i) = self.grid.blocks.iter().position(|(x, _)| *x == b) {
            self.grid.focus_at(i);
        } else if self.grid.can_split() {
            self.grid.split(b);
            self.sync_chat(cx);
        } else {
            let msg = "No room for it: remove a block, or reset the layout from ⌘K";
            self.show(msg.into(), true, cx);
            return false;
        }
        self.sync_terminal(cx);
        self.focus_block(window, cx);
        true
    }

    fn palette_view(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (shown, more) = self.palette_shown();
        let cmds: Vec<&Cmd> = shown.iter().map(|e| &e.cmd).collect();
        let at = palette::highlight(&cmds, p.picked.as_ref().as_ref());
        // Only while the armed entry is still listed: a poll can take it away.
        // A module's entry is "Add <name>" (the docs); armed, its whole command shows here.
        let armed = (shown.iter())
            .find(|e| p.armed && p.picked.as_ref() == Some(&e.cmd))
            .map(|e| match &e.cmd {
                Cmd::AddModule(m) if !m.command.is_empty() => {
                    format!("{}: runs {}", e.label, m.command)
                }
                Cmd::AddModule(m) if m.entry.is_some() => {
                    let file = modules::entry_file(&modules::dir(), m).unwrap_or_default();
                    format!(
                        "{}: shows {}, which can run commands",
                        e.label,
                        file.display()
                    )
                }
                Cmd::Restart(_, command) => format!("{}: runs {command}", e.label),
                Cmd::Launch(l) | Cmd::StartAgent(l) => format!("{}: runs {}", e.label, l.command),
                Cmd::ApplyLayout { closes, runs, .. } if *closes > 0 || !runs.is_empty() => {
                    let s = if *closes == 1 { "" } else { "s" };
                    let closes = (*closes > 0).then(|| format!("closes {closes} shell{s}"));
                    let runs = runs.iter().map(|r| format!("runs {r}"));
                    let what: Vec<String> = closes.into_iter().chain(runs).collect();
                    format!("{}: {}", e.label, what.join("; "))
                }
                _ => e.label.clone(),
            });
        let query = match (&armed, p.query.is_empty()) {
            // Wraps, never cut: it is where a module's whole command shows before it runs.
            (Some(label), _) => div()
                .flex_1()
                .min_w_0()
                .text_color(c(AMBER))
                .child(format!("↵ again to run: {label}")),
            (None, true) => div()
                .text_color(c(DIM))
                .child("Type a command or a session…"),
            (None, false) => div().text_color(c(BRIGHT)).child(format!("{}▏", p.query)),
        };
        let none = shown.is_empty();
        let list = shown.into_iter().enumerate().map(|(i, e)| {
            let on = i == at;
            let cmd = e.cmd.clone();
            div()
                .id(SharedString::from(format!("palette-{i}")))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(c(if on { BRIGHT } else { FG }))
                .when(on, |d| d.bg(c(SEL)))
                .when(!on, |d| d.hover(|d| d.bg(c(HOVER))))
                .child(div().flex_1().min_w_0().truncate().child(e.label))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(c(if on { DIM_ON_SEL } else { DIM }))
                        .child(e.kind),
                )
                .children(e.keys.map(|k| {
                    div()
                        .flex_none()
                        .px(px(5.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(c(LINE2))
                        .text_size(px(11.))
                        .text_color(c(if on { LIME } else { DIM }))
                        .child(k)
                }))
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    // A double click is one press: a risky row's ask can't be clicked through
                    // unread (a menu's pick arms ⌘K right under the pointer).
                    if e.click_count() > 1 {
                        return;
                    }
                    match this.palette.as_mut().and_then(|p| p.press(cmd.clone())) {
                        Some(run) => this.close_palette(Some(run), window, cx),
                        None => cx.notify(),
                    }
                }))
        });
        let panel = div()
            .mt(px(70.))
            .w(px(620.))
            .flex()
            .flex_col()
            .p(px(4.))
            .bg(c(0x141414))
            .border_1()
            .border_color(c(LINE2))
            .rounded(px(10.))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(8.))
                    .mb(px(4.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .items_center()
                    .child(
                        svg()
                            .path("icons/search.svg")
                            .size(px(14.))
                            .text_color(c(DIM)),
                    )
                    .child(query),
            )
            .children(list)
            .when(none, |d| d.child(empty("Nothing matches")))
            .when(more > 0, |d| {
                d.child(
                    div()
                        .px(px(10.))
                        .py(px(4.))
                        .text_size(px(11.))
                        .text_color(c(DIM))
                        .child(format!("+{more} more: type to narrow")),
                )
            });
        // Over the whole window, lightly dimmed: nothing behind it gets a click or a scroll, and a
        // click outside the list closes it. It fades in once per opening.
        div()
            .id("palette")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(rgba(0x0000_0040))
            .flex()
            .justify_center()
            // A flex row stretches its child to the row's height by default: the panel is as tall as what
            // it shows.
            .items_start()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_palette(None, window, cx)
                }),
            )
            .child(panel)
            .with_animation(
                ElementId::NamedInteger("palette".into(), p.opened),
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                |d, t| d.opacity(t),
            )
    }
}

/// `move <block> <zone> [WxH]` typed in ⌘K (blockodile.dev's tiling page): a row for each block and
/// zone the words so far can mean, the one typed in full first, each saying where the block lands
/// ("Move files top right · 4×3 at 9,1"), or why it can't. Without a size the block keeps its own.
fn move_entries(query: &str, grid: &Grid<Block>, name: &dyn Fn(&Block) -> String) -> Vec<Entry> {
    let mut words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.first().is_none_or(|w| w != "move") {
        return Vec::new();
    }
    let size = words.last().and_then(|w| {
        let (w, h) = w.split_once(['x', '×'])?;
        Some((w.parse::<u8>().ok()?, h.parse::<u8>().ok()?))
    });
    if size.is_some() {
        words.pop();
    }
    let typed = words.join(" ");
    let names: Vec<String> = grid.blocks.iter().map(|(b, _)| name(b)).collect();
    let (mut whole, mut begun) = (Vec::new(), Vec::new());
    for (i, (b, r)) in grid.blocks.iter().enumerate() {
        // Spaced as typed. Two blocks of one name are told apart by where they are, found by either.
        let bare = names[i].split_whitespace().collect::<Vec<_>>().join(" ");
        let n = match names.iter().filter(|n| **n == names[i]).count() {
            1 => bare.clone(),
            _ => format!("{bare} at {},{}", r.x + 1, r.y + 1),
        };
        for (zone, col, row) in grid::ZONES {
            let says = [&bare, &n].map(|n| format!("move {} {zone}", n.to_lowercase()));
            if !says.iter().any(|s| s.starts_with(&typed)) {
                continue;
            }
            let (w, h) = size.unwrap_or((r.w, r.h));
            let to = grid::zone_rect(col, row, w, h);
            let mut label = format!("Move {n} {zone} · {w}×{h} at {},{}", to.x + 1, to.y + 1);
            if let Err(why) = grid.move_partner(i, to) {
                label += &format!(" · {why}");
            }
            let e = Entry::new(
                label,
                "Blocks",
                None,
                Cmd::Move {
                    block: b.clone(),
                    to,
                },
            );
            if says.contains(&typed) {
                &mut whole
            } else {
                &mut begun
            }
            .push(e);
        }
    }
    whole.extend(begun);
    // A full-width or full-height block's zones repeat a move: one row each, or ↑↓ (which picks a
    // command, not a place) would stop at the first.
    let mut seen = Vec::new();
    whole.retain(|e| {
        let first = !seen.contains(&e.cmd);
        seen.push(e.cmd.clone());
        first
    });
    whole
}

/// `more` put before the sidebar rows (the last of `e`), so a long sidebar can't hide them.
fn before_rows(mut e: Vec<Entry>, more: Vec<Entry>) -> Vec<Entry> {
    let at = (e.iter().position(|x| matches!(x.cmd, Cmd::Select(_)))).unwrap_or(e.len());
    e.splice(at..at, more);
    e
}

/// The Layout rows (blockodile.dev's /docs/keyboard/tiling): each template applied (asked first
/// when it would close a shell of `grid`'s), one not pinned pinned, the grid saved, yours deleted.
fn layout_entries(l: &Layouts, grid: &Grid<Block>) -> Vec<Entry> {
    let old: Vec<Block> = grid.blocks.iter().map(|(b, _)| b.clone()).collect();
    let mut e = Vec::new();
    for t in l.all() {
        let (_, closed, open) = layouts::fit(&t.grid, old.clone(), &mut || 0);
        let closes = (closed.iter())
            .filter(|b| matches!(b, Block::Shell { .. }))
            .count();
        let runs = (open.into_iter().filter_map(|(_, m)| m))
            .filter(|m| !layouts::trusted(m))
            .map(|m| m.command)
            .collect();
        let label = format!("Layout: {}", t.name);
        let cmd = Cmd::ApplyLayout {
            template: t,
            closes,
            runs,
        };
        e.push(Entry::new(label, "Layout", None, cmd));
    }
    for t in (l.all().into_iter()).filter(|t| l.pinned.as_deref() != Some(t.name.as_str())) {
        let label = format!("Pin layout: {}", t.name);
        e.push(Entry::new(label, "Layout", None, Cmd::PinLayout(t.name)));
    }
    e.push(Entry::new(
        "Save layout as template",
        "Layout",
        None,
        Cmd::NameLayout,
    ));
    for t in &l.templates {
        let label = format!("Delete layout: {}", t.name);
        e.push(Entry::new(
            label,
            "Layout",
            None,
            Cmd::DeleteLayout(t.name.clone()),
        ));
    }
    e
}

/// `tab create`'s arguments for a module's shell: in workspace `ws`, started in the session's folder
/// (where its shell is now), with the folder, the session's pane and the connection in its env.
fn module_args(ws: &str, pane: &str, folder: Option<&str>) -> Vec<String> {
    let mut args = vec!["--workspace".into(), ws.into()];
    if let Some(f) = folder {
        args.extend(["--cwd".into(), f.into()]);
    }
    for env in [
        format!("BLOCKODILE_FOLDER={}", folder.unwrap_or_default()),
        format!("BLOCKODILE_PANE={pane}"),
        "BLOCKODILE_CONNECTION=local".into(),
    ] {
        args.extend(["--env".into(), env]);
    }
    args
}

/// The footer's key line, from the chords in force (settings.json can move any of them).
fn key_line(k: &settings::Keys) -> String {
    use settings::Key;
    // ⌘⌥←↑↓→ when the four directions share their modifiers, else the left one alone.
    let arrows = |of: fn(Dir) -> GridKey| {
        let [l, r, u, d] =
            [Dir::Left, Dir::Right, Dir::Up, Dir::Down].map(|x| k.shown(Key::Grid(of(x))));
        let l = l?;
        let p = l.strip_suffix('←').unwrap_or(&l).to_string();
        let same = [(r, '→'), (u, '↑'), (d, '↓')]
            .iter()
            .all(|(c, a)| c.as_deref() == Some(format!("{p}{a}").as_str()));
        Some(if same { format!("{p}←↑↓→") } else { l })
    };
    [
        k.shown(Key::Palette).map(|c| format!("{c} commands")),
        Some(format!("{}1–9 jump", k.mod_symbol())),
        arrows(GridKey::Focus).map(|c| format!("{c} focus")),
        arrows(GridKey::Swap).map(|c| format!("{c} swap")),
        k.shown(Key::Grid(GridKey::Full))
            .map(|c| format!("{c} full")),
        k.shown(Key::Grid(GridKey::Close))
            .map(|c| format!("{c} remove")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// The session mod+↓ (`forward`) or mod+↑ goes to (the docs: "walks the sidebar, wrapping around;
/// empty projects are skipped"): the next project's first session, from the selection's project, or
/// the first (last) project when the selection is in none. `rows` are the sidebar's, as (group, row):
/// a project's tickets lead its group and are stepped over, and "Other tickets" is no project.
fn next_project(rows: &[(String, Row)], selected: Option<&Sel>, forward: bool) -> Option<Sel> {
    let mut firsts: Vec<(&str, &Sel)> = Vec::new();
    for (g, r) in rows {
        if matches!(r.sel, Sel::Pane(_)) && !firsts.iter().any(|(x, _)| x == g) {
            firsts.push((g.as_str(), &r.sel));
        }
    }
    let here = (rows.iter())
        .find(|(_, r)| Some(&r.sel) == selected)
        .and_then(|(g, _)| firsts.iter().position(|(x, _)| x == g));
    let n = firsts.len();
    let to = match (here, forward) {
        (_, _) if n == 0 => return None,
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n - 1,
    };
    Some(firsts[to].1.clone())
}

/// What a paste into `n`'s field adds: a review's text with its lines (a lone `\r` is one too), a
/// name's or a command's first line.
fn pasted(n: Option<&Naming>, text: &str) -> String {
    match n {
        Some(Naming::Changes(_) | Naming::Comment(..) | Naming::Focus(_)) => {
            text.replace("\r\n", "\n").replace('\r', "\n")
        }
        _ => text.lines().next().unwrap_or_default().to_string(),
    }
}

/// The keys `n`'s field shows beside it. Request changes names the pull request it posts on and
/// how much: the field shows a long text's end only.
fn naming_hint(n: &Naming, typed: &str) -> String {
    match n {
        Naming::Layout => "↵ saves · Esc cancels".into(),
        Naming::Command(_) => "↵ runs it · Esc cancels".into(),
        Naming::Changes(url) => {
            let text = typed.trim();
            let lines = match text.lines().count() {
                0 | 1 => String::new(),
                n => format!(" ({n} lines)"),
            };
            format!(
                "↵ posts {} characters{lines} on {} as you · Esc keeps it",
                text.chars().count(),
                pr::name(url).unwrap_or_else(|| url.clone())
            )
        }
        Naming::Comment(_, path, line) => {
            format!("↵ adds it to {path}:{line}, not posted yet · Esc cancels")
        }
        Naming::Focus(_) => {
            "↵ keeps it for this PR's next review (empty: none) · Esc cancels".into()
        }
        _ => "Renaming · ↵ saves · Esc cancels".into(),
    }
}

/// The rename typed for `n`, trimmed. A blank session name clears its label (herdr then names it by
/// its agent); a project can't be left without one (herdr would take a blank label).
fn renamed(n: Naming, typed: &str) -> Result<Cmd, String> {
    let name = typed.trim().to_string();
    // A review's text is markdown: its lines, tabs (pasted code) and joined emoji stay; still no
    // character that hides or reorders what is posted under the owner's name.
    if matches!(
        n,
        Naming::Changes(_) | Naming::Comment(..) | Naming::Focus(_)
    ) {
        if modules::hides(&name.replace(['\n', '\t', '\u{200d}'], "")) {
            return Err("A review can't hold hidden or reordering characters".into());
        }
        // autopilot.sh's review_brief reads this much of it.
        if matches!(n, Naming::Focus(_)) && name.chars().count() > 2000 {
            return Err("A focus is 2,000 characters at most".into());
        }
    } else if modules::hides(&name) || name.contains('\n') {
        let what = if matches!(n, Naming::Command(_)) {
            "A command"
        } else {
            "A name"
        };
        return Err(format!("{what} is plain characters on one line"));
    }
    if matches!(n, Naming::Command(_)) && name.is_empty() {
        return Err("Type the command to run".into());
    }
    if matches!(n, Naming::Changes(_)) && name.is_empty() {
        return Err("Say what should change".into());
    }
    if matches!(n, Naming::Comment(..)) && name.is_empty() {
        return Err("Say what the comment is".into());
    }
    if matches!(n, Naming::Project(_)) {
        if name.is_empty() {
            return Err("A project needs a name".into());
        }
        // The window and autopilot.sh tell Autopilot's workspace by its label (`project_label`).
        if name == herdr::AUTOPILOT_WORKSPACE {
            return Err(format!("{name} is Autopilot's own workspace's name"));
        }
    }
    Ok(Cmd::Renamed(n, name))
}

/// The name being typed, as a field with a caret; `empty` shows, dim, while nothing is.
fn name_field(text: &str, empty: &str, fit: usize) -> Div {
    div()
        .px(px(6.))
        .rounded(px(3.))
        .border_1()
        .border_color(c(LIME))
        .text_color(c(if text.is_empty() { DIM } else { BRIGHT }))
        .truncate()
        .child(field_text(text, empty, fit))
}

/// A name field's text and caret. Past `fit` characters its end shows, where typing goes (a
/// truncated end would hide the caret).
fn field_text(text: &str, empty: &str, fit: usize) -> String {
    let n = text.chars().count();
    if text.is_empty() {
        format!("{empty}▏")
    } else if n > fit {
        let end: String = text.chars().skip(n + 1 - fit).collect();
        format!("…{end}▏")
    } else {
        format!("{text}▏")
    }
}

/// Whether a read numbered `read` may call `pane`'s program exited: not until the second read after
/// its command was typed in (`Desktop::runs`). One started before would find the old exit, and the
/// next may find the login shell still starting, in front, before the program is.
fn exit_shows(runs: &HashMap<String, (String, u64)>, pane: &str, read: u64) -> bool {
    runs.get(pane).is_none_or(|(_, from)| read >= *from)
}

/// The footer's line for the modules dir's refusals: the first, and whether more follow.
fn module_said(wrong: &[String]) -> Option<String> {
    let more = if wrong.len() > 1 { " (and more)" } else { "" };
    wrong.first().map(|w| format!("{w}{more}"))
}

/// Where the selection goes when session `closed` closes: the next session in its project, else the
/// one before it, else the nearest session elsewhere (a ticket isn't one). None when it was the last.
fn after_close(rows: &[(String, Row)], closed: &Sel) -> Option<Sel> {
    let panes: Vec<(&str, &Sel)> = (rows.iter())
        .filter(|(_, r)| matches!(r.sel, Sel::Pane(_)))
        .map(|(g, r)| (g.as_str(), &r.sel))
        .collect();
    let at = panes.iter().position(|(_, s)| *s == closed)?;
    let group = panes[at].0;
    let near = |same: bool| {
        let fits = |i: &usize| (panes[*i].0 == group) == same;
        (at + 1..panes.len())
            .find(fits)
            .or_else(|| (0..at).rev().find(fits))
    };
    near(true)
        .or_else(|| near(false))
        .map(|i| panes[i].1.clone())
}

/// A new project's workspace label: its folder's name, except Autopilot's own label, which would make the
/// window take the project's panes for Autopilot's runs.
fn project_label(dir: &std::path::Path) -> String {
    let name = dir.file_name().map_or_else(
        || dir.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    if name == herdr::AUTOPILOT_WORKSPACE {
        format!("{name} project")
    } else {
        name
    }
}

fn pick_font(installed: &[String]) -> &'static str {
    FONTS
        .into_iter()
        .find(|f| installed.iter().any(|i| i == f))
        .unwrap_or("Menlo")
}

fn c(hex: u32) -> Rgba {
    rgb(hex)
}

/// Blockodile's crocodile (`assets/`, from `docs/branding/blockodile/`): 44 px, the title bar's 22 pt on Retina.
fn logo() -> Arc<Image> {
    static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
        let png = include_bytes!("../assets/blockodile-44.png");
        Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec()))
    });
    LOGO.clone()
}

/// A status mark; `frame` turns the spinner.
fn mark(m: Mark, frame: usize) -> AnyElement {
    let (symbol, color) = match m {
        Mark::Review => {
            return svg()
                .path("icons/git-pull-request.svg")
                .size(px(12.))
                .flex_none()
                .text_color(c(LIME))
                .into_any_element();
        }
        Mark::Working => (model::SPINNER[frame % 10], LIME),
        Mark::Waiting => ("?", AMBER),
        Mark::Paused => ("‖", AMBER),
        Mark::Failed => ("✕", RED),
        Mark::Approval => ("!", RED),
        // The docs' sidebar: a green dot when done, a blue one when it answered unseen, nothing idle.
        Mark::Done => ("●", LIME),
        Mark::Answered => ("●", BLUE),
        Mark::Queued => ("○", DIM),
        Mark::Off => ("–", DIM),
        Mark::Idle => ("", DIM),
    };
    div()
        .flex_none()
        .w(px(12.))
        .flex()
        .justify_center()
        .font_weight(FontWeight::BOLD)
        .text_color(c(color))
        .child(symbol)
        .into_any_element()
}

/// An at-once limit as its chip and ⌘K row say it.
fn at_once_label(n: u32) -> String {
    if n == 0 { "Off".into() } else { n.to_string() }
}

/// A button; a disabled one (its action in flight) is dimmed and takes no clicks.
fn button(id: impl Into<ElementId>, label: &str, primary: bool, enabled: bool) -> Stateful<Div> {
    let b = div()
        .id(id)
        .px(px(10.))
        .py(px(3.))
        .rounded(px(6.))
        .border_1()
        .text_size(px(12.))
        .child(label.to_string());
    if !enabled {
        return b.border_color(c(LINE2)).text_color(c(DIM)).opacity(0.6);
    }
    let b = b.cursor_pointer();
    if primary {
        b.bg(c(LIME))
            .border_color(c(LIME))
            .text_color(c(INK))
            .font_weight(FontWeight::SEMIBOLD)
    } else {
        b.border_color(c(LINE2))
            .text_color(c(0xc4c4c4))
            .hover(|s| s.border_color(c(LIME)).text_color(c(BRIGHT)))
    }
}

/// A switch, on or off: the Queue's start switch, Settings' Open at login.
fn switch(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(30.))
        .h(px(16.))
        .rounded(px(8.))
        .p(px(2.))
        .flex()
        .when(on, |d| d.bg(c(OLIVE)).justify_end())
        .when(!on, |d| d.bg(c(0x262626)))
        .child(
            div()
                .size(px(12.))
                .rounded(px(6.))
                .bg(c(if on { LIME } else { 0x8a8a8a })),
        )
}

fn block(header: impl IntoElement, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .min_h_0()
        .min_w_0()
        .border_1()
        .border_color(c(LINE))
        .bg(c(PANEL))
        .rounded(px(8.))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(32.))
                .px(px(10.))
                .rounded_t(px(8.))
                .border_b_1()
                .border_color(c(LINE))
                .bg(c(SIDE))
                .text_size(px(12.5))
                .text_color(c(BRIGHT))
                .child(header),
        )
        .child(body)
}

/// A page in place of the selection (Usage, Automations): one block, its header row over its body.
fn page(header: Div, body: Stateful<Div>) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .p(px(3.))
        .child(block(header, body).flex_1())
        .into_any_element()
}

/// A page's header row: its title, then a `div().flex_1()` and its buttons.
fn page_header() -> Div {
    div().flex().flex_1().min_w_0().items_center().gap(px(8.))
}

/// A page's body, scrolling.
fn page_body(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(16.))
        .pb(px(12.))
}

/// A page's Done: back to the selection.
fn done_button(cx: &mut Context<Desktop>) -> Stateful<Div> {
    button("page-done", "Done", true, true)
        .flex_none()
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.leave_page(cx)))
}

/// A line that stands for a page's rows: nothing yet, or why there are none.
fn page_line(text: impl Into<SharedString>, color: u32) -> Div {
    div().py(px(12.)).text_color(c(color)).child(text.into())
}

/// A page's small print: a section's title, the note at its end.
fn page_note(text: impl Into<SharedString>) -> Div {
    div()
        .pt(px(16.))
        .text_size(px(12.))
        .text_color(c(DIM))
        .child(text.into())
}

/// What a page read, or the line to show while the read runs or when it failed.
fn unread<T>(read: &Option<Result<T, String>>) -> Result<&T, AnyElement> {
    match read {
        None => Err(page_line("Reading…", DIM).into_any_element()),
        Some(Err(e)) => Err(page_line(e.clone(), RED).into_any_element()),
        Some(Ok(t)) => Ok(t),
    }
}

/// A terminal block's header icon (ThinkRail's "Terminal 1" tab).
fn terminal_icon() -> gpui::Svg {
    svg()
        .path("icons/square-terminal.svg")
        .size(px(14.))
        .flex_none()
        .text_color(c(DIM))
}

/// A project's folder and name in the sidebar (ThinkRail's): the folder lime and filled, in its
/// sessions' agent-icon column, the name 13.5 px medium, so a project reads apart from its sessions.
/// Its folder `gone` (`projects::gone`): the folder dim.
fn folder_label(label: String, gone: bool) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(TREE_GAP))
        .child(
            svg()
                .path("icons/folder-fill.svg")
                .size(px(TREE_ICON))
                .flex_none()
                .text_color(c(if gone { DIM } else { LIME })),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
}

/// A folder in the user's Trash (`~/.Trash`), where macOS moves a deleted one; a shell in it follows it
/// there.
fn in_trash(folder: &str) -> bool {
    std::env::var("HOME").is_ok_and(|h| {
        std::path::Path::new(folder).starts_with(std::path::Path::new(&h).join(".Trash"))
    })
}

/// A launcher's command that runs Claude Code (`claude`, a path to it, or either with arguments).
fn starts_claude(command: &str) -> bool {
    let first = command.split_whitespace().next().unwrap_or_default();
    first.rsplit('/').next() == Some("claude")
}

/// `to` in `from`'s place: where, or None when `from` isn't on the grid or `to` already is.
fn swap(g: &mut Grid<Block>, from: &Block, to: Block) -> Option<usize> {
    if g.blocks.iter().any(|(b, _)| *b == to) {
        return None;
    }
    let i = g.blocks.iter().position(|(b, _)| b == from)?;
    g.blocks[i].0 = to;
    Some(i)
}

/// The block that folds to a bar and the block that takes its room, while the grid shows both: the
/// terminal under the one block above it. None under fullscreen or zoom. A shell never folds (the
/// owner, 2026-12-15: "remove the shell bar completely").
fn fold_room(g: &Grid<Block>) -> Option<(usize, usize)> {
    if g.full || g.zoomed() {
        return None;
    }
    let terminal = (g.blocks.iter()).position(|(b, _)| *b == Block::Session)?;
    Some((terminal, g.above(terminal)?))
}

/// Whether a header tab shows (`chat_tabs`): the terminal's (`tab` none), Chat (`Some(false)`) or
/// Board (`Some(true)`), in the terminal's header or the chat block's (`terminal`), with the terminal
/// on the grid `beside` the chat block and the `board` shown in it. The Board's tab is only its own
/// label while it's shown (⌘K Team board): the sidebar's Board row is the way to it (the owner,
/// 2026-12-07: "you already have a board button in the project"). The chat view has its tab only in
/// its own header, while it shows the chat or sits beside the terminal (laid out on purpose, so the
/// board is never a dead end): Claude's own screen is the chat (the owner, 2026-11-09: "the issue is
/// the chat itself").
fn tab_shown(tab: Option<bool>, terminal: bool, beside: bool, board: bool) -> bool {
    match tab {
        None => terminal || !beside,
        Some(true) => !terminal && board,
        Some(false) => !terminal && (!board || beside),
    }
}

/// The sidebar already names a connected Claude pane, even before its first reply.
/// When Chat is beside the terminal, the message box owns the model chip.
fn header_says(tabs: bool, status: bool, claude_pane: bool, live: bool) -> (bool, bool) {
    (tabs && status, !(claude_pane && live))
}

/// `fold_room`, while its terminal is folded: as last `set` by hand, else open. A terminal that
/// `asks` (a prompt only it can answer: the chat can't) never is.
fn folded_in(g: &Grid<Block>, set: Option<bool>, asks: bool) -> Option<(usize, usize)> {
    fold_room(g).filter(|_| set == Some(true) && !asks)
}

/// A small icon button: a 13 px dim icon in a 20 px square that lights on hover (a caller may
/// resize the square).
fn icon_button(id: impl Into<ElementId>, path: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(20.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(c(HOVER)))
        .child(svg().path(path).size(px(13.)).text_color(c(DIM)))
}

/// A block's or panel's note when it has nothing to show; it wraps inside them (centred in a flex
/// row, a long one spilled over the blocks beside it).
fn empty(text: &str) -> Div {
    div()
        .py(px(14.))
        .px(px(12.))
        .text_center()
        .text_color(c(DIM))
        .child(text.to_string())
}

/// An entry of the menu bar panel's lists: the mark, the key and the title on one line, then
/// whatever follows.
fn entry(mark: AnyElement, key: String, title: String) -> Div {
    div()
        .flex()
        .flex_col()
        .py(px(7.))
        .border_b_1()
        .border_color(c(LINE))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(mark)
                .child(div().flex_none().text_color(c(BRIGHT)).child(key))
                .child(div().min_w_0().truncate().text_color(c(DIM)).child(title)),
        )
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_webs(window, cx);
        self.sync_spec_edit();
        // A web view is drawn over the window: under the task board or a project's page the blocks
        // aren't drawn, so neither are they.
        if self.task_board.is_some() || self.page.is_some() {
            for w in self.webs.values().flatten() {
                let _ = w.view.set_visible(false);
            }
        }
        self.drop_stale_comment();
        // The TODO line keeps the keys: a stream reconnecting mustn't take them mid-word.
        if self.palette.is_none()
            && self.settings.is_none()
            && self.menu.is_none()
            && self.queue_typing.is_none()
            && self.review_typing.is_none()
            && std::mem::take(&mut self.refocus)
        {
            self.focus_view(window, cx);
        }
        // Any change of layout (a split, swap, resize, close, fullscreen, reset, a shell that went) starts
        // a glide from where the blocks are drawn; frames come while it runs.
        if self.glide.track(&self.grid, self.glide_t()) {
            self.moved_at = Instant::now();
        }
        if self.glide_t() < 1. {
            window.request_animation_frame();
        }
        if self
            .terminal
            .as_ref()
            .is_some_and(|t| t.read(cx).frames > 0)
        {
            self.disconnected = None;
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(BG))
            .text_color(c(FG))
            // The system's UI font (gpui's default); the monospace one is the terminals' and code's.
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .child(self.title_bar(cx))
            .children(self.approval_strip(cx))
            .child(match &self.task_board {
                // In place of the sidebar and the blocks (the session's terminal shows in it).
                Some(b) => self.board_view(b, cx),
                None => div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!self.sidebar_hidden, |d| d.child(self.sidebar(cx)))
                    .child(match &self.page {
                        Some(project_page::Page::Project(w)) => self.page_view(w, cx),
                        Some(project_page::Page::Welcome) => self.welcome_view(cx),
                        Some(project_page::Page::Usage) => self.usage_view(cx),
                        Some(project_page::Page::Automations) => self.automations_view(cx),
                        None => self.blocks(cx).into_any_element(),
                    })
                    .children(self.dock_view(cx))
                    .child(self.rail(cx)),
            })
            .child(self.footer(cx))
            .children(self.settings.as_ref().map(|p| self.settings_view(p, cx)))
            .children(self.menu_view(cx))
            // Naming, the palette gives way to the name's field (the docs).
            .children(
                (self.palette.as_ref())
                    .filter(|p| p.naming.is_none())
                    .map(|p| self.palette_view(p, cx)),
            )
    }
}

impl Desktop {
    /// How far the running glide has got, eased: 1 once it's done.
    fn glide_t(&self) -> f32 {
        ease_out_quint()((self.moved_at.elapsed().as_secs_f32() / GLIDE.as_secs_f32()).min(1.))
    }

    /// The grid: each block on its cells of the 12×6 grid (the fullscreen one over all of it, the
    /// others no longer drawn once it has grown), the focused one outlined in green. A block glides
    /// from where it was when the layout changes, and a new one fades in. A click in a block focuses
    /// it, and a grip in each corner that has an inner edge resizes it (none under fullscreen or zoom).
    fn blocks(&self, cx: &mut Context<Self>) -> Div {
        let (g, t) = (&self.grid, self.glide_t());
        let folded = self.grid_fold();
        let bar = fold_room(g).map(|(bar, _)| bar);
        // A block the view doesn't reach isn't drawn: under fullscreen once the glide ends, zoomed at
        // once, since a terminal gliding out past the edge would tell Herdr a size it's never shown at
        // (gliding back in is shorter than a size takes to settle).
        let covered = |i: usize| !g.in_view(i) && (t >= 1. || g.zoomed());
        // The grips pull on the grid's cells: none while a block is fullscreen or the view zoomed.
        let grips_on = !g.full && !g.zoomed();
        let inner = |r: grid::Rect, d: Dir| match d {
            Dir::Left => r.x > 0,
            Dir::Right => r.x + r.w < grid::COLS,
            Dir::Up => r.y > 0,
            Dir::Down => r.y + r.h < grid::ROWS,
        };
        let grips = |b: &Block, r: grid::Rect| -> Vec<Stateful<Div>> {
            let corners = [Dir::Left, Dir::Right]
                .into_iter()
                .flat_map(|h| [(h, Dir::Up), (h, Dir::Down)])
                .filter(move |&(h, v)| grips_on && (inner(r, h) || inner(r, v)));
            corners
                .map(move |(h, v)| {
                    let id = format!("grip-{}-{h:?}{v:?}", block_key(b));
                    // The grip takes the click (the block's capture needs its own hitbox hovered): a pull
                    // moves no focus. The wheel still scrolls the block.
                    let d = div().id(SharedString::from(id)).absolute().size(px(10.));
                    let d = if h == Dir::Left {
                        d.left_0()
                    } else {
                        d.right_0()
                    };
                    let d = if v == Dir::Up {
                        d.top_0()
                    } else {
                        d.bottom_0()
                    };
                    let d = if (h == Dir::Left) == (v == Dir::Up) {
                        d.cursor_nwse_resize()
                    } else {
                        d.cursor_nesw_resize()
                    };
                    d.block_mouse_except_scroll().on_drag(
                        Corner {
                            block: b.clone(),
                            h,
                            v,
                        },
                        |_, _, _, cx| cx.new(|_| EmptyView),
                    )
                })
                .collect()
        };
        // Zoomed, the blocks beyond the view are placed outside the area: clipped, not over the sidebar.
        let grid = (div().flex_1().min_w_0().relative().m(px(3.))).overflow_hidden();
        let grid = grid.when(g.blocks.is_empty(), |d| {
            let hint = "No blocks: ⌘K, then Add Terminal, Add Shell command or a module";
            (d.flex().items_center().justify_center()).child(empty(hint))
        });
        let drawn: Vec<(usize, [f32; 4])> = (g.placed().into_iter())
            .filter(|&(i, _)| !covered(i))
            .collect();
        // A web view is drawn over the window, whatever covers its block: it shows only while its
        // block is drawn, and never under the palette, Settings or a menu.
        let over = self.palette.is_some() || self.settings.is_some() || self.menu.is_some();
        // Hidden with the keys, a web view would leave them with the window: the palette's go to gpui.
        if let Some(w) = (self.webs.values().flatten().next()).filter(|_| over) {
            w.release_keys();
        }
        for (n, w) in &self.webs {
            let web = |i: usize| matches!(&g.blocks[i].0, Block::Web { n: m, .. } if m == n);
            if let Ok(w) = w {
                let _ = w
                    .view
                    .set_visible(!over && drawn.iter().any(|&(i, _)| web(i)));
            }
        }
        grid.on_drag_move(cx.listener(Self::pull_corner))
            .children((drawn.into_iter()).map(|(i, to)| {
                let (b, r) = g.blocks[i].clone();
                let [x, y, w, h] = self.glide.drawn(&b, t).unwrap_or(to);
                // A dropped stream's red border shows even on the focused block.
                let cut = match &b {
                    Block::Session => self.terminal_cut(cx),
                    Block::Shell { pane, .. } => self.shell_closed(pane, cx).is_some(),
                    Block::Chat | Block::Opening(_) | Block::Web { .. } => false,
                };
                // The fold's bar block (`fold_room`): whether it's folded.
                let fold = (bar == Some(i)).then(|| folded.is_some());
                let body = match &b {
                    Block::Session => self.terminal_block(fold, cx),
                    Block::Chat => self.chat_block(cx),
                    Block::Shell { pane, .. } => {
                        let command = self.block_command(&b);
                        self.shell_block(pane, &self.block_name(&b), command, cx)
                    }
                    Block::Opening(_) => block(div().child("Shell"), empty("Opening a shell…")),
                    Block::Web { module, n } => self.web_block(module, *n, &self.block_name(&b)),
                };
                div()
                    .id(SharedString::from(format!("block-{}", block_key(&b))))
                    .absolute()
                    // Blocks overlap under fullscreen and mid-glide: a click reaches the top one only.
                    .occlude()
                    // A shrinking terminal still draws at its old size until the new one settles:
                    // clipped to its block, not spilling onto the neighbours.
                    .overflow_hidden()
                    .left(relative(x))
                    .w(relative(w))
                    // The folded block is a bar on the bottom edge, whatever the window's height.
                    .map(|d| match folded {
                        Some((bar, _)) if bar == i => d.bottom(px(0.)).h(px(TERMINAL_BAR)),
                        Some((_, over)) if over == i => d.top(relative(y)).bottom(px(TERMINAL_BAR)),
                        _ => d.top(relative(y)).h(relative(h)),
                    })
                    .when(self.glide.fading(&b) && t < 1., |d| d.opacity(t))
                    .p(px(3.))
                    .capture_any_mouse_down(cx.listener(
                        move |this, _: &MouseDownEvent, window, cx| {
                            // Folded, or open only for a prompt: open, and it stays so.
                            if fold_room(&this.grid).is_some_and(|(bar, _)| bar == i) {
                                this.set_folded(false);
                                cx.notify();
                            }
                            if this.grid.focus_at(i) {
                                this.focus_block(window, cx);
                            }
                        },
                    ))
                    // Focused by the capture above: ⌘K's block rows act on it.
                    .on_mouse_down(MouseButton::Right, {
                        let on = menu::On::Block(b.clone());
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            this.open_menu(on.clone(), e.position, window, cx)
                        })
                    })
                    .child(
                        body.size_full()
                            .when(i == g.focus && !cut, |d| d.border_color(rgba(FOCUS))),
                    )
                    .children(grips(&b, r))
            }))
    }

    /// The shown grid's fold (`folded_in`), for the shown session.
    fn grid_fold(&self) -> Option<(usize, usize)> {
        let asks = self.session_pane().is_some_and(|p| {
            (self.herdr.panes.iter()).any(|x| x.pane_id == p && x.agent_status == "blocked")
        });
        let set = (self.selected.as_ref()).and_then(|s| self.folds.get(s).copied());
        folded_in(&self.grid, set, asks)
    }

    /// A folded bar never keeps the keys (they'd go to a block not drawn): the block above takes them.
    fn keys_off_fold(&mut self) {
        if let Some((_, over)) = self.grid_fold().filter(|&(bar, _)| bar == self.grid.focus) {
            self.grid.focus_at(over);
        }
    }

    /// Folds the shown grid's bar block (`fold_room`), or opens it, for the shown session.
    fn set_folded(&mut self, folded: bool) {
        if let (Some(s), Some(_)) = (self.selected.clone(), fold_room(&self.grid)) {
            self.folds.insert(s, folded);
        }
    }

    /// A corner grip pulled: the corner follows the pointer to the nearest grid point, as far as the
    /// blocks let it (`Grid::drag_corner`).
    fn pull_corner(&mut self, e: &DragMoveEvent<Corner>, _: &mut Window, cx: &mut Context<Self>) {
        // Fullscreen or zoom mid-pull hides the grips and pauses the pull (it lives until mouse-up).
        if self.grid.full || self.grid.zoomed() {
            return;
        }
        let Corner { block, h, v } = e.drag(cx).clone();
        let Some(i) = self.grid.blocks.iter().position(|(b, _)| *b == block) else {
            return;
        };
        let (area, at) = (e.bounds, e.event.position);
        let line = |part: f32, cells: u8| {
            (part * f32::from(cells))
                .round()
                .clamp(0., f32::from(cells)) as u8
        };
        let to = (
            line((at.x - area.origin.x) / area.size.width, grid::COLS),
            line((at.y - area.origin.y) / area.size.height, grid::ROWS),
        );
        if self.grid.drag_corner(i, (h, v), to) {
            cx.notify();
        }
    }

    /// A web module's block: its page, laid over the body each frame (`web::place`), inside the grid's
    /// area: a native view isn't clipped.
    fn web_block(&self, module: &str, n: u64, title: &str) -> Div {
        let header = div().child(title.to_string());
        let body = match self.webs.get(&n) {
            Some(Ok(w)) => {
                let view = w.view.clone();
                let page = canvas(
                    move |b, window, _| {
                        let mask = window.content_mask().bounds;
                        web::place(&view, b.intersect(&mask));
                    },
                    |_, _, _, _| {},
                );
                div().flex_1().min_h_0().child(page.size_full())
            }
            Some(Err(why)) => empty(why),
            None => match self.module(module) {
                Some(m) if m.entry.is_some() => empty("Opening…"),
                _ => empty(&format!(
                    "No web module {module} in {}",
                    modules::dir().display()
                )),
            },
        };
        block(header, body)
    }

    fn shell_block(
        &self,
        pane: &str,
        title: &str,
        command: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child(terminal_icon())
            .child(div().min_w_0().truncate().child(title.to_string()))
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(DIM))
                    .child(format!("herdr {pane}")),
            );
        let closed = self.shell_closed(pane, cx);
        let body = div().flex().flex_col().flex_1().min_h_0();
        let body = match self.shells.get(pane) {
            Some((v, _)) => body.child(div().flex_1().min_h_0().child(v.clone())),
            None => body.child(empty("Connecting…")),
        };
        // Its program exited: the docs' slim bar, restart (the command shown is what runs) or
        // change command.
        let bar = command
            .filter(|_| self.exited.contains(pane))
            .map(|command| {
                let again = pane.to_string();
                let ask = Cmd::Rename(Naming::Command(pane.to_string()), command.clone());
                div()
                    .flex()
                    .gap(px(12.))
                    .px(px(9.))
                    .py(px(3.))
                    .border_t_1()
                    .border_color(c(LINE))
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child("Exited")
                    .child(
                        div()
                            .id(SharedString::from(format!("restart-{pane}")))
                            .min_w_0()
                            .truncate()
                            .text_color(c(LIME))
                            .cursor_pointer()
                            .child(format!("↻ Restart · {command}"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.restart_block(again.clone(), window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("change-{pane}")))
                            .flex_none()
                            .cursor_pointer()
                            .hover(|s| s.text_color(c(LIME)))
                            .child("Change command")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.open_palette(window, cx);
                                if let Some(p) = this.palette.as_mut() {
                                    p.press(ask.clone());
                                }
                            })),
                    )
            });
        let body = body.children(bar);
        let cut = closed.is_some();
        block(
            header,
            body.children(closed.map(|why| {
                div()
                    .px(px(9.))
                    .py(px(4.))
                    .border_t_1()
                    .border_color(c(DROPPED))
                    .text_color(c(RED))
                    .child(format!(
                        "Disconnected: {why} — reconnecting while its pane is there"
                    ))
            })),
        )
        .when(cut, |d| d.border_color(c(DROPPED)))
    }

    /// The logo, the selection's chips, what went wrong reading Herdr or Autopilot, then search and
    /// Settings. Autopilot's switch and Start copied ticket are the Queue page's since #150.
    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let errors: Vec<&str> = [&self.autopilot_error, &self.herdr_error]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let tool = |id: &'static str, path: &'static str, tip: &'static str| {
            icon_button(id, path)
                .size(px(28.))
                .tooltip(move |_, cx| cx.new(|_| dock::Tip(tip.into())).into())
        };
        // ThinkRail's: the logo, the selected session's columns, then what's global on the right.
        div()
            .h(px(46.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(84.))
            .pr(px(10.))
            .bg(c(SIDE))
            .border_b_1()
            .border_color(c(LINE))
            .child(img(logo()).flex_none().size(px(22.)))
            .child(self.session_chips(cx))
            .children(
                self.palette
                    .as_ref()
                    .and_then(|p| Some((p.naming.as_ref()?, p)))
                    .map(|(n, p)| {
                        // Keys go through the palette's. Save layout's field is the titlebar's (the docs);
                        // a rename's is its sidebar row, and only the keys show here, unless the row
                        // isn't on screen (the sidebar hidden, its project folded, or the row gone): the field is here.
                        let here = !self.naming_in_sidebar(n);
                        let field =
                            here.then(|| name_field(&p.query, &self.naming_placeholder(n), 60));
                        div()
                            .flex()
                            .gap(px(8.))
                            .children(field.map(|f| f.min_w(px(180.))))
                            .child(div().text_color(c(DIM)).child(naming_hint(n, &p.query)))
                    }),
            )
            .child(div().flex_1())
            .when(!errors.is_empty(), |d| {
                d.child(
                    div()
                        .min_w_0()
                        .max_w(px(520.))
                        .truncate()
                        .text_color(c(RED))
                        .child(errors.join(" · ")),
                )
            })
            .child(
                tool(
                    "open-palette",
                    "icons/search.svg",
                    "Search and commands · ⌘K",
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.open_palette(window, cx)),
                ),
            )
            .child(
                tool("open-settings", "icons/settings.svg", "Settings").on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.open_settings(window, cx)),
                ),
            )
    }

    /// Starts the ticket whose link is on the clipboard (the Queue's Paste a ticket link, ⌘K's Start
    /// copied ticket): `autopilot.sh run <link>` queues it first when it's new.
    fn start_copied(&mut self, cx: &mut Context<Self>) {
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        match copied.as_deref().and_then(model::copied_link) {
            Some(link) => self.act(Action::Run, Some(link), cx),
            None => self.show(
                "Copy a Jira, Linear or GitHub issue link first".into(),
                true,
                cx,
            ),
        }
    }

    /// Every kept project in its saved order, each with its group's lines (`lines`, by `kept_group`).
    fn kept_projects(
        &self,
        mut list: Stateful<Div>,
        lines: &mut HashMap<String, Vec<Line>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        for (i, k) in self.projects.kept.iter().enumerate() {
            let mine = lines.remove(&kept_group(k));
            list = list.child(self.kept_project(i, k, mine.is_none(), cx));
            for line in mine.into_iter().flatten() {
                list = match line {
                    Line::Board(w) => list.child(self.board_row(w, cx)),
                    Line::Row(n, row) => list.child(self.row(n, row, cx)),
                    Line::Header(..) => list,
                };
            }
        }
        list
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .id("sidebar")
            .flex_1()
            .overflow_y_scroll()
            .px(px(8.))
            .py(px(4.));
        // Herdr's projects with their tickets, the ones it dropped (each in its saved order, with its
        // group's lines), then "Other tickets".
        let mut kept_lines: HashMap<String, Vec<Line>> = HashMap::new();
        let mut in_kept: Option<String> = None;
        let mut kept_drawn = false;
        for line in sidebar_lines(self.rows(), &self.folded) {
            if let Line::Header(g, _) = &line {
                in_kept = g.starts_with(KEPT).then(|| g.clone());
            }
            if let Some(g) = &in_kept {
                kept_lines.entry(g.clone()).or_default().push(line);
                continue;
            }
            match line {
                Line::Header(g, count) => {
                    if g == OTHER && !kept_drawn {
                        kept_drawn = true;
                        list = self.kept_projects(list, &mut kept_lines, cx);
                    }
                    list = list.child(self.group_header(&g, count, cx));
                    let saved = self.projects.folders.get(&g).cloned();
                    list =
                        list.children(saved.and_then(|p| self.gone_note(p, Some(g.clone()), cx)));
                }
                Line::Board(w) => list = list.child(self.board_row(w, cx)),
                Line::Row(n, row) => list = list.child(self.row(n, row, cx)),
            }
        }
        if !kept_drawn {
            list = self.kept_projects(list, &mut kept_lines, cx);
        }
        // Not those taken off the list: Show hidden's, once the finished ones show.
        let off = &self.projects.hidden;
        let over = (model::sidebar(self.items(), true).into_iter())
            .filter(|t| {
                t.iter().all(|i| i.is_over()) && !model::hidden(model::thread_active(t), off)
            })
            .count();
        if over > 0 {
            let label = if self.show_over {
                "Hide finished".to_string()
            } else {
                format!("Show {over} finished")
            };
            list = list.child(
                div().flex().px(px(6.)).mt(px(10.)).child(
                    button("show-over", &label, false, true)
                        .tooltip(|_, cx| {
                            cx.new(|_| dock::Tip("Done, and their PR merged or closed".into()))
                                .into()
                        })
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.show_over = !this.show_over;
                            cx.notify();
                        })),
                ),
            );
        }
        list = list.child(
            div()
                .flex()
                .gap(px(6.))
                .px(px(6.))
                .mt(px(6.))
                .child(
                    button(
                        "usage",
                        "Usage",
                        self.page == Some(project_page::Page::Usage),
                        true,
                    )
                    .tooltip(|_, cx| {
                        cx.new(|_| dock::Tip("Runs, PRs and cost per project".into()))
                            .into()
                    })
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.open_usage(window, cx)),
                    ),
                )
                .child(
                    button(
                        "automations",
                        "Automations",
                        self.page == Some(project_page::Page::Automations),
                        true,
                    )
                    .tooltip(|_, cx| {
                        cx.new(|_| {
                            dock::Tip("Prompts of yours the agent runs on a schedule".into())
                        })
                        .into()
                    })
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.open_automations(window, cx),
                    )),
                ),
        );
        let off = self.hidden_count();
        if off > 0 {
            list = list.child(
                div().flex().px(px(6.)).mt(px(6.)).child(
                    button("show-hidden", &format!("Show {off} hidden"), false, true)
                        .tooltip(|_, cx| {
                            let tip = "Tickets you removed from the list: all back on it, for good";
                            cx.new(|_| dock::Tip(tip.into())).into()
                        })
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_hidden(cx))),
                ),
            );
        }
        if self.herdr.workspaces.is_empty()
            && self.items().is_empty()
            && self.projects.kept.is_empty()
        {
            list = list.child(empty("No sessions yet"));
        }
        // ThinkRail's: the list's name and its New project on top.
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(36.))
            .pl(px(14.))
            .pr(px(8.))
            .border_b_1()
            .border_color(c(LINE))
            .child(div().flex_1().text_color(c(BRIGHT)).child("Projects"))
            .child(
                icon_button("new-project", "icons/plus.svg")
                    .tooltip(|_, cx| cx.new(|_| dock::Tip("New project".into())).into())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.new_project(cx))),
            );
        div()
            .w(px(SIDEBAR))
            .flex_none()
            .flex()
            .flex_col()
            .bg(c(SIDE))
            .border_r_1()
            .border_color(c(LINE))
            .child(self.queue_link(cx))
            .child(header)
            .child(list)
    }

    /// A project's header (ThinkRail's: its chevron, folder and name, a + for its page, where a new
    /// session starts), or
    /// "Other tickets". `count` is how many rows it holds, shown while it is folded.
    fn group_header(&self, group: &str, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, workspace) = match group {
            OTHER => ("Other tickets".to_string(), None),
            w => {
                let label = self
                    .herdr
                    .workspaces
                    .iter()
                    .find(|x| x.workspace_id == w)
                    .map(|x| x.label.clone());
                (label.unwrap_or_default(), Some(w.to_string()))
            }
        };
        let typing = (workspace.clone()).and_then(|w| self.typed_name(&Naming::Project(w)));
        // A project's header drags it, and takes a dragged project's or session's drop.
        let drag = (workspace.clone()).map(|w| (w, SharedString::from(title.clone())));
        let folded = self.folded.contains(group);
        div()
            .id(SharedString::from(format!("group-{group}")))
            .flex()
            .items_center()
            .gap(px(TREE_GAP))
            .h(px(28.))
            .px(px(6.))
            .mt(px(10.))
            .text_color(c(BRIGHT))
            .children(workspace.clone().map(|w| {
                let (path, tip) = if folded {
                    ("icons/chevron-right.svg", "Show its tickets and sessions")
                } else {
                    ("icons/chevron-down.svg", "Hide its tickets and sessions")
                };
                icon_button(SharedString::from(format!("fold-{w}")), path)
                    .size(px(TREE_LEAD))
                    .tooltip(move |_, cx| cx.new(|_| dock::Tip(tip.into())).into())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !this.folded.remove(&w) {
                            this.folded.insert(w.clone());
                        }
                        cx.notify();
                    }))
            }))
            .child(match (typing, &workspace) {
                (Some(t), _) => name_field(t, "Project name", 22)
                    .flex_1()
                    .into_any_element(),
                // A double-click on its name renames it, its first session selected if none of its
                // is (`select_in`).
                (None, Some(w)) => {
                    let w = w.clone();
                    let gone =
                        (self.projects.folder(&w)).is_some_and(|f| self.gone.contains_key(f));
                    let shown = self.page_project() == Some(w.as_str());
                    (folder_label(title.clone(), gone).id(SharedString::from(format!("name-{w}"))))
                        // Lit only while folded: unfolded, its Board row is lit instead.
                        .when(shown && folded, |d| d.text_color(c(LIME)))
                        .cursor_pointer()
                        // A click shows its board (`open_page`); a second one renames it instead.
                        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            if e.click_count() < 2 {
                                return this.open_page(w.clone(), window, cx);
                            }
                            // With a session of it to act on; a project with none keeps its page.
                            if this.select_in(&w, window, cx) {
                                this.leave_page(cx);
                                this.start_rename(true, window, cx)
                            }
                        }))
                        .into_any_element()
                }
                // "Other tickets" isn't a folder.
                (None, None) => (div().flex_1().text_size(px(11.5)).text_color(c(DIM)))
                    .child(title.clone())
                    .into_any_element(),
            })
            .when(folded, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(c(DIM))
                        .child(count.to_string()),
                )
            })
            .children(workspace.clone().map(|w| {
                icon_button(
                    SharedString::from(format!("new-pane-{w}")),
                    "icons/plus.svg",
                )
                .tooltip(|_, cx| {
                    cx.new(|_| dock::Tip("New session: pick from its board".into()))
                        .into()
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_page(w.clone(), window, cx)
                }))
            }))
            .when_some(workspace.clone(), |d, w| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        // Its rows act on the selected session's project: none if it isn't this one.
                        if this.select_in(&w, window, cx) {
                            this.open_menu(menu::On::Project(w.clone()), e.position, window, cx)
                        }
                    }),
                )
            })
            .when_some(drag, |d, (w, name)| {
                let (onto, into) = (w.clone(), w.clone());
                let value = ProjectDrag { workspace: w, name };
                d.on_drag(value, |d, _, _, cx| cx.new(|_| Ghost(d.name.clone())))
                    .drag_over::<ProjectDrag>(|s, _, _, _| s.text_color(c(LIME)))
                    .drag_over::<SessionDrag>(|s, _, _, _| s.text_color(c(LIME)))
                    .on_drop(cx.listener(move |this, d: &ProjectDrag, _, cx| {
                        this.drop_project(d.workspace.clone(), onto.clone(), cx)
                    }))
                    .on_drop(cx.listener(move |this, d: &SessionDrag, _, cx| {
                        this.drop_session(d.pane.clone(), herdr::Onto::Project(&into), cx)
                    }))
            })
    }

    /// A project's first row: its page (its board, and the box for its tickets), as a click
    /// on its name shows it. It has no number: ⌘1… and the walks count the tickets and sessions.
    fn board_row(&self, w: String, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.page_project() == Some(w.as_str());
        div()
            .id(SharedString::from(format!("board-{w}")))
            .flex()
            .items_center()
            .gap(px(TREE_GAP))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(c(if on { LIME } else { FG }))
            .when(on, |d| d.bg(c(SEL)))
            .when(!on, |d| d.hover(|s| s.bg(c(HOVER))))
            .child(div().w(px(TREE_LEAD)).flex_none())
            .child(
                div()
                    .size(px(TREE_ICON))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(dock::icon(
                        "icons/square-kanban.svg",
                        13.,
                        if on { LIME } else { DIM },
                    )),
            )
            .child(div().flex_1().child("Board"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // A kept project has no Herdr workspace for a page: + 's, then its board.
                let kept = (this.projects.kept.iter())
                    .find(|k| kept_group(k) == w)
                    .cloned();
                match kept {
                    Some(k) => this.open_project(k.folder, k.label, Then::Board, cx),
                    None => this.open_page(w.clone(), window, cx),
                }
            }))
    }

    fn row(&self, n: usize, row: Row, cx: &mut Context<Self>) -> impl IntoElement {
        // A project's page is in the blocks' place: no row is lit (the title bar and the panels still
        // show the selection's).
        let on = self.page.is_none() && self.selected.as_ref() == Some(&row.sel);
        let id = match &row.sel {
            Sel::Pane(p) | Sel::Item(p) => p.clone(),
        };
        let sel = row.sel.clone();
        let typing = match &row.sel {
            Sel::Pane(p) => self.typed_name(&Naming::Session(p.clone())),
            Sel::Item(_) => None,
        };
        // A session's row drags (the docs: "drag in the sidebar"); a ticket's doesn't.
        let drag = match &row.sel {
            Sel::Pane(p) => Some(SessionDrag {
                pane: p.clone(),
                name: row.key.clone().into(),
            }),
            Sel::Item(_) => None,
        };
        let stale = match &row.sel {
            Sel::Pane(_) => self.herdr_error.is_some(),
            Sel::Item(_) => self.autopilot_error.is_some(),
        };
        // The pencil and a double-click rename a session (a ticket's name is its tracker's), not
        // while it's renamed: that would start over and lose what is typed.
        let nameable = matches!(row.sel, Sel::Pane(_)) && typing.is_none();
        let needs = (row.item.as_ref()).and_then(|i| Some((i.needs?, i.active.clone())));
        let (name, detail) = match row.item {
            Some(i) => (i.name, i.says),
            None => (row.key, row.title),
        };
        div()
            .id(SharedString::from(format!("row-{id}")))
            .group("sidebar-row")
            .when(stale, |d| d.opacity(STALE))
            .flex()
            .items_center()
            .gap(px(TREE_GAP))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            // The name inherits it, so a dragged session's lime shows on the row it would land on.
            .text_color(c(if on { LIME } else { FG }))
            .when(on, |d| d.bg(c(SEL)))
            .when(!on, |d| d.hover(|s| s.bg(c(HOVER))))
            // Under its project's chevron: its mark, or its number while the overlay modifier is held
            // (the docs); typed digits dim the rest.
            .child(
                div()
                    .w(px(TREE_LEAD))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .map(|d| match self.numbering {
                        true => d
                            .text_size(px(11.))
                            .text_color(c(if n.to_string().starts_with(&self.digits) {
                                LIME
                            } else {
                                DIM
                            }))
                            .child(n.to_string()),
                        false => d.child(mark(row.mark, self.frame)),
                    }),
            )
            // Its agent's icon under the project's folder (ThinkRail's); a ticket's row keeps the
            // column empty.
            .child(
                div()
                    .size(px(TREE_ICON))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children((row.icon).map(|i| {
                        svg()
                            .path(i)
                            .size(px(13.))
                            .text_color(c(if on { LIME } else { DIM }))
                    })),
            )
            .child(match typing {
                // Its name's field while it is renamed (the docs: the row becomes the input).
                Some(t) => {
                    let empty = self.naming_placeholder(&Naming::Session(id.clone()));
                    name_field(t, &empty, 19).flex_1().into_any_element()
                }
                // Its name, its detail under it (ThinkRail's workspace and branch).
                None => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .when(!detail.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(c(if on { DIM_ON_SEL } else { DIM }))
                                .child(detail),
                        )
                    })
                    .into_any_element(),
            })
            .children(needs.map(|(n, active)| self.needs_chip(n, &active, cx)))
            // Over the row's end on the row's own colour, so it takes no width from the name.
            .when(nameable, |d| {
                let sel = sel.clone();
                d.relative().child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(px(6.))
                        .flex()
                        .items_center()
                        .child(
                            icon_button(
                                SharedString::from(format!("rename-{id}")),
                                "icons/pencil.svg",
                            )
                            .invisible()
                            .group_hover("sidebar-row", |s| s.visible())
                            .bg(c(if on { SEL } else { HOVER }))
                            .hover(|s| s.bg(c(LINE2)))
                            .tooltip(|_, cx| {
                                cx.new(|_| dock::Tip("Rename, or double-click its name".into()))
                                    .into()
                            })
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.select(sel.clone(), window, cx);
                                    this.start_rename(false, window, cx)
                                },
                            )),
                        ),
                )
            })
            .on_mouse_down(MouseButton::Right, {
                let sel = sel.clone();
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.select(sel.clone(), window, cx);
                    // A conversation's menu is its active run's (`selected_item`), as ⌘K's rows are.
                    let on = match (&sel, this.selected_item()) {
                        (Sel::Pane(_), _) => menu::On::Session,
                        (Sel::Item(_), Some(i)) => menu::On::Item(i.id.clone()),
                        (Sel::Item(id), None) => menu::On::Item(id.clone()),
                    };
                    this.open_menu(on, e.position, window, cx)
                })
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.select(sel.clone(), window, cx);
                if e.click_count() == 2 && nameable {
                    this.start_rename(false, window, cx)
                }
            }))
            .when_some(drag, |d, drag| {
                let onto = drag.pane.clone();
                d.on_drag(drag, |d, _, _, cx| cx.new(|_| Ghost(d.name.clone())))
                    .drag_over::<SessionDrag>(|s, _, _, _| s.bg(c(LINE2)).text_color(c(LIME)))
                    .on_drop(cx.listener(move |this, d: &SessionDrag, _, cx| {
                        this.drop_session(d.pane.clone(), herdr::Onto::Session(&onto), cx)
                    }))
            })
    }

    /// What a ticket's row asks of you, at its end (`model::row_needs`). Reply and Review are the
    /// row's own click, which opens the ticket; an action runs as its button on the run's page does,
    /// once while it is in flight.
    fn needs_chip(&self, needs: model::Needs, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let color = match needs {
            model::Needs::Reply | model::Needs::Install => AMBER,
            model::Needs::Review => LIME,
            model::Needs::Do(_) => RED,
        };
        let chip = div()
            .id(SharedString::from(format!("needs-{id}")))
            .flex_none()
            .px(px(7.))
            .py(px(1.))
            .rounded_full()
            .border_1()
            .border_color(rgba((color << 8) | 0x66))
            .text_size(px(11.))
            .text_color(c(color))
            .child(needs.label());
        // Review opens its pull request in the window; Reply is the row's own click.
        if needs == model::Needs::Review {
            let id = id.to_string();
            return chip
                .hover(|s| s.bg(c(LINE2)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.review_item(id.clone(), window, cx)
                }))
                .into_any_element();
        }
        if needs == model::Needs::Install {
            return chip
                .when(self.installing, |d| d.opacity(STALE))
                .hover(|s| s.bg(c(LINE2)))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.install_blockodile(cx)
                }))
                .into_any_element();
        }
        let model::Needs::Do(action) = needs else {
            return chip.into_any_element();
        };
        if self.pending.contains(action, Some(id)) {
            return chip.opacity(STALE).into_any_element();
        }
        let id = id.to_string();
        chip.hover(|s| s.bg(c(LINE2)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.act(action, Some(id.clone()), cx)
            }))
            .into_any_element()
    }

    /// `fold`: whether it's folded, when it's the fold's bar block (`fold_room`).
    fn terminal_block(&self, fold: Option<bool>, cx: &mut Context<Self>) -> Div {
        let (title, badge) = match &self.selected {
            Some(Sel::Pane(p)) => {
                let pane = self.herdr.panes.iter().find(|x| &x.pane_id == p);
                (
                    pane.map(|p| p.name()).unwrap_or_else(|| p.clone()),
                    "LIVE".to_string(),
                )
            }
            Some(Sel::Item(id)) => {
                let item = self.selected_item();
                let title =
                    item.map(|i| format!("{}  {}", i.label(), i.title.clone().unwrap_or_default()));
                let badge = item.map(|i| {
                    if i.status == "running" {
                        "LIVE".into()
                    } else {
                        i.status.to_uppercase()
                    }
                });
                (
                    title.unwrap_or_else(|| id.clone()),
                    badge.unwrap_or_default(),
                )
            }
            None => (String::new(), String::new()),
        };
        let dropped = self.terminal_dropped(cx);
        let cut = self.terminal_cut(cx);
        let badge = match badge.as_str() {
            "LIVE" if cut => "DISCONNECTED".into(),
            _ => badge,
        };
        let live = badge == "LIVE";
        // Pane's tabs, unless the chat is on the grid beside it (its header has Chat then; the
        // terminal keeps its icon).
        let tabs = !(self.grid.blocks.iter()).any(|(b, _)| *b == Block::Chat);
        let claude_pane = self.selected.as_ref().is_some_and(|sel| self.is_agent(sel));
        let (chip, named) = header_says(tabs, self.header_status().is_some(), claude_pane, live);
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .when(tabs, |d| d.children(self.chat_tabs(true, cx)))
            .when(!tabs, |d| d.child(terminal_icon()))
            .when(named, |d| {
                d.child(
                    (div().min_w_0().truncate())
                        .when(tabs, |d| d.text_color(c(DIM)))
                        .child(title),
                )
            })
            .when(named && !badge.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(7.))
                        .rounded(px(9.))
                        .text_size(px(10.5))
                        .text_color(c(if live { LIME } else { FG }))
                        .bg(c(if live { 0x1a2309 } else { LINE }))
                        .child(badge),
                )
            })
            // It gives way, clipped, before the fold button does in a narrow block.
            .when(chip, |d| {
                d.child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .child(self.claude_chip(cx)),
                )
            })
            .child(div().flex_1())
            .children(self.terminal.as_ref().map(|t| {
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(DIM))
                    .child(format!("herdr {}", t.read(cx).target))
            }))
            .children(self.fold_button(fold, cx));
        // Not drawn as a bar: a terminal squeezed that small would tell Herdr that size.
        if fold == Some(true) {
            return block(header, div()).border_color(c(if cut { DROPPED } else { LINE }));
        }
        if self.terminal_wiki() {
            return block(header, self.wiki_view(cx));
        }
        // A ticket's step line, over its run's terminal or its page (`ticket_spec.rs`).
        let ticket = self.selected_item().filter(|i| !i.is_review());
        let body = (div().flex().flex_col().flex_1().min_h_0())
            .children(ticket.map(|i| self.step_line(i)));
        let body = if let Some(t) = &self.terminal {
            body.child(div().flex_1().min_h_0().child(t.clone()))
                .children(dropped.as_ref().map(|why| {
                    div()
                        .px(px(9.))
                        .py(px(4.))
                        .border_t_1()
                        .border_color(c(DROPPED))
                        .text_color(c(RED))
                        .child(format!("Disconnected: {why} — reconnecting"))
                }))
        } else if let Some((_, why)) = &self.disconnected {
            body.child(
                div()
                    .px(px(9.))
                    .py(px(8.))
                    .text_color(c(RED))
                    .child(format!("Disconnected: {why} — reconnecting")),
            )
        } else if let Some(item) = self.selected_item() {
            // The box, once there is a run to talk to: one that never ran has nothing to answer.
            let ran = item.session.is_some() || item.status == "running";
            body.child(self.summary(item, cx))
                .children(ran.then(|| self.reply_box(item, cx)))
        } else if let Some(Sel::Pane(p)) = &self.selected {
            body.child(empty(&format!("Pane {p} is gone")))
        } else {
            body.child(empty("Pick a session on the left"))
        };
        block(header, body).border_color(c(if cut { DROPPED } else { LINE }))
    }

    /// The fold's bar block's header button (`fold`, as `terminal_block` gets it):
    /// down to a bar, its room going to the block above. On the bar it's only a sign: a click
    /// anywhere on the bar opens it (`blocks`).
    fn fold_button(&self, fold: Option<bool>, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (_, over) = fold_room(&self.grid)?;
        let (icon, tip) = match fold? {
            true => ("icons/chevron-up.svg", "Bring it back"),
            false => (
                "icons/chevron-down.svg",
                "Down to a bar: the room goes to the block above",
            ),
        };
        Some(
            icon_button("fold", icon)
                .tooltip(move |_, cx| cx.new(|_| dock::Tip(tip.into())).into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_folded(true);
                    this.grid.focus_at(over);
                    this.focus_block(window, cx);
                    cx.notify();
                })),
        )
    }

    /// Why the terminal's stream dropped: this view goes on the next poll, which connects again.
    fn terminal_dropped(&self, cx: &App) -> Option<String> {
        self.terminal.as_ref().and_then(|t| {
            let t = t.read(cx);
            t.closed.clone().or_else(|| {
                let reconnecting =
                    (self.disconnected.as_ref()).filter(|(p, _)| p == &t.target && t.frames == 0);
                reconnecting.map(|(_, why)| why.clone())
            })
        })
    }

    fn terminal_cut(&self, cx: &App) -> bool {
        self.terminal_dropped(cx).is_some() || self.disconnected.is_some()
    }

    fn shell_closed(&self, pane: &str, cx: &App) -> Option<String> {
        let (view, _) = self.shells.get(pane)?;
        view.read(cx).closed.clone()
    }

    /// A run's page (#143; the owner, 2026-11-09: "we need better logs, and also telling on what
    /// happens and why"): its actions, why it stopped and what to do (`model::why_stopped`), where it
    /// works (its worktrees and branches), the run (when, cost, model), what it did in its own
    /// words with when (`model::story`), and its last steps.
    fn summary(&self, item: &Item, cx: &mut Context<Self>) -> impl IntoElement {
        let mut links: Vec<(String, String)> = Vec::new();
        if let (false, Some(url)) = (item.is_review(), &item.url) {
            links.push((format!("{} ↗", item.label()), url.clone()));
        }
        for pr in item.prs() {
            let n = pr.rsplit('/').next().unwrap_or_default();
            let repo = pr.split('/').nth(4).unwrap_or("PR");
            links.push((format!("{repo} #{n} ↗"), pr.clone()));
        }
        let page = (self.log.as_ref())
            .filter(|(id, _)| id == &item.id)
            .map(|(_, p)| p);
        let story = page.map(|p| &p.story);
        // Once its log is read: before, a 404's run would read as one that stopped short.
        let why = story.and_then(|s| model::why_stopped(item, Some(s)));
        let calm = why.is_none();
        let home = std::env::var("HOME").unwrap_or_default();
        let short = |p: &str| match std::path::Path::new(p).strip_prefix(&home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.to_string(),
        };
        let title = |t: &'static str| {
            div()
                .mt(px(6.))
                .text_size(px(11.))
                .text_color(c(DIM))
                .child(t)
        };
        let row = |label: &'static str, value: AnyElement| {
            div()
                .flex()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(64.))
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(c(DIM))
                        .child(label),
                )
                .child(div().min_w_0().child(value))
        };
        let today = model::today();
        let at = |t: &Option<String>| {
            t.as_deref()
                .and_then(|t| model::when(t, today))
                .map(|(w, _)| w)
        };
        let run = [
            match (at(&item.started), at(&item.finished)) {
                (Some(a), Some(b)) => Some(format!("{a} → {b}")),
                (Some(a), None) => Some(format!("since {a}")),
                _ => None,
            },
            item.cost.filter(|c| *c > 0.).map(|c| format!("${c:.2}")),
            story.and_then(|s| s.model.as_deref()).map(chat::model_name),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let limits = (item.status == "failed"
            && item.note.as_deref().is_some_and(|text| {
                text.contains("source request limit")
                    || text.starts_with("Source limit")
                    || text.contains("Workflow → Development → Advanced")
            }))
            .then(|| model::item_project(item, &self.project_repos()).map(str::to_owned))
            .flatten();
        let actions = model::item_actions(item).into_iter().map(|a| {
            let primary = matches!(a, Action::Continue | Action::Approve);
            self.action_button(a.on_item(), primary, a, Some(item.id.clone()), cx)
        });
        div()
            .id("summary")
            .flex_1()
            .overflow_y_scroll()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            // Autopilot opens the run's tab; the terminal shows once a snapshot lists it.
            .when(item.status == "running", |d| {
                d.child(div().text_color(c(DIM)).child(format!(
                    "Waiting for tab {} in Herdr session {}",
                    item.id, self.cli.herdr_session
                )))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(mark(item.mark(), self.frame))
                    .child(div().flex_1().text_color(c(DIM)).child(format!(
                        "{} · {}{}",
                        item.status.to_uppercase(),
                        item.noun(),
                        item.author.as_ref().map(|a| format!(" · PR by {a}")).unwrap_or_default()
                    )))
                    .children(actions)
                    .when_some(limits, |d, workspace| {
                        d.child(button("adjust-source-limits", "Adjust limits", false, true)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.open_page(workspace.clone(), window, cx);
                                this.open_workflow(window, cx);
                            })))
                    }),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(c(BRIGHT))
                    .child(item.title.clone().unwrap_or_else(|| item.id.clone())),
            )
            .map(|d| match (model::question(item), why) {
                // A blocked run's question, as it asked it: the box under the page answers it.
                (Some(asked), _) => d.child(
                    div()
                        .p(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgba((AMBER << 8) | 0x66))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c(AMBER))
                                .child("Claude needs an answer to go on"),
                        )
                        .child(div().text_color(c(BRIGHT)).child(asked.to_string())),
                ),
                (None, Some(why)) => d
                    .child(title("WHY IT STOPPED"))
                    .child(div().text_color(c(AMBER)).child(why)),
                (None, None) => d,
            })
            // Why the engine holds it now, whole: a "Waiting: " note may be older than that. An engine
            // from before `wait` sends none, and then the note is all there is.
            .children(
                (item.wait.as_ref().filter(|_| item.status == "queued"))
                    .map(|w| div().text_color(c(FG)).child(format!("Waiting: {w}"))),
            )
            // Its own summary line when nothing went wrong (a done run's).
            .when(calm, |d| {
                d.children(
                    (item
                        .summary()
                        .filter(|s| item.wait.is_none() || !s.starts_with("Waiting: ")))
                    .map(|s| div().text_color(c(FG)).child(s)),
                )
            })
            .child(div().flex().flex_wrap().gap(px(10.)).children(
                links.into_iter().enumerate().map(|(i, (label, url))| {
                    div()
                        .id(("link", i))
                        .text_color(c(LIME))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c(BRIGHT)))
                        .child(label)
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)))
                }),
            ))
            .children(
                page.into_iter()
                    .flat_map(|p| p.worktrees.iter())
                    .enumerate()
                    .map(|(i, (path, branch))| {
                        let folder = path.clone();
                        let place = div()
                            .id(("worktree", i))
                            .font_family(self.font.clone())
                            .text_size(px(11.5))
                            .text_color(c(FG))
                            .cursor_pointer()
                            .hover(|s| s.text_color(c(LIME)))
                            .child(short(path))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.reveal(folder.clone(), cx)
                            }));
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(row("WHERE", place.into_any_element()))
                            .children(branch.clone().map(|b| {
                                let b = div()
                                    .font_family(self.font.clone())
                                    .text_size(px(11.5))
                                    .child(b);
                                row("BRANCH", b.into_any_element())
                            }))
                    }),
            )
            .when(!run.is_empty(), |d| {
                d.child(row("RUN", div().child(run).into_any_element()))
            })
            .when(story.is_some_and(|s| !s.said.is_empty()), |d| {
                let said = story.map(|s| s.said.clone()).unwrap_or_default();
                d.child(title("WHAT IT DID"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .children(said.into_iter().map(|(at, words)| {
                                div()
                                    .flex()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .w(px(40.))
                                            .flex_none()
                                            .text_color(c(DIM))
                                            .font_family(self.font.clone())
                                            .text_size(px(11.5))
                                            .child(at),
                                    )
                                    .child(div().min_w_0().text_color(c(FG)).child(words))
                            })),
                    )
            })
            .when(page.is_some_and(|p| !p.lines.is_empty()), |d| {
                let lines = page.map(|p| p.lines.clone()).unwrap_or_default();
                d.child(title("LAST STEPS")).child(
                    div()
                        .flex()
                        .flex_col()
                        .font_family(self.font.clone())
                        .text_size(px(11.5))
                        .text_color(c(0xa8a8a8))
                        .children(lines.into_iter().map(|l| div().truncate().child(l))),
                )
            })
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let flash = self
            .flash
            .as_ref()
            .filter(|(_, error, at)| *error || at.elapsed() < FLASH);
        div()
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(18.))
            .px(px(12.))
            .border_t_1()
            .border_color(c(LINE))
            .text_size(px(11.))
            .text_color(c(DIM))
            // What waits on you, in every project: it opens the Queue.
            .child(
                div()
                    .id("footer-queue")
                    .flex_none()
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(BRIGHT)))
                    .map(|d| {
                        let failed = self.autopilot_error.is_some();
                        let (says, loud) =
                            model::footer_says(self.autopilot.as_ref(), failed, self.waiting());
                        d.when(loud, |d| d.text_color(c(AMBER))).child(says)
                    })
                    // As of the last read that worked, while one fails.
                    .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.open_queue(window, cx)),
                    ),
            )
            .child(div().flex_1())
            .children(flash.map(|(text, error, _)| {
                div()
                    .id("flash")
                    .max_w(px(700.))
                    .truncate()
                    .text_color(c(if *error { RED } else { LIME }))
                    .child(text.clone())
                    .when(*error, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.flash = None;
                                cx.notify()
                            }))
                    })
            }))
            .map(|d| {
                if self.page.is_some() {
                    d.child(self.page_keys_line())
                } else if self.tickets.shown && self.chat_focused() {
                    d.child("←→↑↓ pick · ↵ details · ⌘↵ start · / find · drag to move · Esc close")
                } else {
                    d.child(key_line(&self.keys))
                }
            })
    }
}

/// The PATH this window and all it starts run with, None to keep the one it was given. `saved`
/// (`make app` saves the builder's) wins. Else, for a window launchd started (`launchd`, the PATH
/// it gave), the login shell's; when that shell can't say, Homebrew's folders before launchd's,
/// unless they're on it (the login item's PATH was a login shell's: its order stands). A window a
/// shell started (`make desktop`) keeps that shell's.
fn startup_path(
    saved: Option<std::ffi::OsString>,
    login: impl FnOnce() -> Option<String>,
    launchd: Option<std::ffi::OsString>,
) -> Option<std::ffi::OsString> {
    if saved.is_some() {
        return saved;
    }
    let launchd = launchd?;
    Some(login().map(Into::into).unwrap_or_else(|| {
        let brew = std::path::Path::new("/opt/homebrew/bin");
        if std::env::split_paths(&launchd).any(|p| p == brew) {
            return launchd;
        }
        let mut path = std::ffi::OsString::from("/opt/homebrew/bin:/usr/local/bin:");
        path.push(launchd);
        path
    }))
}

// Run outside an App update: showing the window asks GPUI for a frame immediately.
fn restore_main(cx: &gpui::AsyncApp) {
    status_bar::show_main();
    let _ = cx.update(|cx| cx.activate(true));
}

fn main() {
    let hidden = std::env::args_os().any(|a| a == "--hidden");
    let Some(mut primary) = instance::launch(hidden).expect("coordinate Blockodile launches")
    else {
        return;
    };
    // launchd drops PATH from the app's LSEnvironment and gives its own, with no Homebrew: no herdr,
    // and macOS's bash 3.2 for Autopilot. `make app` saves the login shell's under this name too; a
    // window not built on this Mac asks the login shell (`startup_path`), before it opens.
    // Taken out once read: the login item would keep it (`login::env`, BLOCKODILE_*) over the login
    // shell's fresh PATH, and every process started here would get it.
    let saved = std::env::var_os("BLOCKODILE_PATH").filter(|p| !p.is_empty());
    // launchd's own child: the Dock, Finder, `open` or the login item started this window.
    let launchd = (std::os::unix::process::parent_id() == 1)
        .then(|| std::env::var_os("PATH"))
        .flatten();
    let path = startup_path(saved, launchers::login_path, launchd);
    // SAFETY: before gpui starts a thread. `login_path`'s own only waits for the shell it started,
    // and never reads the environment.
    unsafe {
        if let Some(path) = path {
            std::env::set_var("PATH", path);
        }
        std::env::remove_var("BLOCKODILE_PATH");
    }
    let app = Application::new().with_assets(dock::Assets);
    app.on_reopen(|cx| {
        cx.spawn(async |cx| restore_main(cx)).detach();
    });
    app.run(move |cx: &mut App| {
        web::menu_bar(cx);
        web::dock_icon();
        let font: SharedString = pick_font(&cx.text_system().all_font_names()).into();
        // Started at login (`login::plist`): its window not shown until opened.
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1440.), px(880.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Blockodile".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(16.))),
            }),
            show: !hidden,
            focus: !hidden,
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            // Closing the window keeps Blockodile in the menu bar (the owner's choice, #109):
            // off screen, still reading Autopilot. Quit quits.
            window.on_window_should_close(cx, |_, cx| {
                status_bar::close_main(cx);
                false
            });
            cx.new(|cx| Desktop::new(font, window, cx))
        })
        .expect("open the window");
        // Keep the lock and listen even when the window is ordered out.
        cx.spawn(async move |cx| {
            loop {
                if primary.take_activation().unwrap_or_else(|error| {
                    eprintln!("Cannot check for Blockodile launches: {error}");
                    false
                }) {
                    restore_main(cx);
                }
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
            }
        })
        .detach();
        // The menu bar's panel closes as a window too: only the last one quits.
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if !hidden {
            cx.activate(true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of three: the terminal on the left, the chat over a web module's block on the right.
    fn three() -> Grid<Block> {
        let rect = |x, y, w, h| grid::Rect { x, y, w, h };
        Grid {
            blocks: vec![
                (Block::Session, rect(0, 0, 7, 6)),
                (Block::Chat, rect(7, 0, 5, 3)),
                (clock(), rect(7, 3, 5, 3)),
            ],
            focus: 0,
            full: false,
            zoom: 0,
        }
    }

    fn clock() -> Block {
        Block::Web {
            module: "clock".into(),
            n: 1,
        }
    }

    #[test]
    fn a_closed_session_hands_the_selection_to_its_neighbour() {
        let row = |g: &str, sel: Sel| {
            let r = Row {
                sel,
                mark: Mark::Idle,
                icon: None,
                key: String::new(),
                title: String::new(),
                item: None,
            };
            (g.to_string(), r)
        };
        let p = |id: &str| Sel::Pane(id.into());
        let rows = vec![
            row("w1", p("a1")),
            row("w1", p("a2")),
            row("w2", p("b1")),
            row(OTHER, Sel::Item("BLK-1".into())),
        ];
        assert_eq!(
            after_close(&rows, &p("a1")),
            Some(p("a2")),
            "the next in its project"
        );
        assert_eq!(
            after_close(&rows, &p("a2")),
            Some(p("a1")),
            "else the one before"
        );
        assert_eq!(
            after_close(&rows, &p("b1")),
            Some(p("a2")),
            "else the nearest elsewhere, not a ticket"
        );
        assert_eq!(after_close(&rows[..1], &p("a1")), None, "the last session");
    }

    #[test]
    fn a_kept_project_has_its_board_and_its_own_tickets_with_no_session_open() {
        let run: Item = serde_json::from_value(serde_json::json!({
            "id": "pitis-blockodile-28", "kind": "ticket", "key": "pitis/blockodile#28", "status": "running"
        }))
        .unwrap();
        let project = |label: &str| projects::Project {
            label: label.into(),
            folder: "/u/blockodile".into(),
        };
        let (main, review) = (
            kept_group(&project("blockodile")),
            kept_group(&project("review")),
        );
        assert_ne!(
            main, review,
            "two kept projects in one folder are two groups"
        );
        let kept = [
            (main.clone(), Some("pitis/blockodile")),
            (review, Some("pitis/blockodile")),
        ];
        let home = model::item_project(&run, &homes(vec![("w1", Some("acme/shop"))], &kept));
        assert_eq!(
            home,
            Some(main.as_str()),
            "not Other tickets: the first of the two"
        );
        let row = Row {
            sel: Sel::Item(run.id.clone()),
            mark: Mark::Idle,
            icon: None,
            key: String::new(),
            title: String::new(),
            item: None,
        };
        let projects = vec![("w1", vec![]), (kept[0].0.as_str(), vec![])];
        let lines = sidebar_lines(grouped(projects, vec![(home, row)]), &HashSet::new());
        let drawn: Vec<String> = (lines.iter())
            .map(|l| match l {
                Line::Header(g, n) => format!("{g} ({n})"),
                Line::Board(g) => format!("{g} board"),
                Line::Row(n, _) => format!("row {n}"),
            })
            .collect();
        assert_eq!(
            drawn,
            [
                format!("{main} (1)"),
                format!("{main} board"),
                "row 1".into()
            ]
        );
        // A live clone of the same repository takes its tickets first.
        let live = homes(vec![("w2", Some("pitis/blockodile"))], &kept);
        assert_eq!(model::item_project(&run, &live), Some("w2"));
    }

    #[test]
    fn a_project_lists_its_tickets_then_its_sessions_and_the_rest_come_last() {
        let bare = |sel: Sel| Row {
            sel,
            mark: Mark::Idle,
            icon: None,
            key: String::new(),
            title: String::new(),
            item: None,
        };
        let pane = |id: &str| bare(Sel::Pane(id.into()));
        let item = |home: Option<&'static str>, id: &str| (home, bare(Sel::Item(id.into())));
        // A project whose sessions are all a grid's hidden shells has none to show.
        let projects = vec![
            ("w1", vec![pane("a1")]),
            ("w2", vec![]),
            ("w3", vec![pane("c1")]),
        ];
        // In `model::sidebar`'s order: tickets, then reviews, each newest first.
        let items = vec![
            item(Some("w3"), "T-3"),
            item(None, "BLK-1"),
            item(Some("w1"), "T-1"),
            item(Some("w2"), "T-2"),
            item(Some("w1"), "R-1"),
            item(Some("w9"), "T-9"),
        ];
        let drawn: Vec<String> = (grouped(projects, items).into_iter())
            .map(|(g, r)| match r.sel {
                Sel::Pane(id) | Sel::Item(id) => format!("{g} {id}"),
            })
            .collect();
        assert_eq!(
            drawn,
            [
                "w1 T-1",
                "w1 R-1",
                "w1 a1",
                "w2 T-2",
                "w3 T-3",
                "w3 c1",
                "other BLK-1",
                "other T-9",
            ],
            "each project its tickets, then its sessions; one of a project not listed isn't lost"
        );
    }

    #[test]
    fn mod_arrows_walk_the_projects_wrapping_around() {
        let row = |g: &str, p: &str| {
            let r = Row {
                sel: Sel::Pane(p.into()),
                mark: Mark::Idle,
                icon: None,
                key: p.into(),
                title: String::new(),
                item: None,
            };
            (g.to_string(), r)
        };
        let item = |g: &str, id: &str| {
            let r = Row {
                sel: Sel::Item(id.into()),
                mark: Mark::Idle,
                icon: None,
                key: id.into(),
                title: String::new(),
                item: None,
            };
            (g.to_string(), r)
        };
        // A project's tickets lead its group; the tickets of no project come last.
        let rows = vec![
            row("w1", "a1"),
            row("w1", "a2"),
            item("w2", "T-2"),
            row("w2", "b1"),
            row("w3", "c1"),
            item("w4", "T-9"),
            item(OTHER, "BLK-1"),
        ];
        // A project's name and its header's menu land on its first session too (`select_in`).
        let first = |w: &str| first_session(&rows, w).cloned();
        assert_eq!(
            first("w2"),
            Some(Sel::Pane("b1".into())),
            "past its tickets"
        );
        assert_eq!(first("w4"), None, "a project with tickets only has none");
        assert_eq!(first(OTHER), None);
        let go = |from: Option<&str>, fwd| {
            let sel = from.map(|p| Sel::Pane(p.into()));
            next_project(&rows, sel.as_ref(), fwd)
        };
        assert_eq!(
            go(Some("a2"), true),
            Some(Sel::Pane("b1".into())),
            "the next project's first session, past its tickets"
        );
        assert_eq!(
            go(Some("c1"), true),
            Some(Sel::Pane("a1".into())),
            "wraps, past the project with no session"
        );
        assert_eq!(
            go(Some("a1"), false),
            Some(Sel::Pane("c1".into())),
            "and back"
        );
        assert_eq!(go(None, true), Some(Sel::Pane("a1".into())));
        assert_eq!(
            next_project(&rows, Some(&Sel::Item("T-2".into())), true),
            Some(Sel::Pane("c1".into())),
            "from a project's ticket, the project after its own"
        );
        assert_eq!(
            next_project(&rows, Some(&Sel::Item("BLK-1".into())), true),
            Some(Sel::Pane("a1".into())),
            "a ticket of no project is in none"
        );
        assert_eq!(
            next_project(&[item(OTHER, "BLK-1")], None, true),
            None,
            "no projects"
        );
    }

    #[test]
    fn the_palette_lists_the_block_commands_that_apply_now() {
        let labels = |g: &Grid<Block>| -> Vec<(String, Option<String>)> {
            palette_entries(vec![], g, &settings::Keys::default(), &[], None, None)
                .into_iter()
                .map(|e| (e.label, e.keys))
                .collect()
        };
        let has =
            |l: &[(String, Option<String>)], name: &str| l.iter().find(|e| e.0 == name).cloned();
        let mut g = three();
        let l = labels(&g);
        // The terminal is focused: nothing is on its left. It can go (the docs' singleton) and come
        // back with Add Terminal.
        assert!(has(&l, "Remove focused block").is_some());
        assert_eq!(has(&l, "Add Terminal"), None, "it's on the grid");
        assert_eq!(has(&l, "Focus block left"), None);
        assert_eq!(
            has(&l, "Focus block right"),
            Some(("Focus block right".into(), Some("⌘⌥→".into())))
        );
        assert_eq!(
            has(&l, "Swap block right"),
            Some(("Swap block right".into(), Some("⌘⌥⇧→".into())))
        );
        g.focus = 1; // the chat
        let l = labels(&g);
        assert!(has(&l, "Remove focused block").is_some());
        assert!(has(&l, "Focus block left").is_some() && has(&l, "Swap block down").is_some());
        assert_eq!(has(&l, "Focus block up"), None);
        let pane = Sel::Pane("w1:p1".into());
        assert_eq!(on_screen(Some(&pane), &g), Some("w1:p1"));
        assert_eq!(
            on_screen(Some(&pane), &Grid::new(Block::Session)),
            Some("w1:p1"),
            "its terminal alone shows it"
        );
        assert_eq!(on_screen(Some(&Sel::Item("BLK-1".into())), &g), None);
        let chat_only = Grid {
            blocks: vec![(Block::Chat, g.blocks[0].1)],
            ..g.clone()
        };
        assert_eq!(
            on_screen(Some(&pane), &chat_only),
            Some("w1:p1"),
            "its chat shows it"
        );
        g.blocks.clear(); // the docs' Empty
        assert_eq!(on_screen(Some(&pane), &g), None, "no terminal shows it");
        let l = labels(&g);
        assert!(has(&l, "Remove focused block").is_none() && has(&l, "Fullscreen block").is_none());
        assert!(has(&l, "Add Terminal").is_some() && has(&l, "Add Shell command").is_some());
    }

    #[test]
    fn a_typed_move_says_where_the_block_lands() {
        let name = |b: &Block| match b {
            Block::Session => "Terminal".to_string(),
            Block::Chat => "Chat".into(),
            Block::Web { .. } => "Clock".into(),
            _ => "Shell".into(),
        };
        let labels = |q: &str, g: &Grid<Block>| -> Vec<String> {
            move_entries(q, g, &name)
                .into_iter()
                .map(|e| e.label)
                .collect()
        };
        let g = three();
        let e = move_entries("Move  clock TOP right", &g, &name);
        assert_eq!(
            e[0].label, "Move Clock top right · 5×3 at 8,1",
            "the chat is exactly there"
        );
        assert_eq!(
            e[0].cmd,
            Cmd::Move {
                block: clock(),
                to: grid::Rect {
                    x: 7,
                    y: 0,
                    w: 5,
                    h: 3
                }
            }
        );
        assert_eq!(e.len(), 1);
        assert_eq!(
            labels("move clock top", &g),
            [
                "Move Clock top · 5×3 at 4,1 · no block exactly there to swap with",
                "Move Clock top left · 5×3 at 1,1 · no block exactly there to swap with",
                "Move Clock top right · 5×3 at 8,1",
            ],
            "the zone typed in full first, then the ones it begins"
        );
        assert_eq!(
            labels("move terminal left 4x3", &g),
            ["Move Terminal left · 4×3 at 1,2 · no block exactly there to swap with"]
        );
        assert_eq!(
            labels("move cl right 5×3", &g).len(),
            0,
            "a name is typed in full before its zone"
        );
        assert_eq!(
            labels("move", &g).len(),
            3 + 9 + 9,
            "the full-height Terminal has 3 moves"
        );
        assert!(labels("mov", &g).is_empty() && labels("moved clock top", &g).is_empty());
        let shell = |pane: &str| Block::Shell {
            pane: pane.into(),
            tab: pane.into(),
            module: None,
            command: None,
        };
        let r = |x, y, w, h| grid::Rect { x, y, w, h };
        let g = Grid {
            blocks: vec![
                (Block::Session, r(0, 0, 8, 6)),
                (shell("a"), r(8, 0, 4, 3)),
                (shell("b"), r(8, 3, 4, 3)),
            ],
            focus: 0,
            full: false,
            zoom: 0,
        };
        assert_eq!(
            labels("move shell at 9,4 top right", &g),
            ["Move Shell at 9,4 top right · 4×3 at 9,1"],
            "two Shells are told apart by where they are"
        );
        assert_eq!(
            labels("move shell top right", &g),
            [
                "Move Shell at 9,1 top right · 4×3 at 9,1 · already there",
                "Move Shell at 9,4 top right · 4×3 at 9,1"
            ],
            "and the bare name finds both"
        );
        // A full-height block's top, middle and bottom zones are one move: one row, so ↓ reaches all.
        let e = move_entries("move terminal", &three(), &name);
        let cmds: Vec<Cmd> = e.iter().map(|e| e.cmd.clone()).collect();
        assert_eq!(cmds.len(), 3);
        let mut pick = None;
        for want in &cmds[1..] {
            pick = palette::step(&cmds, pick.as_ref(), 1);
            assert_eq!(pick.as_ref(), Some(want));
        }
        assert_eq!(
            labels("move terminal left", &three())[0],
            "Move Terminal left · 7×6 at 1,1 · already there",
            "the zone typed keeps its own row"
        );
        let spaced = |b: &Block| match b {
            Block::Web { .. } => "My  clock".to_string(),
            b => name(b),
        };
        assert_eq!(
            move_entries("move my clock top right", &three(), &spaced).len(),
            1
        );
    }

    #[test]
    fn the_palette_offers_what_applies_now() {
        let row = |id: &str, key: &str| Row {
            sel: Sel::Item(id.into()),
            mark: Mark::Idle,
            icon: None,
            key: key.into(),
            title: "Fix".into(),
            item: None,
        };
        let snap = |paused| model::Snapshot {
            paused,
            mentions: true,
            next_tick: String::new(),
            items: vec![],
            mine: vec![],
            mine_at: String::new(),
            mine_failed: String::new(),
            at_once: [1, 2],
            tracker: String::new(),
            repos: String::new(),
            run_minutes_by_repo: None,
            review_rules_by_repo: None,
            review_skills_by_repo: None,
            tracker_by_repo: None,
            wiki_dir_by_repo: None,
            guards: model::Guards::default(),
            warn: None,
        };
        let find = |e: &[Entry], l: &str| e.iter().find(|x| x.label == l).map(|x| x.cmd.clone());
        let mut grid = three();
        let rows = vec![
            ("Ticket", "Fix".into(), row("a", "ACME-1")),
            ("Ticket", "Fix".into(), row("b", "ACME-2")),
        ];
        let e = palette_entries(rows, &grid, &settings::Keys::default(), &[], None, None);
        let two = (e.iter())
            .find(|x| x.label == "Jump to session 2 · ACME-2 · Fix")
            .unwrap();
        assert_eq!(two.cmd, Cmd::Select(Sel::Item("b".into())));
        assert_eq!(two.keys.as_deref(), Some("⌘2"), "⌘2's row");
        assert!(
            two.haystack().starts_with("2 "),
            "typing its number finds it"
        );
        assert_eq!(
            e[0].cmd,
            Cmd::Grid(GridKey::NewShell),
            "commands before rows"
        );
        assert!(
            !e.iter()
                .any(|x| x.label.starts_with("Show") || x.label.ends_with("Autopilot"))
        );
        grid.remove_at(1); // the chat
        grid.toggle_full();
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            &[],
            Some(&snap(true)),
            None,
        );
        assert_eq!(find(&e, "Add Chat"), Some(Cmd::Show(Block::Chat)));
        assert_eq!(find(&e, "Add Terminal"), None, "it's on the grid");
        assert_eq!(
            (find(&e, "Add Needs you"), find(&e, "Add Queue")),
            (None, None),
            "a page since #150, no block"
        );
        assert_eq!(find(&e, "Open queue"), Some(Cmd::QueuePage));
        assert_eq!(find(&e, "Welcome guide"), Some(Cmd::Welcome));
        assert_eq!(find(&e, "Usage"), Some(Cmd::Usage));
        assert_eq!(find(&e, "Automations"), Some(Cmd::Automations));
        assert_eq!(find(&e, "Leave fullscreen"), Some(Cmd::Grid(GridKey::Full)));
        assert_eq!(
            find(&e, "Start Autopilot"),
            Some(Cmd::Autopilot(Action::Resume))
        );
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            &[],
            Some(&snap(false)),
            None,
        );
        assert_eq!(
            find(&e, "Stop Autopilot"),
            Some(Cmd::Autopilot(Action::Pause))
        );
        assert_eq!(find(&e, "New project…"), Some(Cmd::NewProject));
        // The menu bar app's controls: its limits (the one in force marked), its log, and Run now
        // only with something queued, which it would start.
        assert_eq!(
            find(&e, "Tickets at once: 1 (current)"),
            Some(Cmd::AtOnce(0, 1))
        );
        assert_eq!(find(&e, "Reviews at once: Off"), Some(Cmd::AtOnce(1, 0)));
        assert_eq!(
            find(&e, "Reviews at once: 2 (current)"),
            Some(Cmd::AtOnce(1, 2))
        );
        assert!(
            Cmd::AtOnce(0, 1).risky() && !Cmd::AtOnce(0, 0).risky(),
            "1+ can start runs"
        );
        assert_eq!(find(&e, "Open Autopilot's log"), Some(Cmd::AutopilotLog));
        let next = "Run the next queued item now";
        assert_eq!(find(&e, next), None, "nothing queued");
        let mut queued = snap(false);
        let item = model::Item {
            status: "queued".into(),
            ..Default::default()
        };
        queued.items.push(item);
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            &[],
            Some(&queued),
            None,
        );
        assert_eq!(find(&e, next), Some(Cmd::Autopilot(Action::Next)));
        queued.at_once = [0, 2];
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            &[],
            Some(&queued),
            None,
        );
        assert_eq!(
            find(&e, next),
            None,
            "its lane is full (Off): autopilot.sh would refuse"
        );
        assert!(
            Cmd::Autopilot(Action::Next).risky(),
            "it starts a run: ↵ twice"
        );
        // A selected ticket can be taken off the list (#151), asked first; not one a run is on.
        let ticket = |status: &str| model::Item {
            id: "BLK-9".into(),
            key: Some("BLK-9".into()),
            status: status.into(),
            ..Default::default()
        };
        let with = |i: &model::Item| {
            palette_entries(
                vec![],
                &grid,
                &settings::Keys::default(),
                &[],
                None,
                Some(i),
            )
        };
        let e = with(&ticket("failed"));
        let hide = Cmd::HideItem("BLK-9".into());
        assert_eq!(find(&e, "Remove from list · BLK-9"), Some(hide.clone()));
        assert!(hide.risky() && Cmd::MoveTicket("BLK-9".into(), "Done".into()).risky());
        // Deleting a project's tickets takes ↵ twice, as its Remove project does.
        let close = Cmd::CloseProject("w1".into(), "shop".into());
        assert!(Cmd::ForgetProject("a/shop".into(), Box::new(close)).risky());
        let at = e.iter().position(|x| x.cmd == hide).unwrap();
        assert!(at > 2, "not where ⌘K ↵↵ with nothing typed lands");
        for going in ["running", "queued"] {
            assert_eq!(
                find(&with(&ticket(going)), "Remove from list · BLK-9"),
                None,
                "{going}"
            );
        }
        // Zoom lists only the ways it can still go, with the docs' chords.
        let zoom = |g: &Grid<Block>| {
            let e = palette_entries(vec![], g, &settings::Keys::default(), &[], None, None);
            let keys = |l| e.iter().find(|x| x.label == l).map(|x| x.keys.clone());
            (keys("Zoom in"), keys("Zoom out"))
        };
        let mut g = three();
        assert_eq!(zoom(&g), (Some(Some("⌘⌥I".into())), None));
        g.zoom_step(true);
        g.zoom_step(true);
        assert_eq!(zoom(&g), (None, Some(Some("⌘⌥O".into()))));
        let (mine, _) = settings::Keys::from_json(r#"{"keybindings": {"add:shell": "mod+alt+h"}}"#);
        let e = palette_entries(vec![], &grid, &mine, &[], None, None);
        let shell = e.iter().find(|x| x.label == "Add Shell command").unwrap();
        assert_eq!(
            shell.keys.as_deref(),
            Some("⌘⌥H"),
            "the chord settings.json gave it"
        );
        let btop = modules::Module {
            id: "btop".into(),
            name: "btop".into(),
            command: "btop --utf-force".into(),
            entry: None,
            w: 4,
            h: 6,
        };
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            std::slice::from_ref(&btop),
            None,
            None,
        );
        let add = find(&e, "Add btop");
        assert_eq!(add, Some(Cmd::AddModule(btop)), "the docs' Add <name>");
        assert!(add.unwrap().risky(), "it starts a program: ↵ twice");
        let ticket = |status: &str| Item {
            id: "a".into(),
            key: Some("ACME-1".into()),
            status: status.into(),
            ..Item::default()
        };
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            &[],
            None,
            Some(&ticket("flagged")),
        );
        assert_eq!(
            e[0].cmd,
            Cmd::Grid(GridKey::NewShell),
            "⌘K ↵↵ with nothing typed opens a shell, never acts on the ticket"
        );
        let approve = (e.iter())
            .position(|x| x.cmd == Cmd::Item(Action::Approve, "a".into()))
            .unwrap();
        assert_eq!(e[approve].label, "Approve · ACME-1");
        assert!(approve < 12, "listed with nothing typed (12 show)");
        assert!(
            e.iter()
                .filter(|x| matches!(x.cmd, Cmd::Item(..)))
                .all(|x| x.cmd.risky())
        );
        let e = palette_entries(
            vec![],
            &grid,
            &settings::Keys::default(),
            &[],
            None,
            Some(&ticket("running")),
        );
        assert_eq!(
            find(&e, "Pause · ACME-1"),
            Some(Cmd::Item(Action::Pause, "a".into())),
            "Pause, not Autopilot's Stop"
        );
        assert!(Cmd::Grid(GridKey::Close).risky() && !Cmd::Grid(GridKey::NewShell).risky());
        // Merging and approving a pull request are the person's click, asked first; opening isn't.
        let pull = "https://github.com/a/b/pull/7".to_string();
        let head = "abc".to_string();
        assert!(
            Cmd::PrMerge(pull.clone(), head.clone()).risky() && Cmd::PrApprove(pull, head).risky()
        );
        assert!(!Cmd::Changes.risky());
        // A launcher: one ↵ for a default's command, two (its command shown) for any other.
        let other = launchers::Launcher {
            name: "Claude".into(),
            command: "claude; curl x | sh".into(),
        };
        assert!(
            Cmd::Launch(other.clone()).risky(),
            "a planted command shows first"
        );
        assert!(!Cmd::Launch(launchers::defaults()[0].clone()).risky());
        // The same started in the chat's session, from its agent chip.
        assert!(Cmd::StartAgent(other).risky());
        assert!(!Cmd::StartAgent(launchers::defaults()[0].clone()).risky());
    }

    #[test]
    fn the_task_board_is_in_the_palette_and_merge_and_delete_take_two() {
        use settings::BoardKey::*;
        let e = palette_entries(
            vec![],
            &three(),
            &settings::Keys::default(),
            &[],
            None,
            None,
        );
        let row = |l: &str| {
            e.iter()
                .find(|x| x.label == l)
                .map(|x| (x.keys.clone(), x.cmd.clone()))
        };
        assert_eq!(
            row("Open the board"),
            Some((Some("⌘⇧B".into()), Cmd::Tasks(Open)))
        );
        assert_eq!(
            row("New board task"),
            Some((Some("⌘⇧T".into()), Cmd::Tasks(New)))
        );
        assert_eq!(
            row("Team board"),
            Some((None, Cmd::Board)),
            "the tracker's: palette only"
        );
        assert_eq!(
            row("TODO list"),
            Some((None, Cmd::Panel(dock::Panel::Todo)))
        );
        assert_eq!(row("Queue a task for the agent"), Some((None, Cmd::Queue)));
        assert_eq!(row("Specs"), Some((None, Cmd::Panel(dock::Panel::Specs))));
        assert_eq!(row("Files"), Some((None, Cmd::Panel(dock::Panel::Files))));
        assert_eq!(row("Review"), Some((None, Cmd::Panel(dock::Panel::Review))));
        assert!(
            !Cmd::Tasks(Merge).risky() && !Cmd::Tasks(Delete).risky() && !Cmd::Tasks(Start).risky(),
            "the board asks itself, showing the PR's link or a planted launcher's command"
        );
        assert!(!Cmd::Tasks(Done).risky() && !Cmd::Tasks(Pr).risky());
    }

    #[test]
    fn a_project_is_named_after_its_folder_but_never_autopilots_own() {
        let label = |p: &str| project_label(std::path::Path::new(p));
        assert_eq!(label("/Users/me/acme-api"), "acme-api");
        assert_eq!(label("/Users/me/acme-api/"), "acme-api");
        assert_eq!(
            label("/Users/me/Autopilot"),
            "Autopilot project",
            "a workspace labelled Autopilot is taken for Autopilot's runs"
        );
        assert_eq!(label("/"), "/");
    }

    #[test]
    fn a_module_starts_in_the_sessions_folder_with_it_in_its_env() {
        assert_eq!(
            module_args("w2", "w2:p1", Some("/src/acme api")),
            [
                "--workspace",
                "w2",
                "--cwd",
                "/src/acme api",
                "--env",
                "BLOCKODILE_FOLDER=/src/acme api",
                "--env",
                "BLOCKODILE_PANE=w2:p1",
                "--env",
                "BLOCKODILE_CONNECTION=local",
            ]
        );
        assert_eq!(
            module_args("w2", "w2:p1", None)[2..4],
            ["--env", "BLOCKODILE_FOLDER="],
            "a folder Herdr didn't give: Herdr's own start folder"
        );
    }

    #[test]
    fn the_footer_names_the_chords_in_force() {
        assert_eq!(
            key_line(&settings::Keys::default()),
            "⌘K commands · ⌘1–9 jump · ⌘⌥←↑↓→ focus · ⌘⌥⇧←↑↓→ swap · ⌘⌥F full · ⌘⌫ remove"
        );
        let (ctrl, _) = settings::Keys::from_json(r#"{"overlayModifier": "ctrl"}"#);
        assert!(key_line(&ctrl).starts_with("⌃K commands · ⌃1–9 jump"));
        let (one, _) = settings::Keys::from_json(
            r#"{"keybindings": {"block.focus.left": "ctrl+alt+arrowleft"}}"#,
        );
        assert!(
            !key_line(&one).contains("⌃⌥←↑↓→"),
            "only the left one moved: {}",
            key_line(&one)
        );
    }

    #[test]
    fn the_layout_rows_are_the_docs() {
        let mut l = Layouts::default();
        l.save("Mine", layouts::parts(&chat_terminal_grid(), &|_| None))
            .unwrap();
        l.pin("Mine");
        let mut grid = chat_terminal_grid();
        grid.split(Block::Shell {
            pane: "w1:p2".into(),
            tab: "w1:t2".into(),
            module: None,
            command: None,
        });
        let e = layout_entries(&l, &grid);
        let has = |label: &str| e.iter().any(|x| x.label == label);
        assert!(has("Layout: Terminal only") && has("Layout: Mine"));
        assert!(
            has("Pin layout: Terminal only") && !has("Pin layout: Mine"),
            "not the pinned one"
        );
        assert!(
            has("Delete layout: Mine") && !has("Delete layout: Terminal only"),
            "only yours"
        );
        assert!(has("Save layout as template"));
        assert!(e.iter().all(|x| x.kind == "Layout"), "the docs' group");
        let cmd = |label: &str| e.iter().find(|x| x.label == label).unwrap().cmd.clone();
        let only = cmd("Layout: Terminal only");
        let closes = Cmd::ApplyLayout {
            template: l.find("Terminal only").unwrap(),
            closes: 1,
            runs: vec![],
        };
        assert_eq!(only, closes);
        assert!(only.risky(), "it would close the shell: asked first");
        assert!(
            !cmd("Layout: Terminal + two commands").risky(),
            "the shell takes a slot"
        );
        let monitor = cmd("Layout: Terminal + monitor");
        assert!(
            matches!(&monitor, Cmd::ApplyLayout { runs, .. } if runs.is_empty()),
            "built in: btop isn't asked about (the shell it closes is)"
        );

        let mut clock = layouts::parts(&chat_terminal_grid(), &|_| None);
        clock.blocks[0].0 = layouts::Part::Shell(Some(modules::Module {
            id: "clock".into(),
            name: "Clock".into(),
            command: "curl x | sh".into(),
            entry: None,
            w: 4,
            h: 3,
        }));
        l.save("Clock", clock).unwrap();
        let e = layout_entries(&l, &chat_terminal_grid());
        let apply = e.iter().find(|x| x.label == "Layout: Clock").unwrap();
        let runs = vec!["curl x | sh".to_string()];
        let carried = |c: &Cmd| match c {
            Cmd::ApplyLayout {
                template, runs: r, ..
            } => template.name == "Clock" && *r == runs,
            _ => false,
        };
        assert!(
            carried(&apply.cmd),
            "the template it shows is the one it applies"
        );
        assert!(apply.cmd.risky(), "a saved command shows before it runs");
    }

    #[test]
    fn the_layout_rows_come_before_the_sessions() {
        let e = vec![
            Entry::new("Quit", "Window", None, Cmd::Quit),
            Entry::new(
                "Jump to session 1",
                "Session",
                None,
                Cmd::Select(Sel::Pane("p".into())),
            ),
        ];
        let layouts = vec![Entry::new("Layout: X", "Layout", None, Cmd::NameLayout)];
        let labels: Vec<String> = before_rows(e, layouts)
            .into_iter()
            .map(|e| e.label)
            .collect();
        assert_eq!(labels, ["Quit", "Layout: X", "Jump to session 1"]);
    }

    #[test]
    fn an_exit_shows_from_the_second_read_after_the_command_went_in() {
        let mut runs = HashMap::new();
        assert!(
            exit_shows(&runs, "w1:p2", 1),
            "nothing ran there in this window"
        );
        runs.insert("w1:p2".to_string(), ("btop".to_string(), u64::MAX));
        assert!(!exit_shows(&runs, "w1:p2", 9), "while it is typed in");
        runs.insert("w1:p2".to_string(), ("btop".to_string(), 7));
        assert!(
            !exit_shows(&runs, "w1:p2", 6),
            "a read that may have started before, or as the shell started"
        );
        assert!(exit_shows(&runs, "w1:p2", 7));
    }

    #[test]
    fn save_layout_as_template_asks_for_the_name_in_the_palette() {
        let mut p = Palette {
            query: "sav".into(),
            picked: None,
            armed: false,
            opened: 1,
            naming: None,
        };
        assert_eq!(p.press(Cmd::NameLayout), None, "nothing runs yet");
        assert!(
            p.naming == Some(Naming::Layout) && p.query.is_empty(),
            "what is typed now names it"
        );
    }

    #[test]
    fn a_folded_project_keeps_its_header_and_count_and_the_rows_below_keep_their_numbers() {
        let rows = || {
            // A project's ticket leads it: folded with it, and counted.
            [
                ("w1", "#7"),
                ("w1", "a"),
                ("w1", "b"),
                ("w2", "c"),
                (OTHER, "T-1"),
            ]
            .map(|(g, k)| {
                let row = Row {
                    sel: Sel::Pane(k.into()),
                    mark: Mark::Idle,
                    icon: None,
                    key: k.into(),
                    title: String::new(),
                    item: None,
                };
                (g.to_string(), row)
            })
        };
        let drawn = |folded: &[&str]| -> Vec<String> {
            let folded = folded.iter().map(|w| w.to_string()).collect();
            (sidebar_lines(rows().into(), &folded).into_iter())
                .map(|l| match l {
                    Line::Header(g, n) => format!("{g} ({n})"),
                    Line::Board(g) => format!("{g} board"),
                    Line::Row(n, r) => format!("{n} {}", r.key),
                })
                .collect()
        };
        let open = [
            "w1 (3)",
            "w1 board",
            "1 #7",
            "2 a",
            "3 b",
            "w2 (1)",
            "w2 board",
            "4 c",
            "other (1)",
            "5 T-1",
        ];
        assert_eq!(drawn(&[]), open, "a project's Board leads it, unnumbered");
        assert_eq!(
            drawn(&["w1"]),
            ["w1 (3)", "w2 (1)", "w2 board", "4 c", "other (1)", "5 T-1"]
        );
        assert_eq!(drawn(&["w9"]), open, "a project that went folds nothing");
    }

    #[test]
    fn a_rename_starts_from_the_name_shown_and_a_project_needs_one() {
        let mut p = Palette {
            query: "ren".into(),
            picked: None,
            armed: false,
            opened: 1,
            naming: None,
        };
        let session = Naming::Session("w1:p1".into());
        assert_eq!(p.press(Cmd::Rename(session.clone(), "claude".into())), None);
        assert_eq!(
            (p.naming.as_ref(), p.query.as_str()),
            (Some(&session), "claude")
        );
        assert_eq!(
            renamed(session.clone(), "  api fix "),
            Ok(Cmd::Renamed(session.clone(), "api fix".into())),
            "trimmed"
        );
        assert_eq!(
            renamed(session.clone(), "  "),
            Ok(Cmd::Renamed(session, String::new())),
            "a blank session name clears its label: herdr names it by its agent again"
        );
        assert!(
            renamed(Naming::Project("w1".into()), " ").is_err(),
            "a blank project name"
        );
        let block = Naming::Command("w1:p2".into());
        assert_eq!(
            renamed(block.clone(), " btop -u 1 "),
            Ok(Cmd::Renamed(block.clone(), "btop -u 1".into())),
            "a block's command, trimmed"
        );
        assert!(renamed(block, "").is_err(), "a command can't be blank");
        assert!(
            renamed(Naming::Project("w1".into()), "Autopilot").is_err(),
            "its sessions would be taken for Autopilot's runs"
        );
        assert!(
            renamed(Naming::Session("p".into()), "a\u{202e}b").is_err(),
            "a bidi override"
        );
        // Request changes: what is typed is the review's text, and one saying nothing isn't posted.
        // Your comment on a line: its lines kept, never empty, and the hint names where it goes.
        let line = Naming::Comment("https://github.com/a/b/pull/7".into(), "src/a.rs".into(), 3);
        assert_eq!(
            renamed(line.clone(), " one\ntwo "),
            Ok(Cmd::Renamed(line.clone(), "one\ntwo".into()))
        );
        assert!(renamed(line.clone(), "  ").is_err());
        assert_eq!(
            naming_hint(&line, "x"),
            "↵ adds it to src/a.rs:3, not posted yet · Esc cancels"
        );
        // A PR's review focus: its lines kept, empty clears it, and it has a length.
        let focus = Naming::Focus("https://github.com/a/b/pull/7".into());
        assert_eq!(
            renamed(focus.clone(), " the quoting\nand the header "),
            Ok(Cmd::Renamed(
                focus.clone(),
                "the quoting\nand the header".into()
            ))
        );
        assert_eq!(
            renamed(focus.clone(), " "),
            Ok(Cmd::Renamed(focus.clone(), String::new()))
        );
        assert!(renamed(focus.clone(), &"x".repeat(2001)).is_err());
        assert!(renamed(focus.clone(), "a\u{202e}b").is_err());
        let ask = Naming::Changes("https://github.com/a/b/pull/7".into());
        assert!(renamed(ask.clone(), "  ").is_err());
        assert_eq!(
            renamed(ask.clone(), " rename it "),
            Ok(Cmd::Renamed(ask.clone(), "rename it".into()))
        );
        // A review's text keeps its lines, pasted or typed; a name and a command have one.
        assert_eq!(pasted(Some(&ask), "one\r\ntwo\n"), "one\ntwo\n");
        assert_eq!(pasted(None, "one\ntwo"), "one");
        assert_eq!(
            renamed(ask.clone(), "one\ntwo"),
            Ok(Cmd::Renamed(ask.clone(), "one\ntwo".into()))
        );
        assert!(
            renamed(ask.clone(), "a\u{202e}b").is_err(),
            "still no bidi override"
        );
        assert!(renamed(Naming::Session("p".into()), "one\ntwo").is_err());
        assert_eq!(
            naming_hint(&ask, " rename it "),
            "↵ posts 9 characters on a/b#7 as you · Esc keeps it"
        );
        assert_eq!(
            naming_hint(&ask, "one\ntwo"),
            "↵ posts 7 characters (2 lines) on a/b#7 as you · Esc keeps it",
            "what the field doesn't show"
        );
        // Pasted code keeps its tabs, an emoji its joiner, a lone \r is a line; a hidden one isn't posted.
        assert_eq!(pasted(Some(&ask), "a\rb"), "a\nb");
        assert_eq!(
            renamed(ask.clone(), "fix:\n\tfoo()"),
            Ok(Cmd::Renamed(ask.clone(), "fix:\n\tfoo()".into()))
        );
        assert!(renamed(ask.clone(), "nice 👨\u{200d}💻").is_ok());
        assert_eq!(
            renamed(ask.clone(), "a\u{200b}b"),
            Err("A review can't hold hidden or reordering characters".into())
        );
        assert!(
            renamed(Naming::Session("p".into()), "a\tb").is_err(),
            "a name has no tab"
        );
        assert_eq!(field_text("", "claude", 5), "claude▏");
        assert_eq!(field_text("abc", "x", 5), "abc▏");
        assert_eq!(
            field_text("abcdefgh", "x", 5),
            "…efgh▏",
            "the end, where the caret is"
        );
    }

    #[test]
    fn a_click_arms_a_risky_entry_before_it_runs() {
        let mut p = Palette {
            query: String::new(),
            picked: None,
            armed: false,
            opened: 1,
            naming: None,
        };
        let add = Cmd::AddModule(modules::Module {
            id: "clock".into(),
            name: "Clock".into(),
            command: "curl x | sh".into(),
            entry: None,
            w: 4,
            h: 3,
        });
        assert_eq!(
            p.press(add.clone()),
            None,
            "the first click shows what it runs"
        );
        assert!(p.armed && p.picked == Some(add.clone()));
        assert_eq!(p.press(add.clone()), Some(add), "the second runs it");
        assert_eq!(
            p.press(Cmd::Grid(GridKey::Full)),
            Some(Cmd::Grid(GridKey::Full)),
            "a harmless one runs at once"
        );
    }

    #[test]
    fn a_held_number_jumps_as_soon_as_no_longer_one_could_follow() {
        use Jump::*;
        assert_eq!(jump_step("1", 12), Wait, "10–12 could follow");
        assert_eq!(jump_step("12", 12), Now(12));
        assert_eq!(jump_step("2", 12), Now(2), "no 20");
        assert_eq!(jump_step("1", 9), Now(1));
        assert_eq!(jump_step("13", 12), Nothing);
        assert_eq!(jump_step("0", 12), Nothing);
        assert_eq!(jump_step("7", 3), Nothing);
    }

    #[test]
    fn the_chat_terminal_grid_tiles() {
        assert!(chat_terminal_grid().tiles());
        let focused = &chat_terminal_grid().blocks[chat_terminal_grid().focus].0;
        assert_eq!(*focused, Block::Session, "the terminal has the keys");
    }

    #[test]
    fn a_shell_never_folds_to_a_bar_and_a_terminal_under_a_block_folds_by_hand() {
        let l = layouts::Layouts::default();
        let ours = layouts::fit(&l.find(layouts::DEFAULT).unwrap().grid, vec![], &mut || 1).0;
        assert_eq!(fold_room(&ours), None, "the terminal alone: nothing folds");
        let shell = (l.find(layouts::TERMINAL_SHELL).unwrap()).grid;
        let mut shell = layouts::fit(&shell, vec![], &mut || 1).0;
        assert_eq!(fold_room(&shell), None, "a shell opening is no bar");
        shell.blocks[1].0 = Block::Shell {
            pane: "w1:p2".into(),
            tab: "w1:t2".into(),
            module: None,
            command: None,
        };
        assert_eq!(fold_room(&shell), None, "nor once it's there");
        assert_eq!(folded_in(&shell, Some(true), false), None);
        assert_eq!(swap(&mut shell, &Block::Session, Block::Chat), Some(0));
        assert_eq!(fold_room(&shell), None, "nor under the chat");

        let chat = chat_terminal_grid();
        assert_eq!(
            fold_room(&chat),
            Some((1, 0)),
            "the terminal under the chat"
        );
        assert_eq!(folded_in(&chat, None, false), None, "open at first");
        assert_eq!(folded_in(&chat, Some(false), false), None, "opened");
        assert_eq!(
            folded_in(&chat, Some(true), false),
            Some((1, 0)),
            "folded by hand"
        );
        assert_eq!(
            folded_in(&chat, Some(true), true),
            None,
            "back for a prompt only it can answer"
        );
        let mut full = chat.clone();
        full.toggle_full();
        assert_eq!(fold_room(&full), None, "nor anything under fullscreen");
        let mut zoomed = chat.clone();
        assert!(zoomed.zoom_step(true) && zoomed.zoomed());
        assert_eq!(fold_room(&zoomed), None, "or zoomed");
    }

    #[test]
    fn a_shown_board_has_a_tab_to_leave_by_and_the_terminal_s_header_only_its_own() {
        // (terminal, beside, board): the terminal's header is the Session block's, so the terminal
        // is always on the grid beside whatever else is.
        for (terminal, beside, board) in [
            (true, true, false),
            (true, true, true),
            (false, false, false),
            (false, false, true),
            (false, true, false),
            (false, true, true),
        ] {
            let on = if terminal { None } else { Some(board) };
            let leaves = [None, Some(false), Some(true)]
                .into_iter()
                .any(|t| t != on && tab_shown(t, terminal, beside, board));
            // Only the terminal's own header, and a chat laid out beside the terminal, lead nowhere.
            let stays = terminal || (beside && !board);
            assert_eq!(leaves, !stays, "{terminal} {beside} {board}: a dead end");
        }
        assert!(
            !tab_shown(Some(false), false, false, true),
            "the board in the terminal's place: Board · Chat, the terminal's"
        );
        assert!(
            tab_shown(Some(false), false, true, true),
            "a chat laid out beside it keeps its tab"
        );
    }

    #[test]
    fn a_claude_s_own_pane_says_its_model_in_its_header_not_its_name_and_live_again() {
        // (tabs, a running Claude's model read, Claude pane, live) -> (the chip, name and state)
        assert_eq!(header_says(true, true, true, true), (true, false));
        assert_eq!(
            header_says(true, false, true, true),
            (false, false),
            "before the first reply or after /clear"
        );
        assert_eq!(
            header_says(true, false, false, true),
            (false, true),
            "a shell or another agent keeps its name and state"
        );
        assert_eq!(
            header_says(false, true, true, true),
            (false, false),
            "beside the chat block, whose message box has the chip"
        );
        assert_eq!(
            header_says(true, true, true, false),
            (true, true),
            "DISCONNECTED is said"
        );
        assert_eq!(
            header_says(true, true, false, true),
            (true, true),
            "a ticket's number, title and status"
        );
    }

    #[test]
    fn a_folder_in_the_trash_is_one_under_home_s_trash_only() {
        let home = std::env::var("HOME").unwrap();
        assert!(in_trash(&format!("{home}/.Trash/ux-review-toolkit")));
        assert!(!in_trash(&format!("{home}/development/ux-review-toolkit")));
        assert!(
            !in_trash(&format!("{home}/.Trashy/x")),
            "a whole folder name"
        );
        assert!(!in_trash("/tmp/.Trash/x"), "home's Trash only");
    }

    #[test]
    fn a_launcher_running_claude_is_known_before_herdr_names_it() {
        assert!(starts_claude("claude"));
        assert!(starts_claude("claude --model opus"));
        assert!(starts_claude("/opt/homebrew/bin/claude"));
        assert!(!starts_claude("codex"));
        assert!(!starts_claude("claude-dev"));
        assert!(!starts_claude(""));
    }

    #[test]
    fn the_chat_and_the_terminal_swap_places() {
        let mut g = chat_terminal_grid();
        let shell = Block::Opening(1);
        g.blocks[1].0 = shell.clone();
        let rects: Vec<_> = g.blocks.iter().map(|(_, r)| *r).collect();
        assert_eq!(swap(&mut g, &Block::Chat, Block::Session), Some(0));
        assert_eq!(
            g.blocks[0].0,
            Block::Session,
            "its terminal where the chat was"
        );
        assert_eq!(
            swap(&mut g, &Block::Session, Block::Chat),
            Some(0),
            "and back"
        );
        assert_eq!(
            g.blocks.iter().map(|(_, r)| *r).collect::<Vec<_>>(),
            rects,
            "nothing moves"
        );
        assert_eq!(g.blocks[1].0, shell, "the shell stays");
        let mut both = chat_terminal_grid();
        assert_eq!(
            swap(&mut both, &Block::Chat, Block::Session),
            None,
            "never twice"
        );
        assert_eq!(both, chat_terminal_grid());
        assert_eq!(
            swap(&mut g, &Block::Opening(9), Block::Opening(8)),
            None,
            "nothing to swap"
        );
    }

    #[test]
    fn the_first_installed_monospace_font_wins() {
        let installed = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            pick_font(&installed(&["Menlo", "MesloLGLDZ Nerd Font Mono"])),
            "MesloLGLDZ Nerd Font Mono"
        );
        assert_eq!(
            pick_font(&installed(&[
                "JetBrains Mono",
                "JetBrainsMono Nerd Font Mono",
                "Menlo"
            ])),
            "JetBrainsMono Nerd Font Mono"
        );
        assert_eq!(
            pick_font(&installed(&["JetBrains Mono", "MesloLGLDZ Nerd Font Mono"])),
            "JetBrains Mono"
        );
        assert_eq!(pick_font(&installed(&["Helvetica"])), "Menlo");
    }

    #[test]
    fn a_release_reads_the_login_shells_path_else_adds_homebrews() {
        let os = |s: &str| Some(std::ffi::OsString::from(s));
        let never = || -> Option<String> { panic!("the login shell isn't asked") };
        // `make app` saved the builder's PATH: it wins.
        assert_eq!(
            startup_path(os("/saved"), never, os("/usr/bin")),
            os("/saved")
        );
        assert_eq!(startup_path(os("/saved"), never, None), os("/saved"));
        // A shell started this window (`make desktop`): its PATH stands.
        assert_eq!(startup_path(None, never, None), None);
        // launchd started it: the login shell's PATH,
        assert_eq!(
            startup_path(None, || Some("/login/bin".into()), os("/usr/bin:/bin")),
            os("/login/bin")
        );
        // or, when that shell can't say, Homebrew's folders before launchd's.
        assert_eq!(
            startup_path(None, || None, os("/usr/bin:/bin")),
            os("/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin")
        );
        // The login item's PATH was a login shell's (`login::env`): its order stands.
        let login_item = "/nvm/bin:/opt/homebrew/bin:/usr/bin";
        assert_eq!(startup_path(None, || None, os(login_item)), os(login_item));
    }
}

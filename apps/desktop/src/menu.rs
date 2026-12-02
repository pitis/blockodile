//! Right-click menus (#58): what was clicked gets ⌘K's own rows for it, at the pointer. The docs:
//! "Right-click menus call the same commands, so mouse and keyboard cannot drift." A pick goes
//! through the palette as a click on its row does: a risky one opens ⌘K armed on it (↵ runs it),
//! a rename turns its row into the field; the rest run at once. Since #151 (the owner: "right
//! clicks need more settings, like removing a session, etc") its rows come in three groups with a
//! thin line between: what you do, what copies or opens, and what removes, in red (`section`).

use gpui::prelude::FluentBuilder;
use gpui::{
    ClickEvent, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, StatefulInteractiveElement, Styled, Window, anchored, deferred,
    div, px,
};

use crate::{
    BRIGHT, Block, Cmd, DIM, Desktop, Entry, GridKey, LINE2, Naming, RED, SEL, c, projects,
};

/// What was right-clicked. Selected or focused first, as a left click does, so ⌘K's rows (which
/// act on the selection and the focused block) act on it.
#[derive(Clone, Debug, PartialEq)]
pub enum On {
    /// The selected session: its sidebar row, or its terminal (with the block's rows).
    Session,
    /// A project's header, by its workspace.
    Project(String),
    /// A project herdr dropped (the docs: "context menu on empty row").
    Kept(projects::Project),
    /// An Autopilot ticket or review row.
    Item(String),
    /// The focused block.
    Block(Block),
    /// The chat's chips: the model chip (its Claude's models and efforts) or a plain shell's agent
    /// chip (the agents it can start).
    Agent,
    /// The picked card of the ticket board.
    Card,
}

/// An open menu: where, its rows, and whether closing it gives the keys back to the focused block
/// (not when the window had them: a TODO line or comment being typed keeps them).
pub struct Menu {
    pub at: Point<Pixels>,
    pub entries: Vec<Entry>,
    back: bool,
}

/// Whether ⌘K's row `e` belongs in `on`'s menu.
pub fn holds(on: &On, e: &Entry) -> bool {
    match on {
        // Its folder's rows too: its own when it works in a worktree (the Git rows), and its
        // project's (not a picked card's link, which is a copy too). And the agents it can start
        // again, once its agent has left the shell.
        On::Session => {
            let folder = matches!(e.cmd, Cmd::CopyPath(_) | Cmd::RevealProject(_));
            e.kind == "Git"
                || (folder && e.kind == "Workspace")
                || matches!(
                    e.cmd,
                    Cmd::NewTerminal
                        | Cmd::Launch(_)
                        | Cmd::Rename(Naming::Session(_), _)
                        | Cmd::MoveSession(_)
                        | Cmd::CloseSession(_)
                        | Cmd::StartAgent(_)
                )
        }
        On::Project(w) => match &e.cmd {
            Cmd::Rename(Naming::Project(x), _)
            | Cmd::CloseProject(x, _)
            | Cmd::ProjectPage(x)
            | Cmd::ProjectSettings(x) => x == w,
            Cmd::NewTerminal | Cmd::Launch(_) | Cmd::MoveProject(_) => true,
            // The project's own, not the Git rows' folder or branch.
            Cmd::CopyPath(_) | Cmd::RevealProject(_) | Cmd::OpenLink(_) => e.kind == "Workspace",
            _ => false,
        },
        On::Kept(k) => matches!(&e.cmd, Cmd::RemoveProject(p) if p == k),
        // Its run's actions and Remove from list, and its chips' rows (the Git kind's, which are
        // the selected ticket's while one is selected: its links, its branch, where its card goes).
        On::Item(id) => {
            e.kind == "Git" || matches!(&e.cmd, Cmd::Item(_, x) | Cmd::HideItem(x) if x == id)
        }
        On::Card => e.kind == "Card",
        On::Agent => matches!(
            e.cmd,
            Cmd::Prompt(_) | Cmd::StartAgent(_) | Cmd::StartFlag(_)
        ),
        On::Block(b) => match &e.cmd {
            Cmd::Grid(k) => matches!(
                k,
                GridKey::Close | GridKey::Full | GridKey::Zoom(_) | GridKey::NewShell
            ),
            Cmd::Restart(p, _) | Cmd::Rename(Naming::Command(p), _) => {
                matches!(b, Block::Shell { pane, .. } if pane == p)
            }
            _ => *b == Block::Session && holds(&On::Session, e),
        },
    }
}

/// A row's group in a menu: 0 what you do, 1 what copies or opens, 2 what removes (drawn red; each
/// asks once, in ⌘K, as `Cmd::risky` has it).
pub fn section(cmd: &Cmd) -> u8 {
    match cmd {
        Cmd::CloseSession(_)
        | Cmd::CloseProject(..)
        | Cmd::RemoveProject(_)
        | Cmd::HideItem(_)
        | Cmd::Grid(GridKey::Close) => 2,
        Cmd::CopyPath(_) | Cmd::RevealProject(_) | Cmd::OpenLink(_) => 1,
        _ => 0,
    }
}

impl Desktop {
    /// Opens `on`'s menu at `at` (the caller selected or focused it); nothing to hold, no menu.
    pub(crate) fn open_menu(
        &mut self,
        on: On,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Read as ⌘K reads them on opening: a launcher or module just written shows.
        self.modules_read(crate::modules::read(&crate::modules::dir()), cx);
        self.launchers_read(cx);
        // From the whole list, then each command once: the picked card's rows and the selected
        // ticket's can be the same commands, and each menu holds its own.
        let held = (self.palette_all().into_iter()).filter(|e| holds(&on, e));
        let mut entries = crate::model::once(held.collect(), |e: &Entry| &e.cmd);
        // In its groups, each in ⌘K's order.
        entries.sort_by_key(|e| section(&e.cmd));
        if entries.is_empty() {
            return self.close_menu(window, cx);
        }
        let back = (self.menu.take()).map_or(!self.focus.is_focused(window), |m| m.back);
        self.menu = Some(Menu { at, entries, back });
        // Its keys: Esc closes it (`key_down`).
        self.focus.focus(window);
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.menu.take() {
            if m.back {
                self.focus_block(window, cx);
            }
            cx.notify();
        }
    }

    /// A row picked: as a click on it in ⌘K, while ⌘K still has it (a poll may have taken it, as
    /// ⌘K's own ↵ never runs what took a gone row's place).
    pub(crate) fn pick(&mut self, e: Entry, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if !self.palette_all().iter().any(|x| x.cmd == e.cmd) {
            self.focus_block(window, cx);
            return self.show(format!("{} isn't there anymore", e.label), true, cx);
        }
        self.open_palette(window, cx);
        let cmd = self.palette.as_mut().and_then(|p| {
            p.query = e.label.clone();
            p.press(e.cmd)
        });
        if cmd.is_some() {
            self.close_palette(cmd, window, cx);
        }
    }

    pub(crate) fn menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let m = self.menu.as_ref()?;
        let rows = m.entries.iter().enumerate().map(|(i, e)| {
            let picked = e.clone();
            let group = section(&e.cmd);
            // A thin line where the next group starts.
            let first = i > 0 && section(&m.entries[i - 1].cmd) != group;
            div()
                .id(("menu-row", i))
                .flex()
                .justify_between()
                .gap(px(18.))
                .px(px(10.))
                .py(px(3.))
                .rounded(px(3.))
                .cursor_pointer()
                .when(first, |d| {
                    d.mt(px(4.)).pt(px(7.)).border_t_1().border_color(c(LINE2))
                })
                .when(group == 2, |d| d.text_color(c(RED)))
                .hover(|d| {
                    d.bg(c(SEL))
                        .text_color(c(if group == 2 { RED } else { BRIGHT }))
                })
                .child(div().min_w_0().truncate().child(e.label.clone()))
                .when_some(e.keys.clone(), |d, k| {
                    d.child(div().flex_none().text_color(c(DIM)).child(k))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pick(picked.clone(), window, cx)
                }))
        });
        let list = div()
            .id("menu")
            .occlude()
            .min_w(px(180.))
            .max_w(px(420.))
            .p(px(4.))
            .bg(c(0x141414))
            .border_1()
            .border_color(c(LINE2))
            .rounded(px(5.))
            .shadow_lg()
            .text_size(px(12.))
            .on_mouse_down_out(cx.listener(|this, e: &MouseDownEvent, window, cx| {
                this.close_menu(window, cx);
                // The click that closes it does nothing else, as with a native menu (it would
                // push from the title bar's chip); a right-click opens the next menu.
                if e.button == MouseButton::Left {
                    cx.stop_propagation();
                }
            }))
            .children(rows);
        let at = anchored().position(m.at).snap_to_window_with_margin(px(8.));
        Some(deferred(at.child(list)).with_priority(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: &'static str, cmd: Cmd) -> Entry {
        Entry::new("x", kind, None, cmd)
    }

    #[test]
    fn each_menu_holds_its_own_rows_only() {
        let shell = Block::Shell {
            pane: "p2".into(),
            tab: "t".into(),
            module: None,
            command: None,
        };
        let rows = [
            e("Session", Cmd::CloseSession("p1".into())),
            e(
                "Session",
                Cmd::Rename(Naming::Session("p1".into()), "a".into()),
            ),
            e(
                "Workspace",
                Cmd::Rename(Naming::Project("w1".into()), "A".into()),
            ),
            e(
                "Workspace",
                Cmd::Rename(Naming::Project("w2".into()), "B".into()),
            ),
            e("Workspace", Cmd::CopyPath("/w1".into())),
            e("Git", Cmd::CopyPath("feat/x".into())),
            e("Blocks", Cmd::Grid(GridKey::Close)),
            e("Blocks", Cmd::Grid(GridKey::Reset)),
            e("Shell", Cmd::Restart("p2".into(), "make".into())),
            e("Shell", Cmd::Restart("p3".into(), "make".into())),
            e("Ticket", Cmd::Item(crate::Action::Retry, "T-1".into())),
            e("App", Cmd::Quit),
            e("Agent", Cmd::Prompt("/model opus".into())),
            e(
                "Agent",
                Cmd::StartAgent(crate::launchers::defaults()[0].clone()),
            ),
            e("Agent", Cmd::StartFlag("--effort high".into())),
            e("Workspace", Cmd::ProjectPage("w1".into())),
            e("Workspace", Cmd::ProjectPage("w2".into())),
            e("Workspace", Cmd::RevealProject("/w1".into())),
            e("Workspace", Cmd::OpenLink("https://github.com/a/w1".into())),
            e("Ticket", Cmd::HideItem("T-1".into())),
            e("Ticket", Cmd::HideItem("T-2".into())),
            e("Card", Cmd::MoveTicket("a/w1#4".into(), "Done".into())),
            e("Workspace", Cmd::CloseProject("w1".into(), "A".into())),
            e(
                "Card",
                Cmd::CopyPath("https://github.com/a/w1/issues/4".into()),
            ),
            e("Git", Cmd::RevealProject("/w1/.worktrees/x".into())),
            e("Workspace", Cmd::CloseProject("w2".into(), "B".into())),
            e("Git", Cmd::MoveTicket("a/w1#4".into(), "Done".into())),
        ];
        let picked =
            |on: On| -> Vec<usize> { (0..rows.len()).filter(|&i| holds(&on, &rows[i])).collect() };
        assert_eq!(
            picked(On::Session),
            [0, 1, 4, 5, 13, 17, 24, 26],
            "its rows, the Git ones, its project's folder, an agent to start again: not a card's link"
        );
        assert_eq!(
            picked(On::Project("w1".into())),
            [2, 4, 15, 17, 18, 22],
            "its rename, path, board, repository and removal: not a worktree's folder"
        );
        assert_eq!(
            picked(On::Item("T-1".into())),
            [5, 10, 19, 24, 26],
            "its actions, its chips' rows and its own removal"
        );
        assert_eq!(picked(On::Card), [21, 23], "the picked card's rows only");
        assert_eq!(
            picked(On::Block(shell)),
            [6, 8],
            "its own restart, not the layout's reset"
        );
        assert_eq!(
            picked(On::Block(Block::Session)),
            [0, 1, 4, 5, 6, 13, 17, 24, 26],
            "a terminal is its session"
        );
        assert!(picked(On::Block(Block::Chat)) == [6]);
        assert_eq!(
            picked(On::Agent),
            [12, 13, 14],
            "the chat chips' rows only: a model, or an agent to start and what on"
        );
        // A menu's groups: what you do, what copies or opens, what removes.
        let mut menu: Vec<&Entry> = rows.iter().filter(|r| holds(&On::Session, r)).collect();
        menu.sort_by_key(|r| section(&r.cmd));
        assert_eq!(
            menu.iter().map(|r| section(&r.cmd)).collect::<Vec<_>>(),
            [0, 0, 0, 1, 1, 1, 1, 2],
            "Close session last, after the copies"
        );
        assert_eq!(menu.last().unwrap().cmd, Cmd::CloseSession("p1".into()));
        for removes in [0, 6, 19, 20, 22, 25] {
            assert_eq!(section(&rows[removes].cmd), 2, "{removes}");
            assert!(rows[removes].cmd.risky(), "asks once: {removes}");
        }
        assert_eq!(
            section(&Cmd::RemoveProject(projects::Project {
                label: "A".into(),
                folder: "/a".into(),
            })),
            2
        );
        assert_eq!(
            (section(&rows[18].cmd), section(&rows[10].cmd)),
            (1, 0),
            "a link opens; Retry is something you do"
        );
        // The card's menu keeps its own rows though the selected ticket's, the same commands,
        // come first in ⌘K's list; ⌘K itself lists each once.
        let card: Vec<&Entry> = rows.iter().filter(|r| holds(&On::Card, r)).collect();
        assert!(card.iter().any(|r| r.cmd == rows[26].cmd), "its Move to");
        let listed = crate::model::once(rows.iter().collect(), |r: &&Entry| &r.cmd);
        assert_eq!(
            listed.iter().filter(|r| r.cmd == rows[26].cmd).count(),
            1,
            "once in ⌘K"
        );
    }
}

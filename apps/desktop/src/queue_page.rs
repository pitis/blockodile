//! The Queue (#150, a page; #31, the right panel's first tab): every ticket, review and fix round
//! Blockodile holds, in every project. The owner, 2026-11-11: "we can see a real queue of all the
//! tasks". Since #31 it is one line, time running down it (`model::timeline`): Earlier, what ran,
//! oldest first; Now, what runs and what waits on you; Up next, numbered in the order Autopilot
//! starts them, each queued row moved by its arrows, Alt+↑/↓ (the selected one) or a drag
//! (`autopilot.sh order`). Its top holds what the title bar held: whether assigned tickets start by
//! themselves, how many run at once, the copied ticket and Check GitHub.

use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, InteractiveElement, IntoElement, Keystroke,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::dock::{self, Panel, icon};
use crate::model::{self, Action, Item};
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, SEL, STALE, Sel, button, c, empty, mark,
};

/// Earlier shows this many, the newest; "Show N earlier" opens the rest.
const EARLIER_SHOWN: usize = 3;
// shortcut: "Show earlier" opens the newest 30 only; every item ever, redrawn as terminals print, would stutter. A
// list that scrolls by itself, when someone needs older ones.
const EARLIER_MOST: usize = 30;

/// An Up next row being dragged to a new place.
#[derive(Clone)]
pub(crate) struct QueueDrag {
    id: String,
    name: SharedString,
}

impl Desktop {
    /// The sidebar's Queue row, the footer's count and ⌘K's Open queue: the Queue panel, open
    /// (it stays open; its rail icon or ✕ closes it).
    pub(crate) fn open_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dock.contains(&Panel::Queue) {
            self.toggle_panel(Panel::Queue, cx);
        }
        self.focus.focus(window);
    }

    /// Moves a queued item `by` places in Up next (down positive): one `autopilot.sh order`, so a
    /// drag is one command, whatever its distance.
    pub(crate) fn reorder(&mut self, id: String, by: i64, cx: &mut Context<Self>) {
        let action = if by < 0 {
            Action::MoveUp
        } else {
            Action::MoveDown
        };
        // One move of a row at a time, either way: two would each move from the order the other changes.
        if by == 0 || self.pending.busy(&id) || !self.pending.start(action, Some(&id)) {
            return;
        }
        cx.notify();
        let cli = self.cli.clone();
        let mut argv = action.argv(Some(&id));
        argv.push(by.unsigned_abs().to_string());
        cx.spawn(async move |this, cx| {
            let ran = argv.clone();
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot_within(&ran, Duration::from_secs(30)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending.finish(action, Some(&id), this.reads + 1);
                if let Err(e) = r {
                    this.show(
                        format!("autopilot.sh {} failed: {e}", argv.join(" ")),
                        true,
                        cx,
                    );
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Alt+↑/↓ moves the selected item a place in Up next, while the Queue panel shows it.
    pub(crate) fn queue_move_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        let by = match k.key.as_str() {
            "up" => -1,
            "down" => 1,
            _ => return false,
        };
        if !m.alt || m.platform || m.control || m.shift || !self.dock.contains(&Panel::Queue) {
            return false;
        }
        let Some(Sel::Item(id)) = self.selected.clone() else {
            return false;
        };
        if !(self.items().iter()).any(|i| i.id == id && i.status == "queued") {
            return false;
        }
        self.reorder(id, by, cx);
        true
    }

    /// How many wait on you (`model::waiting`), with the sessions whose agent asks in its terminal.
    /// Not the tickets taken off the list (#151).
    pub(crate) fn waiting(&self) -> [usize; 3] {
        let asking = self.herdr.blocked(&self.shell_tabs()).len();
        let off = &self.projects.hidden;
        let listed = self.items().iter().filter(|i| !model::hidden(i, off));
        model::waiting(listed, asking)
    }

    /// The sidebar's first row: the Queue, and how many wait on you.
    pub(crate) fn queue_link(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let n: usize = self.waiting().iter().sum();
        let on = self.dock.contains(&Panel::Queue);
        let snap = self.autopilot.as_ref();
        let says = match n {
            0 => model::nothing_waits(snap, self.autopilot_error.is_some()).to_string(),
            1 => "1 needs you".to_string(),
            n => format!("{n} need you"),
        };
        let loud =
            n > 0 || snap.is_some_and(|s| s.guards.waiting() || model::runs_wait(s).is_some());
        div()
            .id("open-queue")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(36.))
            .pl(px(14.))
            .pr(px(10.))
            .border_b_1()
            .border_color(c(LINE))
            .cursor_pointer()
            .when(on, |d| d.bg(c(SEL)))
            .when(!on, |d| d.hover(|s| s.bg(c(HOVER))))
            .child(icon("icons/list-todo.svg", 14., if on { LIME } else { FG }).flex_none())
            .child(
                div()
                    .flex_1()
                    .text_color(c(if on { LIME } else { BRIGHT }))
                    .child("Queue"),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(c(if loud { AMBER } else { DIM }))
                    // As of the last read that worked, while one fails.
                    .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
                    .child(says),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_queue(window, cx)))
    }

    /// Whether assigned tickets start by themselves (`autopilot.sh pause` and `resume`, the title
    /// bar's Autopilot switch until #150), dimmed while a change is on its way.
    fn start_switch(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.autopilot.as_ref().is_some_and(|s| !s.paused);
        // Dim, and no click, while a change is on its way or its state was never read.
        let busy = self.pending.contains(Action::Pause, None)
            || self.pending.contains(Action::Resume, None)
            || self.autopilot.is_none();
        crate::switch("autopilot-switch", on)
            .when(busy, |d| d.opacity(0.4))
            .when(!busy, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.act(if on { Action::Pause } else { Action::Resume }, None, cx)
                    }))
            })
    }

    /// The start switch with what it does in words: the Queue's top, and Settings → Runs.
    pub(crate) fn start_row(&self, cx: &mut Context<Self>) -> Div {
        let state = match self.autopilot.as_ref() {
            Some(s) if s.paused => "Off: a ticket runs only when you start it".to_string(),
            Some(s) => format!("On · next check {}", s.next_tick),
            None => "…".into(),
        };
        let off = self.autopilot.as_ref().is_some_and(|s| s.paused);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(6.))
            .child(self.start_switch(cx))
            .child(
                div()
                    .text_color(c(FG))
                    .child("Start my assigned tickets by itself"),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(c(if off { AMBER } else { DIM }))
                    .child(state),
            )
    }

    /// The page's top: the start switch, then each lane's at-once limit and Run now
    /// (`at_once_row`, the Queue block's).
    fn queue_controls(&self, cx: &mut Context<Self>) -> Div {
        let lanes = (self.autopilot.as_ref())
            .map(|s| [0, 1].map(|lane| self.at_once_row(lane, s, lane == 0, cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(c(LINE))
            // As of the last read that worked, while one fails.
            .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
            .child(self.start_row(cx))
            .children(lanes.into_iter().flatten())
    }

    /// A row of the Queue: its mark and name, then its project and why it is there (`says`), then
    /// what can be done with it. Its text opens it, as its sidebar row does.
    fn queue_row(
        &self,
        mark: AnyElement,
        [project, name, says]: [String; 3],
        open: Sel,
        buttons: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let (Sel::Pane(id) | Sel::Item(id)) = &open;
        let says = match project.is_empty() {
            true => says,
            false => format!("{project} · {says}"),
        };
        let text = div()
            .id(SharedString::from(format!("q-{id}")))
            .flex()
            .flex_col()
            .min_w_0()
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(mark)
                    .child(div().min_w_0().truncate().text_color(c(BRIGHT)).child(name)),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(c(DIM))
                    .child(says),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(open.clone(), window, cx)
            }));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .mt(px(6.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(c(LINE))
            .hover(|s| s.bg(c(HOVER)))
            .child(text)
            .child(buttons.flex().flex_wrap().gap(px(6.)))
    }

    /// An item's row: Reply, Review or Read it opens it (its page has the box, the pull request,
    /// what was flagged), then its actions, ⌘K's list (`model::queue_buttons`). `home`: its project's name, if
    /// an open project has its repository.
    fn item_row(
        &self,
        item: &Item,
        home: Option<String>,
        s: &model::Snapshot,
        cx: &mut Context<Self>,
    ) -> Div {
        let project = (home.clone())
            .or_else(|| Some(model::item_repo(item)?.rsplit('/').next()?.to_string()))
            .unwrap_or_default();
        let open = Sel::Item(item.id.clone());
        let mut buttons = div();
        let (opens, actions) = model::queue_buttons(item);
        if let Some(label) = opens {
            // Review opens its pull request's Changes tab; Reply and Read it, the ticket.
            let (id, review) = (item.id.clone(), label == model::Needs::Review.label());
            buttons = buttons.child(
                button(
                    SharedString::from(format!("q-open-{}", item.id)),
                    label,
                    true,
                    true,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    match review {
                        true => this.review_item(id.clone(), window, cx),
                        false => this.select(Sel::Item(id.clone()), window, cx),
                    }
                })),
            );
        }
        for action in actions {
            let primary = matches!(action, Action::Continue | Action::Run | Action::Unpause);
            let id = Some(item.id.clone());
            buttons = buttons.child(self.action_button(action.on_item(), primary, action, id, cx));
        }
        let says = [
            project,
            model::row_name(item, home.is_some()),
            model::queue_says(item, s, model::now()),
        ];
        self.queue_row(
            mark(model::row_mark(item), self.frame),
            says,
            open,
            buttons,
            cx,
        )
        .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
    }

    /// A session whose agent asks in its terminal: answered there, so its row opens it.
    fn asking_row(&self, p: &crate::herdr::Pane, cx: &mut Context<Self>) -> Div {
        let project = (self.herdr.workspaces.iter())
            .find(|w| w.workspace_id == p.workspace_id)
            .map(|w| w.label.clone())
            .unwrap_or_default();
        let open = Sel::Pane(p.pane_id.clone());
        let to = open.clone();
        let buttons = div().child(
            button(
                SharedString::from(format!("q-open-{}", p.pane_id)),
                "Open",
                true,
                true,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(to.clone(), window, cx)
            })),
        );
        let says = "Waiting for your answer in its terminal".to_string();
        self.queue_row(
            mark(p.mark(), self.frame),
            [project, p.name(), says],
            open,
            buttons,
            cx,
        )
        .when(self.herdr_error.is_some(), |d| d.opacity(STALE))
    }

    /// A part of the line: its name, what it says beside it, then its rows on the line, solid
    /// up to Now and dashed below it.
    fn line_part(
        &self,
        name: &str,
        aside: Option<String>,
        dashed: bool,
        rows: Vec<AnyElement>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .mt(px(12.))
                    .text_size(px(12.))
                    .text_color(c(DIM))
                    .child(
                        div()
                            .text_color(c(if name == "Now" { LIME } else { BRIGHT }))
                            .child(name.to_string()),
                    )
                    .children(aside),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .ml(px(4.))
                    .pl(px(8.))
                    .border_l_2()
                    .border_color(c(if name == "Now" { LIME } else { LINE }))
                    .when(dashed, |d| d.border_dashed())
                    .children(rows),
            )
    }

    /// An Up next row: its place, the item's row, then its arrows (dim until the row is hovered).
    /// A queued one can be dragged onto another; a paused one keeps its place and shows Unpause.
    fn next_row(
        &self,
        n: usize,
        item: &Item,
        [first, last]: [bool; 2],
        home: Option<String>,
        s: &model::Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let queued = item.status == "queued";
        let group = SharedString::from(format!("next-{}", item.id));
        let arrow =
            |action: Action, by: i64, off: bool| {
                let id = item.id.clone();
                let key = SharedString::from(format!("{action:?}-{}", item.id));
                let busy = self.pending.contains(Action::MoveUp, Some(&item.id))
                    || self.pending.contains(Action::MoveDown, Some(&item.id));
                let b = button(key, action.label(), false, !off && !busy);
                match off || busy {
                    true => b,
                    false => b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.reorder(id.clone(), by, cx)
                    })),
                }
            };
        let arrows = queued.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .mt(px(6.))
                .opacity(0.35)
                .group_hover(group.clone(), |s| s.opacity(1.))
                .child(arrow(Action::MoveUp, -1, first))
                .child(arrow(Action::MoveDown, 1, last))
        });
        let row = div()
            .id(SharedString::from(format!("next-row-{}", item.id)))
            .group(group)
            .flex()
            .items_start()
            .gap(px(6.))
            .child(
                div()
                    .w(px(14.))
                    .flex_none()
                    .mt(px(12.))
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(n.to_string()),
            )
            .child(self.item_row(item, home, s, cx))
            .children(arrows)
            .drag_over::<QueueDrag>(|s, _, _, _| s.bg(c(SEL)));
        let to = item.id.clone();
        let row = row.on_drop(cx.listener(move |this, d: &QueueDrag, _, cx| {
            let by = (this.autopilot.as_ref()).map_or(0, |s| {
                model::places_to(&model::up_next(&s.items), &d.id, &to)
            });
            this.reorder(d.id.clone(), by, cx)
        }));
        match queued {
            true => {
                let drag = QueueDrag {
                    id: item.id.clone(),
                    name: model::row_name(item, false).into(),
                };
                row.on_drag(drag, |d, _, _, cx| cx.new(|_| crate::Ghost(d.name.clone())))
                    .into_any_element()
            }
            false => row.into_any_element(),
        }
    }

    /// The right panel's Queue (#31): its controls, then the line, top to bottom: Earlier, Now and
    /// Up next (`model::timeline`).
    pub(crate) fn queue_panel(&self, cx: &mut Context<Self>) -> Div {
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .py(px(4.))
            .child(
                // Named for what a click does: it starts a run, it doesn't wait for a paste.
                button("paste-ticket", "▶ Start copied ticket", false, true)
                    .whitespace_nowrap()
                    .tooltip(|_, cx| {
                        let tip =
                            "Copy a ticket's link (Jira, Linear, GitHub), then click: it starts";
                        cx.new(|_| dock::Tip(tip.into())).into()
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_copied(cx))),
            )
            .child(
                self.action_button("Check GitHub", false, Action::Refresh, None, cx)
                    .whitespace_nowrap(),
            );
        let mut list = div()
            .id("queue-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(10.));
        let asking: Vec<_> = (self.herdr.blocked(&self.shell_tabs()).into_iter())
            .cloned()
            .collect();
        // Each project's repository once, not once a row.
        let repos = self.project_repos();
        let home = |i: &Item| {
            let id = model::item_project(i, &repos)?;
            let w = (self.herdr.workspaces.iter()).find(|w| w.workspace_id == id)?;
            Some(w.label.clone())
        };
        let snap = self.autopilot.as_ref();
        match (snap, &self.autopilot_error) {
            // Never read: why, not a "Reading…" that never ends. The sessions asking still show.
            (None, Some(why)) => list = list.child(empty(why)),
            (None, None) => list = list.child(empty("Reading what Blockodile holds…")),
            (Some(s), _) if s.items.is_empty() && asking.is_empty() => {
                let none = "Nothing yet: start a ticket from a project's board, or copy its link";
                list = list.child(empty(none))
            }
            _ => {}
        }
        if let Some(s) = snap {
            // Not the tickets taken off the list (#151).
            let [earlier, now, next] = model::timeline(&s.items).map(|mut v| {
                v.retain(|i| !model::hidden(i, &self.projects.hidden));
                v
            });
            let stale = |d: Div| d.when(self.autopilot_error.is_some(), |d| d.opacity(STALE));
            // Earlier: the newest few, oldest at the top; the rest behind a button.
            let hidden = match self.queue_all_earlier {
                true => earlier.len().saturating_sub(EARLIER_MOST),
                false => earlier.len().saturating_sub(EARLIER_SHOWN),
            };
            let today = |i: &&Item| {
                (i.finished.as_deref())
                    .and_then(|f| model::when(f, model::today()))
                    .is_some_and(|w| w.1)
            };
            let more = (hidden > 0 && !self.queue_all_earlier).then(|| {
                let when = if earlier[..hidden].iter().all(today) {
                    " today"
                } else {
                    ""
                };
                button(
                    "queue-earlier",
                    &format!("Show {hidden} earlier{when}"),
                    false,
                    true,
                )
                .mt(px(6.))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.queue_all_earlier = true;
                    cx.notify();
                }))
                .into_any_element()
            });
            let (n, cost) = model::today_done(&s.items, model::today());
            let mut rows: Vec<AnyElement> = more.into_iter().collect();
            for i in &earlier[hidden..] {
                rows.push(stale(self.item_row(i, home(i), s, cx)).into_any_element());
            }
            list = list.child(self.line_part(
                "Earlier",
                Some(format!("Today · {n} done · ${cost:.2}")),
                false,
                rows,
            ));
            // Now: what runs, the sessions asking in their terminals, then what's held on you.
            let (running, held): (Vec<&Item>, Vec<&Item>) =
                now.into_iter().partition(|i| i.status == "running");
            let mut rows: Vec<AnyElement> = Vec::new();
            for i in &running {
                rows.push(stale(self.item_row(i, home(i), s, cx)).into_any_element());
            }
            for p in &asking {
                rows.push(self.asking_row(p, cx).into_any_element());
            }
            for i in &held {
                rows.push(stale(self.item_row(i, home(i), s, cx)).into_any_element());
            }
            let rows = match rows.is_empty() {
                true => vec![empty("Nothing runs, nothing waits on you ✓").into_any_element()],
                false => rows,
            };
            let (_, (h, m)) = model::local(model::now());
            let clock = format!("{h:02}:{m:02}");
            list = list.child(self.line_part("Now", Some(clock), false, rows));
            // Up next, numbered in the order Autopilot starts them.
            let queued: Vec<&str> = (next.iter())
                .filter(|i| i.status == "queued")
                .map(|i| i.id.as_str())
                .collect();
            let ends = |i: &Item| {
                [
                    queued.first() == Some(&i.id.as_str()),
                    queued.last() == Some(&i.id.as_str()),
                ]
            };
            let mut rows: Vec<AnyElement> = Vec::new();
            for (n, i) in next.iter().enumerate() {
                rows.push(self.next_row(n + 1, i, ends(i), home(i), s, cx));
            }
            if rows.is_empty() {
                rows.push(empty("Nothing queued").into_any_element());
            }
            list = list.child(self.line_part("Up next", Some(next.len().to_string()), true, rows));
        } else {
            list = list.children(asking.iter().map(|p| self.asking_row(p, cx)));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.panel_header(Panel::Queue, cx))
            .child(self.queue_controls(cx).child(actions))
            .child(list)
    }
}

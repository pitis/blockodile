//! The Queue (#150, a page; #31, the right panel's first tab): every ticket, review and fix round
//! Blockodile holds, in every project. The owner, 2026-11-11: "we can see a real queue of all the
//! tasks". Since #31 it is one line, time running down it (`model::timeline`): Earlier, what ran,
//! oldest first; Now, what runs and what waits on you; Up next, numbered in the order Autopilot
//! starts them, each queued row moved by its arrows, Alt+↑/↓ (the selected one) or a drag
//! (`autopilot.sh order`). Drawn as #31's mock-up (#45): a gutter, a rail, quiet Earlier lines.
//! Its top, one block: Check GitHub, whether assigned tickets start by themselves, how many at once.

use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement,
    Keystroke, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
    div, px, relative, rgba,
};

use crate::bar_panel::CARD;
use crate::dock::{Panel, icon};
use crate::model::{self, Action, Item};
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, LINE2, PANEL, RED, SEL, STALE, Sel, button,
    c, empty,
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
        // The run picked in the Queue while its conversation is selected, else the conversation's
        // active run (a queued review or fix round), not its ticket's id.
        let Some(Sel::Item(head)) = &self.selected else {
            return false;
        };
        let picked = (self.picked.as_deref())
            .filter(|p| model::thread_of(self.items(), p).is_some_and(|t| t[0].id == *head))
            .and_then(|p| self.item(p))
            .filter(|i| i.status == "queued");
        let Some(id) = (picked.or_else(|| self.selected_item()))
            .filter(|i| i.status == "queued")
            .map(|i| i.id.clone())
        else {
            return false;
        };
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

    /// The panel's top, as the mock-up has it, one block: Queue and Check GitHub, then the start
    /// switch, what it does, and how many tickets run at once (set in Settings → Runs). No ✕:
    /// the dock's own icon closes it.
    fn queue_header(&self, cx: &mut Context<Self>) -> Div {
        let snap = self.autopilot.as_ref();
        let says = match snap {
            Some(s) if s.paused => "Starts nothing by itself",
            Some(_) => "Starts work by itself",
            None => "…",
        };
        let at_once = snap.map(|s| match s.at_once[0] {
            0 => "No tickets at once".to_string(),
            n => format!("{n} at once"),
        });
        let title = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(BRIGHT))
                    .child("Queue"),
            )
            .child(self.action_button("Check GitHub", false, Action::Refresh, None, cx));
        let controls = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .mt(px(8.))
            .text_size(px(12.))
            .text_color(c(DIM))
            // As of the last read that worked, while one fails.
            .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
            .child(self.start_switch(cx))
            .child(says)
            .children(at_once);
        div()
            .flex_none()
            .px(px(14.))
            .pt(px(12.))
            .pb(px(10.))
            .border_b_1()
            .border_color(c(LINE))
            .child(title)
            .child(controls)
    }

    /// One row of the line: its gutter (a time, a number, Now or Next), its rail with a mark,
    /// then what it holds. The rail is dashed below Now; `ends`: the line starts or stops here.
    fn tl_row(
        &self,
        gut: Div,
        mark: Option<AnyElement>,
        [dashed, first, last]: [bool; 3],
        body: impl IntoElement,
    ) -> Div {
        let line = div()
            .absolute()
            .top(px(if first { 14. } else { 0. }))
            .when(last, |d| d.h(px(14.)))
            .when(!last, |d| d.bottom_0())
            .left(px(10.))
            .border_l_1()
            .border_color(c(LINE2))
            .when(dashed, |d| d.border_dashed());
        let rail = div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .w(px(22.))
            .flex_none()
            .child(line)
            .children(mark);
        div()
            .flex()
            .gap(px(6.))
            .child(
                gut.w(px(46.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(px(11.))
                    .font_family(self.font.clone())
                    .text_color(c(DIM)),
            )
            .child(rail)
            .child(div().flex_1().min_w_0().child(body))
    }

    /// A mark on the rail: an icon in a disc of the panel's own color, so the line stops at it.
    fn rail_mark(path: &'static str, color: u32, top: f32) -> AnyElement {
        div()
            .relative()
            .mt(px(top))
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(c(PANEL))
            .child(icon(path, 13., color))
            .into_any_element()
    }

    /// The small grey line under a row's title.
    fn meta(text: String) -> Div {
        div()
            .mt(px(2.))
            .truncate()
            .text_size(px(12.))
            .text_color(c(DIM))
            .child(text)
    }

    /// An Earlier row: when it finished, a ✓ or ✕, its title, then its key and what came of it
    /// in its color. Quiet: no buttons; a click opens it, where its actions are.
    fn earlier_row(&self, i: &Item, first: bool, cx: &mut Context<Self>) -> Div {
        let (says, came) = model::earlier_says(i);
        let (path, color) = match came {
            model::Came::Stopped => ("icons/circle-x.svg", RED),
            model::Came::Yours => ("icons/circle-check.svg", LIME),
            model::Came::Over if i.status != "done" => ("icons/circle-x.svg", DIM),
            model::Came::Over => ("icons/circle-check.svg", DIM),
        };
        let at = (i.finished.as_deref()).map(|f| model::gut_time(f, model::today()));
        let id = i.id.clone();
        let body = div()
            .id(SharedString::from(format!("q-{}", i.id)))
            .min_w_0()
            .pt(px(7.))
            .pb(px(9.))
            .cursor_pointer()
            .child(
                div()
                    .truncate()
                    .text_color(c(FG))
                    .child(model::row_name(i, false)),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .mt(px(2.))
                    .text_size(px(12.))
                    .text_color(c(DIM))
                    .child(
                        div()
                            .flex_none()
                            .child(format!("{}, ", model::short_key(i))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(came != model::Came::Over, |d| d.text_color(c(color)))
                            .child(says),
                    ),
            )
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| match came {
                    // A PR for your review opens its Changes tab, as its Review button did.
                    model::Came::Yours => this.review_item(id.clone(), window, cx),
                    _ => this.select(Sel::Item(id.clone()), window, cx),
                }),
            );
        self.tl_row(
            div().pt(px(9.)).children(at),
            Some(Self::rail_mark(path, color, 9.)),
            [false, first, false],
            body,
        )
        .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
    }

    /// A Now row's card: a run's (its time against its limit, what it's doing, how much of its
    /// time is used) or one held on you (why, amber). Then its buttons (`model::queue_buttons`):
    /// what carries it on, lit; the one that opens it, named for why; then Skip, or a run's Pause.
    fn now_box(&self, i: &Item, s: &model::Snapshot, cx: &mut Context<Self>) -> Div {
        let running = i.status == "running";
        let time = running.then(|| model::run_time(i, model::now())).flatten();
        let (opens, actions) = model::queue_buttons(i);
        let lit = |a: &Action| {
            matches!(
                a,
                Action::Approve | Action::Continue | Action::Run | Action::Unpause
            )
        };
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for a in actions {
            let b = self.action_button(a.on_item(), lit(&a), a, Some(i.id.clone()), cx);
            if lit(&a) { first.push(b) } else { rest.push(b) }
        }
        let mut buttons = (div().flex().flex_wrap().gap(px(6.)).mt(px(10.))).children(first);
        let label = opens.or(running.then_some("Open session"));
        if let Some(label) = label {
            let (id, review) = (i.id.clone(), label == model::Needs::Review.label());
            buttons = buttons.child(
                button(
                    SharedString::from(format!("q-open-{}", i.id)),
                    label,
                    false,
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
        let buttons = buttons.children(rest);
        let to = i.id.clone();
        let title = div()
            .id(SharedString::from(format!("q-{}", i.id)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(Sel::Item(to.clone()), window, cx)
            }))
            .flex()
            .justify_between()
            .gap(px(10.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(c(BRIGHT))
                    .child(model::row_name(i, false)),
            )
            .children(time.as_ref().map(|(t, _)| {
                div()
                    .flex_none()
                    .pt(px(2.))
                    .text_size(px(11.))
                    .font_family(self.font.clone())
                    .text_color(c(DIM))
                    .child(t.clone())
            }));
        let says = match running {
            true => i.doing.clone().filter(|d| !d.is_empty()),
            false => Some(model::queue_says(i, s, model::now())),
        };
        let bar = time.and_then(|(_, used)| used).map(|used| {
            div()
                .mt(px(8.))
                .h(px(2.))
                .rounded(px(1.))
                .bg(c(LINE))
                .child(div().h(px(2.)).w(relative(used)).bg(c(LIME)))
        });
        div()
            .my(px(4.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .when(running, |d| d.border_color(c(LINE)).bg(c(CARD)))
            .when(!running, |d| {
                d.border_color(rgba(0xf2c1_4e59)).bg(rgba(0xf2c1_4e0f))
            })
            .child(title)
            .child(Self::meta(format!("{}, {}", model::short_key(i), i.noun())))
            .children(says.map(|t| {
                div()
                    .mt(px(if running { 10. } else { 8. }))
                    .text_size(px(12.))
                    .text_color(c(if running { FG } else { AMBER }))
                    .child(t)
            }))
            .children(bar)
            .child(buttons)
            .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
    }

    /// A Now row: when it started (or was queued), its mark, its card.
    fn now_row(&self, i: &Item, s: &model::Snapshot, cx: &mut Context<Self>) -> Div {
        let running = i.status == "running";
        let at = (i
            .started
            .as_deref()
            .filter(|_| running)
            .or(i.queued.as_deref()))
        .map(|t| model::gut_time(t, model::today()));
        let mark = match running {
            true => div()
                .relative()
                .mt(px(9.))
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(c(PANEL))
                .child(div().size(px(8.)).rounded_full().bg(c(LIME)))
                .into_any_element(),
            false => Self::rail_mark("icons/circle-alert.svg", AMBER, 9.),
        };
        self.tl_row(
            div().pt(px(9.)).children(at),
            Some(mark),
            [false, false, false],
            self.now_box(i, s, cx),
        )
    }

    /// A session whose agent asks in its terminal: answered there, so its card opens it.
    fn asking_row(&self, p: &crate::herdr::Pane, cx: &mut Context<Self>) -> Div {
        let project = (self.herdr.workspaces.iter())
            .find(|w| w.workspace_id == p.workspace_id)
            .map(|w| w.label.clone())
            .unwrap_or_default();
        let to = Sel::Pane(p.pane_id.clone());
        let open =
            button(
                SharedString::from(format!("q-open-{}", p.pane_id)),
                "Open",
                false,
                true,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(to.clone(), window, cx)
            }));
        let card = div()
            .my(px(4.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(0xf2c1_4e59))
            .bg(rgba(0xf2c1_4e0f))
            .child(div().truncate().text_color(c(BRIGHT)).child(p.name()))
            .child(Self::meta(format!("{project}, session")))
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(c(AMBER))
                    .child("Waiting for your answer in its terminal"),
            )
            .child(div().flex().mt(px(10.)).child(open))
            .when(self.herdr_error.is_some(), |d| d.opacity(STALE));
        self.tl_row(
            div().pt(px(9.)),
            Some(Self::rail_mark("icons/circle-alert.svg", AMBER, 9.)),
            [false, false, false],
            card,
        )
    }

    /// An Up next row: its place, a dashed mark, a grip, its title and key, then on hover its
    /// arrows and Start now (Unpause, lit, for a paused one, which keeps its place). A queued one
    /// can be dragged onto another.
    fn next_row(
        &self,
        n: usize,
        item: &Item,
        [first, last, end]: [bool; 3],
        s: &model::Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let queued = item.status == "queued";
        let paused = item.status == "paused";
        let group = SharedString::from(format!("next-{}", item.id));
        let busy = self.pending.contains(Action::MoveUp, Some(&item.id))
            || self.pending.contains(Action::MoveDown, Some(&item.id));
        let go = model::queue_actions(item)
            .into_iter()
            .find(|a| matches!(a, Action::Run | Action::Unpause))
            .map(|a| self.action_button(a.on_item(), paused, a, Some(item.id.clone()), cx));
        let arrow = |action: Action, path: &'static str, by: i64, off: bool| {
            let id = item.id.clone();
            let b = div()
                .id(SharedString::from(format!("{action:?}-{}", item.id)))
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .child(icon(path, 13., if off || busy { LINE2 } else { DIM }));
            match off || busy {
                true => b,
                false => {
                    b.cursor_pointer()
                        .hover(|s| s.bg(c(LINE)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.reorder(id.clone(), by, cx)
                        }))
                }
            }
        };
        let moves = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(6.))
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(10.))
            .bg(c(HOVER))
            .opacity(0.)
            .group_hover(group.clone(), |s| s.opacity(1.))
            .when(queued, |d| {
                d.child(arrow(Action::MoveUp, "icons/chevron-up.svg", -1, first))
                    .child(arrow(Action::MoveDown, "icons/chevron-down.svg", 1, last))
            })
            .children(go);
        let meta = match model::held(item, s) {
            Some(why) => format!("{}, {why}", model::short_key(item)),
            None if paused => format!("{}, paused by you", model::short_key(item)),
            None => format!("{}, {}", model::short_key(item), item.noun()),
        };
        let id = item.id.clone();
        let text = div()
            .id(SharedString::from(format!("q-{}", item.id)))
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .child(
                div()
                    .truncate()
                    .text_color(c(if paused { DIM } else { BRIGHT }))
                    .child(model::row_name(item, false)),
            )
            .child(Self::meta(meta))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(Sel::Item(id.clone()), window, cx)
            }));
        let row = div()
            .id(SharedString::from(format!("next-row-{}", item.id)))
            .group(group.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .my(px(1.))
            .pl(px(4.))
            .pr(px(6.))
            .py(px(6.))
            .rounded(px(6.))
            .hover(|s| s.bg(c(HOVER)))
            .child(
                icon("icons/grip-vertical.svg", 13., LINE2)
                    .flex_none()
                    .group_hover(group, |s| s.text_color(c(DIM))),
            )
            .child(text)
            .child(moves)
            .drag_over::<QueueDrag>(|s, _, _, _| s.bg(c(SEL)));
        let to = item.id.clone();
        let row = row.on_drop(cx.listener(move |this, d: &QueueDrag, _, cx| {
            let by = (this.autopilot.as_ref()).map_or(0, |s| {
                model::places_to(&model::up_next(&s.items), &d.id, &to)
            });
            this.reorder(d.id.clone(), by, cx)
        }));
        let row = match queued {
            true => {
                let drag = QueueDrag {
                    id: item.id.clone(),
                    name: model::row_name(item, false).into(),
                };
                row.on_drag(drag, |d, _, _, cx| cx.new(|_| crate::Ghost(d.name.clone())))
                    .into_any_element()
            }
            false => row.into_any_element(),
        };
        self.tl_row(
            div().pt(px(10.)).child(n.to_string()),
            Some(Self::rail_mark("icons/circle-dashed.svg", DIM, 9.)),
            [true, false, end],
            row,
        )
        .when(self.autopilot_error.is_some(), |d| d.opacity(STALE))
        .into_any_element()
    }

    /// A quiet line in the line's body column: what a part says when it holds nothing.
    fn quiet(text: &str) -> Div {
        div()
            .pt(px(9.))
            .pb(px(6.))
            .text_size(px(12.))
            .text_color(c(DIM))
            .child(text.to_string())
    }

    /// The right panel's Queue (#31's mock-up): its switch, then one line, top to bottom: Earlier
    /// (the newest few, what waits on you always), the Now line and what runs or waits on you,
    /// then Next, numbered in the order Autopilot starts them (`model::timeline`).
    pub(crate) fn queue_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .id("queue-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(4.))
            .pl(px(4.))
            .pr(px(14.))
            .pb(px(16.));
        let asking: Vec<_> = (self.herdr.blocked(&self.shell_tabs()).into_iter())
            .cloned()
            .collect();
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
            let shown = if self.queue_all_earlier {
                EARLIER_MOST
            } else {
                EARLIER_SHOWN
            };
            let (rows, folded) = model::earlier_shown(&earlier, shown);
            let today = |i: &&&Item| {
                (i.finished.as_deref())
                    .and_then(|f| model::when(f, model::today()))
                    .is_some_and(|w| w.1)
            };
            let fold = match (self.queue_all_earlier, folded) {
                (true, _) => Some("Show less".to_string()),
                (false, 0) => None,
                (false, n) => {
                    let over: Vec<_> = earlier.iter().filter(|i| !model::waits(i)).collect();
                    let today = over[..n].iter().all(today);
                    Some(format!(
                        "Show {n} earlier{}",
                        if today { " today" } else { "" }
                    ))
                }
            };
            let first = fold.is_none();
            if let Some(label) = fold {
                let more = div()
                    .id("queue-earlier")
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .text_size(px(12.))
                    .text_color(c(DIM))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(BRIGHT)))
                    .child(label)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.queue_all_earlier = !this.queue_all_earlier;
                        cx.notify();
                    }));
                list = list.child(self.tl_row(div(), None, [false, true, false], more));
            }
            for (n, i) in rows.iter().enumerate() {
                list = list.child(self.earlier_row(i, first && n == 0, cx));
            }
            // The Now line: the time, on a hairline.
            let (_, (h, m)) = model::local(model::now());
            let clock = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(16.))
                .child(div().flex_1().h(px(1.)).bg(rgba(0xb4ee_3559)))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_family(self.font.clone())
                        .text_color(c(LIME))
                        .child(format!("{h:02}:{m:02}")),
                );
            let dot = div()
                .relative()
                .mt(px(5.))
                .size(px(6.))
                .rounded_full()
                .bg(c(LIME))
                .into_any_element();
            list = list.child(
                self.tl_row(
                    div().child("Now"),
                    Some(dot),
                    [false, rows.is_empty() && first, false],
                    clock,
                )
                .my(px(6.)),
            );
            let (running, held): (Vec<&Item>, Vec<&Item>) =
                now.into_iter().partition(|i| i.status == "running");
            for i in &running {
                list = list.child(self.now_row(i, s, cx));
            }
            for p in &asking {
                list = list.child(self.asking_row(p, cx));
            }
            for i in &held {
                list = list.child(self.now_row(i, s, cx));
            }
            if running.is_empty() && held.is_empty() && asking.is_empty() {
                // A stopped run or a PR for your review is under Earlier, and still waits on you.
                let quiet = match earlier.iter().any(|i| model::waits(i)) {
                    true => Self::quiet("Nothing runs"),
                    false => Self::quiet("Nothing runs, nothing waits on you"),
                };
                list = list.child(self.tl_row(div(), None, [false, false, false], quiet));
            }
            // Next, numbered in the order Autopilot starts them.
            let hint = match next.is_empty() {
                true => "Nothing queued",
                false => "Drag a row, or Alt ↑ ↓, to change what starts first",
            };
            list = list.child(
                self.tl_row(
                    div().pt(px(1.)).child("Next"),
                    None,
                    [true, false, next.is_empty()],
                    div().text_size(px(12.)).text_color(c(DIM)).child(hint),
                )
                .mt(px(8.)),
            );
            let queued: Vec<&str> = (next.iter())
                .filter(|i| i.status == "queued")
                .map(|i| i.id.as_str())
                .collect();
            for (n, i) in next.iter().enumerate() {
                let ends = [
                    queued.first() == Some(&i.id.as_str()),
                    queued.last() == Some(&i.id.as_str()),
                    n + 1 == next.len(),
                ];
                list = list.child(self.next_row(n + 1, i, ends, s, cx));
            }
            if !s.paused && !next.is_empty() {
                let join = Self::quiet("Tickets assigned to you join at the end.").pl(px(4.));
                list = list.child(div().pl(px(80.)).child(join));
            }
        } else {
            list = list.children(asking.iter().map(|p| self.asking_row(p, cx)));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.queue_header(cx))
            .child(list)
    }
}

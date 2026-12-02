//! The Queue page (#150): every ticket, review and fix round Blockodile holds, in every project, in
//! place of the blocks. The owner, 2026-11-11: "we can see a real queue of all the tasks". Before,
//! they were spread over the sidebar, the Needs you and Queue blocks (added from ⌘K) and the menu
//! bar panel. Its groups say what each needs from you (`model::queue_groups`), and its top holds
//! what the title bar held: whether assigned tickets start by themselves, how many run at once,
//! the copied ticket and Check GitHub.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::dock::{self, icon};
use crate::model::{self, Action, Group, Item};
use crate::project_page::Page;
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, SEL, STALE, Sel, block, button, c, empty,
    mark,
};

impl Desktop {
    /// The sidebar's Queue row, the footer's count and ⌘K's Open queue. Leaves a project's page
    /// first, so its board goes back to the selection's.
    pub(crate) fn open_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The task board is drawn in the blocks' place too, over any page: the footer's count is
        // clickable under it, and the Queue would open unseen.
        if self.task_board.is_some() {
            self.close_board(window, cx);
        }
        self.leave_page(cx);
        self.page = Some(Page::Queue);
        self.focus.focus(window);
        cx.notify();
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
        let on = self.page == Some(Page::Queue);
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

    /// A row of the Queue: its mark, then its project, its name and why it is there (`says`), and
    /// what can be done with it. The left of it opens it, as its sidebar row does.
    fn queue_row(
        &self,
        mark: AnyElement,
        [project, name, says]: [String; 3],
        open: Sel,
        buttons: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let (Sel::Pane(id) | Sel::Item(id)) = &open;
        let text = div()
            .id(SharedString::from(format!("q-{id}")))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .child(mark)
            .child(
                div()
                    .w(px(96.))
                    .flex_none()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(c(DIM))
                    .child(project),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_color(c(BRIGHT)).child(name))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c(DIM))
                            .child(says),
                    ),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(open.clone(), window, cx)
            }));
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .mt(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(c(LINE))
            .hover(|s| s.bg(c(HOVER)))
            .child(text)
            .child(buttons.flex().flex_none().gap(px(6.)))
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

    /// In place of the blocks: the Queue's controls, then its groups, each with its count. A group
    /// with nothing in it isn't drawn.
    pub(crate) fn queue_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child("Queue")
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(c(DIM))
                    .child("Every ticket Blockodile holds, in every project"),
            )
            .child(div().flex_1())
            .child(
                // Named for what a click does: it starts a run, it doesn't wait for a paste.
                button("paste-ticket", "▶ Start copied ticket", false, true)
                    .flex_none()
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
                    .flex_none()
                    .whitespace_nowrap(),
            );
        let mut list = div()
            .id("queue-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(12.));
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
            (Some(_), _) if self.waiting() == [0, 0, 0] => {
                list = list.child(empty("Nothing waits on you ✓"))
            }
            _ => {}
        }
        let groups = snap.map_or_else(
            || vec![(Group::Answer, Vec::new())],
            |s| model::queue_groups(&s.items),
        );
        for (group, mut items) in groups {
            // Not the tickets taken off the list (#151).
            items.retain(|i| !model::hidden(i, &self.projects.hidden));
            let asking: &[_] = match group {
                Group::Answer => &asking,
                _ => &[],
            };
            let count = items.len() + asking.len();
            if count == 0 {
                continue;
            }
            let today = snap.filter(|_| group == Group::Done).map(|s| {
                let (n, cost) = model::today_done(&s.items, model::today());
                format!("Today · {n} done · ${cost:.2}")
            });
            // Done is the one group that only grows (`model::DONE_SHOWN`).
            let shown = match group {
                Group::Done => model::DONE_SHOWN,
                _ => usize::MAX,
            };
            let older = items.len().saturating_sub(shown);
            list = list
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .mt(px(14.))
                        .text_size(px(12.))
                        .text_color(c(DIM))
                        .child(div().text_color(c(BRIGHT)).child(group.title()))
                        .child(count.to_string())
                        .children(today),
                )
                .children(asking.iter().map(|p| self.asking_row(p, cx)))
                .children(snap.into_iter().flat_map(|s| {
                    (items.iter().take(shown))
                        .map(|i| self.item_row(i, home(i), s, cx))
                        .collect::<Vec<_>>()
                }))
                .children((older > 0).then(|| {
                    div()
                        .mt(px(6.))
                        .text_size(px(12.))
                        .text_color(c(DIM))
                        .child(format!("{older} earlier aren't listed"))
                }));
        }
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.queue_controls(cx))
            .child(list);
        // The blocks' own inset, so the page sits where they do.
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p(px(3.))
            .child(block(header, body).flex_1())
            .into_any_element()
    }
}

//! The menu bar icon's panel (#109): a gpui pop-up under the icon, drawn by the window's own code
//! (`Desktop::bar_panel` says what it shows). It closes on Esc, on a second click of the icon, and
//! when it loses the keys.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext, Bounds, ClickEvent, Context, Div, Entity,
    FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, WindowBounds,
    WindowKind, WindowOptions, div, point, px, size,
};

use crate::model::{self, Action, Item, Mark, MyPr, PrState};
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, HOVER, INK, LIME, LINE, LINE2, PANEL, RED, Sel, button, c,
    status_bar,
};

/// The panel's size as it opens: the menu bar app's width; its height is then its content's (`fit`).
const SIZE: (f32, f32) = (400., 360.);

thread_local! {
    static OPEN: RefCell<Option<AnyWindowHandle>> = const { RefCell::new(None) };
    /// When the panel last closed on losing the keys: a click on the icon does that before it
    /// reaches the icon, which must not open it again.
    static CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The panel's view: the window's `Desktop`, drawn again whenever it changes.
struct Panel {
    desktop: Entity<Desktop>,
    /// Its keys: Esc closes it, as the menu bar app's did.
    focus: FocusHandle,
    _changes: Subscription,
    _keys: Subscription,
}

impl Panel {
    fn new(desktop: Entity<Desktop>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _changes = cx.observe(&desktop, |_, _, cx| cx.notify());
        let _keys = cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                OPEN.take();
                CLOSED.set(Some(Instant::now()));
                window.remove_window();
            }
        });
        let focus = cx.focus_handle();
        focus.focus(window);
        Panel {
            desktop,
            focus,
            _changes,
            _keys,
        }
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let escape = cx.listener(|_, e: &KeyDownEvent, window, _| {
            if e.keystroke.key == "escape" {
                leave(window);
            }
        });
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(escape)
            .child(self.desktop.update(cx, |d, cx| d.bar_panel(cx)))
    }
}

/// A click on the icon: the panel opens under it, or closes. `at`: the icon's left edge, its bottom
/// and its screen's right edge (`status_bar::Bar::anchor`). Not from inside a `Desktop` update:
/// opening draws the panel at once, and its view updates the `Desktop`.
pub fn toggle(desktop: Entity<Desktop>, at: Option<(f64, f64, f64)>, cx: &mut App) {
    if let Some(w) = OPEN.take() {
        let _ = w.update(cx, |_, window, _| window.remove_window());
        return;
    }
    if CLOSED
        .get()
        .is_some_and(|t| t.elapsed() < Duration::from_millis(400))
    {
        return;
    }
    desktop.update(cx, |d, cx| d.read_board(cx));
    let (w, h) = (px(SIZE.0), px(SIZE.1));
    // A new window: fitted again, even to the last one's height.
    FITTED.set(0.);
    // Global coordinates and no display: gpui then places it from the main display's top left,
    // which reaches any display's menu bar.
    let (x, y, right) = at.unwrap_or((8., 30., f64::MAX));
    let x = x.min(right - SIZE.0 as f64 - 8.);
    let origin = point(px(x as f32), px(y as f32 + 4.));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin,
            size: size(w, h),
        })),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: None,
        ..Default::default()
    };
    let open = cx.open_window(options, |window, cx| {
        status_bar::bare(window);
        cx.new(|cx| Panel::new(desktop, window, cx))
    });
    if let Ok(w) = open {
        OPEN.set(Some(w.into()));
    }
}

/// A pick in the panel that leaves it: it closes first.
fn leave(window: &mut Window) {
    OPEN.take();
    window.remove_window();
}

impl Desktop {
    /// The panel's contents (the owner's mockup, 2026-11-04: Vorssaint's layout in the window's look):
    /// the croc and the state, the tabs, the Autopilot card (its switch, the lane's at-once chips and
    /// Run now, or today's count and cost), the tab's sections as cards, and the footer. As tall as
    /// it is (`fit`), its sections scrolling past `BODY_MAX`.
    pub(crate) fn bar_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Without the tickets taken off the list (`listed`); its warning goes on a line of its own.
        let mut s = self.listed();
        let warn = s.as_mut().and_then(|s| s.warn.take());
        let error = self.autopilot_error.as_deref();
        let said = (self.flash.as_ref()).filter(|f| f.1).map(|f| f.0.clone());
        let now = model::now();
        let header = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .pt(px(4.))
            .child(gpui::img(crate::logo()).size(px(34.)))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(c(BRIGHT))
                    .child(model::state_text(s.as_ref(), error.is_some())),
            )
            .children(warn.map(|w| {
                div()
                    .px(px(12.))
                    .text_size(px(11.))
                    .text_color(c(AMBER))
                    .child(w)
            }));
        let items: &[Item] = s.as_ref().map_or(&[], |s| &s.items);
        let open = |lane: usize| {
            (items.iter())
                .filter(|i| model::in_lane(i, lane) && !model::finished(i))
                .count()
        };
        let to_do = match &self.board {
            Some(Ok(tickets)) => model::board_waiting(tickets, items).len(),
            _ => 0,
        };
        let counts = [open(0) + to_do, open(1), model::done(items).len()];
        const TABS: [(&str, &str); 3] = [
            ("Tickets", "icons/square-check.svg"),
            ("Reviews", "icons/git-pull-request.svg"),
            ("Done", "icons/check.svg"),
        ];
        let tabs =
            card()
                .flex_row()
                .gap(px(4.))
                .p(px(4.))
                .children(TABS.into_iter().enumerate().map(|(t, (name, path))| {
                    let on = self.bar_tab == t;
                    let colour = if on { LIME } else { FG };
                    div()
                        .id(("bar-tab", t))
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .py(px(6.))
                        .rounded(px(RADIUS))
                        .cursor_pointer()
                        .when(on, |d| d.bg(gpui::rgba(LIME_TINT)))
                        .when(!on, |d| d.hover(|d| d.bg(c(HOVER))))
                        .child(crate::dock::icon(path, 13., colour))
                        .child(div().text_color(c(colour)).child(name))
                        .child(div().text_color(c(DIM)).child(counts[t].to_string()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.bar_tab = t;
                            cx.notify();
                        }))
                }));
        let problems = (error.map(String::from).into_iter().chain(said)).map(|e| {
            div()
                .px(px(2.))
                .text_size(px(11.))
                .text_color(c(RED))
                .child(e)
        });
        let lane = (self.bar_tab < 2).then_some(self.bar_tab);
        let autopilot = s.as_ref().map(|s| self.bar_autopilot(lane, s, cx));
        let body = match lane {
            Some(l) => self.bar_lane(l, s.as_ref(), now, cx),
            None => self.bar_done(items, cx),
        };
        let footer = div()
            .flex()
            .gap(px(8.))
            .child(
                wide("bar-open", "icons/square-terminal.svg", "Open").on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| {
                        leave(window);
                        this.open_in_window(None, cx);
                    },
                )),
            )
            .child(self.check_github(cx))
            .child(
                wide("bar-quit", "icons/x.svg", "Quit")
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.quit())),
            );
        // As tall as what it shows: measured after layout, the window fitted to it (`fit`).
        let measure = gpui::canvas(
            |bounds, window, cx| fit(bounds.size.height, window, cx),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .bg(c(PANEL))
            .text_size(px(12.))
            .text_color(c(FG))
            .child(header)
            .child(tabs)
            .children(problems)
            .children(autopilot)
            .child(
                div()
                    .id("bar-body")
                    .max_h(px(BODY_MAX))
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(footer)
            .child(measure)
            .into_any_element()
    }

    /// The footer's Check GitHub (the owner's mockup, 2026-11-04, in Log's place: the window's Queue
    /// and ⌘K keep the log): review requests, tickets and my PRs read now (`autopilot.sh refresh`).
    fn check_github(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        if self.pending.contains(Action::Refresh, None) {
            return wide("bar-refresh", "icons/git-pull-request.svg", "Checking…");
        }
        wide("bar-refresh", "icons/git-pull-request.svg", "Check GitHub").on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                this.act(Action::Refresh, None, cx);
                this.read_board(cx);
            },
        ))
    }

    /// The Autopilot card in one row (the owner's mockup, 2026-11-04): its switch, which says on
    /// hover what it means, then the lane's at-once chips, or on Done today's count and cost. Run now
    /// gets a row of its own while it would start something on this tab.
    fn bar_autopilot(
        &mut self,
        lane: Option<usize>,
        s: &model::Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (on, a) = match s.paused {
            true => (false, Action::Resume),
            false => (true, Action::Pause),
        };
        let busy = self.pending.contains(Action::Pause, None)
            || self.pending.contains(Action::Resume, None);
        let tip = SharedString::from(match on {
            true => format!("Picking up work. Next check at {}.", s.next_tick),
            false => "Stopped: nothing new starts until you switch it on.".to_string(),
        });
        let switch = self.bar_switch("bar-switch", on, busy, a, tip, cx);
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(8.))
            .child(switch)
            .child((div().flex_1().text_color(c(BRIGHT))).child(if on {
                "Picking up work"
            } else {
                "Stopped"
            }));
        let mut card = card().px(px(10.));
        match lane {
            Some(l) => {
                let chips = (0..=3).map(|n| {
                    let picked = s.at_once[l] == n;
                    div()
                        .id(SharedString::from(format!("bar-at-once-{l}-{n}")))
                        .w(px(28.))
                        .flex()
                        .justify_center()
                        .py(px(2.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .when(picked, |d| {
                            d.bg(c(LIME))
                                .text_color(c(INK))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!picked, |d| d.text_color(c(FG)).hover(|d| d.bg(c(LINE))))
                        .child(crate::at_once_label(n))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_at_once(l, n, cx)
                        }))
                });
                row = row.child(div().text_color(c(DIM)).child("At once")).child(
                    div()
                        .flex()
                        .gap(px(2.))
                        .p(px(2.))
                        .rounded(px(RADIUS))
                        .border_1()
                        .border_color(c(LINE))
                        .bg(c(PANEL))
                        .children(chips),
                );
                card = card.child(row);
                // On Reviews, whether @mentions of you get answered (#119): they run in its lane.
                if l == 1 {
                    card = card.child(self.bar_mentions(s, cx));
                }
                // On the tab of the item Run now would start: `next` takes either kind.
                if model::next_lane(&s.items) == Some(l) {
                    let run = match model::next_fits(s) {
                        true => self
                            .action_button("▶ Run now", true, Action::Next, None, cx)
                            .into_any_element(),
                        false => (div().text_size(px(11.)).text_color(c(DIM)))
                            .child("Queued, but its lane is full: raise its at-once limit")
                            .into_any_element(),
                    };
                    card = card.child(
                        (div().flex().py(px(8.)).border_t_1().border_color(c(LINE))).child(run),
                    );
                }
            }
            None => {
                let (n, cost) = model::today_done(&s.items, model::today());
                let today = format!("Today: {n} done, ${cost:.2}");
                card = card.child(row.child(div().text_color(c(DIM)).child(today)));
            }
        }
        card.into_any_element()
    }

    /// The Reviews card's mentions row (`mentions-on|mentions-off`, #119): its switch, which says on
    /// hover what it means.
    fn bar_mentions(&mut self, s: &model::Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let on = s.mentions;
        let a = if on {
            Action::MentionsOff
        } else {
            Action::MentionsOn
        };
        let busy = self.pending.contains(Action::MentionsOn, None)
            || self.pending.contains(Action::MentionsOff, None);
        let tip = SharedString::from(match on {
            true => "@mentions of you in your repos get an answer, or wait in Needs you.",
            false => "Off: @mentions of you are left alone.",
        });
        let switch = self.bar_switch("bar-mentions-switch", on, busy, a, tip, cx);
        (div().flex().items_center().gap(px(10.)).py(px(8.)))
            .border_t_1()
            .border_color(c(LINE))
            .child(switch)
            .child((div().flex_1().text_color(c(BRIGHT))).child(if on {
                "Answering @mentions"
            } else {
                "Leaving @mentions alone"
            }))
            .into_any_element()
    }

    /// A switch on the Autopilot card, lime and to the right when on: a click runs `a`.
    fn bar_switch(
        &mut self,
        id: &'static str,
        on: bool,
        busy: bool,
        a: Action,
        tip: SharedString,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .w(px(30.))
            .h(px(18.))
            .p(px(2.))
            .rounded_full()
            .when(on, |d| d.justify_end())
            .bg(c(if on { LIME } else { LINE2 }))
            .when(busy, |d| d.opacity(0.5))
            .child(
                div()
                    .size(px(14.))
                    .rounded_full()
                    .bg(c(if on { INK } else { FG })),
            )
            .tooltip(move |_, cx| cx.new(|_| crate::dock::Tip(tip.clone())).into())
            .when(!busy, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.act(a, None, cx)))
            })
    }

    /// A lane's tab (tickets 0, reviews 1), in the menu bar app's order: what needs you, then on
    /// Tickets what runs, what's paused, what resumes where it stopped and what hasn't started; on
    /// Reviews what's paused, the reviews running and not started, my open PRs, then what resumes.
    fn bar_lane(
        &mut self,
        lane: usize,
        s: Option<&model::Snapshot>,
        now: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(s) = s else {
            // A failed first read says so above; "Loading…" only while there is none.
            let says = if self.autopilot_error.is_some() {
                "No status to show"
            } else {
                "Loading…"
            };
            return crate::empty(says).into_any_element();
        };
        let ours = |i: &&Item| model::in_lane(i, lane);
        let lane_of =
            |items: Vec<&Item>| -> Vec<Item> { items.into_iter().filter(ours).cloned().collect() };
        let needs = lane_of(model::needs_you(&s.items));
        // On Reviews, requests waiting for your OK get short rows of their own (the owner's mockup,
        // 2026-11-04); a review that failed or is blocked stays in Needs you.
        let (asks, needs): (Vec<Item>, Vec<Item>) = (needs.into_iter())
            .partition(|i| lane == 1 && i.status == "flagged" && i.kind == "review");
        let running = lane_of(s.items.iter().filter(|i| i.status == "running").collect());
        let paused = lane_of(s.items.iter().filter(|i| i.status == "paused").collect());
        let queued = lane_of(
            model::up_next(&s.items)
                .into_iter()
                .filter(|i| i.status == "queued")
                .collect(),
        );
        // Autopilot takes the lane's first queued item next, which may be an unfinished one.
        let next = queued.first().map(Item::label);
        // Started before and stopped (paused, an API error, the laptop asleep): these resume.
        let (unfinished, fresh): (Vec<Item>, Vec<Item>) =
            queued.into_iter().partition(|i| i.session.is_some());
        let mut body = div().flex().flex_col().gap(px(10.));
        let approval = s.guards.waiting().then(|| {
            let approve = self.approve_button(&s.guards, cx);
            div()
                .py(px(8.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(5.))
                .child(
                    div()
                        .text_color(c(BRIGHT))
                        .child("Autopilot needs your approval"),
                )
                .child(div().text_size(px(11.)).child(s.guards.says()))
                .child(approve)
                .into_any_element()
        });
        let rows: Vec<AnyElement> = (approval.into_iter())
            .chain(needs.iter().map(|i| {
                let actions = model::needs_you_actions(i);
                let failed = (i.status == "failed").then(|| "Failed without a result".into());
                self.bar_item(i, i.summary().or(failed), actions, "Dismiss", cx)
            }))
            .collect();
        if !rows.is_empty() {
            let n = Some(rows.len().to_string());
            body = body.child(section("Needs you", n, rows));
        }
        if lane == 0 && !running.is_empty() {
            let rows: Vec<AnyElement> = running.iter().map(|i| self.bar_run(i, now, cx)).collect();
            body = body.child(section("Now", None, rows));
        }
        body = body.children(self.bar_waiting("Paused", &paused, cx));
        body = body.children(self.bar_requests(&asks, cx));
        // On Reviews, as the menu bar app's: the reviews running and not started, then the fix rounds
        // on my PRs (#117), then my PRs.
        if lane == 1 {
            let (fixing, reviewing): (Vec<Item>, Vec<Item>) = (running.iter().chain(&fresh))
                .cloned()
                .partition(|i| i.kind == "fix");
            let next = next.as_deref();
            body =
                body.children(self.bar_working("Reviewing for others", &reviewing, next, now, cx));
            body = body.children(self.bar_working(
                "My PRs · autopilot fixing",
                &fixing,
                next,
                now,
                cx,
            ));
        }
        if lane == 1 && (!s.mine.is_empty() || !s.mine_failed.is_empty()) {
            body = body.child(self.bar_mine(s, cx));
        }
        let unfinished_title = "Unfinished · resumes where it stopped";
        body = body.children(self.bar_waiting(unfinished_title, &unfinished, cx));
        if let (0, false, Some(next)) = (lane, fresh.is_empty(), next) {
            let says = Some(format!("{} not started · next {next}", fresh.len()));
            let rows: Vec<AnyElement> = (fresh.iter())
                .map(|i| self.bar_item(i, None, model::queue_actions(i), "Skip", cx))
                .collect();
            body = body.child(section("Queue", says, rows));
        }
        if lane == 0 {
            body = body.child(self.bar_to_do(&s.items, cx));
        }
        body.into_any_element()
    }

    /// The tracker's tickets Autopilot isn't on (`autopilot.sh board`, anyone's), read when the panel
    /// opens and by Check GitHub. Only ▶ starts one: a tick takes only what's assigned to you.
    fn bar_to_do(&mut self, items: &[Item], cx: &mut Context<Self>) -> AnyElement {
        let says = model::board_says(
            &self.board,
            self.board_reads.reading(),
            self.approval().is_some(),
        );
        if let Some((text, failed)) = says {
            return crate::empty(&text)
                .when(failed, |d| d.text_color(c(RED)))
                .into_any_element();
        }
        let tickets: Vec<model::BoardTicket> = match &self.board {
            Some(Ok(t)) => model::board_waiting(t, items)
                .into_iter()
                .cloned()
                .collect(),
            _ => vec![],
        };
        if tickets.is_empty() {
            return crate::empty("No tickets to do").into_any_element();
        }
        let rows: Vec<AnyElement> = (tickets.iter())
            .map(|t| {
                let who = if t.assignee.is_empty() {
                    "unassigned"
                } else {
                    &t.assignee
                };
                let line = (div().flex().items_center().gap(px(6.)))
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(self.key_tag(&t.key))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(format!("{} · {who}", t.status)),
                    );
                let start = self.outline_button("▶ Start", Action::Run, &t.url, cx);
                self.link_row(
                    SharedString::from(format!("bar-ticket-{}", t.key)),
                    ("icons/square-check.svg", FG),
                    t.title.clone(),
                    line,
                    Some(start),
                    Some(t.url.clone()),
                    cx,
                )
            })
            .collect();
        section("To do", Some(rows.len().to_string()), rows).into_any_element()
    }

    /// Items that wait under `title` (Paused, Unfinished), with their count and Skip.
    fn bar_waiting(
        &mut self,
        title: &str,
        list: &[Item],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if list.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = (list.iter())
            .map(|i| self.bar_item(i, None, model::queue_actions(i), "Skip", cx))
            .collect();
        Some(section(title, Some(list.len().to_string()), rows).into_any_element())
    }

    /// Items running or not started yet under `title`: a run's card, or a queued item with Start now
    /// and Skip; the count, and which comes next when it is one of these.
    fn bar_working(
        &mut self,
        title: &str,
        list: &[Item],
        next: Option<&str>,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if list.is_empty() {
            return None;
        }
        let n = list.len();
        let says =
            match next.filter(|l| list.iter().any(|i| i.status == "queued" && i.label() == *l)) {
                Some(next) => format!("{n} · next {next}"),
                None => n.to_string(),
            };
        let rows: Vec<AnyElement> = (list.iter())
            .map(|i| match i.status.as_str() {
                "running" => self.bar_run(i, now, cx),
                _ => self.bar_item(i, None, model::queue_actions(i), "Skip", cx),
            })
            .collect();
        Some(section(title, Some(says), rows).into_any_element())
    }

    /// My open PRs (the menu bar app's `myPRsSection`) by repo, with when they were read, and a
    /// failed read in red: the list it keeps may be stale.
    fn bar_mine(&mut self, s: &model::Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let changes = (s.mine.iter())
            .filter(|p| model::pr_state(p) == PrState::ChangesRequested)
            .count();
        let mut says = format!("{} open, {changes} need changes", s.mine.len());
        if !s.mine_at.is_empty() {
            says += &format!(" · {}", s.mine_at);
        }
        let mut rows = Vec::new();
        if !s.mine_failed.is_empty() {
            let why = format!(
                "Couldn't read GitHub at {}: Autopilot's log says why",
                s.mine_failed
            );
            rows.push(
                (div().py(px(7.)).text_size(px(11.)).text_color(c(RED)))
                    .child(why)
                    .into_any_element(),
            );
        }
        for (repo, prs) in model::repo_groups(&s.mine) {
            let folded = self.bar_folded.contains(repo);
            rows.push(self.bar_repo(repo, prs.len(), folded, cx));
            if !folded {
                rows.extend(
                    (prs.into_iter()).map(|p| self.bar_pr(p, model::fix_for(&s.items, p), cx)),
                );
            }
        }
        section("My open PRs", Some(says), rows).into_any_element()
    }

    /// Review requests waiting for your OK (the owner's mockup, 2026-11-04): why, once, when no
    /// author is trusted, then a short row each with Approve and ✕.
    fn bar_requests(&mut self, asks: &[Item], cx: &mut Context<Self>) -> Option<AnyElement> {
        if asks.is_empty() {
            return None;
        }
        let untrusted =
            (asks.iter()).any(|i| i.note.as_deref().is_some_and(|n| n.starts_with(UNTRUSTED)));
        let mut rows = Vec::new();
        if untrusted {
            let trust = div()
                .id("bar-trust")
                .text_color(c(LIME))
                .cursor_pointer()
                .child("Trust authors")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    leave(window);
                    this.open_autopilot_settings(cx);
                }));
            rows.push(
                (div()
                    .flex()
                    .gap(px(4.))
                    .py(px(7.))
                    .border_b_1()
                    .border_color(c(LINE)))
                .text_size(px(11.))
                .text_color(c(DIM))
                .child("Every review waits for your OK.")
                .child(trust)
                .into_any_element(),
            );
        }
        rows.extend(asks.iter().map(|i| self.bar_request(i, cx)));
        let n = asks.len();
        let says = format!("{n} {} for your OK", if n == 1 { "waits" } else { "wait" });
        Some(section("Review requests", Some(says), rows).into_any_element())
    }

    /// A review request: its title without the ticket key, then the repo and number, the key and
    /// who asked (or why it was flagged); Approve and ✕ (Skip); a click opens the PR.
    fn bar_request(&mut self, i: &Item, cx: &mut Context<Self>) -> AnyElement {
        let (key, title) = model::split_key(i.title.as_deref().unwrap_or_default());
        let mut line = (div()
            .flex()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(c(DIM)))
        .child(div().flex_none().child(i.label()));
        if let Some(k) = key {
            line = line.child(self.key_tag(k));
        }
        line = line.children(
            (i.author.as_ref()).map(|a| div().min_w_0().truncate().child(format!("by {a}"))),
        );
        // Why the screen flagged it, whole: Approve skips the screen for this text.
        let why = (i.note.as_deref())
            .filter(|n| !n.starts_with(UNTRUSTED))
            .map(|n| n.strip_prefix("Needs approval: ").unwrap_or(n).to_string());
        let line = (div().flex().flex_col().gap(px(2.)))
            .child(line)
            .children(why.map(|w| div().text_size(px(11.)).text_color(c(AMBER)).child(w)));
        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .child(self.outline_button("Approve", Action::Approve, &i.id, cx))
            .child(self.dismiss_button(&i.id, cx))
            .into_any_element();
        let id = SharedString::from(format!("bar-request-{}", i.id));
        let url = i
            .url
            .clone()
            .or_else(|| i.prs.as_ref().and_then(|p| p.first().cloned()));
        self.link_row(
            id,
            ("icons/circle-alert.svg", AMBER),
            title.to_string(),
            line,
            Some(right),
            url,
            cx,
        )
    }

    /// A repo's line in My open PRs: its chevron, short name and count; a click folds it.
    fn bar_repo(
        &mut self,
        repo: &str,
        n: usize,
        folded: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = repo.to_string();
        let chevron = match folded {
            true => "icons/chevron-right.svg",
            false => "icons/chevron-down.svg",
        };
        div()
            .id(SharedString::from(format!("bar-repo-{repo}")))
            .flex()
            .items_center()
            .gap(px(6.))
            .pt(px(8.))
            .pb(px(4.))
            .cursor_pointer()
            .text_size(px(11.5))
            .child(crate::dock::icon(chevron, 10., DIM))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(FG))
                    .child(repo.rsplit('/').next().unwrap_or(repo).to_string()),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(n.to_string()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.bar_folded.remove(&key) {
                    this.bar_folded.insert(key.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// One of my open PRs (the owner's mockup, 2026-11-04): its state's icon, its title without
    /// the ticket key, then its number, the key, the state and CI; the reviewers counted at the
    /// right, named on hover; a click opens it.
    fn bar_pr(&mut self, pr: &MyPr, fixing: Option<&Item>, cx: &mut Context<Self>) -> AnyElement {
        let state = model::pr_state(pr);
        let (icon, colour) = match state {
            PrState::Approved => ("icons/circle-check.svg", LIME),
            PrState::Conflicts => ("icons/triangle-alert.svg", RED),
            PrState::ChangesRequested => ("icons/circle-x.svg", RED),
            PrState::Commented => ("icons/message-square.svg", DIM),
            PrState::Waiting => ("icons/clock.svg", AMBER),
            PrState::NoReview => ("icons/clock.svg", DIM),
            PrState::Draft => ("icons/circle-dashed.svg", DIM),
        };
        let (key, title) = model::split_key(&pr.title);
        let mut line = (div()
            .flex()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(c(DIM)))
        .child(div().flex_none().child(format!("#{}", pr.number)));
        if let Some(k) = key {
            line = line.child(self.key_tag(k));
        }
        line = line.child(div().flex_none().text_color(c(colour)).child(state.label()));
        if let Some(ci) = model::ci_note(pr) {
            let tint = if ci == "CI failing" { RED } else { DIM };
            line = line.child(div().flex_none().text_color(c(tint)).child(ci));
        }
        // A fix round that isn't over says so; without one, a PR with changes requested gets Fix (#117).
        if let Some(f) = fixing {
            let (says, tint) = match f.status.as_str() {
                "running" => ("autopilot fixing", LIME),
                "paused" => ("autopilot paused", DIM),
                "flagged" | "blocked" => ("fix needs you", AMBER),
                _ => ("autopilot queued", DIM),
            };
            line = line.child(div().flex_none().text_color(c(tint)).child(says));
        }
        let fix = (fixing.is_none() && state == PrState::ChangesRequested).then(|| {
            let pr_id = format!("{}#{}", pr.repo, pr.number);
            self.outline_button("Fix", Action::Fix, &pr_id, cx)
        });
        let right = match (fix, reviewers(pr)) {
            (None, who) => who,
            (Some(fix), who) => Some(
                (div().flex().flex_none().items_center().gap(px(8.)))
                    .children(who)
                    .child(fix)
                    .into_any_element(),
            ),
        };
        let id = SharedString::from(format!("bar-pr-{}-{}", pr.repo, pr.number));
        self.link_row(
            id,
            (icon, colour),
            title.to_string(),
            line,
            right,
            Some(pr.url.clone()),
            cx,
        )
    }

    /// A row of the Reviews tab's lists: its icon, its title over a line of detail, and what sits
    /// at the right; a click opens `url`, a web link only (it comes from the code host).
    #[allow(clippy::too_many_arguments)]
    fn link_row(
        &mut self,
        id: SharedString,
        (icon, colour): (&'static str, u32),
        title: String,
        line: Div,
        right: Option<AnyElement>,
        url: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(9.))
            .py(px(7.))
            .border_b_1()
            .border_color(c(LINE))
            .cursor_pointer()
            .hover(|d| d.bg(c(HOVER)))
            .child(crate::dock::icon(icon, 14., colour).flex_none())
            .child(
                (div().flex().flex_col().gap(px(2.)).flex_1().min_w_0())
                    .child(div().truncate().text_color(c(BRIGHT)).child(title))
                    .child(line),
            )
            .children(right)
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| match url.as_deref() {
                    Some(u) if u.starts_with("https://") => cx.open_url(u),
                    Some(u) => this.show(format!("Not a web link: {u}"), true, cx),
                    None => {}
                }),
            )
            .into_any_element()
    }

    /// A ticket key, small and in the window's mono font.
    fn key_tag(&self, key: &str) -> Div {
        div()
            .flex_none()
            .font_family(self.font.clone())
            .text_size(px(10.5))
            .child(key.to_string())
    }

    /// A row's own action, outlined in lime (Approve); its click doesn't open the row's link.
    fn outline_button(
        &mut self,
        label: &'static str,
        action: Action,
        item: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.pending.contains(action, Some(item));
        let item = item.to_string();
        div()
            .id(SharedString::from(format!("bar-{action:?}-{item}")))
            .px(px(9.))
            .py(px(3.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(gpui::rgba(LIME_EDGE))
            .text_color(c(LIME))
            .child(label)
            .when(busy, |d| d.opacity(0.5))
            .when(!busy, |d| {
                d.cursor_pointer().hover(|d| d.bg(gpui::rgba(LIME_TINT)))
            })
            // Busy too: a second click mustn't reach the row and open the PR.
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if !busy {
                    this.act(action, Some(item.clone()), cx)
                }
            }))
            .into_any_element()
    }

    /// ✕: Skip, quietly (Dismiss on hover).
    fn dismiss_button(&mut self, item: &str, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.pending.contains(Action::Skip, Some(item));
        let item = item.to_string();
        div()
            .id(SharedString::from(format!("bar-dismiss-{item}")))
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(gpui::transparent_black())
            .child(crate::dock::icon("icons/x.svg", 12., DIM))
            .tooltip(|_, cx| cx.new(|_| crate::dock::Tip("Dismiss".into())).into())
            .when(busy, |d| d.opacity(0.5))
            .when(!busy, |d| {
                d.cursor_pointer().hover(|d| d.border_color(c(LINE2)))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if !busy {
                    this.act(Action::Skip, Some(item.clone()), cx)
                }
            }))
            .into_any_element()
    }

    /// Settings → Reviews in the window, where the trusted review authors are set.
    fn open_autopilot_settings(&mut self, cx: &mut Context<Self>) {
        let main = self.main_window;
        cx.spawn(async move |this, cx| {
            status_bar::show_main();
            let _ = cx.update(|cx| cx.activate(true));
            let _ = main.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.open_setting("reviewAuthors", window, cx)
                })
            });
        })
        .detach();
    }

    /// An item to act on: its mark, key and title, a line of detail, its actions and Open.
    fn bar_item(
        &mut self,
        i: &Item,
        detail: Option<String>,
        actions: Vec<Action>,
        skip: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut buttons = div().flex().flex_wrap().gap(px(6.)).mt(px(5.));
        for a in actions {
            let label = if a == Action::Skip { skip } else { a.label() };
            buttons = buttons.child(self.action_button(
                label,
                a != Action::Skip,
                a,
                Some(i.id.clone()),
                cx,
            ));
        }
        crate::entry(
            crate::mark(i.mark(), self.frame),
            i.label(),
            i.title.clone().unwrap_or_default(),
        )
        .children(detail.map(|d| div().text_size(px(11.)).text_color(c(DIM)).child(d)))
        .child(buttons.child(self.open_button(i, cx)))
        .into_any_element()
    }

    /// A running item (the menu bar app's `RunCard`): how long it has gone, Open and Pause, its
    /// steps, what it's doing, and its last log lines with when each came.
    fn bar_run(&mut self, i: &Item, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let gone = (i.started.as_deref())
            .and_then(model::epoch)
            .map(|t| model::elapsed(t, now));
        let steps = (i.steps.as_deref()).map(|s| model::step_marks(s, i.step.unwrap_or(0)));
        let bar = steps.map(|marks| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .mt(px(4.))
                .text_size(px(10.5))
                .children(marks.into_iter().map(|(name, m)| {
                    let (colour, bold) = match m {
                        Mark::Working => (LIME, true),
                        Mark::Done => (LIME, false),
                        _ => (DIM, false),
                    };
                    div()
                        .text_color(c(colour))
                        .when(bold, |d| d.font_weight(FontWeight::BOLD))
                        .child(name)
                }))
        });
        let lines = i.recent.clone().unwrap_or_default();
        let at = i.recent_at.clone().unwrap_or_default();
        let last = lines.len().saturating_sub(1);
        let log = div()
            .mt(px(5.))
            .p(px(7.))
            .rounded(px(6.))
            .bg(c(0x050505))
            .font_family(self.font.clone())
            .text_size(px(10.5))
            .when(lines.is_empty(), |d| {
                d.child(div().text_color(c(DIM)).child("starting…"))
            })
            .children(lines.into_iter().enumerate().map(|(n, line)| {
                let when = at.get(n).cloned().unwrap_or_default();
                div()
                    .flex()
                    .gap(px(6.))
                    .child(div().flex_none().text_color(c(DIM)).child(when))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(if n == last { BRIGHT } else { FG }))
                            .child(line),
                    )
            }));
        let pause = self.action_button("Pause", false, Action::Pause, Some(i.id.clone()), cx);
        crate::entry(
            crate::mark(i.mark(), self.frame),
            i.label(),
            i.title.clone().unwrap_or_default(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mt(px(4.))
                .children(gone.map(|g| div().text_size(px(11.)).text_color(c(DIM)).child(g)))
                .child(div().flex_1())
                .child(self.open_button(i, cx))
                .child(pause),
        )
        .children(bar)
        // autopilot.sh says "" before a run's log has a line.
        .children(
            (i.doing.clone().filter(|d| !d.is_empty()))
                .map(|d| div().mt(px(3.)).text_color(c(AMBER)).child(d)),
        )
        .child(log)
        .into_any_element()
    }

    /// The Done tab, as the menu bar app's: today's count and cost over what finished today, then what
    /// finished earlier, newest first.
    fn bar_done(&mut self, items: &[Item], cx: &mut Context<Self>) -> AnyElement {
        let today = model::today();
        let done: Vec<Item> = model::done(items).into_iter().cloned().collect();
        let on_day = |i: &Item| {
            (i.finished.as_deref())
                .and_then(|f| model::when(f, today))
                .is_some_and(|w| w.1)
        };
        let (on, before): (Vec<Item>, Vec<Item>) = done.into_iter().partition(on_day);
        let mut body = div().flex().flex_col().gap(px(10.));
        if on.is_empty() && before.is_empty() {
            return crate::empty("Nothing finished yet").into_any_element();
        }
        for (title, list) in [("Today", on), ("Earlier", before)] {
            if !list.is_empty() {
                let n = Some(list.len().to_string());
                let rows: Vec<AnyElement> = list
                    .iter()
                    .map(|i| self.bar_finished(i, today, cx))
                    .collect();
                body = body.child(section(title, n, rows));
            }
        }
        body.into_any_element()
    }

    /// A finished item: when (`21:05` today, else `2 Nov 21:05`), its cost and its summary, and Open.
    fn bar_finished(
        &mut self,
        i: &Item,
        today: (i32, i32, i32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let when = (i.finished.as_deref())
            .and_then(|f| model::when(f, today))
            .map(|w| w.0);
        let meta = (when.into_iter())
            .chain(i.cost.map(|c| format!("${c:.2}")))
            .chain([i.summary().unwrap_or_else(|| i.status.clone())])
            .collect::<Vec<_>>()
            .join(" · ");
        let title = i.title.clone().unwrap_or_default();
        crate::entry(crate::mark(i.mark(), self.frame), i.label(), title)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(meta),
            )
            .child(div().flex().mt(px(4.)).child(self.open_button(i, cx)))
            .into_any_element()
    }

    /// Open: the item selected in the window, brought up.
    fn open_button(&mut self, i: &Item, cx: &mut Context<Self>) -> AnyElement {
        let sel = Sel::Item(i.id.clone());
        button(
            SharedString::from(format!("bar-open-{}", i.id)),
            "Open",
            false,
            true,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            leave(window);
            this.open_in_window(Some(sel.clone()), cx);
        }))
        .into_any_element()
    }

    /// The window back on screen, with `sel` selected there.
    pub(crate) fn open_in_window(&mut self, sel: Option<Sel>, cx: &mut Context<Self>) {
        // After this update: bringing the window up asks gpui for a frame at once, and the select
        // runs in the window's own update, not the panel's that ran this.
        let main = self.main_window;
        cx.spawn(async move |this, cx| {
            status_bar::show_main();
            let _ = cx.update(|cx| cx.activate(true));
            let Some(sel) = sel else {
                return;
            };
            let _ = main.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| this.select(sel, window, cx))
            });
        })
        .detach();
    }
}

/// The note autopilot.sh gives a review request while no author is trusted (`enqueue_reviews`):
/// the Review requests section says it once.
const UNTRUSTED: &str = "Needs approval: REVIEW_AUTHORS is empty";

/// The reviewer counts beside a PR of mine: approved, changes requested, commented, asked; the
/// names on hover.
fn reviewers(pr: &MyPr) -> Option<AnyElement> {
    let counts = model::reviewer_counts(pr);
    if counts.iter().all(|n| *n == 0) {
        return None;
    }
    let tip = SharedString::from(model::reviewer_names(pr));
    let leads = [
        ("✓", LIME),
        ("✗", RED),
        ("icons/message-square.svg", DIM),
        ("icons/clock.svg", DIM),
    ];
    let parts =
        (counts.into_iter().zip(leads))
            .filter(|(n, _)| *n > 0)
            .map(|(n, (lead, colour))| {
                let mark = match lead.ends_with(".svg") {
                    true => crate::dock::icon(lead, 11., colour).into_any_element(),
                    false => div().child(lead).into_any_element(),
                };
                (div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .text_color(c(colour)))
                .child(mark)
                .child(n.to_string())
            });
    Some(
        div()
            .id(SharedString::from(format!(
                "bar-who-{}-{}",
                pr.repo, pr.number
            )))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.))
            .children(parts)
            .tooltip(move |_, cx| cx.new(|_| crate::dock::Tip(tip.clone())).into())
            .into_any_element(),
    )
}

/// The panel's one corner radius for what's inside a card (tabs, chips, buttons); cards take 10.
pub(crate) const RADIUS: f32 = 7.;
/// The lime accent at a tenth, under the picked tab.
const LIME_TINT: u32 = 0xb4ee_3524;
/// The lime accent at a little over half, round an outlined button (Approve).
pub(crate) const LIME_EDGE: u32 = 0xb4ee_358c;
/// A card's fill: a step up from the panel's.
pub(crate) const CARD: u32 = 0x161616;
/// How tall the tab's sections grow before they scroll.
// shortcut: the panel is then about 830 pt at its tallest, past the bottom of a screen under
// ~870 pt; size the body from the screen's visible frame once one is in use.
const BODY_MAX: f32 = 420.;

/// A rounded card with a hairline edge (Vorssaint's).
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(10.))
        .bg(c(CARD))
        .border_1()
        .border_color(c(LINE))
}

/// A titled section: its heading over a card of `rows`.
fn section(title: &str, trailing: Option<String>, rows: Vec<AnyElement>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(heading(title, trailing))
        .child(card().px(px(10.)).children(rows))
}

/// One of the footer's equal buttons: its icon and label.
fn wide(id: &'static str, path: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .py(px(8.))
        .rounded(px(RADIUS))
        .bg(c(CARD))
        .border_1()
        .border_color(c(LINE))
        .cursor_pointer()
        .hover(|d| d.bg(c(HOVER)).border_color(c(LINE2)))
        .child(crate::dock::icon(path, 13., FG))
        .child(div().text_color(c(BRIGHT)).child(label))
}

thread_local! {
    /// The height the panel was last fitted to.
    static FITTED: Cell<f32> = const { Cell::new(0.) };
}

/// The panel's window fitted to `height`, its content's, measured after layout: after this frame
/// (AppKit resizing it now would reach gpui mid-draw), its top kept under the icon.
fn fit(height: Pixels, window: &mut Window, cx: &mut App) {
    let h = f32::from(height).ceil();
    if (FITTED.get() - h).abs() < 1. {
        return;
    }
    FITTED.set(h);
    if let Some(fit) = status_bar::fitter(window) {
        cx.spawn(async move |_| fit(h as f64)).detach();
    }
}

/// A section's heading (the menu bar app's `CardSection`), with its count or note at the right: in
/// sentence case since the owner's mockup (2026-11-04), not small capitals.
fn heading(title: &str, trailing: Option<String>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .px(px(2.))
        .mb(px(5.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(BRIGHT))
                .child(title.to_string()),
        )
        .child(div().flex_1())
        .children(trailing.map(|t| {
            (div()
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .text_color(c(DIM)))
            .child(t)
        }))
}

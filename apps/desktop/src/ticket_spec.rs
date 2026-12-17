//! A ticket as its own spec (#149): with a ticket picked, the Specs panel shows the ticket's text and
//! its checkboxes, and a line under the terminal's header says where the ticket stands between its
//! spec and its merge. The owner, 2026-11-11: "a spec driven agentic IDE, where we have a connection
//! to the tickets, which can be the specs".

use gpui::prelude::FluentBuilder;
use gpui::{
    ClickEvent, Context, Div, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px, rgba,
};

use crate::dock::{Panel, icon};
use crate::model::{self, Item, Step, Tone};
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, LINE2, RED, button, c, chat, cost,
    spec_edit,
};

/// A tone's colour, on the step line and the title bar's pull request chip.
pub(crate) fn tone_color(tone: Tone) -> u32 {
    match tone {
        Tone::Going => BRIGHT,
        Tone::Waits => AMBER,
        Tone::Yours => LIME,
        Tone::Over => DIM,
    }
}

/// A ticket's worktrees' branches, sorted, once each: what its chat and worktree sessions are
/// counted by. Not a default branch, whose work has no pull request, nor a detached HEAD.
fn branches_of(trees: &[(String, Option<String>)]) -> Vec<String> {
    let mut branches: Vec<String> = (trees.iter().filter_map(|(_, b)| b.clone()))
        .filter(|b| !["main", "master", "HEAD"].contains(&b.as_str()))
        .collect();
    branches.sort();
    branches.dedup();
    branches
}

impl Desktop {
    /// The ticket whose spec the Specs panel shows: the selected one, when it is a ticket its tracker
    /// can read by its key. A review's or a fix round's spec is its pull request: not shown here.
    /// With no tracker set there is nothing to read it from: the project's SPEC.md files show.
    pub(crate) fn spec_ticket(&self) -> Option<&Item> {
        let tracked = (self.autopilot.as_ref()).is_some_and(|s| {
            !s.tracker.is_empty()
                || (self.trackers().split_whitespace()).any(|p| !p.ends_with("=off"))
        });
        (self.selected_item()).filter(|i| tracked && !i.is_review() && i.key.is_some())
    }

    /// The first ticket picked in a run of the window opens the Specs panel beside it, once: closed
    /// after that, it stays closed (`model::offers_spec`). Not under the task board or a page, where
    /// the panel would open unseen or beside something else.
    pub(crate) fn offer_spec(&mut self, cx: &mut Context<Self>) {
        let ticket =
            self.spec_ticket().is_some() && self.task_board.is_none() && self.page.is_none();
        let open = self.dock.contains(&Panel::Specs);
        if model::offers_spec(ticket, &mut self.spec_offered, open) {
            self.toggle_panel(Panel::Specs, cx);
        }
        self.sync_ticket_spec(false, cx);
    }

    /// Reads the shown ticket's text (`autopilot.sh ticket-text`), off the UI thread, when it is due
    /// (`model::spec_due`): once per ticket while the Specs panel is open, again when its status
    /// changes, and on Read again (`force`). A read that fails leaves what was read before.
    // shortcut: no timeout, a tracker that never answers leaves this ticket on Reading… (and Read
    // again dim) until the window restarts; give `Cli::autopilot` one when that is seen.
    pub(crate) fn sync_ticket_spec(&mut self, force: bool, cx: &mut Context<Self>) {
        self.sync_cost(force, cx);
        let Some((key, status)) =
            (self.spec_ticket()).and_then(|i| Some((i.key.clone()?, i.status.clone())))
        else {
            return;
        };
        let open = self.dock.contains(&Panel::Specs);
        let approval = self.approval().is_some();
        if !model::spec_due(open, approval, self.ticket_specs.get(&key), &status, force) {
            return;
        }
        let read = self.ticket_specs.entry(key.clone()).or_default();
        (read.reading, read.status) = (true, status);
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let asked = key.clone();
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot(&["ticket-text".into(), asked]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.ticket_specs
                    .entry(key)
                    .or_default()
                    .landed(r, model::now());
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    /// The ticket's own runs and its pull requests' fix rounds: whose sessions its cost counts.
    fn cost_items<'a>(&'a self, ticket: &'a Item) -> Vec<&'a Item> {
        let fix_of =
            |i: &&Item| i.kind == "fix" && i.url.as_ref().is_some_and(|u| ticket.prs().contains(u));
        std::iter::once(ticket)
            .chain(self.items().iter().filter(fix_of))
            .collect()
    }

    /// What the shown ticket's pull request costs at API prices (`cost::cost`), read off the UI
    /// thread while the Specs panel or the Changes tab shows it: again when its runs' statuses or
    /// its branches change, and on Read again (`force`). Autopilot's runs go by their sessions,
    /// chat and worktree sessions by the branches.
    // shortcut: a run's figure is read when it starts and when it stops ("so far" between); read
    // it on a timer while running if the figure is watched live.
    fn sync_cost(&mut self, force: bool, cx: &mut Context<Self>) {
        let shown = self.dock.contains(&Panel::Specs) || self.changes.shown;
        let Some(item) = self.spec_ticket().filter(|_| shown) else {
            return;
        };
        let runs = self.cost_items(item);
        let branches = branches_of(self.run_worktrees(item));
        let stamp = (runs.iter().map(|i| i.status.as_str()))
            .chain(branches.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        let id = item.id.clone();
        if !force && self.pr_costs.get(&id).is_some_and(|(s, _)| *s == stamp) {
            return;
        }
        let ids: Vec<String> = runs.iter().map(|i| i.id.clone()).collect();
        let mut sessions: Vec<String> = runs.iter().filter_map(|i| i.session.clone()).collect();
        let logs = (item.log.as_deref())
            .and_then(|l| std::path::Path::new(l).parent().map(|d| d.to_path_buf()));
        // What was read stays on screen while it is read again.
        let was = self.pr_costs.get(&id).and_then(|(_, c)| c.clone());
        self.pr_costs.insert(id.clone(), (stamp.clone(), was));
        let projects = chat::config_dir().join("projects");
        cx.spawn(async move |this, cx| {
            let cost = (cx.background_executor())
                .spawn(async move {
                    sessions.extend(
                        logs.map(|d| cost::run_sessions(&d, &ids))
                            .unwrap_or_default(),
                    );
                    cost::cost(&projects, &branches, &sessions)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Only for what it was read for: a later status's read replaces it.
                if this.pr_costs.get(&id).is_some_and(|(s, _)| *s == stamp) {
                    this.pr_costs.insert(id, (stamp, cost));
                    cx.notify()
                }
            });
        })
        .detach();
    }

    /// The Specs panel for a picked ticket: its key and a way to it, its title, its text, its
    /// checkboxes as checks, and where its run works.
    pub(crate) fn ticket_spec_panel(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let panel =
            (div().flex().flex_col().flex_1().min_h_0()).child(self.panel_header(Panel::Specs, cx));
        let key = item.key.clone().unwrap_or_default();
        let read = self.ticket_specs.get(&key);
        let reading = read.is_some_and(|r| r.reading);
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .pt(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(self.font.clone())
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(item.label()),
            )
            // A GitHub issue's text is written back from here (`spec_edit.rs`, #158).
            .children(
                (item.url.clone())
                    .filter(|u| spec_edit::is_issue(u))
                    .and_then(|url| {
                        let key = key.clone();
                        self.edit_button(spec_edit::Target::Issue { url, key }, cx)
                    }),
            )
            .children(item.url.clone().map(|url| {
                button("spec-open", "Open ticket", false, true).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.open_web(&url, cx)),
                )
            }));
        let title = div()
            .flex_none()
            .px(px(10.))
            .pt(px(6.))
            .text_size(px(14.))
            .text_color(c(BRIGHT))
            .child(item.title.clone().unwrap_or_else(|| item.id.clone()));
        let heading = |t: &'static str| {
            div()
                .mt(px(10.))
                .text_size(px(11.))
                .text_color(c(DIM))
                .child(t)
        };
        let mut body = div()
            .id("ticket-spec")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.));
        // Why the last read failed, over what was read before (kept: the Board's rule).
        body = body.children(read.and_then(|r| r.failed.as_ref()).map(|why| {
            div()
                .text_color(c(RED))
                .child(format!("Couldn't read the ticket: {why}"))
        }));
        body = match read.and_then(|r| r.spec.as_ref()) {
            None if self.approval().is_some() => {
                let why = "Approve Autopilot's changes to read this ticket";
                body.child(div().text_color(c(DIM)).child(why))
            }
            None if reading || read.is_none() => {
                body.child(div().text_color(c(DIM)).child("Reading the ticket…"))
            }
            None => body,
            Some((text, checks, _)) => body
                .map(|d| match text.is_empty() {
                    true if checks.is_empty() => {
                        d.child(div().text_color(c(DIM)).child("No description."))
                    }
                    true => d,
                    false => d.child(div().text_color(c(FG)).child(text.clone())),
                })
                .when(!checks.is_empty(), |d| {
                    d.child(heading("Checks from the ticket"))
                        .children(checks.iter().map(|(ticked, what)| {
                            let (path, color) = match ticked {
                                true => ("icons/circle-check.svg", LIME),
                                false => ("icons/circle-dashed.svg", DIM),
                            };
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(div().pt(px(2.)).child(icon(path, 13., color).flex_none()))
                                .child(div().min_w_0().text_color(c(FG)).child(what.clone()))
                        }))
                }),
        };
        // Where its run works: from its page once that is read (`model::run_page`), and while it
        // runs from its worktrees alone (`run_trees`: its log, which names its model, isn't read
        // while it grows).
        let page = (self.log.as_ref())
            .filter(|(id, _)| id == &item.id)
            .map(|(_, p)| p);
        let agent = page.and_then(|p| {
            let model = p.story.model.as_deref()?;
            let provider = if p.story.codex {
                "Codex"
            } else {
                "Claude Code"
            };
            Some(format!("{provider} on {}", chat::model_name(model)))
        });
        let trees = self.run_worktrees(item);
        if agent.is_some() || !trees.is_empty() {
            let home = std::env::var("HOME").unwrap_or_default();
            body = body
                .child(heading("This run"))
                .children(agent.map(|m| div().text_color(c(FG)).child(m)))
                .children(
                    self.ticket_cost(item)
                        .map(|line| div().text_color(c(FG)).child(line)),
                )
                .children(self.run_rules(item).map(|line| {
                    div()
                        .id("spec-rules")
                        .text_color(c(FG))
                        .cursor_pointer()
                        .hover(|d| d.text_color(c(BRIGHT)))
                        .child(line)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if !this.dock.contains(&Panel::Rules) {
                                this.toggle_panel(Panel::Rules, cx);
                            }
                        }))
                }))
                .children(trees.iter().enumerate().map(|(n, (path, branch))| {
                    let short = match std::path::Path::new(path).strip_prefix(&home) {
                        Ok(rest) => format!("~/{}", rest.display()),
                        Err(_) => path.clone(),
                    };
                    let (folder, branch) = (path.clone(), branch.clone());
                    div()
                        .id(("spec-tree", n))
                        .flex()
                        .flex_col()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|d| d.bg(c(HOVER)))
                        .child(div().truncate().text_color(c(FG)).child(short))
                        .children(branch.map(|b| {
                            div()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(c(DIM))
                                .child(b)
                        }))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.reveal(folder.clone(), cx)
                        }))
                }));
        }
        // When it was read: it isn't followed live, and a window stays open for days.
        let age = read.and_then(|r| r.spec.as_ref()).map(|(.., at)| {
            match model::elapsed(*at, model::now()).as_str() {
                "0m" => "Read just now".to_string(),
                ago => format!("Read {ago} ago"),
            }
        });
        let again = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .border_t_1()
            .border_color(c(LINE))
            .child(
                // Dim while a read runs, or couldn't (`spec_due`: an approval waits).
                button(
                    "spec-again",
                    "Read again",
                    false,
                    read.is_some() && !reading && self.approval().is_none(),
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.sync_ticket_spec(true, cx)),
                ),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(match reading {
                        true => "Reading…".to_string(),
                        false => age.unwrap_or_default(),
                    }),
            );
        let editing = (item.url.clone()).is_some_and(|url| {
            self.editing(&spec_edit::Target::Issue {
                url,
                key: key.clone(),
            })
        });
        let asked = self.asked_block(item, editing, cx);
        // Edited, the text box takes the place of the text, the checks and the run; what the run
        // asked stays over it.
        if editing {
            return (panel.child(top).child(title))
                .children(asked)
                .children(self.spec_editor(cx));
        }
        (panel.child(top).child(title))
            .children(asked)
            .child(body)
            .child(again)
    }

    /// What a ticket's run asked before it started (#158), over its text: answered there (Edit, Save
    /// to GitHub), then Start again runs on the new text (`run`: also while Autopilot is off, as ▶
    /// Start does). Not while the text is being edited: the run would read the old one.
    fn asked_block(&self, item: &Item, editing: bool, cx: &mut Context<Self>) -> Option<Div> {
        let questions = model::asked(item)?;
        // Edit is a GitHub issue's (`spec_edit::is_issue`): another tracker's is edited there.
        let editable = item.url.as_deref().is_some_and(spec_edit::is_issue);
        let hint = match (editing, editable) {
            (true, _) => "Save your answers to GitHub, then Start again",
            (false, true) => "Answer them in the ticket's text (Edit), then Start again",
            (false, false) => "Answer them in the ticket (Open ticket), then Start again",
        };
        let id = item.id.clone();
        let again = button("spec-run-again", "Start again", true, !editing).when(!editing, |b| {
            b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.act(crate::Action::Run, Some(id.clone()), cx)
            }))
        });
        Some(
            (div().flex_none().mx(px(10.)).mt(px(8.)).p(px(8.)))
                .rounded(px(6.))
                .border_1()
                .border_color(c(AMBER))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().text_color(c(AMBER)).child("Waiting for your answer"))
                .child(
                    (div().text_size(px(11.5)).text_color(c(DIM)))
                        .child("Before starting, Claude asks:"),
                )
                .children(
                    questions
                        .iter()
                        .enumerate()
                        .map(|(n, q)| div().text_color(c(FG)).child(format!("{}. {q}", n + 1))),
                )
                .child(
                    (div().flex().items_center().gap(px(8.)).mt(px(4.)))
                        .child(
                            (div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .text_color(c(DIM)))
                            .child(hint),
                        )
                        .child(again),
                ),
        )
    }

    /// What the rules did in the ticket's run, while the chat shows its session (#157): "1 action
    /// stopped, 0 asked". Its click opens the Rules panel.
    fn run_rules(&self, ticket: &Item) -> Option<String> {
        // The transcript is read without the chat too (`sync_chat`): the count is of its messages.
        let chat = (self.grid.blocks.iter()).any(|(b, _)| *b == crate::Block::Chat);
        let (id, r) = self.chat.as_ref().filter(|_| chat)?;
        (ticket.session.as_deref() == Some(id.as_str())).then_some(())?;
        let (stopped, asked) = chat::rules_count(&self.chat_shown);
        let s = if stopped == 1 { "" } else { "s" };
        // The chat keeps a long run's last lines only: then it can't say what came before.
        let what = if r.cut {
            "Rules, in the messages shown"
        } else {
            "Rules"
        };
        Some(format!(
            "{what}: {stopped} action{s} stopped, {asked} asked"
        ))
    }

    /// What a ticket's pull request costs at API prices, once read (`sync_cost`): "so far" while
    /// one of its runs goes.
    pub(crate) fn ticket_cost(&self, ticket: &Item) -> Option<String> {
        let cost = self.pr_costs.get(&ticket.id)?.1.as_ref()?;
        let running = self
            .cost_items(ticket)
            .iter()
            .any(|i| i.status == "running");
        Some(cost::label(cost, running))
    }

    /// A selected ticket's worktrees with their branches: its page's once that is read, its running
    /// run's while it goes (`refresh`).
    pub(crate) fn run_worktrees(&self, item: &Item) -> &[(String, Option<String>)] {
        let page = (self.log.as_ref())
            .filter(|(id, _)| id == &item.id)
            .map(|(_, p)| p.worktrees.as_slice());
        let running = (self.run_trees.as_ref())
            .filter(|(id, _)| id == &item.id)
            .map(|(_, trees)| trees.as_slice());
        page.or(running).unwrap_or_default()
    }

    /// A ticket's step line, under the terminal's header: the steps behind it ticked, the one it is
    /// on in words (amber while it waits on you, lime when it is yours to do, dim once it left the
    /// road), the ones ahead dim. One row: the step it is on is cut short before the line would
    /// wrap, which would resize the terminal under it at every word a run says.
    pub(crate) fn step_line(&self, item: &Item) -> Div {
        let chip = |label: SharedString, text: u32| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .rounded_full()
                .border_1()
                .border_color(c(LINE))
                .text_size(px(11.5))
                .text_color(c(text))
                .child(label)
        };
        // "Your turn" stands on the last check of which pull requests ended (`autopilot.sh ended`):
        // dimmed while that check can't run or last failed.
        let unsure = self.ended_said.is_some() || self.approval().is_some();
        div()
            .flex()
            .flex_none()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .overflow_hidden()
            .border_b_1()
            .border_color(c(LINE))
            .children(
                model::steps(item, model::now())
                    .into_iter()
                    .map(|step| match step {
                        Step::Done(name) => chip(name.into(), FG)
                            .child(icon("icons/check.svg", 11., LIME).flex_none()),
                        Step::Todo(name) => chip(name.into(), DIM),
                        Step::Now(says, tone) => {
                            let color = tone_color(tone);
                            let edge = match tone {
                                Tone::Going | Tone::Over => c(LINE2),
                                Tone::Waits | Tone::Yours => rgba((color << 8) | 0x66),
                            };
                            div()
                                .flex()
                                .min_w_0()
                                .px(px(8.))
                                .rounded_full()
                                .border_1()
                                .border_color(edge)
                                .text_size(px(11.5))
                                .text_color(c(color))
                                .when(tone == Tone::Yours && unsure, |d| d.opacity(0.5))
                                .child(div().min_w_0().truncate().child(says))
                        }
                    }),
            )
    }
}

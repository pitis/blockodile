//! The Changes tab (#155; the owner: "we should also be able to review PRs"): the selected
//! ticket's pull request, or the one a review is of, read in the window (`pr.rs`): its title, one
//! line on its size, its merge and its checks, its files, the picked file's diff, and Open on
//! GitHub, Request changes, Approve and Merge. gh runs off the UI thread; Merge is the person's
//! click only (no run calls it) and asks once, in ⌘K, as the board's does.

use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::files::{self, Kind};
use crate::findings::{self, Finding};
use crate::model::{self, Action};
use crate::pr::{self, Pr};
use crate::{
    BLUE, BRIGHT, Cmd, DIM, Desktop, Entry, FG, HOVER, LIME, LINE, Naming, RED, SEL, board, button,
    c, empty,
};

/// A file of the pull request: its path, its own part of the diff, and what it adds and removes.
struct File {
    path: String,
    part: String,
    added: usize,
    removed: usize,
}

/// A pull request as read: what GitHub says of it, its files, and the picked one's diff as lines,
/// styled once (one file at a time: a big pull request draws no more than that).
pub(crate) struct Read {
    pr: Pr,
    files: Vec<File>,
    picked: usize,
    lines: Vec<(Kind, SharedString)>,
    /// Each of those lines' line on the diff's new side: where a finding goes (#156).
    rows: Vec<Option<usize>>,
    /// Why its diff couldn't be read (GitHub refuses one of over 300 files): shown in its body,
    /// with what `gh pr view` read kept.
    diff_err: Option<String>,
}

impl Read {
    fn pick(&mut self, i: usize) {
        let part = self.files.get(i).map_or("", |f| f.part.as_str());
        (self.picked, self.lines, self.rows) = (
            i,
            files::styled(part, true, false),
            findings::new_lines(part),
        );
    }
}

#[derive(Default)]
pub(crate) struct Changes {
    /// The tab is picked, in place of the chat.
    pub shown: bool,
    /// The pull request read last, by its link, or why it couldn't be.
    read: Option<(String, Result<Read, String>)>,
    /// The link being read now, and which read it is: an older one that lands later is dropped.
    reading: Option<String>,
    asked: u64,
    /// Approve, Request changes or Merge is on its way.
    busy: bool,
    /// What Request changes had typed when its post failed, by its link: its field starts from it.
    draft: Option<(String, String)>,
    /// The findings of the pull request on screen (#156), by its link: read again at each sync.
    findings: Option<(String, findings::Findings)>,
    /// Its findings file is there and can't be read: said in the bar, never shown as "No review yet".
    unread: bool,
    /// A finding's Post on the PR, asked once, by its pull request: the second click posts it.
    arm: Option<(String, Finding)>,
    /// A post is on its way.
    posting: bool,
    /// The pull request picked among its ticket's several (`qa::pr_tabs`): Merge needs it picked.
    pub(crate) pick: Option<String>,
    /// QA (#73): the kept results of the pull request on screen, by its link.
    pub(crate) qa: Option<(String, Option<crate::qa::Results>)>,
    pub(crate) qa_generation: u64,
    /// Its project's QA config from the default branch, by its link: None inside when its project
    /// isn't in the window.
    pub(crate) qa_config: Option<(String, Option<crate::qa::ConfigRead>)>,
    /// The link QA is running on, and why the last run of a link couldn't run.
    pub(crate) qa_running: Option<String>,
    pub(crate) qa_error: Option<(String, String)>,
}

impl Changes {
    /// What `url`'s Request changes field starts from: what a failed post had typed, else nothing.
    fn draft_for(&self, url: &str) -> String {
        (self.draft.as_ref())
            .filter(|(u, _)| u == url)
            .map_or_else(String::new, |(_, t)| t.clone())
    }

    /// Keeps what Request changes typed for `url`, for its field: closed unposted, or its post
    /// failed. A blank one forgets `url`'s; another pull request's is kept.
    pub(crate) fn keep(&mut self, url: &str, text: &str) {
        if !text.trim().is_empty() {
            self.draft = Some((url.to_string(), text.to_string()));
        } else if self.draft.as_ref().is_some_and(|(u, _)| u == url) {
            self.draft = None;
        }
    }

    /// After a post: a failed one's text is kept, a posted one's dropped.
    fn posted(&mut self, url: &str, typed: Option<String>, ok: bool) {
        if let Some(t) = typed {
            self.keep(url, if ok { "" } else { &t });
        }
    }

    /// A read of `url` asked for: its number. Only the latest asked lands (`land`).
    fn ask(&mut self, url: &str) -> u64 {
        self.reading = Some(url.to_string());
        self.asked += 1;
        self.asked
    }

    /// Read `at` landing: kept only when no read was asked after it, of any link.
    fn land(&mut self, at: u64, url: String, r: Result<Read, String>) -> bool {
        if self.asked != at {
            return false;
        }
        (self.reading, self.read) = (None, Some((url, r)));
        true
    }
}

/// Reads pull request `url` with gh, as the owner: one `gh pr view` (a GraphQL query) and one
/// `gh pr diff` (a REST call), each 1 of GitHub's 5,000 an hour (measured, 2026-11-11). gh's
/// first error line is why; the rest is how to sign in or fetch it some other way.
fn read(url: &str) -> Result<Read, String> {
    let dir = std::env::temp_dir();
    read_by(url, |args| board::run_first("gh", args, &dir))
}

/// `read`, with gh as `gh`. The view first: a push between the two leaves the commit read older
/// than the diff shown, which GitHub then refuses to merge; never the other way round.
fn read_by(
    url: &str,
    mut gh: impl FnMut(&[&str]) -> Result<String, String>,
) -> Result<Read, String> {
    let json = gh(&["pr", "view", url, "--json", pr::FIELDS])?;
    let pr: Pr = serde_json::from_str(&json).map_err(|e| format!("gh pr view: {e}"))?;
    // Without colour: forced colour gives a diff no file can be cut from.
    let (diff, mut diff_err) = match gh(&["pr", "diff", url, "--color=never"]) {
        Ok(d) => (d, None),
        Err(why) => (String::new(), Some(why)),
    };
    let files: Vec<File> = (pr::split(&diff).into_iter())
        .map(|(path, part)| {
            let (added, removed) = pr::counts(part);
            File {
                path,
                part: part.to_string(),
                added,
                removed,
            }
        })
        .collect();
    if files.is_empty() && pr.changed_files > 0 && diff_err.is_none() {
        let n = pr.changed_files;
        diff_err = Some(format!(
            "gh pr diff gave no file, and GitHub says it changes {n}"
        ));
    }
    let mut read = Read {
        pr,
        files,
        picked: 0,
        lines: Vec::new(),
        rows: Vec::new(),
        diff_err,
    };
    read.pick(0);
    Ok(read)
}

impl Desktop {
    /// The pull request the Changes tab is of: the selected ticket's, or the one its review is of.
    pub(crate) fn changes_url(&self) -> Option<String> {
        let all = pr::all_of(self.selected_item()?);
        (self.changes.pick.clone())
            .filter(|u| all.contains(u))
            .or_else(|| all.into_iter().next())
    }

    /// A pull request picked among the ticket's: the tab shows it, and Merge may act on it.
    fn pick_pr(&mut self, url: String, cx: &mut Context<Self>) {
        self.changes.pick = Some(url);
        self.sync_changes(cx);
        cx.notify();
    }

    /// The Changes tab's count: the pull request's files, once it is read.
    pub(crate) fn changes_count(&self) -> Option<usize> {
        let url = self.changes_url()?;
        let (read_url, read) = self.changes.read.as_ref()?;
        (*read_url == url).then(|| read.as_ref().ok().map(|r| r.pr.changed_files))?
    }

    /// Picks the Changes tab, in the chat block, and reads its pull request.
    pub(crate) fn show_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes_url().is_none() {
            return self.show("It has no pull request on GitHub".into(), true, cx);
        }
        // Its page or the task board would hide the tab.
        self.leave_page(cx);
        if self.task_board.is_some() {
            self.close_board(window, cx);
        }
        self.show_tab(Some(false), window, cx);
        self.changes.shown = true;
        self.wiki.shown = false;
        if let Some(url) = self.changes_url() {
            self.load_findings(&url, cx);
            self.load_qa(&url, cx);
        }
        // Read again each time it is picked: what Merge goes by is never older than that. One
        // already on its way (the selection just moved to it) is that read.
        if let Some(url) = self
            .changes_url()
            .filter(|u| self.changes.reading.as_ref() != Some(u))
        {
            self.read_changes(url, cx);
        }
        cx.notify();
    }

    /// Review, on a sidebar row, a Queue row or a board card: its ticket selected, on its Changes
    /// tab when its pull request is GitHub's.
    pub(crate) fn review_item(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.select(crate::Sel::Item(id), window, cx);
        if self.changes_url().is_some() {
            self.show_changes(window, cx);
        }
    }

    /// Reads the shown tab's pull request when it isn't the one read: the selection moved. A
    /// selection with none leaves the tab for the chat.
    pub(crate) fn sync_changes(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.changes_url() else {
            self.changes.shown = false;
            return;
        };
        let have = self.changes.read.as_ref().is_some_and(|(u, _)| *u == url);
        if self.changes.shown {
            self.load_findings(&url, cx);
            if self.changes.qa.as_ref().is_none_or(|(u, _)| *u != url) {
                self.load_qa(&url, cx);
            }
        }
        // An armed Post is of the pull request it was armed on.
        if self.changes.arm.as_ref().is_some_and(|(u, _)| *u != url) {
            self.changes.arm = None;
        }
        if self.changes.shown && !have && self.changes.reading.as_ref() != Some(&url) {
            self.read_changes(url, cx);
        }
    }

    /// `url`'s findings as kept now: a Review now run writes them when it ends.
    fn load_findings(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some(p) = findings::path(&self.cli.state, url) else {
            return;
        };
        let read = findings::read(&p);
        let unread = read.is_none();
        let now = Some((url.to_string(), read.unwrap_or_default()));
        if self.changes.findings != now || self.changes.unread != unread {
            (self.changes.findings, self.changes.unread) = (now, unread);
            cx.notify();
        }
    }

    /// The status of `url`'s fix round, while that round is one on its review's findings (#16).
    fn findings_round(&self, url: &str) -> Option<&str> {
        (self.item(&id_of(url).replacen("findings-", "fix-", 1)))
            .filter(|i| i.followup.as_deref() == Some("findings"))
            .map(|i| i.status.as_str())
    }

    /// The findings on screen, when they are `url`'s.
    fn findings_of(&self, url: &str) -> Option<&findings::Findings> {
        (self.changes.findings.as_ref())
            .filter(|(u, _)| u == url)
            .map(|(_, f)| f)
    }

    /// Changes `url`'s findings in the file as it is now (a Review now run may have written it
    /// since), then shows them; false when it could not be saved (said).
    fn edit_findings(
        &mut self,
        url: &str,
        edit: impl FnOnce(&mut findings::Findings),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(p) = findings::path(&self.cli.state, url) else {
            return false;
        };
        let Some(mut all) = findings::read(&p) else {
            let why = format!(
                "{} can't be read: not written over (it may hold your comments)",
                p.display()
            );
            self.show(why, true, cx);
            return false;
        };
        edit(&mut all);
        if let Err(e) = findings::write(&p, &all) {
            self.show(format!("Couldn't save the findings: {e}"), true, cx);
            return false;
        }
        (self.changes.findings, self.changes.unread) = (Some((url.to_string(), all)), false);
        cx.notify();
        true
    }

    /// A finding's new state ("sent", "posted", "dismissed"): it is found again by what it says.
    fn mark_finding(&mut self, url: &str, f: &Finding, state: &str, cx: &mut Context<Self>) {
        let same =
            |x: &Finding| x.path == f.path && x.line == f.line && x.text == f.text && x.by == f.by;
        self.edit_findings(
            url,
            |all| {
                all.findings
                    .iter_mut()
                    .filter(|x| same(x))
                    .for_each(|x| x.state = state.into())
            },
            cx,
        );
    }

    /// Your comment on a line, typed in the title bar's field: it waits there with Claude's, to send,
    /// post or dismiss.
    pub(crate) fn add_comment(
        &mut self,
        url: String,
        path: String,
        line: usize,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let head = (self.changes_pr(&url)).map_or_else(String::new, |p| p.head_ref_oid.clone());
        let f = Finding {
            path,
            line,
            text,
            by: "you".into(),
            state: "open".into(),
            head,
            ..Default::default()
        };
        self.edit_findings(&url, |all| all.findings.push(f), cx);
    }

    /// What this pull request's reviews should look at, typed in the title bar's field (#16): kept
    /// with its findings, where the next review's prompt reads it. Empty: none.
    pub(crate) fn set_focus(&mut self, url: String, text: String, cx: &mut Context<Self>) {
        let said = match text.is_empty() {
            true => "No focus: its next review goes by the project's rules alone",
            false => "Kept: this pull request's next review reads it (Review again starts one)",
        };
        // Said only once it is in the file: a file that can't be read or written said why.
        if self.edit_findings(&url, |all| all.focus = text, cx) {
            self.show(said.into(), false, cx);
        }
    }

    /// Under the pull request's line (#16): how its reviews go (the project's rules and chosen
    /// skills, with Edit on its Settings page; this pull request's focus), then each of Claude's
    /// findings with its priority and what became of it.
    fn review_strip(
        &self,
        url: &str,
        all: &findings::Findings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (repo, _) = pr::github(url).unwrap_or_default();
        let (rules, skills) = (self.autopilot.as_ref())
            .map(|s| crate::project_settings::review_of(s, repo))
            .unwrap_or_default();
        // Before Autopilot's first snapshot nothing is known: not "none".
        let none = |of: &'static str| match self.autopilot {
            Some(_) => of,
            None => "Not read yet",
        };
        let fixing = matches!(
            self.findings_round(url),
            Some("running" | "queued" | "paused")
        );
        let project = (self.settings_projects().into_iter())
            .map(|(w, _)| w)
            .find(|w| (self.project_web(w)).is_some_and(|(r, _)| r.eq_ignore_ascii_case(repo)));
        let edit = match project {
            Some(w) => button("changes-review-edit", "Edit", false, true).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.open_project_settings(w.clone(), window, cx)
                },
            )),
            // No project of this repository in the window: nothing to open.
            None => button("changes-review-edit", "Edit", false, false),
        };
        let ask = Entry::new(
            format!("Review focus · {}", pr::name(url).unwrap_or_default()),
            "Git",
            None,
            Cmd::Rename(Naming::Focus(url.to_string()), all.focus.clone()),
        );
        let focus = button(
            "changes-review-focus",
            if all.focus.is_empty() {
                "Set focus"
            } else {
                "Change focus"
            },
            false,
            true,
        )
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(ask.clone(), window, cx)),
        );
        let says = |label: &str, value: Option<String>, none: &str| {
            div()
                .flex()
                .gap(px(6.))
                .min_w_0()
                .text_size(px(11.))
                .child(
                    div()
                        .flex_none()
                        .text_color(c(DIM))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(if value.is_some() { FG } else { DIM }))
                        .child(value.unwrap_or_else(|| none.to_string())),
                )
        };
        let line = || div().flex().items_center().gap(px(10.)).min_w_0();
        let found: Vec<AnyElement> = (all.findings.iter())
            .filter(|f| f.is_review())
            .map(|f| {
                let done = f.state != "open";
                div()
                    .flex()
                    .gap(px(8.))
                    .min_w_0()
                    .text_size(px(11.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(20.))
                            .text_color(c(if done { DIM } else { LIME }))
                            .child(f.priority.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(if done { DIM } else { FG }))
                            .child(format!("{} · {}:{}", f.reviewer(), f.path, f.line)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(if done { DIM } else { BRIGHT }))
                            .child(findings::outcome(f, fixing)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(DIM))
                            .child(f.text.replace(['\n', '\t'], " ")),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .px(px(12.))
            .py(px(6.))
            .border_b_1()
            .border_color(c(LINE))
            .child(
                line()
                    .child(says("Review rules", rules, none("None of its own")))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(c(DIM))
                            .child("+ project processes from the base branch"),
                    )
                    .child(says("Skills", skills, none("None")))
                    .child(edit),
            )
            .child(
                line()
                    .child(says(
                        "This PR's focus",
                        (!all.focus.is_empty()).then(|| all.focus.replace('\n', " ")),
                        "None",
                    ))
                    .child(focus),
            )
            .when(!found.is_empty(), |d| {
                d.child(
                    div()
                        .id("changes-review-findings")
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .max_h(px(110.))
                        .overflow_y_scroll()
                        .children(found),
                )
            })
            .into_any_element()
    }

    /// Review now: a run that reads the pull request and gives its findings to this tab, posting
    /// nothing (`autopilot.sh findings`).
    fn review_now(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(name) = pr::name(&url) else {
            return;
        };
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot(&["findings".to_string(), name]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(said) => this.show(
                        format!("{}: its findings show here when it is done", said.trim()),
                        false,
                        cx,
                    ),
                    Err(e) => this.show(format!("Couldn't start a review: {e}"), true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Send to Claude to fix: the findings as one message to the run of the ticket whose pull request
    /// this is (the reply card's command), naming each place.
    // shortcut: a ticket whose session can't be resumed says why; start a fix round from it if that is wanted.
    fn send_findings(&mut self, url: String, list: Vec<Finding>, cx: &mut Context<Self>) {
        if !list.iter().all(findings::plain) {
            return self.show(
                "A finding holds hidden or reordering characters: not sent".into(),
                true,
                cx,
            );
        }
        let Some(item) = self.selected_item().filter(|i| i.kind == "ticket").cloned() else {
            return self.show(
                "Only your ticket's pull request has a run to send them to".into(),
                true,
                cx,
            );
        };
        if let Some(why) = model::reply_closed(&item) {
            return self.show(why.into(), true, cx);
        }
        if self.approval().is_some() {
            return self.show("Approve Autopilot's changes first".into(), true, cx);
        }
        if self.pending.busy(&item.id) || !self.pending.start(Action::Reply, Some(&item.id)) {
            return self.show(
                "Something is already on its way for this ticket: try again in a moment".into(),
                false,
                cx,
            );
        }
        let message = findings::fix_message(&list.iter().collect::<Vec<_>>());
        let (cli, id) = (self.cli.clone(), item.id.clone());
        cx.spawn(async move |this, cx| {
            let to = id.clone();
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot_with(&Action::Reply.argv(Some(&to)), &message) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending
                    .finish(Action::Reply, Some(&id), this.reads + 1);
                match r {
                    Ok(_) => {
                        for f in &list {
                            this.mark_finding(&url, f, "sent", cx);
                        }
                        let n = list.len();
                        this.show(
                            format!(
                                "Sent {n} finding{} to its run, once a slot is free",
                                if n == 1 { "" } else { "s" }
                            ),
                            false,
                            cx,
                        )
                    }
                    Err(e) => this.show(format!("Couldn't send them: {e}"), true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Post on the PR, asked once: a review comment as you, on the commit read, on its line (or its
    /// file when the line isn't in the diff any more).
    fn post_finding(&mut self, url: String, f: Finding, on_line: bool, cx: &mut Context<Self>) {
        if !findings::plain(&f) {
            let why = "This finding holds hidden or reordering characters: not posted";
            return self.show(why.into(), true, cx);
        }
        if self.changes.posting {
            return self.show(
                "A post is on its way: try again in a moment".into(),
                false,
                cx,
            );
        }
        let asked = Some((url.clone(), f.clone()));
        if self.changes.arm != asked {
            self.changes.arm = asked;
            let says = "Click Post on the PR again to post it as you";
            return self.show(says.into(), false, cx);
        }
        (self.changes.arm, self.changes.posting) = (None, true);
        let head = self
            .changes_pr(&url)
            .map(|p| p.head_ref_oid.clone())
            .unwrap_or_default();
        let Some(args) = findings::comment_args(&url, &head, &f, on_line) else {
            return self.show(
                "Not posted: its head commit wasn't read: Refresh".into(),
                true,
                cx,
            );
        };
        let name = pr::name(&url).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    board::run_first("gh", &args, &std::env::temp_dir())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.changes.posting = false;
                match r {
                    Ok(_) => {
                        this.mark_finding(&url, &f, "posted", cx);
                        this.show(format!("Posted on {name} as you"), false, cx)
                    }
                    Err(e) => this.show(format!("Not posted: {e}"), true, cx),
                }
            });
        })
        .detach();
    }

    /// The bar's findings: how many are open, Review now (again), and Send all to Claude.
    fn findings_bar(
        &self,
        url: &str,
        open: &[Finding],
        mine: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = format!("findings-{}", url.rsplit('/').next().unwrap_or_default());
        // Its review run as it stands (one that failed or is held is said, not passed over), and
        // the fix round on its findings.
        let review = self.item(&id_of(url)).map(|i| i.status.as_str());
        let fix = self.findings_round(url);
        let running = matches!(review, Some("running" | "queued" | "paused"));
        let none = findings::Findings::default();
        let kept = self.findings_of(url).unwrap_or(&none);
        let reviewed = !kept.at.is_empty();
        let n = open.len();
        let count = match self.changes.unread {
            true => "Its findings file can't be read".to_string(),
            false => findings::state(kept, review, fix),
        };
        let u = url.to_string();
        let review = match running {
            true => button(
                SharedString::from(format!("{id}-review")),
                "Reviewing…",
                false,
                false,
            ),
            false => button(
                SharedString::from(format!("{id}-review")),
                if reviewed {
                    "Review again"
                } else {
                    "Review now"
                },
                false,
                true,
            )
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.review_now(u.clone(), cx)),
            ),
        };
        let (u, all) = (url.to_string(), open.to_vec());
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().text_size(px(11.)).text_color(c(DIM)).child(count))
            .child(review)
            .when(mine && n > 1, |d| {
                d.child(
                    button(
                        SharedString::from(format!("{id}-send")),
                        "Send all to Claude",
                        false,
                        true,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.send_findings(u.clone(), all.clone(), cx)
                        },
                    )),
                )
            })
            .into_any_element()
    }

    /// A finding as a card under its line: who said it, what, and what to do with it.
    fn finding_card(
        &self,
        url: &str,
        f: &Finding,
        on_line: bool,
        mine: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = |id: &str| {
            SharedString::from(format!(
                "finding-{id}-{}-{}-{}",
                f.path,
                f.line,
                f.text.len()
            ))
        };
        let act =
            |label: &'static str, primary: bool, id: &str| button(card(id), label, primary, true);
        let (u, f1, f2, f3) = (url.to_string(), f.clone(), f.clone(), f.clone());
        let armed = self
            .changes
            .arm
            .as_ref()
            .is_some_and(|(u, a)| u == url && a == f);
        div()
            .mx(px(12.))
            .my(px(6.))
            .ml(px(36.))
            .max_w(px(560.))
            .p(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(c(if f.by == "you" { BLUE } else { LIME }))
            .bg(c(SEL))
            .flex()
            .flex_col()
            .gap(px(6.))
            .whitespace_normal()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(if f.by == "you" { BLUE } else { LIME }))
                    .child(match (f.by.as_str(), on_line) {
                        ("you", true) => "Your comment".to_string(),
                        ("you", false) => {
                            format!("Your comment on line {}, not in the diff any more", f.line)
                        }
                        (_, true) => f.reviewer().to_string(),
                        _ => format!(
                            "{} of line {}, not in the diff any more",
                            f.reviewer(),
                            f.line
                        ),
                    }),
            )
            .child(div().text_color(c(BRIGHT)).child(f.text.clone()))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .when(mine, |d| {
                        let u = u.clone();
                        d.child(
                            act("Send to Claude to fix", true, "send").on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.send_findings(u.clone(), vec![f1.clone()], cx)
                                },
                            )),
                        )
                    })
                    .child({
                        let u = u.clone();
                        act(
                            if armed {
                                "Post it as you"
                            } else {
                                "Post on the PR"
                            },
                            armed,
                            "post",
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.post_finding(u.clone(), f2.clone(), on_line, cx)
                            },
                        ))
                    })
                    .child(act("Dismiss", false, "dismiss").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.mark_finding(&u, &f3, "dismissed", cx)
                        },
                    ))),
            )
            .into_any_element()
    }

    /// Reads `url` again off the UI thread; what comes for a link no longer asked for is dropped.
    fn read_changes(&mut self, url: String, cx: &mut Context<Self>) {
        let at = self.changes.ask(&url);
        cx.spawn(async move |this, cx| {
            let asked = url.clone();
            let r = (cx.background_executor())
                .spawn(async move { read(&asked) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.changes.land(at, url, r) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn pick_change(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some((_, Ok(read))) = self.changes.read.as_mut() {
            read.pick(i);
        }
        cx.notify();
    }

    /// The pull request read, when it is `url`'s: what Merge and its ⌘K row go by.
    fn changes_read(&self, url: &str) -> Option<&Read> {
        let (read_url, read) = self.changes.read.as_ref()?;
        read.as_ref().ok().filter(|_| read_url == url)
    }

    /// What GitHub said of `url` when it was read: what a write goes by (`pr::read_of`).
    pub(crate) fn changes_pr(&self, url: &str) -> Option<&Pr> {
        self.changes_read(url).map(|r| &r.pr)
    }

    /// One of the tab's writes to GitHub, off the UI thread, one at a time; the pull request is
    /// read again after it, whatever it said.
    fn changes_do(
        &mut self,
        url: String,
        typed: Option<String>,
        run: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.changes.busy, true) {
            self.changes.posted(&url, typed, false);
            return self.show(
                "Still on the last one: try again in a moment".into(),
                true,
                cx,
            );
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { run(&std::env::temp_dir()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.changes.busy = false;
                this.changes.posted(&url, typed, r.is_ok());
                match r {
                    Ok(done) => this.show(done, false, cx),
                    Err(why) => this.show(why, true, cx),
                }
                // Not when the selection moved on: that would drop the read of the one on screen.
                if this.changes_url().as_ref() == Some(&url) {
                    this.read_changes(url, cx);
                }
                // Autopilot's own view of it (merged, closed) follows at its next read.
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Posts a review as the owner: Approve of the commit `head` (the one shown when it was
    /// asked), or Request changes with what should change, on the commit read.
    pub(crate) fn pr_review(
        &mut self,
        url: String,
        head: Option<String>,
        changes: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let number = pr::name(&url).unwrap_or_else(|| url.clone());
        let read = self.changes_pr(&url);
        let head =
            head.unwrap_or_else(|| read.map_or_else(String::new, |p| p.head_ref_oid.clone()));
        let shown = self.changes_url();
        let args = match pr::review_args(shown.as_deref(), &url, read, &head, changes.as_deref()) {
            Ok(args) => args,
            Err(why) => {
                self.changes.posted(&url, changes, false);
                return self.show(why, true, cx);
            }
        };
        let done = match &changes {
            None => format!("Approved {number}"),
            Some(text) => format!("Asked for changes on {number}: {text}"),
        };
        let run = move |dir: &Path| {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            board::run_first("gh", &args, dir).map(|_| done)
        };
        self.changes_do(url, changes, run, cx);
    }

    /// Merge, asked once in ⌘K: of the commit `head` shown when it was asked, after the shared
    /// check reads it and its base branch's tip again (`pr::merge_fresh`, #71): a push since, a
    /// state that can't merge or a fork behind its base is refused; behind its base, the merge
    /// waits and a sync of its branch starts (`autopilot.sh sync`), and merging it after is a new click.
    pub(crate) fn pr_merge(&mut self, url: String, head: String, cx: &mut Context<Self>) {
        if self.changes_url().as_deref() != Some(&url)
            || pr::read_of(self.changes_pr(&url), &head).is_err()
        {
            return self.show(
                "Not merged: review the current pull request first".into(),
                true,
                cx,
            );
        }
        if let Some(why) = self.merge_wait(&url, &head) {
            return self.show(format!("Not merged: {why}"), true, cx);
        }
        let folder = self.qa_folder(&url);
        let cli = self.cli.clone();
        let asked = url.clone();
        let run = move |dir: &Path| {
            let sync = |name: &str| cli.autopilot(&["sync".to_string(), name.to_string()]);
            let qa = |oid: &str| {
                crate::qa::merge_check(folder.as_deref().map(Path::new), &asked, &cli.state, oid)
            };
            pr::merge_fresh(&asked, Some(&head), dir, qa, sync).map(|(_, said)| said)
        };
        self.changes_do(url, None, run, cx);
    }

    /// ⌘K's rows for the selected ticket's pull request (its menu's too): the tab's own buttons,
    /// under the same names. Merge only once the pull request is read and can be merged, or synced (#71).
    pub(crate) fn changes_entries(&self) -> Vec<Entry> {
        let Some(url) = self.changes_url() else {
            return Vec::new();
        };
        let Some(n) = pr::name(&url) else {
            return Vec::new();
        };
        let row = |name: String, cmd: Cmd| Entry::new(name, "Git", None, cmd);
        let mut e = vec![row(format!("Open changes · {n}"), Cmd::Changes)];
        let Some(read) = self.changes_pr(&url) else {
            return e;
        };
        // Each with the commit on screen: a read of a commit pushed since is another row, so one
        // asked before it runs nothing.
        let head = read.head_ref_oid.clone();
        // Only on someone else's, read and open: GitHub refuses a review from its author.
        if read.state == "OPEN" && self.selected_item().is_some_and(pr::reviewable) {
            e.push(row(
                format!("Approve pull request {n}"),
                Cmd::PrApprove(url.clone(), head.clone()),
            ));
            e.push(row(
                format!("Request changes on {n}"),
                Cmd::Rename(Naming::Changes(url.clone()), self.changes.draft_for(&url)),
            ));
        }
        if (pr::blocked(read).is_none() || pr::syncable(read))
            && self.merge_wait(&url, &head).is_none()
        {
            e.push(row(
                format!("Merge pull request {n}"),
                Cmd::PrMerge(url, head),
            ));
        }
        e
    }

    /// A button of the tab's bar: it runs as a click on its ⌘K row does (`menu::pick`), so Merge
    /// is asked there first and Request changes opens its field. Off without its row, and while
    /// another is on its way.
    fn changes_button(
        &self,
        id: &'static str,
        label: &str,
        primary: bool,
        row: Option<Entry>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let Some(row) = row.filter(|_| !self.changes.busy) else {
            return button(id, label, false, false);
        };
        button(id, label, primary, true).on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(row.clone(), window, cx)),
        )
    }

    /// The tab: the pull request's title and line, its files beside the picked one's diff, and
    /// its buttons.
    pub(crate) fn changes_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let says = |t: &str| empty(t).into_any_element();
        let Some(url) = self.changes_url() else {
            return says("This has no pull request on GitHub");
        };
        let refresh = button("changes-refresh", "Refresh", false, true).on_click(cx.listener({
            let url = url.clone();
            move |this, _: &ClickEvent, _, cx| {
                this.read_changes(url.clone(), cx);
                this.load_qa(&url, cx);
            }
        }));
        let prs = self.selected_item().map(pr::all_of).unwrap_or_default();
        let tabs = (prs.len() > 1).then(|| {
            crate::qa::pr_tabs(&prs, &url, cx, |this: &mut Self, u, cx| this.pick_pr(u, cx))
        });
        let result = self
            .changes
            .read
            .as_ref()
            .filter(|(u, _)| *u == url)
            .map(|(_, r)| r);
        let (panel, read, refresh) = match changes_panel::<_, _, Box<Div>>(tabs, result, refresh) {
            Ok(ready) => ready,
            Err(placeholder) => return (*placeholder).into_any_element(),
        };
        let blocked = pr::blocked(&read.pr);
        let head = read.pr.head_ref_oid.clone();
        let wait = if pr::syncable(&read.pr) {
            self.merge_wait(&url, &head).or_else(|| {
                blocked
                    .as_ref()
                    .map(|why| format!("{why}: Merge syncs it first"))
            })
        } else {
            blocked.clone().or_else(|| self.merge_wait(&url, &head))
        };
        // What its ticket's work cost, as This run says it (`ticket_spec.rs`).
        let spent = self.spec_ticket().and_then(|t| self.ticket_cost(t));
        let reading = self.changes.reading.is_some();
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .border_b_1()
            .border_color(c(LINE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().truncate().text_color(c(BRIGHT)).child(format!(
                        "{} {}",
                        pr::name(&url).unwrap_or_default(),
                        read.pr.title
                    )))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(c(if blocked.is_some() { DIM } else { FG }))
                            .child(match spent {
                                Some(cost) => format!("{} · {cost}", pr::says(&read.pr)),
                                None => pr::says(&read.pr),
                            }),
                    ),
            )
            .child(refresh.when(reading, |d| d.opacity(0.4)));
        // The picked file's findings: above its diff when their line isn't in it, else under that line.
        let none = findings::Findings::default();
        let all = self.findings_of(&url).unwrap_or(&none);
        let picked = read.files.get(read.picked).map_or("", |f| f.path.as_str());
        let (above, under) = findings::placed(all, picked, &read.rows, &read.pr.head_ref_oid);
        let mine = self.selected_item().is_some_and(|i| i.kind == "ticket");
        let mut rows_and_cards: Vec<AnyElement> = (above.iter())
            .map(|&i| self.finding_card(&url, &all.findings[i], false, mine, cx))
            .collect();
        for (n, (kind, line)) in read.lines.iter().enumerate() {
            let color = match kind {
                Kind::Added => LIME,
                Kind::Removed => RED,
                Kind::Hunk => BLUE,
                Kind::Plain => FG,
            };
            let row = div()
                .id(SharedString::from(format!("changes-row-{n}")))
                .min_h(px(16.))
                .px(px(10.))
                .whitespace_nowrap()
                .text_color(c(color))
                .child(line.clone());
            // A line on the new side takes your comment: a click opens its field.
            let row = match read.rows.get(n).copied().flatten() {
                Some(at) => {
                    let ask = Entry::new(
                        format!("Comment on {picked}:{at}"),
                        "Git",
                        None,
                        Cmd::Rename(
                            Naming::Comment(url.clone(), picked.to_string(), at),
                            String::new(),
                        ),
                    );
                    row.cursor_pointer()
                        .hover(|d| d.bg(c(HOVER)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.pick(ask.clone(), window, cx)
                        }))
                }
                None => row,
            };
            rows_and_cards.push(row.into_any_element());
            for &i in under.get(&n).into_iter().flatten() {
                rows_and_cards.push(self.finding_card(&url, &all.findings[i], true, mine, cx));
            }
        }
        let open_findings: Vec<Finding> = all.open().map(|(_, f)| f.clone()).collect();
        let per_file = |path: &str| open_findings.iter().filter(|f| f.path == path).count();
        let list = div()
            .id("changes-files")
            .flex_none()
            .w(px(260.))
            .overflow_y_scroll()
            .py(px(4.))
            .border_r_1()
            .border_color(c(LINE))
            .children(read.files.iter().enumerate().map(|(i, f)| {
                let on = i == read.picked;
                // The name first: a long folder is what gets cut.
                let (dir, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
                div()
                    .id(SharedString::from(format!("changes-file-{i}")))
                    .flex()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(3.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(c(SEL)))
                    .when(!on, |d| d.hover(|d| d.bg(c(HOVER))))
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(if on { BRIGHT } else { FG }))
                            .child(name.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(c(DIM))
                            .child(dir.to_string()),
                    )
                    .when(per_file(&f.path) > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_color(c(BLUE))
                                .child(format!("● {}", per_file(&f.path))),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(LIME))
                            .child(format!("+{}", f.added)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(RED))
                            .child(format!("−{}", f.removed)),
                    )
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_change(i, cx)),
                    )
            }));
        // In the terminal's font, each line on one row: a long one scrolls sideways.
        let diff = div()
            .id("changes-diff")
            .flex_1()
            .min_w_0()
            .overflow_scroll()
            // Lines as wide as they are, not the pane: else the sideways scroll range is zero.
            .flex()
            .flex_col()
            .items_start()
            .py(px(4.))
            .font_family(self.font.clone())
            .text_size(px(11.5))
            .children(rows_and_cards);
        let body = match (&read.diff_err, read.files.is_empty()) {
            (Some(why), _) => div()
                .flex_1()
                .p(px(12.))
                .text_color(c(RED))
                .child(format!("Its diff couldn't be read: {why}"))
                .into_any_element(),
            (None, true) => says("It changes no file"),
            (None, false) => div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(list)
                .child(diff)
                .into_any_element(),
        };
        let rows = self.changes_entries();
        let row = |want: fn(&Cmd) -> bool| rows.iter().find(|e| want(&e.cmd)).cloned();
        let open = button("changes-open", "Open on GitHub", false, true).on_click(cx.listener({
            let url = url.clone();
            move |this, _: &ClickEvent, _, cx| this.open_web(&url, cx)
        }));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(6.))
            .border_t_1()
            .border_color(c(LINE))
            .child(open)
            .child(self.findings_bar(&url, &open_findings, mine, cx))
            .child(div().flex_1())
            // Why Merge is off, beside it.
            .children(wait.map(|why| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(why)
            }))
            .child(self.changes_button(
                "changes-request",
                "Request changes",
                false,
                row(|c| matches!(c, Cmd::Rename(Naming::Changes(_), _))),
                cx,
            ))
            .child(self.changes_button(
                "changes-approve",
                "Approve",
                false,
                row(|c| matches!(c, Cmd::PrApprove(..))),
                cx,
            ))
            .child(self.changes_button(
                "changes-merge",
                "Merge",
                true,
                row(|c| matches!(c, Cmd::PrMerge(..))),
                cx,
            ));
        panel
            .child(top)
            .child(self.review_strip(&url, all, cx))
            .child(self.qa_strip(&url, &head, cx))
            .child(body)
            .child(bar)
            .into_any_element()
    }
}

/// Keep navigation above the selected PR even while it loads or after a failed read.
/// The desktop boxes the placeholder while the QA picker returns it directly.
pub(crate) fn changes_panel<T, R: IntoElement, E: From<Div>>(
    tabs: Option<Div>,
    result: Option<&Result<T, String>>,
    refresh: R,
) -> Result<(Div, &T, R), E> {
    let panel = div().flex().flex_col().flex_1().min_h_0().children(tabs);
    match result {
        Some(Ok(read)) => Ok((panel, read, refresh)),
        Some(Err(why)) => Err(E::from(
            panel.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(8.))
                    .p(px(12.))
                    .child(div().text_color(c(RED)).child(why.clone()))
                    .child(refresh),
            ),
        )),
        None => Err(E::from(panel.child(empty("Reading the pull request…")))),
    }
}

/// The Review now item of the pull request at `url`, as `autopilot.sh findings` names it.
fn id_of(url: &str) -> String {
    let (repo, n) = pr::github(url).unwrap_or_default();
    let repo: String = (repo.chars())
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("findings-{repo}-{n}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_now_item_is_named_as_autopilot_sh_names_it() {
        assert_eq!(
            id_of("https://github.com/acme/web.app/pull/7"),
            "findings-acme-web.app-7"
        );
        assert_eq!(
            id_of("https://github.com/a/b/pull/12/files"),
            "findings-a-b-12"
        );
    }

    #[test]
    fn a_request_for_changes_keeps_what_was_typed_until_it_is_posted() {
        let (pull, other) = (
            "https://github.com/a/b/pull/7",
            "https://github.com/a/b/pull/8",
        );
        let mut c = Changes::default();
        c.posted(pull, Some("rename it".into()), false);
        assert_eq!(c.draft_for(pull), "rename it", "its field starts from it");
        assert_eq!(
            c.draft_for(other),
            "",
            "another pull request's starts empty"
        );
        c.posted(pull, None, true);
        assert_eq!(
            c.draft_for(pull),
            "rename it",
            "an Approve or a Merge leaves it"
        );
        c.posted(other, Some("x".into()), true);
        assert_eq!(c.draft_for(pull), "rename it", "another's post leaves it");
        c.posted(pull, Some("rename it".into()), true);
        assert_eq!(c.draft_for(pull), "", "posted");
        // Closed unposted (Esc, ⌘K, a click outside): kept; emptied first, forgotten.
        c.keep(pull, "half a review");
        assert_eq!(c.draft_for(pull), "half a review");
        c.keep(pull, "  ");
        assert_eq!(c.draft_for(pull), "");
    }

    #[test]
    fn only_the_read_asked_last_lands() {
        let pull = "https://github.com/a/b/pull/7";
        let mut c = Changes::default();
        let first = c.ask(pull);
        let second = c.ask(pull);
        // The same link asked twice (Refresh, a write's re-read): the older read is still dropped.
        assert!(!c.land(first, pull.into(), Err("old".into())));
        assert!(c.read.is_none() && c.reading.as_deref() == Some(pull));
        assert!(c.land(second, pull.into(), Err("new".into())));
        assert!(matches!(&c.read, Some((_, Err(why))) if why == "new"));
        assert!(c.reading.is_none());
    }

    const VIEW: &str = r#"{"title":"T","url":"https://github.com/a/b/pull/7","number":7,"state":"OPEN",
        "changedFiles":1,"headRefOid":"abc"}"#;
    const DIFF: &str = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n";

    /// `read_by` with gh answering `view` and `diff`, and the calls it got.
    fn read_with(
        view: Result<&str, &str>,
        diff: Result<&str, &str>,
    ) -> (Result<Read, String>, Vec<String>) {
        let mut calls = Vec::new();
        let r = read_by("https://github.com/a/b/pull/7", |args| {
            calls.push(args.join(" "));
            let r = if args[1] == "view" { view } else { diff };
            r.map(str::to_string).map_err(str::to_string)
        });
        (r, calls)
    }

    #[test]
    fn a_pull_request_is_read_view_first_and_kept_when_its_diff_is_refused() {
        let (r, calls) = read_with(Ok(VIEW), Ok(DIFF));
        let read = r.unwrap();
        assert_eq!(
            calls,
            [
                format!(
                    "pr view https://github.com/a/b/pull/7 --json {}",
                    pr::FIELDS
                ),
                "pr diff https://github.com/a/b/pull/7 --color=never".to_string(),
            ],
            "the commit Merge goes by is read before the diff shown, never after"
        );
        assert_eq!(
            (read.files.len(), read.pr.head_ref_oid.as_str()),
            (1, "abc")
        );
        assert!(read.diff_err.is_none());
        // Refused (over 300 files): what gh pr view read stays, with why.
        let (r, _) = read_with(Ok(VIEW), Err("too many files"));
        let read = r.unwrap();
        assert_eq!(read.pr.title, "T");
        assert_eq!(read.diff_err.as_deref(), Some("too many files"));
        // No file where GitHub says one changed: said, not an empty tab.
        let (r, _) = read_with(Ok(VIEW), Ok(""));
        assert!(
            r.unwrap()
                .diff_err
                .unwrap()
                .contains("GitHub says it changes 1")
        );
        let (r, calls) = read_with(Err("not signed in"), Ok(DIFF));
        assert_eq!(r.err().as_deref(), Some("not signed in"));
        assert_eq!(calls.len(), 1, "no diff without the view");
    }
}

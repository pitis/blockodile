//! The title bar's session chips on screen (`branch.rs` reads git and gh): the selected session's
//! Project, Workspace (its folder), Branch, Remote and PR, each one click from its next step, and
//! ⌘K's rows for the same.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, ClickEvent, Context, Div, InteractiveElement, ParentElement, SharedString,
    Stateful, StatefulInteractiveElement, Styled, div, px, rgba, svg,
};

use crate::board;
use crate::branch::{self, Checks, Git, Pr, Remote, Step};
use crate::dock::Tip;
use crate::herdr::Pane;
use crate::model::{self, Item};
use crate::{AMBER, BLUE, BRIGHT, Cmd, DIM, Desktop, FG, HOVER, LIME, RED, c};

/// How often git is read again for the selected session, and gh asked again for its PR.
const GIT_EVERY: Duration = Duration::from_secs(5);
const PR_EVERY: Duration = Duration::from_secs(60);
/// A running step's chip.
const BUSY: &str = "Running: what it did shows in the footer";

/// A title bar column (ThinkRail's): its name small and dim over its value.
fn chip(id: &'static str, name: &str, value: Div, tip: String) -> Stateful<Div> {
    let tip = SharedString::from(tip);
    div()
        .id(id)
        .flex()
        .flex_col()
        .min_w_0()
        .max_w(px(240.))
        // Squeezed, a column shows less, it doesn't wrap out of the bar.
        .overflow_hidden()
        .whitespace_nowrap()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .hover(|d| d.bg(c(HOVER)))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
        .child(
            div()
                .text_size(px(10.5))
                .text_color(c(DIM))
                .child(name.to_string()),
        )
        .child(value)
}

/// A column's value: its icon, if any, then its text, in one colour.
fn value(icon: Option<&'static str>, text: String, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .min_w_0()
        .text_color(c(color))
        .children(icon.map(|i| svg().path(i).size(px(13.)).flex_none().text_color(c(color))))
        .child(div().min_w_0().truncate().child(text))
}

/// The PR's value: a found one is a pill tinted its colour (ThinkRail's green "PR #89 ✓").
fn pr_value(pr: &Pr) -> Div {
    let color = pr_color(pr);
    match pr {
        Pr::Found(_) => value(None, format!("PR {}", branch::pr_label(pr)), color)
            .px(px(7.))
            .rounded(px(9.))
            .bg(rgba(color << 8 | 0x24)),
        _ => value(
            Some("icons/git-pull-request.svg"),
            branch::pr_label(pr),
            color,
        ),
    }
}

fn remote_color(r: &Remote) -> u32 {
    match r {
        Remote::Ab(0, 0) => FG,
        Remote::Gone | Remote::Ab(1.., 1..) => RED,
        _ => AMBER,
    }
}

fn remote_tip(g: &Git) -> String {
    let next = match branch::remote_step(g) {
        Ok(Step::Publish) => "click publishes it: git push -u origin HEAD".into(),
        Ok(s) => format!("click: {}", s.name().to_lowercase()),
        Err(why) => why.to_string(),
    };
    match g.remote {
        Remote::Ab(a, b) => format!("{a} ahead, {b} behind its upstream, as last fetched · {next}"),
        _ => next,
    }
}

fn pr_color(pr: &Pr) -> u32 {
    match pr {
        Pr::Found(f) if f.state == "merged" => BLUE,
        Pr::Found(f) if f.state != "open" => FG,
        Pr::Found(f) => match f.checks {
            Checks::Failed(_) => RED,
            Checks::Pending => AMBER,
            Checks::Passed => LIME,
            Checks::None => FG,
        },
        Pr::None => AMBER,
        Pr::Unknown(_) => DIM,
    }
}

fn pr_tip(pr: &Pr, branch: &str) -> String {
    match (pr, branch::pr_step(pr)) {
        (Pr::Unknown(why), _) => format!("{why} · click asks gh again"),
        (Pr::None, _) => {
            format!("No PR for {branch} · click pushes it and opens one (gh pr create --fill)")
        }
        (Pr::Found(f), Some(Step::OpenPr(url))) if url != f.url => {
            format!("{} · click opens its checks", f.url)
        }
        (Pr::Found(f), _) => format!("{} · click opens it", f.url),
    }
}

impl Desktop {
    /// The selected session's folder: its terminal's (a worktree's, after a `cd`), else its
    /// project's.
    pub(crate) fn session_dir(&self) -> Option<String> {
        // A ticket's chips are its record's (`item_chips`): no git or gh is read for its run's tab,
        // and ⌘K offers no push or pull in Autopilot's workspace.
        if self.selected_item().is_some() {
            return None;
        }
        let pane = self.shown_pane()?;
        (pane.cwd.clone()).or_else(|| self.projects.folder(&pane.workspace_id).map(String::from))
    }

    fn shown_pane(&self) -> Option<&Pane> {
        let p = self.session_pane()?;
        self.herdr.panes.iter().find(|x| x.pane_id == p)
    }

    /// The chips' git and gh, as read for the session shown now.
    fn branch_shown(&self) -> Option<&branch::Shown> {
        let dir = self.session_dir()?;
        self.branch.as_ref().filter(|s| s.dir == dir)
    }

    /// Reads the selected session's branch again, off the UI thread: when the session changes,
    /// after a step (`force`, gh too), and every 5 s; then `sync_pr`. A result for a session no
    /// longer shown is dropped; a forced read asked while one runs follows it.
    pub(crate) fn sync_branch(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(dir) = self.session_dir() else {
            if self.branch.take().is_some() {
                cx.notify();
            }
            return;
        };
        if self.branch_reading {
            self.branch_again |= force;
            return;
        }
        let same = self.branch.as_ref().filter(|s| s.dir == dir);
        if same.is_some_and(|s| s.git_at.elapsed() < GIT_EVERY) && !force {
            return;
        }
        self.branch_reading = true;
        let folder = dir.clone();
        cx.spawn(async move |this, cx| {
            let git = (cx.background_executor())
                .spawn(async move { branch::read_git(Path::new(&folder)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.branch_reading = false;
                let again = std::mem::take(&mut this.branch_again);
                if this.session_dir().as_ref() != Some(&dir) {
                    return this.sync_branch(true, cx);
                }
                let old = this.branch.take().filter(|s| s.dir == dir);
                let (pr, pr_at) = old.map_or((None, None), |s| (s.pr, s.pr_at));
                this.branch = Some(branch::Shown {
                    dir,
                    git,
                    pr,
                    git_at: Instant::now(),
                    pr_at,
                });
                match again {
                    true => this.sync_branch(true, cx),
                    false => this.sync_pr(force, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks gh for the shown branch's PR, in a job of its own (the network mustn't hold git's
    /// chips): when the branch changes, each minute, and when forced; a forced ask while one runs
    /// reads everything again after it.
    fn sync_pr(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(s) = self.branch_shown() else {
            return;
        };
        let wants = s.git.as_ref().ok().filter(|g| !g.default);
        let Some(b) = wants.and_then(|g| g.branch.clone()) else {
            return;
        };
        if self.pr_reading {
            self.branch_again |= force;
            return;
        }
        let same = s.pr.as_ref().is_some_and(|(at, _)| *at == b);
        if same && s.pr_at.is_some_and(|at| at.elapsed() < PR_EVERY) && !force {
            return;
        }
        let dir = s.dir.clone();
        let folder = dir.clone();
        self.pr_reading = true;
        cx.spawn(async move |this, cx| {
            let pr = (cx.background_executor())
                .spawn(async move { branch::read_pr(Path::new(&folder)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pr_reading = false;
                if let Some(s) = this.branch.as_mut().filter(|s| s.dir == dir) {
                    (s.pr, s.pr_at) = (Some((b, pr)), Some(Instant::now()));
                }
                if std::mem::take(&mut this.branch_again) {
                    this.sync_branch(true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A chip's step (or ⌘K's) on the selected session's branch, one at a time; then git and gh
    /// are read again.
    pub(crate) fn git_step(&mut self, step: Step, cx: &mut Context<Self>) {
        if let Step::OpenPr(url) = &step {
            return cx.open_url(url);
        }
        if let Some((_, busy)) = &self.branch_busy {
            return self.show(format!("{} Wait for it first", busy.doing()), true, cx);
        }
        let shown = self.branch_shown();
        let name = shown.and_then(|s| s.git.as_ref().ok()?.branch.clone());
        let (Some(s), Some(name)) = (shown, name) else {
            return self.show("No branch to do it on".into(), true, cx);
        };
        let dir = s.dir.clone();
        // A board task's PR goes onto the branch it was cut from, as the board's Open PR.
        let panes: Vec<&Pane> = self.herdr.panes.iter().collect();
        let pane = self.session_pane();
        let task =
            (self.tasks.tasks.iter()).find(|t| t.live(&panes).map(|p| &p.pane_id) == pane.as_ref());
        let (id, base) = task.map_or((None, None), |t| (Some(t.id.clone()), t.base.clone()));
        self.branch_busy = Some((dir.clone(), step.clone()));
        cx.notify();
        let made = step == Step::CreatePr;
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(
                    async move { branch::run_step(Path::new(&dir), &step, &name, base.as_deref()) },
                )
                .await;
            let _ = this.update(cx, |this, cx| {
                this.branch_busy = None;
                match r {
                    // Its task keeps it, as the board's Open PR does (Merge needs it).
                    Ok(url) if made => {
                        let set = |t: &mut board::Tasks| {
                            let t = t.tasks.iter_mut().find(|t| Some(&t.id) == id.as_ref());
                            t.into_iter().for_each(|t| t.pr = Some(url.clone()));
                        };
                        if id.is_none() || this.change_tasks(set, cx) {
                            this.show(format!("PR: {url}"), false, cx);
                        }
                    }
                    Ok(said) => this.show(said, false, cx),
                    Err(e) => this.show(e, true, cx),
                }
                this.sync_branch(true, cx);
            });
        })
        .detach();
    }

    /// The selected session's Project, Workspace, Branch, Remote and PR (ThinkRail's title bar).
    pub(crate) fn session_chips(&self, cx: &mut Context<Self>) -> Div {
        if let Some(item) = self.selected_item() {
            return self.item_chips(item, cx);
        }
        let mut row = div().flex().items_center().gap(px(6.)).min_w_0();
        let Some(pane) = self.shown_pane() else {
            return row;
        };
        let ws = (self.herdr.workspaces.iter()).find(|w| w.workspace_id == pane.workspace_id);
        let folder =
            (self.projects.folder(&pane.workspace_id).map(String::from)).or(pane.cwd.clone());
        if let (Some(ws), Some(folder)) = (ws, folder) {
            let tip = format!("{folder} · click shows it in Finder");
            row = row.child(
                chip(
                    "chip-project",
                    "Project",
                    value(None, ws.label.clone(), BRIGHT),
                    tip,
                )
                .cursor_pointer()
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(folder.clone(), cx)),
                ),
            );
        }
        let Some(s) = self.branch_shown() else {
            return row;
        };
        let dir = s.dir.clone();
        let name = Path::new(&dir).file_name();
        let name = name.map_or(dir.clone(), |n| n.to_string_lossy().into_owned());
        let tip = format!("Its folder, {dir} · click copies the path");
        row = row.child(
            chip(
                "chip-workspace",
                "Workspace",
                value(None, name, BRIGHT),
                tip,
            )
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.copy_path(dir.clone(), cx)),
            ),
        );
        let branch_icon = Some("icons/git-branch.svg");
        let g = match &s.git {
            Ok(g) => g,
            Err(why) => {
                let tip = format!("{why} · git is read again every 5 s");
                let v = value(branch_icon, "No git".into(), DIM);
                return row.child(chip("chip-branch", "Branch", v, tip));
            }
        };
        let Some(b) = g.branch.clone() else {
            let tip = "Detached: no branch to push, pull or open a PR from".to_string();
            let v = value(branch_icon, "Detached".into(), DIM);
            return row.child(chip("chip-branch", "Branch", v, tip));
        };
        let busy = (self.branch_busy.as_ref())
            .filter(|(at, _)| *at == s.dir)
            .map(|(_, step)| step);
        let copy = b.clone();
        row = row.child(
            chip(
                "chip-branch",
                "Branch",
                value(branch_icon, b.clone(), BRIGHT),
                "Click copies the branch name".into(),
            )
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.copy_path(copy.clone(), cx)),
            ),
        );
        let remote = match busy.filter(|s| **s != Step::CreatePr) {
            Some(s) => chip(
                "chip-remote",
                "Remote",
                value(None, s.doing().into(), DIM),
                BUSY.into(),
            ),
            None => {
                let next = branch::remote_step(g);
                let synced = g.remote == Remote::Ab(0, 0);
                let v = value(
                    synced.then_some("icons/check.svg"),
                    branch::remote_label(g),
                    remote_color(&g.remote),
                );
                chip("chip-remote", "Remote", v, remote_tip(g))
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| match next.clone() {
                            Ok(step) => this.git_step(step, cx),
                            Err(why) => this.show(why.into(), true, cx),
                        }),
                    )
            }
        };
        row = row.child(remote);
        let pr = s.pr.as_ref().filter(|(at, _)| *at == b && !g.default);
        let pr = match (busy.filter(|s| **s == Step::CreatePr), pr) {
            (Some(s), _) => {
                let v = value(None, s.doing().into(), DIM);
                Some(chip("chip-pr", "Pull request", v, BUSY.into()))
            }
            (None, Some((_, pr))) => {
                let next = branch::pr_step(pr);
                Some(
                    chip("chip-pr", "Pull request", pr_value(pr), pr_tip(pr, &b))
                        .cursor_pointer()
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| match next.clone() {
                                Some(step) => this.git_step(step, cx),
                                None => this.sync_branch(true, cx),
                            },
                        )),
                )
            }
            (None, None) => None,
        };
        row.children(pr)
    }

    /// A picked ticket's chips (#149): its project, the ticket, its run's branch and its pull
    /// request, each a click from where it lives. A review's or a fix round's are its project and
    /// its pull request. They are the run's, not a session's: no git is read for them.
    fn item_chips(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().items_center().gap(px(6.)).min_w_0();
        if let Some((name, folder)) = self.item_project(item) {
            let tip = format!("{folder} · click shows it in Finder");
            row = row.child(
                chip("chip-project", "Project", value(None, name, BRIGHT), tip)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.reveal(folder.clone(), cx)
                    })),
            );
        }
        let what = if item.is_review() {
            "Pull request"
        } else {
            "Ticket"
        };
        // A review's pull request, once it is over, says so.
        let ended = item.pr_ended.as_deref().filter(|_| item.is_review());
        let (says, color) = match ended {
            Some(ended) => (format!("{} {ended}", item.label()), DIM),
            None => (item.label(), BRIGHT),
        };
        let tip = match item.url {
            Some(_) => "Click opens it in the browser",
            None => "Its record has no link to it",
        };
        let ticket = chip("chip-ticket", what, value(None, says, color), tip.into());
        row = row.child(match item.url.clone() {
            Some(url) => ticket
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_web(&url, cx))),
            None => ticket,
        });
        if item.is_review() {
            return row;
        }
        // Its run's branch: its first worktree's (`run_worktrees`).
        let branch = (self.run_worktrees(item).iter()).find_map(|(_, b)| b.clone());
        if let Some(branch) = branch {
            let copy = branch.clone();
            row =
                row.child(
                    chip(
                        "chip-branch",
                        "Branch",
                        value(Some("icons/git-branch.svg"), branch, BRIGHT),
                        "Its run's branch · click copies it".into(),
                    )
                    .cursor_pointer()
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.copy_path(copy.clone(), cx),
                    )),
                );
        }
        let (says, tone, link) = model::pr_chip(item);
        let icon = link.map(|_| "icons/git-pull-request.svg");
        let tip = match (link, item.status.as_str()) {
            (Some(_), _) => "Click opens it in the browser",
            (None, "done") => "Its run's last line named no pull request",
            (None, _) => "Its run hasn't reported one",
        };
        let pr = chip(
            "chip-pr",
            "Pull request",
            value(icon, says, crate::ticket_spec::tone_color(tone)),
            tip.into(),
        );
        row.child(match link.map(String::from) {
            Some(url) => pr
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_web(&url, cx))),
            None => pr,
        })
    }

    /// ⌘K's rows for the chips' clicks (the docs: every action has a keyboard path).
    pub(crate) fn branch_palette(&self) -> Vec<(String, Cmd)> {
        let mut rows = Vec::new();
        // A ticket's chips: its ticket and pull request in the browser, its run's branch copied.
        if let Some(item) = self.selected_item() {
            let what = if item.is_review() {
                "pull request"
            } else {
                "ticket"
            };
            if let Some(url) = &item.url {
                let label = format!("Open {what} · {}", item.label());
                rows.push((label, Cmd::OpenLink(url.clone())));
                let label = format!("Copy link · {}", item.label());
                rows.push((label, Cmd::CopyPath(url.clone())));
            }
            if item.is_review() {
                return rows;
            }
            let trees = self.run_worktrees(item);
            let branch = trees.iter().find_map(|(_, b)| b.clone());
            rows.extend(branch.map(|b| (format!("Copy branch · {b}"), Cmd::CopyPath(b))));
            if let Some((path, _)) = trees.first() {
                let name = Path::new(path).file_name().map(|n| n.to_string_lossy());
                let label = format!("Show worktree in folder · {}", name.unwrap_or_default());
                rows.push((label, Cmd::RevealProject(path.clone())));
            }
            if let Some(pr) = item.prs().first() {
                let label = format!("Open pull request · {}", model::pr_label(pr));
                rows.push((label, Cmd::OpenLink(pr.clone())));
            }
            // Where its card can go on its project's board, while that board is the one read. Not
            // while a run is on it: Blockodile moves its card itself.
            if let Some(key) = item.key.as_ref().filter(|_| !model::run_going(item)) {
                let moves = model::moves(key, &self.lanes()).into_iter();
                rows.extend(moves.map(|(label, to)| (label, Cmd::MoveTicket(key.clone(), to))));
            }
            return rows;
        }
        let Some(s) = self.branch_shown() else {
            return rows;
        };
        let folder = self
            .shown_pane()
            .and_then(|p| self.projects.folder(&p.workspace_id));
        if folder != Some(s.dir.as_str()) {
            let name = Path::new(&s.dir).file_name().map(|n| n.to_string_lossy());
            let name = name.unwrap_or_else(|| s.dir.as_str().into());
            rows.push((format!("Copy path · {name}"), Cmd::CopyPath(s.dir.clone())));
            let label = format!("Show in folder · {name}");
            rows.push((label, Cmd::RevealProject(s.dir.clone())));
        }
        let Some((g, b)) = (s.git.as_ref().ok()).and_then(|g| Some((g, g.branch.as_ref()?))) else {
            return rows;
        };
        rows.push((format!("Copy branch · {b}"), Cmd::CopyPath(b.clone())));
        if let Ok(step) = branch::remote_step(g) {
            rows.push((format!("{} · {b}", step.name()), Cmd::Git(step)));
        }
        let pr = s.pr.as_ref().filter(|(at, _)| at == b && !g.default);
        if let Some((_, pr)) = pr
            && let Some(step) = branch::pr_step(pr)
        {
            let what = match &step {
                Step::OpenPr(_) => branch::pr_label(pr),
                _ => b.clone(),
            };
            rows.push((format!("{} · {what}", step.name()), Cmd::Git(step)));
        }
        rows
    }
}

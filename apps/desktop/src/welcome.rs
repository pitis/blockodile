//! The welcome guide (#68): on the first run, in place of the blocks, the four things Blockodile
//! needs (Herdr installed, Blockodile installed, a project added, Autopilot set up: three the
//! owner agreed to, Install Blockodile from the brew-install plan), each ticked once it's done, or with why not and the button that does it. Leaving it for the
//! selection or another page (Done, Escape, a session, the Queue, a project's page) marks it seen;
//! ⌘K Welcome guide shows it again.

use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::dock::icon;
use crate::project_page::Page;
use crate::{BRIGHT, DIM, Desktop, FG, LIME, LINE, RED, block, button, c, setup};

/// There once the guide was left: it was seen. Beside settings.json, so `BLOCKODILE_SETTINGS`
/// moves it too.
fn seen_path(settings: &Path) -> PathBuf {
    settings.with_file_name("welcomed")
}

fn seen(settings: &Path) -> bool {
    seen_path(settings).exists()
}

/// A failed write only means the guide opens by itself again next time.
fn mark_seen(settings: &Path) {
    let _ = crate::layouts::write(&seen_path(settings), "");
}

/// The demo (`demo/run.sh`) uses this Mac's settings.json: it neither opens on the guide nor marks
/// it seen for the real window.
fn demo() -> bool {
    std::env::var_os("BLOCKODILE_DEMO").is_some_and(|v| !v.is_empty())
}

/// Whether the guide shows when the window opens: never seen with this settings.json.
pub fn first_run() -> bool {
    !demo() && !seen(&crate::settings::path())
}

/// A step's fix: what its button does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fix {
    CopyInstall,
    Install,
    NewProject,
    Tracker,
}

struct Step {
    name: &'static str,
    /// What it's for, and how it's done.
    what: &'static str,
    /// None: not known yet (herdr still answering, Autopilot not read yet).
    done: Option<bool>,
    /// Why it isn't done, when something said so.
    why: Option<String>,
    button: &'static str,
    fix: Fix,
}

/// The guide's steps, in order: `herdr` and `policy` are Health's checks (None: still checking;
/// `policy` its Policy hook row), `projects` the sidebar's count, `tracker` Autopilot's tickets
/// setting as in force (None: not read yet; empty: none set; an error: Autopilot couldn't be read).
fn steps(
    herdr: Option<Result<(), &str>>,
    policy: Option<Result<&str, &str>>,
    projects: usize,
    tracker: Option<Result<&str, &str>>,
) -> [Step; 4] {
    let done = |r: Option<Result<bool, &str>>| {
        let why = r.and_then(Result::err).map(String::from);
        (r.map(|r| r.unwrap_or(false)), why)
    };
    let (herdr, herdr_why) = done(herdr.map(|r| r.map(|()| true)));
    let (policy, policy_why) = done(policy.map(|r| r.map(|_| true)));
    let (tracker, tracker_why) = done(tracker.map(|r| r.map(|t| !t.trim().is_empty())));
    [
        Step {
            name: "Install Herdr",
            what: "It runs every terminal and agent. Paste its install command into a terminal.",
            done: herdr,
            why: herdr_why,
            button: "Copy install command",
            fix: Fix::CopyInstall,
        },
        Step {
            name: "Install Blockodile",
            what: "The hook that stops what an agent shouldn't do, and the agent. No password.",
            done: policy,
            why: policy_why,
            button: "Install",
            fix: Fix::Install,
        },
        Step {
            name: "Add a project",
            what: "A folder you work in: its sessions and tickets show in the sidebar.",
            done: Some(projects > 0),
            why: None,
            button: "New project…",
            fix: Fix::NewProject,
        },
        Step {
            name: "Set up Autopilot",
            what: "Where your tickets are (GitHub, Jira or Linear), so Autopilot can work them.",
            done: tracker,
            why: tracker_why,
            button: "Settings → Tracker",
            fix: Fix::Tracker,
        },
    ]
}

impl Desktop {
    /// ⌘K's Welcome guide. Health's check runs again, so the Herdr step is fresh once herdr answers.
    pub(crate) fn open_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task_board.is_some() {
            self.close_board(window, cx);
        }
        self.leave_page(cx);
        self.check_setup(false, cx);
        self.page = Some(Page::Welcome);
        self.focus.focus(window);
        cx.notify();
    }

    /// The guide was left: it doesn't open by itself again.
    pub(crate) fn welcome_seen(&self) {
        if !demo() {
            mark_seen(&crate::settings::path());
        }
    }

    /// Back in the window with the guide up and herdr or Blockodile not found yet: checked again, so
    /// one just installed from a terminal ticks its step.
    pub(crate) fn welcome_back(&mut self, cx: &mut Context<Self>) {
        let found = matches!(
            (&self.setup_herdr, &self.setup_policy),
            (Some(Ok(_)), Some(Ok(_)))
        );
        if self.page == Some(Page::Welcome) && !found {
            self.check_setup(false, cx);
        }
    }

    fn welcome_fix(&mut self, fix: Fix, window: &mut Window, cx: &mut Context<Self>) {
        let copy = |text: &str, this: &mut Self, cx: &mut Context<Self>| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
            this.show(
                format!("Copied {text}: paste it into a terminal"),
                false,
                cx,
            );
        };
        match fix {
            Fix::CopyInstall => copy(setup::INSTALL_HERDR, self, cx),
            Fix::Install => self.install_blockodile(cx),
            Fix::NewProject => self.new_project(cx),
            Fix::Tracker => self.open_setting("tickets", window, cx),
        }
    }

    pub(crate) fn welcome_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let herdr =
            (self.setup_herdr.as_ref()).map(|r| r.as_ref().map(|_| ()).map_err(|e| e.as_str()));
        // Herdr's workspaces, and the projects the sidebar keeps after Herdr dropped them.
        let projects = self.herdr.projects(&[]).len() + self.projects.kept.len();
        let tracker = match (&self.autopilot, &self.autopilot_error) {
            (Some(s), _) => Some(Ok(s.tracker.as_str())),
            (None, Some(e)) => Some(Err(e.as_str())),
            (None, None) => None,
        };
        let policy = (self.setup_policy.as_ref())
            .map(|r| r.as_ref().map(String::as_str).map_err(String::as_str));
        let all = steps(herdr, policy, projects, tracker);
        let left = all.iter().filter(|s| s.done != Some(true)).count();
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child("Welcome to Blockodile")
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(c(DIM))
                    .child(match left {
                        0 => "All set".to_string(),
                        1 => "1 step left".to_string(),
                        n => format!("{n} steps left"),
                    }),
            )
            .child(div().flex_1())
            .child(
                button("welcome-done", "Done", true, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.leave_page(cx))),
            );
        let rows = all.into_iter().enumerate().map(|(i, s)| {
            let (mark, color) = match s.done {
                Some(true) => ("icons/circle-check.svg", LIME),
                Some(false) => ("icons/circle-dashed.svg", FG),
                None => ("icons/clock.svg", DIM),
            };
            let fix = s.fix;
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(12.))
                .border_b_1()
                .border_color(c(LINE))
                .child(icon(mark, 16., color).flex_none())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_color(c(BRIGHT))
                                .child(format!("{}. {}", i + 1, s.name)),
                        )
                        .child(div().text_size(px(12.)).text_color(c(DIM)).child(s.what))
                        .children(
                            (s.why.filter(|_| s.done == Some(false)))
                                .map(|w| div().text_size(px(12.)).text_color(c(RED)).child(w)),
                        ),
                )
                .when(s.done == Some(false), |d| {
                    d.child(
                        button(("welcome-fix", i), s.button, false, true)
                            .flex_none()
                            .whitespace_nowrap()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.welcome_fix(fix, window, cx)
                            })),
                    )
                })
                .when(s.done == Some(true), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c(LIME))
                            .child("Done"),
                    )
                })
        });
        let body =
            div()
                .id("welcome")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(16.))
                .pb(px(12.))
                .child(div().py(px(12.)).text_color(c(FG)).child(
                    "Four things and Blockodile is ready. Each ticks itself once it's done.",
                ))
                .children(rows)
                .child(
                    div()
                        .pt(px(12.))
                        .text_size(px(12.))
                        .text_color(c(DIM))
                        .child("⌘K Welcome guide shows this again"),
                );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_is_done_unknown_or_has_its_fix() {
        let not_installed = Some(Err(crate::install::NOT_INSTALLED));
        let none = steps(
            Some(Err("herdr isn't installed")),
            not_installed,
            0,
            Some(Ok("")),
        );
        let fixes: Vec<_> = none.iter().map(|s| (s.done, s.fix)).collect();
        assert_eq!(
            fixes,
            [
                (Some(false), Fix::CopyInstall),
                (Some(false), Fix::Install),
                (Some(false), Fix::NewProject),
                (Some(false), Fix::Tracker),
            ],
            "in the owner's order, none done"
        );
        assert_eq!(
            none[0].why.as_deref(),
            Some("herdr isn't installed"),
            "Health's reason"
        );
        let all = steps(Some(Ok(())), Some(Ok("Applied")), 2, Some(Ok("github")));
        assert!(all.iter().all(|s| s.done == Some(true) && s.why.is_none()));
        let unread = steps(None, None, 0, None);
        assert_eq!(unread[0].done, None, "herdr still answering");
        assert_eq!(unread[3].done, None, "Autopilot not read yet: not known");
        let blank = steps(None, None, 0, Some(Ok("  ")));
        assert_eq!(blank[3].done, Some(false), "blank is no tracker");
        let broken = steps(None, None, 0, Some(Err("autopilot.sh json failed")));
        assert_eq!(
            (broken[3].done, broken[3].why.as_deref()),
            (Some(false), Some("autopilot.sh json failed")),
            "Autopilot that can't be read is not done, and says why: not a clock forever"
        );
    }

    #[test]
    fn install_blockodile_is_a_step_ticked_by_health() {
        let step = |policy: Option<Result<&str, &str>>| {
            let s = &steps(None, policy, 0, None)[1];
            (s.name, s.done, s.fix, s.why.clone())
        };
        assert_eq!(
            step(Some(Err(crate::install::NOT_INSTALLED))),
            (
                "Install Blockodile",
                Some(false),
                Fix::Install,
                Some("Not installed".into())
            )
        );
        assert_eq!(step(Some(Ok("Applied"))).1, Some(true));
        assert_eq!(step(None).1, None, "Health still checking");
    }

    #[test]
    fn the_guide_is_seen_once_left_even_with_no_config_folder_yet() {
        let dir = std::env::temp_dir().join(format!("bk-welcome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Its folder isn't made yet: a fresh Mac.
        let settings = dir.join("blockodile/settings.json");
        assert!(!seen(&settings), "first run");
        mark_seen(&settings);
        assert!(
            dir.join("blockodile/welcomed").exists(),
            "beside settings.json"
        );
        assert!(seen(&settings), "it doesn't open by itself again");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

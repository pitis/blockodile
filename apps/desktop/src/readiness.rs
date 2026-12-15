//! A project's readiness for an agent (#36), on its page's Readiness tab beside its Board: its level
//! of five, how many criteria pass with each level's share of them, each pillar with its criteria
//! (a click opens one to its reason and fix), and the level over its runs. The scoring is the CLI's
//! (`blockodile readiness <folder> --json`, from the repository's files alone); the tab opens on the
//! report it kept (`--last`) and Refresh reads the files again.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, div, px, relative,
};
use serde::Deserialize;

use crate::ticket_board::tab;
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, INK, LIME, LINE, RED, button, c, cli, install, model,
};

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Level {
    pub level: u32,
    pub name: String,
    pub passed: u32,
    pub total: u32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Pillar {
    pub pillar: String,
    pub passed: u32,
    pub total: u32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Criterion {
    pub id: String,
    pub name: String,
    pub level: u32,
    pub pillar: String,
    /// passed, failed or n/a.
    pub result: String,
    pub reason: String,
    pub fix: Option<String>,
    /// How many of what it checks pass (a monorepo's apps, else 1); none when not applicable.
    pub count: Option<(u32, u32)>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Next {
    pub level: u32,
    pub name: String,
    pub need: u32,
    pub criteria: Vec<String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Run {
    pub at: String,
    pub level: u32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Report {
    pub at: String,
    /// Over 30 days old, as the CLI said when it printed it.
    // shortcut: a report kept open in a window for weeks turns stale only when read again; ask the
    // CLI on a timer if windows start staying open that long on this tab.
    pub stale: bool,
    pub level: u32,
    pub name: String,
    pub passed: u32,
    pub total: u32,
    pub levels: Vec<Level>,
    pub pillars: Vec<Pillar>,
    pub criteria: Vec<Criterion>,
    pub next: Option<Next>,
    pub history: Vec<Run>,
}

#[derive(Default)]
pub struct State {
    /// A project's page shows its Readiness tab, not its Board.
    pub shown: bool,
    /// Each project's folder's report as last read, or why it couldn't be.
    reports: HashMap<String, Result<Report, String>>,
    /// The folders being read.
    reading: HashSet<String>,
    /// The criteria opened to their reason and fix, by id.
    open: HashSet<String>,
}

/// How many runs the level over time shows.
const RUNS: usize = 14;

pub fn parse(out: &str) -> Result<Report, String> {
    serde_json::from_str(out).map_err(|e| format!("readiness isn't readable: {e}"))
}

/// The CLI's arguments: the kept report (`last`, which reads the files when none is kept) or a new one.
fn args(folder: &str, last: bool) -> Vec<String> {
    let mut args = vec!["readiness".to_string(), folder.to_string(), "--json".into()];
    if last {
        args.push("--last".into());
    }
    args
}

/// `node <bundle> readiness …` on `path` (the login shell's): the report, or the CLI's last words.
fn run(node: &Path, bundle: &Path, path: &str, folder: &str, last: bool) -> Result<Report, String> {
    let out = (Command::new(node).arg(bundle).args(args(folder, last)))
        .env("PATH", path)
        .output()
        .map_err(|e| format!("{}: {e}", node.display()))?;
    if out.status.success() {
        return parse(&String::from_utf8_lossy(&out.stdout));
    }
    Err(cli::last_line(&String::from_utf8_lossy(&out.stderr)).unwrap_or(out.status.to_string()))
}

/// What a criterion's row says at its right: Complete, n/a, or how many pass ("3 / 4").
fn mark(c: &Criterion) -> (String, u32) {
    match c.count {
        None => ("n/a".into(), DIM),
        Some((passed, of)) if passed == of => ("Complete".into(), LIME),
        Some((passed, of)) => (format!("{passed} / {of}"), AMBER),
    }
}

fn share(passed: u32, total: u32) -> f32 {
    passed as f32 / total.max(1) as f32
}

/// The progress bar's parts, one per level: how much of the bar it takes (its share of the criteria
/// that apply) and how full it is. So what is filled, in all, is the share of all criteria passing.
fn parts(levels: &[Level]) -> Vec<(f32, f32)> {
    let all: u32 = levels.iter().map(|l| l.total).sum();
    (levels.iter())
        .map(|l| (share(l.total, all), share(l.passed, l.total)))
        .collect()
}

/// Under the level: what reaches the next one, by the criteria's names.
fn next_line(r: &Report) -> String {
    let Some(n) = &r.next else {
        return "Level 5 is the top".into();
    };
    let names: Vec<&str> = (n.criteria.iter())
        .filter_map(|id| r.criteria.iter().find(|c| c.id == *id))
        .map(|c| c.name.as_str())
        .collect();
    format!(
        "To reach Level {}, {}: {} more of Level {}'s criteria, such as {}",
        n.level,
        n.name,
        n.need,
        r.level,
        names.join(", ")
    )
}

/// A bar `full` (0 to 1) of its width.
fn bar(full: f32, color: u32) -> Div {
    div().h(px(6.)).rounded(px(3.)).bg(c(LINE)).child(
        div()
            .h_full()
            .rounded(px(3.))
            .w(relative(full))
            .bg(c(color)),
    )
}

impl Desktop {
    /// Reads `folder`'s report off the UI thread, with the CLI this app carries (a window run from
    /// a checkout: the one it built) and the login shell's Node, as Install does.
    pub(crate) fn read_readiness(&mut self, folder: String, last: bool, cx: &mut Context<Self>) {
        // The PATH's own read lands a moment after the window opens: the tab's click reads then.
        let Some(path) = self.agent_path.clone() else {
            return;
        };
        if !self.readiness.reading.insert(folder.clone()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let dir = folder.clone();
            let read = (cx.background_executor())
                .spawn(async move {
                    let node = install::on_path("node", &path)
                        .ok_or("Readiness needs Node 24 or newer on your PATH")?;
                    let bundle = install::bundle();
                    if !bundle.exists() {
                        return Err(format!(
                            "No CLI built at {}: run make app",
                            bundle.display()
                        ));
                    }
                    run(&node, &bundle, &path, &dir, last)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.readiness.reading.remove(&folder);
                this.readiness.reports.insert(folder, read);
                cx.notify();
            });
        })
        .detach();
    }

    /// A project's page opened, or its Readiness tab picked: its kept report, read once per window.
    pub(crate) fn readiness_once(&mut self, w: &str, cx: &mut Context<Self>) {
        let folder = self.project_folder(w).map(String::from);
        if let Some(folder) = folder.filter(|f| !self.readiness.reports.contains_key(f)) {
            self.read_readiness(folder, true, cx);
        }
    }

    fn report(&self, w: &str) -> Option<&Result<Report, String>> {
        self.readiness.reports.get(self.project_folder(w)?)
    }

    /// The page's Readiness tab, with the project's level once it is read.
    pub(crate) fn readiness_tab(&self, w: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let level = match self.report(w) {
            Some(Ok(r)) => Some(r.level),
            _ => None,
        };
        let w = w.to_string();
        tab("Readiness", None, self.readiness.shown)
            .children(level.map(|l| div().text_color(c(LIME)).child(format!("L{l}"))))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.readiness.shown = true;
                this.tickets.finding = false;
                this.readiness_once(&w, cx);
                cx.notify()
            }))
    }

    /// The header's right side on the Readiness tab: when it was checked, and Refresh.
    pub(crate) fn readiness_tools(&self, w: &str, cx: &mut Context<Self>) -> Div {
        let folder = self.project_folder(w).map(String::from);
        let reading = (folder.as_ref()).is_some_and(|f| self.readiness.reading.contains(f));
        let checked = match self.report(w) {
            Some(Ok(r)) => Some(format!("Checked {}", r.at.get(..10).unwrap_or(&r.at))),
            _ => None,
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(checked.map(|at| div().text_color(c(DIM)).child(at)))
            .child(
                button(
                    "readiness-refresh",
                    &model::refresh_label(reading, self.frame),
                    false,
                    folder.is_some() && !reading,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(folder) = folder.clone() {
                        this.read_readiness(folder, false, cx);
                        cx.notify()
                    }
                })),
            )
    }

    /// The tab's body.
    pub(crate) fn readiness_view(&self, w: &str, cx: &mut Context<Self>) -> AnyElement {
        let body = div()
            .id("readiness")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .py(px(12.));
        let says = |text: &str, color: u32| div().text_color(c(color)).child(text.to_string());
        let r = match self.report(w) {
            Some(Ok(r)) => r,
            Some(Err(e)) => return body.child(says(e, RED)).into_any_element(),
            None if self.project_folder(w).is_none() => {
                let why = "This project's folder isn't known yet";
                return body.child(says(why, DIM)).into_any_element();
            }
            None => {
                // No read in flight: the login shell's PATH hadn't landed when the page opened.
                let reading =
                    (self.project_folder(w)).is_some_and(|f| self.readiness.reading.contains(f));
                let why = match reading {
                    true => "Reading…",
                    false => "Not read yet: Refresh reads it",
                };
                return body.child(says(why, DIM)).into_any_element();
            }
        };
        let small = || div().text_size(px(12.)).text_color(c(DIM));
        let top = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .px(px(7.))
                    .rounded(px(4.))
                    .bg(c(LIME))
                    .text_color(c(INK))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("L{}", r.level)),
            )
            .child(div().text_color(c(BRIGHT)).child(r.name.clone()))
            .child(div().text_color(c(DIM)).child(format!(
                "{} of {} criteria pass · {}%",
                r.passed,
                r.total,
                (share(r.passed, r.total) * 100.).round()
            )));
        // The bar: a part per level, as wide as its share of the criteria, as full as it passes.
        let levels = r
            .levels
            .iter()
            .zip(parts(&r.levels))
            .map(|(l, (wide, full))| {
                let reached = l.level <= r.level;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .w(relative(wide))
                    .min_w(px(24.))
                    .child(bar(full, if reached { LIME } else { DIM }))
                    .child(
                        small()
                            .truncate()
                            .text_color(c(if reached { FG } else { DIM }))
                            .child(format!(
                                "L{} {} {} / {}",
                                l.level, l.name, l.passed, l.total
                            )),
                    )
            });
        let mut body = body
            .child(top)
            .child(small().pt(px(4.)).child(next_line(r)))
            .children(r.stale.then(|| {
                div()
                    .pt(px(4.))
                    .text_color(c(AMBER))
                    .child("This report is over 30 days old")
            }))
            .child(
                div()
                    .flex()
                    .gap(px(3.))
                    .pt(px(12.))
                    .pb(px(8.))
                    .children(levels),
            );
        for p in &r.pillars {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .pt(px(12.))
                    .pb(px(4.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .text_color(c(BRIGHT))
                    .child(div().flex_1().min_w_0().truncate().child(p.pillar.clone()))
                    .child(bar(share(p.passed, p.total), LIME).w(px(120.)).flex_none())
                    .child(
                        div()
                            .w(px(70.))
                            .flex_none()
                            .text_right()
                            .child(format!("{} / {}", p.passed, p.total)),
                    ),
            );
            for (i, k) in (r.criteria.iter().enumerate()).filter(|(_, k)| k.pillar == p.pillar) {
                let (says, color) = mark(k);
                let open = self.readiness.open.contains(&k.id);
                let id = k.id.clone();
                let fix =
                    (k.fix.as_ref()).map(|f| div().text_color(c(FG)).child(format!("Fix: {f}")));
                body = body.child(
                    div()
                        .id(("readiness-criterion", i))
                        .flex()
                        .flex_col()
                        .py(px(5.))
                        .pl(px(12.))
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().text_color(c(FG)).child(k.name.clone()))
                                .child(small().child(format!("L{}", k.level)))
                                .child(div().flex_1())
                                .child(div().text_color(c(color)).child(says)),
                        )
                        .children(open.then(|| {
                            small()
                                .pt(px(3.))
                                .pl(px(12.))
                                .child(k.reason.clone())
                                .children(fix)
                        }))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if !this.readiness.open.remove(&id) {
                                this.readiness.open.insert(id.clone());
                            }
                            cx.notify()
                        })),
                );
            }
        }
        let runs = &r.history[r.history.len().saturating_sub(RUNS)..];
        let runs = runs.iter().map(|run| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .w(px(48.))
                .child(small().child(format!("L{}", run.level)))
                .child(
                    div().h(px(40.)).flex().flex_col().justify_end().child(
                        div()
                            .w(px(18.))
                            .h(px(40. * share(run.level, 5)))
                            .bg(c(LIME)),
                    ),
                )
                .child(small().child(run.at.get(5..10).unwrap_or(&run.at).to_string()))
        });
        body.child(
            small()
                .pt(px(18.))
                .pb(px(6.))
                .child(format!("Level over time, last {RUNS} runs")),
        )
        .child(div().flex().gap(px(4.)).children(runs))
        .child(
            small()
                .pt(px(16.))
                .child("Read from the repository's files. blockodile readiness prints the same."),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = r#"{"repo":"/p/shop","at":"2026-12-15T10:00:00.000+02:00","stale":true,"level":2,"name":"Documented",
      "passed":3,"total":4,"apps":["apps/web","apps/api"],
      "levels":[{"level":1,"name":"Functional","passed":2,"total":2},{"level":2,"name":"Documented","passed":1,"total":2},
        {"level":3,"name":"Standardized","passed":0,"total":0}],
      "pillars":[{"pillar":"Testing","passed":1,"total":2}],
      "criteria":[{"id":"readme","name":"README","level":1,"pillar":"Documentation","result":"passed","reason":"README.md","count":[1,1]},
        {"id":"unit-tests","name":"Unit tests","level":2,"pillar":"Testing","result":"failed","reason":"Missing in apps/api","fix":"Add tests","count":[1,2]},
        {"id":"agent-runs","name":"The agent's runs end done","level":5,"pillar":"Testing","result":"n/a","reason":"No record"}],
      "next":{"level":3,"name":"Standardized","need":1,"criteria":["unit-tests"]},
      "history":[{"at":"2026-12-01T10:00:00.000+02:00","level":1,"passed":2,"total":4},{"at":"2026-12-15T10:00:00.000+02:00","level":2,"passed":3,"total":4}]}"#;

    #[test]
    fn the_clis_report_reads_with_its_marks_bar_and_next_line() {
        let r = parse(OUT).unwrap();
        assert_eq!((r.level, r.name.as_str(), r.stale), (2, "Documented", true));
        let marks: Vec<_> = r.criteria.iter().map(mark).collect();
        assert_eq!(
            marks,
            [
                ("Complete".to_string(), LIME),
                ("1 / 2".to_string(), AMBER),
                ("n/a".to_string(), DIM)
            ]
        );
        assert_eq!(r.criteria[1].fix.as_deref(), Some("Add tests"));
        // Each level's part of the bar and how full it is: three quarters of the bar is filled, as 3 of 4 pass.
        assert_eq!(parts(&r.levels), [(0.5, 1.0), (0.5, 0.5), (0.0, 0.0)]);
        assert_eq!(
            next_line(&r),
            "To reach Level 3, Standardized: 1 more of Level 2's criteria, such as Unit tests"
        );
        assert_eq!(
            r.history.iter().map(|h| h.level).collect::<Vec<_>>(),
            [1, 2]
        );
        let top = Report { next: None, ..r };
        assert_eq!(next_line(&top), "Level 5 is the top");
        assert!(
            parse("not json")
                .unwrap_err()
                .starts_with("readiness isn't readable")
        );
    }

    #[test]
    fn the_cli_is_asked_for_the_kept_report_or_a_new_one() {
        assert_eq!(
            args("/p/shop", true),
            ["readiness", "/p/shop", "--json", "--last"]
        );
        assert_eq!(args("/p/shop", false), ["readiness", "/p/shop", "--json"]);
    }

    #[test]
    fn a_run_gives_the_report_or_the_clis_last_words() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bk-readiness-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A stand-in for node: it prints the file it is given, or fails as the CLI does on a folder
        // that isn't a repository.
        let node = dir.join("node");
        let script = "#!/bin/sh\n[ \"$3\" = /p/shop ] && exec cat \"$1\"\necho \"blockodile: $3 isn't a git repository\" >&2\nexit 1\n";
        std::fs::write(&node, script).unwrap();
        std::fs::set_permissions(&node, PermissionsExt::from_mode(0o755)).unwrap();
        let bundle = dir.join("blockodile.mjs");
        std::fs::write(&bundle, OUT).unwrap();
        let path = "/usr/bin:/bin";
        let read = run(&node, &bundle, path, "/p/shop", true);
        let refused = run(&node, &bundle, path, "/p/other", false);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read.unwrap().level, 2);
        assert_eq!(
            refused.unwrap_err(),
            "blockodile: /p/other isn't a git repository"
        );
    }
}

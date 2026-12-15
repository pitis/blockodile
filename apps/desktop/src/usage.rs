//! The Usage page (#38): runs, the PRs tickets opened and how many merged, run time and cost at API
//! prices, per project and in all, over a week, a month or all of it, with the last 7 days' runs as
//! bars. The numbers are the engine's (`autopilot.sh usage --json`), as `blockodile usage` prints them.

use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use serde::Deserialize;

use crate::project_page::Page;
use crate::{BRIGHT, DIM, Desktop, FG, LIME, LINE, RED, block, button, c};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Period {
    #[default]
    Week,
    Month,
    All,
}

impl Period {
    const ALL: [Period; 3] = [Period::Week, Period::Month, Period::All];

    fn arg(self) -> &'static str {
        match self {
            Period::Week => "week",
            Period::Month => "month",
            Period::All => "all",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Period::Week => "Last 7 days",
            Period::Month => "Last 30 days",
            Period::All => "All",
        }
    }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Sums {
    pub project: String,
    pub runs: u64,
    pub opened: u64,
    pub merged: u64,
    pub seconds: u64,
    pub cost: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Day {
    pub day: String,
    pub runs: u64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Usage {
    pub projects: Vec<Sums>,
    pub all: Sums,
    pub days: Vec<Day>,
}

/// The page's state: its period, and the last read of it (None while the first one runs).
#[derive(Default)]
pub struct State {
    pub period: Period,
    pub read: Option<Result<Usage, String>>,
}

pub fn parse(out: &str) -> Result<Usage, String> {
    serde_json::from_str(out).map_err(|e| format!("usage isn't readable: {e}"))
}

pub(crate) fn money(usd: f64) -> String {
    format!("${usd:.2}")
}

pub(crate) fn time(seconds: u64) -> String {
    let (h, m) = (seconds / 3600, seconds % 3600 / 60);
    if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

/// Each day's bar height, 0 to 1 of the busiest day's.
fn bars(days: &[Day]) -> Vec<f32> {
    let top = days.iter().map(|d| d.runs).max().unwrap_or(0).max(1) as f32;
    days.iter().map(|d| d.runs as f32 / top).collect()
}

/// Where Export CSV writes: Downloads, one file per period, replaced on each export.
fn csv_path(period: Period) -> std::path::PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_default();
    std::path::Path::new(&home)
        .join("Downloads")
        .join(format!("blockodile-usage-{}.csv", period.arg()))
}

impl Desktop {
    /// ⌘K's Usage and the sidebar's: the page, read now.
    pub(crate) fn open_usage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task_board.is_some() {
            self.close_board(window, cx);
        }
        self.leave_page(cx);
        self.page = Some(Page::Usage);
        self.read_usage(cx);
        self.focus.focus(window);
        cx.notify();
    }

    fn read_usage(&mut self, cx: &mut Context<Self>) {
        let (cli, period) = (self.cli.clone(), self.usage.period);
        cx.spawn(async move |this, cx| {
            let out = (cx.background_executor())
                .spawn(async move {
                    cli.autopilot(&["usage".into(), period.arg().into(), "--json".into()])
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // A read for a period no longer shown is dropped.
                if this.usage.period == period {
                    this.usage.read = Some(out.and_then(|o| parse(&o)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn usage_period(&mut self, period: Period, cx: &mut Context<Self>) {
        self.usage.period = period;
        self.usage.read = None;
        self.read_usage(cx);
        cx.notify();
    }

    fn export_usage(&mut self, cx: &mut Context<Self>) {
        let (cli, period) = (self.cli.clone(), self.usage.period);
        cx.spawn(async move |this, cx| {
            let path = csv_path(period);
            let saved = (cx.background_executor())
                .spawn({
                    let path = path.clone();
                    async move {
                        let csv =
                            cli.autopilot(&["usage".into(), period.arg().into(), "--csv".into()])?;
                        std::fs::write(&path, csv).map_err(|e| e.to_string())
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| match saved {
                Ok(()) => this.show(format!("Saved {}", path.display()), false, cx),
                Err(e) => this.show(format!("Export CSV: {e}"), true, cx),
            });
        })
        .detach();
    }

    pub(crate) fn usage_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = self.usage.period;
        let mut header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child("Usage")
            .child(div().text_color(c(DIM)).child("at API prices"))
            .child(div().flex_1());
        for (i, p) in Period::ALL.into_iter().enumerate() {
            header = header.child(
                button(("usage-period", i), p.label(), p == now, true)
                    .flex_none()
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.usage_period(p, cx)),
                    ),
            );
        }
        let header = header
            .child(
                button("usage-csv", "Export CSV", false, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export_usage(cx))),
            )
            .child(
                button("usage-done", "Done", true, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.leave_page(cx))),
            );
        let cell = |s: String, w: f32| div().w(px(w)).flex_none().text_right().child(s);
        let row = |s: &Sums, color: u32| {
            div()
                .flex()
                .items_center()
                .py(px(8.))
                .border_b_1()
                .border_color(c(LINE))
                .text_color(c(color))
                .child(div().flex_1().min_w_0().truncate().child(s.project.clone()))
                .child(cell(s.runs.to_string(), 60.))
                .child(cell(s.opened.to_string(), 90.))
                .child(cell(s.merged.to_string(), 70.))
                .child(cell(time(s.seconds), 90.))
                .child(cell(money(s.cost), 90.))
        };
        let head = div()
            .flex()
            .py(px(8.))
            .border_b_1()
            .border_color(c(LINE))
            .text_size(px(12.))
            .text_color(c(DIM))
            .child(div().flex_1().child("Project"))
            .child(cell("Runs".into(), 60.))
            .child(cell("PRs opened".into(), 90.))
            .child(cell("Merged".into(), 70.))
            .child(cell("Run time".into(), 90.))
            .child(cell("Cost".into(), 90.));
        let body = div()
            .id("usage")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .pb(px(12.));
        let body = match &self.usage.read {
            None => body.child(div().py(px(12.)).text_color(c(DIM)).child("Reading…")),
            Some(Err(e)) => body.child(div().py(px(12.)).text_color(c(RED)).child(e.clone())),
            Some(Ok(u)) if u.all.runs == 0 => body.child(
                div()
                    .py(px(12.))
                    .text_color(c(DIM))
                    .child("No runs in this period yet. Each run that ends counts here."),
            ),
            Some(Ok(u)) => {
                let heights = bars(&u.days);
                let days = u.days.iter().zip(heights).map(|(d, h)| {
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .w(px(48.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(DIM))
                                .child(d.runs.to_string()),
                        )
                        .child(
                            div().h(px(48.)).flex().flex_col().justify_end().child(
                                div()
                                    .w(px(18.))
                                    .h(px((48. * h).max(1.)))
                                    .bg(c(if d.runs > 0 { LIME } else { LINE })),
                            ),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(DIM))
                                .child(d.day.get(5..).unwrap_or(&d.day).to_string()),
                        )
                });
                body.child(head)
                    .children(u.projects.iter().map(|s| row(s, FG)))
                    .child(row(&u.all, BRIGHT))
                    .child(
                        div()
                            .pt(px(16.))
                            .pb(px(6.))
                            .text_size(px(12.))
                            .text_color(c(DIM))
                            .child("Runs per day, last 7 days"),
                    )
                    .child(div().flex().gap(px(4.)).children(days))
            }
        };
        let body = body.child(div().pt(px(16.)).text_size(px(12.)).text_color(c(DIM)).child(
            "Cost at API prices: on a subscription nothing is billed per token. blockodile usage prints the same.",
        ));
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
    fn the_engines_usage_reads_with_its_sums_and_bars() {
        let out = r#"{"period":"week","projects":[{"project":"acme/shop","runs":2,"opened":1,"merged":1,"seconds":4200,"cost":4.734}],
          "all":{"project":"All","runs":2,"opened":1,"merged":1,"seconds":4200,"cost":4.734},
          "days":[{"day":"2026-12-13","runs":1},{"day":"2026-12-14","runs":2},{"day":"2026-12-12","runs":0}]}"#;
        let u = parse(out).unwrap();
        assert_eq!(u.projects[0].project, "acme/shop");
        assert_eq!(
            (money(u.all.cost), time(u.all.seconds)),
            ("$4.73".into(), "1h 10m".into())
        );
        assert_eq!(time(59 * 60), "59m");
        assert_eq!(bars(&u.days), vec![0.5, 1.0, 0.0]);
        assert!(
            parse("not json")
                .unwrap_err()
                .starts_with("usage isn't readable")
        );
    }
}

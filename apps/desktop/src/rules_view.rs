//! The Rules panel on screen (`rules.rs` reads the CLI's folder): the default policy's rules, this
//! Mac's, and the hook's latest asks, warns and blocks.

use std::time::{Duration, Instant};

use gpui::{
    Context, Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px,
};

use crate::dock::Panel;
use crate::rules::{self, Section};
use crate::{AMBER, BRIGHT, DIM, Desktop, FG, LINE, RED, c, empty};

/// How often the panel reads the files again while it's open.
const RULES_EVERY: Duration = Duration::from_secs(5);

fn heading(text: String) -> Div {
    (div().pt(px(10.)).pb(px(2.)).text_color(c(BRIGHT))).child(text)
}

fn sections(list: &[Section]) -> Vec<Div> {
    (list.iter())
        .map(|(title, rules)| {
            let lines = rules.iter().map(|r| div().pl(px(10.)).child(r.clone()));
            (div().pt(px(4.)).text_color(c(DIM)).child(*title))
                .children(lines.map(|l| l.text_color(c(FG))))
        })
        .collect()
}

impl Desktop {
    /// Reads the feed again, off the UI thread: when the panel opens (`force`) and every 5 s while
    /// it's open.
    pub(crate) fn sync_rules(&mut self, force: bool, cx: &mut Context<Self>) {
        let fresh = self.rules_at.is_some_and(|at| at.elapsed() < RULES_EVERY);
        if !self.dock.contains(&Panel::Rules) || self.rules_reading || (fresh && !force) {
            return;
        }
        self.rules_reading = true;
        cx.spawn(async move |this, cx| {
            let feed = (cx.background_executor())
                .spawn(async { rules::read(&rules::dir()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                (this.rules, this.rules_at, this.rules_reading) =
                    (Some(feed), Some(Instant::now()), false);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn rules_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel =
            (div().flex().flex_col().flex_1().min_h_0()).child(self.panel_header(Panel::Rules, cx));
        let Some(f) = &self.rules else {
            return panel.child(empty("Reading…"));
        };
        let mut body = div()
            .id("rules-feed")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(8.))
            .flex()
            .flex_col();
        body =
            (body.child(heading("The default".into()))).children(sections(&rules::default_rules()));
        let file = rules::dir().join("rules.json");
        body = body.child(heading(format!("Yours · {}", file.display())));
        body = match &f.local {
            Ok(l) if l.is_empty() => body.child(div().text_color(c(DIM)).child("None")),
            Ok(l) => body.children(sections(l)),
            Err(e) => body.child(div().text_color(c(RED)).child(format!(
                "An installed hook blocks every agent action until this is fixed: {e}"
            ))),
        };
        body = body.child(heading("Decisions · asks, warns and blocks".into()));
        body = match &f.decisions {
            Ok(d) if d.is_empty() => body.child(div().text_color(c(DIM)).child("None yet")),
            Ok(d) => body.children(d.iter().map(|l| {
                let color = match l.decision.as_str() {
                    "block" => RED,
                    "ask" | "warn" => AMBER,
                    _ => FG,
                };
                div()
                    .flex()
                    .gap(px(6.))
                    .py(px(2.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(DIM))
                            .child(rules::when(&l.at)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(c(color))
                            .child(l.decision.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(FG))
                            .child(format!("{} · {} · {}", l.rule, l.kind, l.agent)),
                    )
            })),
            Err(e) => body.child(div().text_color(c(RED)).child(e.clone())),
        };
        panel.child(body)
    }
}

//! The Automations page (#48): prompts of yours the agent runs on a schedule. The list (name, project,
//! schedule, next run, state, last run) with Run now, Pause and Delete; New automation, from a starter or
//! empty; and one automation's page, with its instructions and its runs. All of it is the engine's
//! (`autopilot.sh automation …`), as `blockodile automation` prints it: the window keeps none of its own.

use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, Div, InteractiveElement, IntoElement, Keystroke,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, Window, div, px, rgba,
};
use serde::Deserialize;

use crate::project_page::{Page, Typed, type_key};
use crate::usage::{money, time};
use crate::{
    AMBER, BRIGHT, DIM, Desktop, FG, FOCUS, LIME, LINE, LINE2, RED, SIDE, block, button, c,
};

/// An automation's last run, as the list has it.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Last {
    pub status: String,
    pub at: String,
}

/// One automation, as `automation list --json` gives it. Times are the engine's words, in the Mac's
/// local time.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub project: String,
    pub schedule: String,
    /// The schedule as five cron fields; empty when the engine can't read it.
    #[serde(default)]
    pub cron: String,
    #[serde(default)]
    pub model: String,
    /// "active", "paused" or "failed" (its latest run failed).
    pub state: String,
    /// Why it's paused, when it paused itself or waits for instructions.
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub next_at: String,
    /// A run of it waits or is under way.
    #[serde(default)]
    pub running: bool,
    pub last: Option<Last>,
    pub folder: String,
}

/// A run in an automation's history (`automation log <id> --json`), latest first.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Run {
    pub at: String,
    pub status: String,
    #[serde(default)]
    pub seconds: i64,
    #[serde(default)]
    pub cost: f64,
    /// "schedule", or "you" for Run now.
    #[serde(default)]
    pub by: String,
    /// The file its run wrote, or empty.
    #[serde(default)]
    pub report: String,
    #[serde(default)]
    pub note: String,
}

/// A starter (`automation starters --json`): a prompt and a schedule to begin from.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Starter {
    pub key: String,
    pub name: String,
    pub schedule: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Field {
    #[default]
    Name,
    Project,
    Schedule,
    Model,
}

impl Field {
    const ALL: [Field; 4] = [Field::Name, Field::Project, Field::Schedule, Field::Model];

    fn label(self) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::Project => "Project",
            Field::Schedule => "Schedule",
            Field::Model => "Model",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Field::Name => "What it is, in a few words",
            Field::Project => "owner/repo: its run works in that project's clone",
            Field::Schedule => {
                "daily · weekdays at 9am · every Monday at 5:30pm · hourly · 0 9 * * 1"
            }
            Field::Model => "Optional: sonnet, opus… Empty: the agent's own",
        }
    }
}

/// New automation's form: a starter or none, and the fields `automation add` takes.
#[derive(Default, Debug, PartialEq)]
pub struct Form {
    pub starter: Option<String>,
    pub name: String,
    pub project: String,
    pub schedule: String,
    pub model: String,
    /// The field the keys go to.
    pub at: Field,
    /// Under the fields: the schedule shown back with its next runs, or why it or the form was refused.
    pub said: Option<Result<String, String>>,
    pub saving: bool,
}

impl Form {
    fn text(&self, f: Field) -> &str {
        match f {
            Field::Name => &self.name,
            Field::Project => &self.project,
            Field::Schedule => &self.schedule,
            Field::Model => &self.model,
        }
    }

    fn field(&mut self, f: Field) -> &mut String {
        match f {
            Field::Name => &mut self.name,
            Field::Project => &mut self.project,
            Field::Schedule => &mut self.schedule,
            Field::Model => &mut self.model,
        }
    }

    /// A starter picked: its name and schedule, yours to change before saving; none: an empty one,
    /// what's typed kept.
    fn pick(&mut self, starter: Option<&Starter>) {
        self.starter = starter.map(|s| s.key.clone());
        if let Some(s) = starter {
            (self.name, self.schedule) = (s.name.clone(), s.schedule.clone());
        }
        self.said = None;
    }

    /// `automation add`'s arguments, or what's still missing. Each word is its own argument, the name
    /// behind `--name`: none of it is read as an option.
    pub fn add_args(&self) -> Result<Vec<String>, String> {
        let (name, project, schedule, model) = (
            self.name.trim(),
            self.project.trim(),
            self.schedule.trim(),
            self.model.trim(),
        );
        if name.is_empty() {
            return Err("Give it a name".into());
        }
        if project.is_empty() {
            return Err("Which project: owner/repo".into());
        }
        if schedule.is_empty() {
            return Err("When: daily at 9am, every Monday, hourly, or five cron fields".into());
        }
        let mut args = vec!["automation", "add", "--name", name, "--project", project];
        args.extend(["--schedule", schedule]);
        if !model.is_empty() {
            args.extend(["--model", model]);
        }
        if let Some(key) = &self.starter {
            args.extend(["--starter", key]);
        }
        Ok(args.into_iter().map(String::from).collect())
    }
}

/// One automation's page: its runs and its instructions (None while they're read).
pub struct One {
    pub id: String,
    pub runs: Option<Result<Vec<Run>, String>>,
    pub instructions: Option<Result<String, String>>,
}

#[derive(Default)]
pub enum View {
    #[default]
    List,
    New(Form),
    One(One),
}

#[derive(Default)]
pub struct State {
    /// The engine's list (None while the first read runs).
    pub read: Option<Result<Vec<Automation>, String>>,
    pub starters: Vec<Starter>,
    pub view: View,
    /// The automation whose Delete was clicked once: a second click deletes it.
    pub deleting: Option<String>,
}

pub fn parse(out: &str) -> Result<Vec<Automation>, String> {
    serde_json::from_str(out).map_err(|e| format!("automations aren't readable: {e}"))
}

fn parse_runs(out: &str) -> Result<Vec<Run>, String> {
    serde_json::from_str(out).map_err(|e| format!("its runs aren't readable: {e}"))
}

fn parse_starters(out: &str) -> Result<Vec<Starter>, String> {
    serde_json::from_str(out).map_err(|e| format!("the starters aren't readable: {e}"))
}

/// Its state's word and colour.
fn state_of(a: &Automation) -> (&'static str, u32) {
    match a.state.as_str() {
        "paused" => ("Paused", AMBER),
        "failed" => ("Failed", RED),
        _ => ("Active", LIME),
    }
}

/// A row's second line: project, schedule, next run, last run.
fn about(a: &Automation) -> String {
    let next = match a.next_at.as_str() {
        "" => "no next run".to_string(),
        at => format!("next {at}"),
    };
    let last = match (&a.last, a.running) {
        (_, true) => "running now".to_string(),
        (Some(l), _) => format!("last run {} {}", l.status, l.at),
        (None, _) => "no run yet".to_string(),
    };
    format!("{} · {} · {next} · {last}", a.project, a.schedule)
}

/// The id `automation add` answers with: "added daily-digest: …", "added nightly, paused …".
fn added_id(out: &str) -> Option<String> {
    let id: String = (out.strip_prefix("added ")?.chars())
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    (!id.is_empty()).then_some(id)
}

/// Its instructions, from its own folder: the file itself, never one a link there points at.
fn instructions(folder: &Path) -> Result<String, String> {
    let file = folder.join("instructions.md");
    match std::fs::symlink_metadata(&file) {
        Ok(m) if m.is_file() => std::fs::read_to_string(&file).map_err(|e| e.to_string()),
        _ => Err(format!("No instructions at {}", file.display())),
    }
}

/// Whether `file` is one the page may hand to the system to open: this automation's instructions, or
/// a markdown report in its `reports/` (a run wrote it: nothing else there, and no link).
fn may_open(folder: &Path, file: &Path) -> bool {
    let report = file.parent() == Some(folder.join("reports").as_path())
        && file.extension().is_some_and(|e| e == "md");
    (report || file == folder.join("instructions.md"))
        && std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file())
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

impl Desktop {
    /// ⌘K's Automations and the sidebar's: the list, read now.
    pub(crate) fn open_automations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task_board.is_some() {
            self.close_board(window, cx);
        }
        self.leave_page(cx);
        self.page = Some(Page::Automations);
        (self.automations.view, self.automations.deleting) = (View::List, None);
        // The keys are the page's now, not a dock panel's line's.
        (self.queue_typing, self.review_typing) = (None, None);
        self.read_automations(cx);
        self.focus.focus(window);
        cx.notify();
    }

    fn automation(&self, id: &str) -> Option<&Automation> {
        let list = self.automations.read.as_ref()?.as_ref().ok()?;
        list.iter().find(|a| a.id == id)
    }

    /// The list and the starters, and for one automation's page its runs and instructions, read off
    /// the UI thread.
    fn read_automations(&mut self, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        let one = match &self.automations.view {
            View::One(o) => Some(o.id.clone()),
            _ => None,
        };
        cx.spawn(async move |this, cx| {
            let got = (cx.background_executor())
                .spawn(async move {
                    let list = cli
                        .autopilot(&args(&["automation", "list", "--json"]))
                        .and_then(|o| parse(&o));
                    let starters = cli
                        .autopilot(&args(&["automation", "starters", "--json"]))
                        .and_then(|o| parse_starters(&o));
                    let detail = one.map(|id| {
                        let runs = cli
                            .autopilot(&args(&["automation", "log", &id, "--json"]))
                            .and_then(|o| parse_runs(&o));
                        let folder = (list.as_ref().ok())
                            .and_then(|l| l.iter().find(|a| a.id == id))
                            .map(|a| a.folder.clone());
                        (id, runs, folder.map(|f| instructions(Path::new(&f))))
                    });
                    (list, starters, detail)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (list, starters, detail) = got;
                this.automations.read = Some(list);
                match starters {
                    Ok(s) => this.automations.starters = s,
                    Err(e) => this.show(format!("Automations: {e}"), true, cx),
                }
                // A read for a page no longer shown is dropped.
                if let (View::One(o), Some((id, runs, text))) = (&mut this.automations.view, detail)
                    && o.id == id
                {
                    (o.runs, o.instructions) = (Some(runs), text);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Run now, Pause, Resume and Delete: the engine's own command, what it says in the footer, and
    /// the page read again.
    fn automation_do(&mut self, verb: &'static str, id: String, cx: &mut Context<Self>) {
        self.automations.deleting = None;
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let said = (cx.background_executor())
                .spawn(async move { cli.autopilot(&args(&["automation", verb, &id])) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match said {
                    Ok(out) => {
                        if verb == "remove" {
                            this.automations.view = View::List;
                        }
                        let line = out.lines().next().unwrap_or_default().to_string();
                        this.show(line, false, cx)
                    }
                    Err(e) => this.show(format!("Automations: {e}"), true, cx),
                }
                this.read_automations(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Delete takes two clicks: the first asks, on the button itself.
    fn delete_automation(&mut self, id: String, cx: &mut Context<Self>) {
        if self.automations.deleting.as_deref() == Some(&id) {
            return self.automation_do("remove", id, cx);
        }
        self.automations.deleting = Some(id);
        cx.notify();
    }

    fn open_automation(&mut self, id: String, cx: &mut Context<Self>) {
        self.automations.deleting = None;
        self.automations.view = View::One(One {
            id,
            runs: None,
            instructions: None,
        });
        self.read_automations(cx);
        cx.notify();
    }

    fn new_automation(&mut self, cx: &mut Context<Self>) {
        // With one project, it's that one.
        let repos = self.autopilot.as_ref().map_or("", |s| s.repos.as_str());
        let mut repos = repos.split_whitespace();
        let project = match (repos.next(), repos.next()) {
            (Some(only), None) => only.to_string(),
            _ => String::new(),
        };
        self.automations.deleting = None;
        self.automations.view = View::New(Form {
            project,
            ..Default::default()
        });
        cx.notify();
    }

    fn form(&mut self) -> Option<&mut Form> {
        match &mut self.automations.view {
            View::New(f) => Some(f),
            _ => None,
        }
    }

    /// The schedule shown back: its cron fields and next runs, or why the engine can't read it.
    fn check_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.form() else { return };
        let typed = form.schedule.trim().to_string();
        if typed.is_empty() {
            return;
        }
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let said = (cx.background_executor())
                .spawn({
                    let typed = typed.clone();
                    async move { cli.autopilot(&args(&["automation", "check", &typed])) }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Typed on since: this answer is for another schedule.
                if let Some(f) = this.form()
                    && f.schedule.trim() == typed
                {
                    f.said = Some(said.map(|o| o.trim_end().replace('\n', " · ")));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Create: `automation add` with the form's fields; then its page, where an empty one says what it
    /// waits for.
    fn create_automation(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.form() else { return };
        if form.saving {
            return;
        }
        let add = match form.add_args() {
            Ok(a) => a,
            Err(e) => {
                form.said = Some(Err(e));
                return cx.notify();
            }
        };
        form.saving = true;
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let said = (cx.background_executor())
                .spawn(async move { cli.autopilot(&add) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match said {
                    Ok(out) => {
                        let line = out.lines().next().unwrap_or_default().to_string();
                        this.automations.view = match added_id(&line) {
                            Some(id) => View::One(One {
                                id,
                                runs: None,
                                instructions: None,
                            }),
                            None => View::List,
                        };
                        this.show(line, false, cx);
                        this.read_automations(cx);
                    }
                    Err(e) => {
                        if let Some(f) = this.form() {
                            (f.saving, f.said) = (false, Some(Err(e)));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Its instructions or a run's report, in the app the Mac opens markdown with.
    fn open_automation_file(&mut self, folder: String, file: PathBuf, cx: &mut Context<Self>) {
        match may_open(Path::new(&folder), &file) {
            true => cx.open_with_system(&file),
            false => self.show(format!("{} isn't there", file.display()), true, cx),
        }
    }

    /// The page's keys: in New automation they're the form's (`type_key`: Tab to the next field, ↵
    /// creates, Escape empties the field, then goes back); elsewhere Escape alone, from one
    /// automation to the list, from the list to the selection.
    pub(crate) fn automations_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(form) = self.form() else {
            if k.key != "escape" || k.modifiers.modified() {
                return false;
            }
            self.automations.deleting = None;
            match self.automations.view {
                View::One(_) => {
                    self.automations.view = View::List;
                    self.read_automations(cx);
                }
                _ => self.leave_page(cx),
            }
            cx.notify();
            return true;
        };
        let at = form.at;
        match type_key(form.field(at), k) {
            Typed::Send => self.create_automation(cx),
            Typed::Leave if k.key == "tab" => {
                let i = Field::ALL.iter().position(|f| *f == at).unwrap_or(0);
                let n = Field::ALL.len();
                form.at = Field::ALL[if k.modifiers.shift { i + n - 1 } else { i + 1 } % n];
                if at == Field::Schedule {
                    self.check_schedule(cx);
                }
            }
            Typed::Leave => self.automations.view = View::List,
            Typed::Paste => {
                let text = cx.read_from_clipboard().and_then(|c| c.text());
                let line = text.as_deref().and_then(|t| t.lines().next());
                form.field(at).push_str(line.unwrap_or_default());
            }
            Typed::Edited => {
                // One line each: ⇧↵ is no new line here.
                form.field(at).retain(|ch| ch != '\n');
                if at == Field::Schedule {
                    form.said = None;
                }
            }
            Typed::NotMine => return false,
        }
        cx.notify();
        true
    }

    /// The footer's keys while the page shows.
    pub(crate) fn automations_keys_line(&self) -> &'static str {
        match self.automations.view {
            View::List => "click a name for its page · Esc back",
            View::New(_) => "Tab next field · ↵ create · Esc clear, then back",
            View::One(_) => "Esc back to the list",
        }
    }

    pub(crate) fn automations_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let (header, body) = match &self.automations.view {
            View::List => self.automations_list(cx),
            View::New(form) => self.automation_form(form, cx),
            View::One(one) => self.automation_page(one, cx),
        };
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p(px(3.))
            .child(block(header, body).flex_1())
            .into_any_element()
    }

    fn automations_body(&self) -> Stateful<Div> {
        div()
            .id("automations")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .pb(px(12.))
    }

    /// Run now, Pause or Resume, and Delete, for a row and for one automation's page.
    fn automation_buttons(&self, a: &Automation, at: usize, cx: &mut Context<Self>) -> Div {
        let (id, paused) = (a.id.clone(), a.state == "paused");
        let asked = self.automations.deleting.as_deref() == Some(a.id.as_str());
        let turn = if paused { "resume" } else { "pause" };
        div()
            .flex()
            .flex_none()
            .gap(px(6.))
            .child(
                button(("auto-run", at), "Run now", false, !a.running).on_click(cx.listener({
                    let id = id.clone();
                    move |this, _: &ClickEvent, _, cx| this.automation_do("run", id.clone(), cx)
                })),
            )
            .child(
                button(
                    ("auto-turn", at),
                    if paused { "Resume" } else { "Pause" },
                    false,
                    true,
                )
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _: &ClickEvent, _, cx| this.automation_do(turn, id.clone(), cx)
                })),
            )
            .child(
                button(
                    ("auto-delete", at),
                    if asked { "Delete for good?" } else { "Delete" },
                    false,
                    true,
                )
                .when(asked, |b| b.border_color(c(RED)).text_color(c(RED)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.delete_automation(id.clone(), cx)
                })),
            )
    }

    fn automations_list(&self, cx: &mut Context<Self>) -> (Div, Stateful<Div>) {
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child("Automations")
            .child(
                div()
                    .text_color(c(DIM))
                    .child("times are this Mac's local time"),
            )
            .child(div().flex_1())
            .child(
                button("auto-new", "New automation", false, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.new_automation(cx))),
            )
            .child(
                button("auto-done", "Done", true, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.leave_page(cx))),
            );
        let body = self.automations_body();
        let body = match &self.automations.read {
            None => body.child(div().py(px(12.)).text_color(c(DIM)).child("Reading…")),
            Some(Err(e)) => body.child(div().py(px(12.)).text_color(c(RED)).child(e.clone())),
            Some(Ok(list)) if list.is_empty() => body.child(
                div().py(px(12.)).text_color(c(DIM)).child(
                    "No automations yet. New automation starts one from a starter (a daily digest, a CI triage…) or from nothing.",
                ),
            ),
            Some(Ok(list)) => body.children(list.iter().enumerate().map(|(i, a)| {
                let (state, color) = state_of(a);
                let id = a.id.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id(("auto-open", i))
                                            .cursor_pointer()
                                            .truncate()
                                            .text_color(c(BRIGHT))
                                            .hover(|s| s.text_color(c(LIME)))
                                            .child(a.name.clone())
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    this.open_automation(id.clone(), cx)
                                                },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(12.))
                                            .text_color(c(color))
                                            .child(state),
                                    )
                                    .when_some((!a.why.is_empty()).then(|| a.why.clone()), |d, why| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.))
                                                .text_color(c(AMBER))
                                                .child(why),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(c(DIM))
                                    .child(about(a)),
                            ),
                    )
                    .child(self.automation_buttons(a, i, cx))
            })),
        };
        let body = body.child(div().pt(px(16.)).text_size(px(12.)).text_color(c(DIM)).child(
            "A run that was due while the Mac slept or the agent was off runs once when it's back. After 5 failed runs in a row an automation pauses itself. blockodile automation does the same from a terminal.",
        ));
        (header, body)
    }

    fn automation_form(&self, form: &Form, cx: &mut Context<Self>) -> (Div, Stateful<Div>) {
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child("New automation")
            .child(div().flex_1())
            .child(
                button(
                    "auto-create",
                    if form.saving { "Creating…" } else { "Create" },
                    true,
                    !form.saving,
                )
                .flex_none()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.create_automation(cx))),
            )
            .child(
                button("auto-cancel", "Cancel", false, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.automations.view = View::List;
                        cx.notify()
                    })),
            );
        let label = |s: &'static str| {
            div()
                .w(px(90.))
                .flex_none()
                .text_size(px(12.))
                .text_color(c(DIM))
                .child(s)
        };
        let mut from = div().flex().flex_wrap().gap(px(6.)).child(
            button("auto-empty", "Empty", form.starter.is_none(), true).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    if let Some(f) = this.form() {
                        f.pick(None);
                    }
                    cx.notify()
                },
            )),
        );
        for (i, s) in self.automations.starters.iter().enumerate() {
            let picked = form.starter.as_deref() == Some(s.key.as_str());
            let starter = s.clone();
            from = from.child(button(("auto-starter", i), &s.name, picked, true).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(f) = this.form() {
                        f.pick(Some(&starter));
                    }
                    this.check_schedule(cx);
                    cx.notify()
                }),
            ));
        }
        let about = (self.automations.starters.iter())
            .find(|s| form.starter.as_deref() == Some(s.key.as_str()))
            .map_or(
                "No prompt yet: it's added paused, and Edit instructions on its page opens its instructions.md.".to_string(),
                |s| format!("{}. Its prompt becomes the instructions, yours to edit on its page.", s.description),
            );
        let mut body = self
            .automations_body()
            .child(
                div()
                    .flex()
                    .items_center()
                    .pt(px(12.))
                    .child(label("Start from"))
                    .child(from),
            )
            .child(
                div()
                    .pl(px(90.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .text_size(px(12.))
                    .text_color(c(DIM))
                    .child(about),
            );
        for (i, f) in Field::ALL.into_iter().enumerate() {
            let (text, typing) = (form.text(f), form.at == f);
            let caret = if typing { "▏" } else { "" };
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .py(px(4.))
                    .child(label(f.label()))
                    .child(
                        div()
                            .id(("auto-field", i))
                            .flex_1()
                            .min_w_0()
                            .px(px(10.))
                            .py(px(6.))
                            .bg(c(SIDE))
                            .border_1()
                            .border_color(if typing { rgba(FOCUS) } else { c(LINE2) })
                            .rounded(px(6.))
                            .truncate()
                            .map(|d| match text.is_empty() {
                                true => d.text_color(c(DIM)).child(format!("{caret}{}", f.hint())),
                                false => d.text_color(c(BRIGHT)).child(format!("{text}{caret}")),
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                (this.queue_typing, this.review_typing) = (None, None);
                                let left =
                                    this.form().map(|form| std::mem::replace(&mut form.at, f));
                                if left == Some(Field::Schedule) && f != Field::Schedule {
                                    this.check_schedule(cx);
                                }
                                this.focus.focus(window);
                                cx.notify()
                            })),
                    ),
            );
            if f == Field::Project {
                let repos = self.autopilot.as_ref().map_or("", |s| s.repos.as_str());
                let mut yours = div().flex().flex_wrap().gap(px(6.)).pl(px(90.)).pb(px(4.));
                for (n, repo) in repos.split_whitespace().enumerate() {
                    let pick = repo.to_string();
                    yours = yours.child(
                        button(("auto-repo", n), repo, form.project.trim() == repo, true).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(form) = this.form() {
                                    form.project = pick.clone();
                                }
                                cx.notify()
                            }),
                        ),
                    );
                }
                body = body.child(yours);
            }
        }
        let body = body
            .children(form.said.as_ref().map(|said| {
                let (text, color) = match said {
                    Ok(t) => (t.clone(), FG),
                    Err(e) => (e.clone(), RED),
                };
                div()
                    .pl(px(90.))
                    .pt(px(8.))
                    .text_color(c(color))
                    .child(text)
            }))
            .child(
                div()
                    .pl(px(90.))
                    .pt(px(12.))
                    .text_size(px(12.))
                    .text_color(c(DIM))
                    .child(
                        "Times are this Mac's local time. A schedule with no time runs at 09:00.",
                    ),
            );
        (header, body)
    }

    fn automation_page(&self, one: &One, cx: &mut Context<Self>) -> (Div, Stateful<Div>) {
        let a = self.automation(&one.id);
        let mut header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child(
                button("auto-back", "‹ Automations", false, true)
                    .flex_none()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        (this.automations.view, this.automations.deleting) = (View::List, None);
                        this.read_automations(cx);
                        cx.notify()
                    })),
            )
            .child(
                div()
                    .truncate()
                    .child(a.map_or(one.id.clone(), |a| a.name.clone())),
            );
        if let Some(a) = a {
            let (state, color) = state_of(a);
            let (folder, file) = (
                a.folder.clone(),
                Path::new(&a.folder).join("instructions.md"),
            );
            header = header
                .child(div().flex_none().text_color(c(color)).child(state))
                .child(div().flex_1())
                .child(self.automation_buttons(a, 0, cx))
                .child(
                    button("auto-edit", "Edit instructions", false, true)
                        .flex_none()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_automation_file(folder.clone(), file.clone(), cx)
                        })),
                );
        } else {
            header = header.child(div().flex_1());
        }
        let header = header.child(
            button("auto-done", "Done", true, true)
                .flex_none()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.leave_page(cx))),
        );
        let body = self.automations_body();
        let Some(a) = a else {
            let says = match &self.automations.read {
                None => ("Reading…".to_string(), DIM),
                Some(Err(e)) => (e.clone(), RED),
                Some(Ok(_)) => (format!("No automation \"{}\" anymore", one.id), DIM),
            };
            return (
                header,
                body.child(div().py(px(12.)).text_color(c(says.1)).child(says.0)),
            );
        };
        let title = |s: &'static str| {
            div()
                .pt(px(16.))
                .pb(px(6.))
                .text_size(px(12.))
                .text_color(c(DIM))
                .child(s)
        };
        let when = match a.cron.as_str() {
            "" => format!("{} (the engine can't read it)", a.schedule),
            cron if cron == a.schedule => format!("{cron}, this Mac's local time"),
            cron => format!("{} ({cron}, this Mac's local time)", a.schedule),
        };
        let model = match a.model.as_str() {
            "" => "the agent's own model".to_string(),
            m => format!("model {m}"),
        };
        let mut body = body
            .children((!a.description.is_empty()).then(|| {
                div().pt(px(12.)).child(a.description.clone())
            }))
            .child(
                div()
                    .pt(px(8.))
                    .text_color(c(DIM))
                    .child(format!("{} · {when} · {model}", a.project)),
            )
            .child(div().pt(px(4.)).text_color(c(DIM)).child(match (
                a.running,
                a.next_at.as_str(),
            ) {
                (true, _) => "A run of it is waiting or under way: the Queue has it".to_string(),
                (_, "") => "No next run".to_string(),
                (_, at) => format!("Next run {at}"),
            }))
            .children((!a.why.is_empty()).then(|| {
                div().pt(px(4.)).text_color(c(AMBER)).child(a.why.clone())
            }))
            .child(title("Instructions"))
            .child(
                div()
                    .id("auto-instructions")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .px(px(10.))
                    .py(px(8.))
                    .bg(c(SIDE))
                    .border_1()
                    .border_color(c(LINE2))
                    .rounded(px(6.))
                    .map(|d| match &one.instructions {
                        None => d.text_color(c(DIM)).child("Reading…"),
                        Some(Err(e)) => d.text_color(c(RED)).child(e.clone()),
                        Some(Ok(t)) if t.trim().is_empty() => d.text_color(c(DIM)).child(
                            "Nothing yet: Edit instructions opens the file. Write what each run should do, then Resume.",
                        ),
                        Some(Ok(t)) => d.children(t.lines().map(|l| {
                            div().min_h(px(16.)).child(l.to_string())
                        })),
                    }),
            )
            .child(title("Runs"));
        body = match &one.runs {
            None => body.child(div().text_color(c(DIM)).child("Reading…")),
            Some(Err(e)) => body.child(div().text_color(c(RED)).child(e.clone())),
            Some(Ok(runs)) if runs.is_empty() => body.child(
                div()
                    .text_color(c(DIM))
                    .child("No runs yet. Run now starts one, whatever its schedule says."),
            ),
            Some(Ok(runs)) => body.children(runs.iter().enumerate().map(|(i, r)| {
                let color = match r.status.as_str() {
                    "done" => FG,
                    "failed" => RED,
                    _ => AMBER,
                };
                let cell = |s: String, w: f32| div().w(px(w)).flex_none().child(s);
                let by = if r.by == "you" { "Run now" } else { "schedule" };
                let (folder, report) = (a.folder.clone(), PathBuf::from(&r.report));
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(c(LINE))
                    .child(cell(r.at.clone(), 130.))
                    .child(cell(r.status.clone(), 70.).text_color(c(color)))
                    .child(cell(time(r.seconds.max(0) as u64), 60.))
                    .child(cell(money(r.cost), 60.))
                    .child(cell(by.into(), 70.).text_color(c(DIM)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c(DIM))
                            .child(r.note.clone()),
                    )
                    .children((!r.report.is_empty()).then(|| {
                        button(("auto-report", i), "Open report", false, true)
                            .flex_none()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_automation_file(folder.clone(), report.clone(), cx)
                            }))
                    }))
            })),
        };
        let body = body.child(div().pt(px(16.)).text_size(px(12.)).text_color(c(DIM)).child(format!(
            "Its folder: {}. Reports are in reports/, what a run leaves for the next in memory/. Name, schedule and model: blockodile automation edit {}.",
            a.folder, a.id
        )));
        (header, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[{"id":"daily-digest","name":"Daily digest","description":"What changed","project":"acme/web","schedule":"daily at 9am","cron":"0 9 * * *","model":"","state":"active","why":"","nextAt":"Wed 16 Dec 09:00","running":false,"last":{"status":"done","at":"Tue 15 Dec 09:00"},"folder":"/c/automations/daily-digest"},
      {"id":"nightly","name":"Nightly","description":"","project":"acme/api","schedule":"0 2 * * *","cron":"0 2 * * *","model":"sonnet","state":"paused","why":"Paused itself after 5 failed runs in a row","nextAt":"","running":false,"last":null,"folder":"/c/automations/nightly"},
      {"id":"ci","name":"CI","project":"acme/api","schedule":"hourly","state":"failed","running":true,"last":{"status":"failed","at":"Tue 15 Dec 10:00"},"folder":"/c/automations/ci"}]"#;

    #[test]
    fn the_engines_list_reads_with_each_ones_state_next_and_last_run() {
        let list = parse(LIST).unwrap();
        assert_eq!(
            list.iter().map(state_of).collect::<Vec<_>>(),
            vec![("Active", LIME), ("Paused", AMBER), ("Failed", RED)]
        );
        assert_eq!(
            about(&list[0]),
            "acme/web · daily at 9am · next Wed 16 Dec 09:00 · last run done Tue 15 Dec 09:00"
        );
        // Paused: no next run; never run: said so. One with a run under way says that, not its last.
        assert_eq!(
            about(&list[1]),
            "acme/api · 0 2 * * * · no next run · no run yet"
        );
        assert_eq!(
            about(&list[2]),
            "acme/api · hourly · no next run · running now"
        );
        assert_eq!(list[1].why, "Paused itself after 5 failed runs in a row");
        assert!(
            parse("not json")
                .unwrap_err()
                .starts_with("automations aren't readable")
        );
    }

    #[test]
    fn its_runs_and_the_starters_read() {
        let runs = parse_runs(
            r#"[{"started":"2026-12-15T07:00:00Z","finished":"2026-12-15T07:02:10Z","status":"done","cost":0.42,"note":"DONE — digest written","by":"schedule","report":"/c/automations/daily-digest/reports/2026-12-15-0900.md","at":"Tue 15 Dec 09:00","seconds":130},
              {"status":"failed","at":"Mon 14 Dec 09:00","by":"you"}]"#,
        )
        .unwrap();
        assert_eq!(
            (time(runs[0].seconds as u64), money(runs[0].cost)),
            ("2m".into(), "$0.42".into())
        );
        assert_eq!((runs[1].by.as_str(), runs[1].report.as_str()), ("you", ""));
        let starters = parse_starters(
            r#"[{"key":"digest","name":"Daily status digest","schedule":"weekdays at 9am","description":"What changed"}]"#,
        )
        .unwrap();
        assert_eq!(starters[0].key, "digest");
    }

    #[test]
    fn the_form_gives_add_its_arguments_or_says_what_is_missing() {
        let mut form = Form::default();
        assert_eq!(form.add_args().unwrap_err(), "Give it a name");
        form.name = " --evil ".into();
        assert_eq!(form.add_args().unwrap_err(), "Which project: owner/repo");
        form.project = "acme/web".into();
        assert!(form.add_args().unwrap_err().starts_with("When:"));
        form.schedule = "every Monday at 9am".into();
        // The name rides behind --name, so one that looks like an option is still a name.
        assert_eq!(
            form.add_args().unwrap(),
            args(&[
                "automation",
                "add",
                "--name",
                "--evil",
                "--project",
                "acme/web",
                "--schedule",
                "every Monday at 9am"
            ])
        );
        // A starter fills the name and the schedule, which stay yours to change.
        let starter = Starter {
            key: "digest".into(),
            name: "Daily status digest".into(),
            schedule: "weekdays at 9am".into(),
            description: String::new(),
        };
        form.pick(Some(&starter));
        form.schedule = "daily".into();
        form.model = "sonnet".into();
        let add = form.add_args().unwrap();
        assert_eq!(add[3], "Daily status digest");
        assert_eq!(
            add[6..],
            args(&[
                "--schedule",
                "daily",
                "--model",
                "sonnet",
                "--starter",
                "digest"
            ])
        );
        // Empty again: what's typed stays, the starter goes.
        form.pick(None);
        assert_eq!(
            (form.starter.as_deref(), form.name.as_str()),
            (None, "Daily status digest")
        );
    }

    #[test]
    fn the_answer_of_add_names_the_new_one() {
        assert_eq!(
            added_id(
                "added daily-digest: 0 9 * * * (this Mac's local time), next Wed 16 Dec 09:00"
            ),
            Some("daily-digest".into())
        );
        assert_eq!(
            added_id("added nightly, paused until it has instructions: write them in /x"),
            Some("nightly".into())
        );
        assert_eq!(added_id("there is an automation \"x\" already"), None);
    }

    #[test]
    fn only_its_instructions_and_its_reports_open() {
        let dir = std::env::temp_dir().join(format!("blockodile-auto-{}", std::process::id()));
        let folder = dir.join("digest");
        std::fs::create_dir_all(folder.join("reports")).unwrap();
        std::fs::write(folder.join("instructions.md"), "Summarise.\n").unwrap();
        std::fs::write(folder.join("reports/2026-12-15-0900.md"), "# Report").unwrap();
        std::fs::write(folder.join("reports/run.command"), "echo").unwrap();
        std::fs::write(dir.join("elsewhere.md"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere.md"), folder.join("reports/link.md"))
            .unwrap();
        assert_eq!(instructions(&folder).unwrap(), "Summarise.\n");
        assert!(may_open(&folder, &folder.join("instructions.md")));
        assert!(may_open(
            &folder,
            &folder.join("reports/2026-12-15-0900.md")
        ));
        // Not a script a run left there, a file outside the folder, a link, or one that's gone.
        assert!(!may_open(&folder, &folder.join("reports/run.command")));
        assert!(!may_open(&folder, &dir.join("elsewhere.md")));
        assert!(!may_open(&folder, &folder.join("reports/link.md")));
        assert!(!may_open(&folder, &folder.join("reports/gone.md")));
        assert!(instructions(&dir.join("none")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

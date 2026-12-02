//! A project's own page in Settings (#154): its folder, its repository, whether Autopilot works on
//! its tickets, and its own time limit and review rules. Nothing new is stored: each row reads and
//! writes a setting of Autopilot's that is kept by project (`repos`, `runMinutesByRepo`,
//! `reviewRulesByRepo`), so a change waits for the owner's approval as any of them does.

use gpui::prelude::FluentBuilder;
use gpui::{
    ClickEvent, Context, Div, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::Value;

use crate::settings_view::{Page, note, read_autopilot, setting, word};
use crate::{AMBER, BRIGHT, DIM, Desktop, HOVER, LIME, RED, c, model};

/// A row of a project's page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Row {
    Folder,
    Repository,
    Tickets,
    Minutes,
    Rules,
}

/// The page's rows: a folder with no GitHub repository has only itself to show.
pub(crate) fn rows(github: bool) -> &'static [Row] {
    match github {
        true => &[
            Row::Folder,
            Row::Repository,
            Row::Tickets,
            Row::Minutes,
            Row::Rules,
        ],
        false => &[Row::Folder],
    }
}

/// A by-project setting: its key, what its entries are joined with, and the mark between a
/// project and its value, as autopilot.sh's `run_limit` and `review_rules` read them
/// (`owner/repo=60 ABC=45`, `owner/repo: no debug logs | ABC: every fix has a test`).
type ByProject = (&'static str, &'static str, &'static str);
const MINUTES: ByProject = ("runMinutesByRepo", " ", "=");
const RULES: ByProject = ("reviewRulesByRepo", " | ", ": ");

/// The setting's entries, cut where bash cuts them: pairs at any blank, rules at " | " and at a
/// line's end (a config.env value on two lines).
fn entries(list: &str, by: ByProject) -> Vec<&str> {
    match by == MINUTES {
        true => list.split_whitespace().collect(),
        false => (list.lines().flat_map(|l| l.split(by.1)))
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .collect(),
    }
}

/// An entry's value when it is `repo`'s.
fn value_of<'a>(entry: &'a str, by: ByProject, repo: &str) -> Option<&'a str> {
    entry.strip_prefix(repo)?.strip_prefix(by.2)
}

/// `repo`'s own value in a by-project setting, as its runs get it: of a project listed twice the
/// last time limit, and its rules joined.
fn own(list: &str, by: ByProject, repo: &str) -> Option<String> {
    let mine: Vec<&str> = (entries(list, by).into_iter())
        .filter_map(|e| value_of(e, by, repo))
        .collect();
    match by == MINUTES {
        true => mine.last().map(|m| m.to_string()),
        false => (!mine.is_empty()).then(|| mine.join("; ")),
    }
}

/// The setting with `repo`'s value set to `value` (empty: none of its own), in its entry's place,
/// the others' kept as they are and in their order.
fn with_own(list: &str, by: ByProject, repo: &str, value: &str) -> String {
    let new = (!value.is_empty()).then(|| format!("{repo}{}{value}", by.2));
    let (mut placed, mut out) = (false, Vec::new());
    for e in entries(list, by) {
        match value_of(e, by, repo) {
            None => out.push(e.to_string()),
            Some(_) if !placed => {
                placed = true;
                out.extend(new.clone());
            }
            // A second entry of its own goes: the one written is the one that applies.
            Some(_) => {}
        }
    }
    if !placed {
        out.extend(new);
    }
    out.join(by.1)
}

/// What a save writes for `repo`: none when its own value is `value` already, wherever it is
/// listed. The same again would change nothing but the file's hash, which stops Autopilot.
fn change(list: &str, by: ByProject, repo: &str, value: &str) -> Option<String> {
    (own(list, by, repo).unwrap_or_default() != value).then(|| with_own(list, by, repo, value))
}

/// Whether Autopilot sourced config.env for its snapshot: not before the first approval, nor while
/// config.env itself waits for one (the guard's only absolute path beside the settings' own line).
/// Its values read as empty then, and a write from them would hide config.env's other projects.
fn sourced(g: &model::Guards) -> bool {
    !g.fresh && !(g.changed.iter()).any(|c| c.starts_with('/') && !c.ends_with("#autopilot"))
}

/// The settings a project's page goes by, each as it is in force.
#[derive(Debug, PartialEq)]
struct InForce {
    tracker: String,
    repos: String,
    minutes: String,
    rules: String,
}

/// Each of them as it is in force: settings.json's where it is set there (approved or still
/// waiting), else what Autopilot sourced from config.env. An error where that can't be told.
fn in_force(autopilot: &Value, s: &model::Snapshot) -> Result<InForce, String> {
    let read = |key: &str, from_config: Option<&str>| match autopilot.get(key) {
        Some(v) if !v.is_null() => Ok(word(Some(v))),
        _ if !sourced(&s.guards) => {
            Err("Approve Autopilot's changes first: config.env isn't read until then".to_string())
        }
        // An older autopilot.sh's json doesn't say them.
        _ => from_config.map(String::from).ok_or_else(|| {
            "This Autopilot doesn't say each project's own settings yet: update it".to_string()
        }),
    };
    Ok(InForce {
        tracker: read("tickets", Some(&s.tracker))?,
        repos: read("repos", Some(&s.repos))?,
        minutes: read(MINUTES.0, s.run_minutes_by_repo.as_deref())?,
        rules: read(RULES.0, s.review_rules_by_repo.as_deref())?,
    })
}

/// The name a project's own entries go by: `repos`'s spelling of `repo`, where it is listed.
/// Autopilot matches a project letter for letter against GitHub's own name, which a clone's
/// remote needn't have (a rename, another letter case); switching its tickets on writes GitHub's.
// shortcut: a `repos` typed by hand in another letter case than GitHub's is taken as it is;
// compare without case in autopilot.sh's run_limit and review_rules if that bites.
fn name_in<'a>(repos: &'a str, repo: &str) -> Option<&'a str> {
    let plain = |r: &&str| (r.chars()).all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c));
    (repos.split_whitespace())
        .find(|r| r.eq_ignore_ascii_case(repo))
        .filter(plain)
}

/// Whether Autopilot works on `repo`'s tickets: a tracker is set, and the repository is listed or
/// none is (with none listed it works in every one).
fn works_on(tracker: &str, repos: &str, repo: &str) -> bool {
    !tracker.is_empty() && (repos.trim().is_empty() || model::listed(repos, repo))
}

/// What a click on the tickets' switch does.
#[derive(Debug, PartialEq)]
enum Flip {
    /// What the Board's Show GitHub issues does: GitHub as the tracker, the repository listed.
    On,
    /// Its repository out of `repos`.
    Off,
    /// On because no repository is listed: nothing to take out.
    Every,
    /// Off under Jira or Linear: Show GitHub issues has nothing to write there.
    OtherTracker,
}

fn flip(tracker: &str, repos: &str, repo: &str) -> Flip {
    match works_on(tracker, repos, repo) {
        true if repos.trim().is_empty() => Flip::Every,
        true => Flip::Off,
        false if model::issues_off(tracker, repos, repo) => Flip::On,
        false => Flip::OtherTracker,
    }
}

/// `repos` without `repo`, a list kept a list. Refused for the only one listed: with none,
/// Autopilot takes tickets from every repository.
fn repos_without(autopilot: &Value, repos: &str, repo: &str) -> Result<Value, String> {
    let other = |r: &str| !r.eq_ignore_ascii_case(repo);
    let left: Value = match autopilot.get("repos") {
        Some(Value::Array(a)) => (a.iter())
            .filter(|r| r.as_str().is_none_or(other))
            .cloned()
            .collect(),
        _ => {
            let left: Vec<&str> = repos.split_whitespace().filter(|r| other(r)).collect();
            left.join(" ").into()
        }
    };
    match word(Some(&left)).is_empty() {
        true => Err(format!(
            "Nothing changed: {repo} is the only repository listed, and with none Autopilot works \
             in every one. Clear the tracker in Settings → Tracker to stop its tickets"
        )),
        false => Ok(left),
    }
}

/// What is typed for a project's row, as the setting takes it: whole minutes (0: no limit), or
/// rules on one line that can't be read as the separator. Empty: none of its own.
fn typed(row: Row, text: &str) -> Result<String, String> {
    let t = text.trim();
    if crate::modules::hides(t) {
        return Err("Plain characters on one line only".into());
    }
    match row {
        Row::Minutes if t.is_empty() => Ok(String::new()),
        // As digits: run_limit takes nothing else.
        Row::Minutes => match t.parse::<u64>() {
            Ok(n) if n < 1_000_000_000 => Ok(n.to_string()),
            _ => Err("Whole minutes (0: no limit)".into()),
        },
        // At either end too: joined to the next project's entry it would cut that one off.
        Row::Rules if format!(" {t} ").contains(" | ") => {
            Err("\" | \" separates projects there: write the rules without it".into())
        }
        _ => Ok(t.to_string()),
    }
}

impl Desktop {
    /// The projects with a page in Settings: each one's workspace and name, in the sidebar's order.
    pub(crate) fn settings_projects(&self) -> Vec<(String, String)> {
        (self.herdr.projects(&[]).into_iter())
            .map(|(w, _)| (w.workspace_id.clone(), w.label.clone()))
            .collect()
    }

    /// Settings on project `w`'s page (its menu's Project settings, ⌘K's).
    pub(crate) fn open_project_settings(
        &mut self,
        w: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
        if let Some(page) = self.settings.as_mut() {
            page.open_project(w);
        }
    }

    /// The project page shown is of a project still in the window: its workspace.
    fn shown_project(&self, page: &Page) -> Option<String> {
        let w = page.project.as_ref()?;
        (self.settings_projects().iter().any(|(id, _)| id == w)).then(|| w.clone())
    }

    /// The rows of the project page shown: none for a project that left the window.
    pub(crate) fn project_rows(&self, page: &Page) -> &'static [Row] {
        match self.shown_project(page) {
            Some(w) => rows(self.project_web(&w).is_some()),
            None => &[],
        }
    }

    /// The settings in force (`in_force`), or why they can't be told now: settings.json has a
    /// problem, or Autopilot's own were never read, or not at its last try.
    fn settings_in_force(&self, page: &Page) -> Result<InForce, String> {
        let a = page.autopilot.as_ref().map_err(Clone::clone)?;
        if let Some(why) = &self.autopilot_error {
            return Err(why.clone());
        }
        let unread = "Autopilot's settings aren't read yet: try again in a moment";
        in_force(a, self.autopilot.as_ref().ok_or(unread)?)
    }

    /// The same from the file as it is now: a hand edit since Settings opened counts.
    fn fresh(&mut self) -> Result<InForce, String> {
        let page = self.settings.as_mut().ok_or("Settings closed")?;
        page.autopilot = read_autopilot();
        let page = self.settings.as_ref().ok_or("Settings closed")?;
        self.settings_in_force(page)
    }

    /// ↵ or a click on row `row` of a project's page.
    pub(crate) fn choose_project(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(w) = (self.settings.as_ref()).and_then(|p| self.shown_project(p)) else {
            return;
        };
        let web = self.project_web(&w);
        let Some(&row) = rows(web.is_some()).get(row) else {
            return;
        };
        match (row, web) {
            (Row::Folder, _) => match self.project_folder(&w).map(String::from) {
                Some(folder) => self.reveal(folder, cx),
                None => self.show("Its folder isn't known yet".into(), true, cx),
            },
            (Row::Repository, Some((_, url))) => self.open_web(&url, cx),
            (Row::Tickets, Some((repo, _))) => self.toggle_tickets(&w, repo, cx),
            (_, Some((repo, _))) => self.type_own(row, &repo, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The switch: on writes what the Board's Show GitHub issues writes, off takes only this
    /// repository out of `repos`.
    fn toggle_tickets(&mut self, w: &str, repo: String, cx: &mut Context<Self>) {
        // One at a time: a second would be dropped by `turn_on_issues` with nothing said.
        if self.tickets_turning_on() {
            let why = "Still setting up the last one: try again in a moment";
            return self.show(why.into(), true, cx);
        }
        let now = match self.fresh() {
            Ok(now) => now,
            Err(why) => return self.show(why, true, cx),
        };
        match flip(&now.tracker, &now.repos, &repo) {
            Flip::On => {
                let folder = self.project_folder(w).unwrap_or_default().to_string();
                self.turn_on_issues(repo, folder, cx)
            }
            Flip::Every => {
                let why = "No repository is listed, so Autopilot works in every one: list the \
                           ones it may work in, in Settings → Tracker";
                self.show(why.into(), true, cx)
            }
            // The whole value to type: Tracker's field starts from settings.json's alone.
            Flip::OtherTracker => {
                let (tracker, all) = (&now.tracker, format!("{} {repo}", now.repos));
                let why = format!(
                    "Tickets come from {tracker}: set repos to \"{}\" in Settings → Tracker",
                    all.trim()
                );
                self.show(why, true, cx)
            }
            Flip::Off => {
                let left = (self.settings.as_ref())
                    .and_then(|p| p.autopilot.as_ref().ok())
                    .map(|a| repos_without(a, &now.repos, &repo));
                match left {
                    Some(Ok(left)) => {
                        self.write_autopilot("repos", left, cx);
                    }
                    Some(Err(why)) => self.show(why, true, cx),
                    None => {}
                }
            }
        }
    }

    /// Why a project's own time limit and rules can't be set while `repos` doesn't name it.
    fn unnamed(repos: &str, repo: &str) -> String {
        match repos.trim().is_empty() {
            true => format!(
                "List {repo} in Settings → Tracker's repos first: its own settings go by the name \
                 it has there"
            ),
            false => {
                "Switch its tickets on first: its own settings go by the name repos has for it"
                    .into()
            }
        }
    }

    /// Opens the field of the Time limit or the Review rules on what the project has of its own.
    fn type_own(&mut self, row: Row, repo: &str, cx: &mut Context<Self>) {
        let now = match self.fresh() {
            Ok(now) => now,
            Err(why) => return self.show(why, true, cx),
        };
        let Some(name) = name_in(&now.repos, repo) else {
            return self.show(Self::unnamed(&now.repos, repo), true, cx);
        };
        let has = match row {
            Row::Minutes => own(&now.minutes, MINUTES, name),
            _ => own(&now.rules, RULES, name),
        };
        if let Some(page) = self.settings.as_mut() {
            page.editing = Some(has.unwrap_or_default());
        }
    }

    /// ↵ in the field of row `row`: the project's own value becomes `text`, the other projects'
    /// kept as they are. False while it couldn't be saved: the field stays, with what was typed.
    pub(crate) fn save_own(&mut self, row: usize, text: &str, cx: &mut Context<Self>) -> bool {
        let shown = (self.settings.as_ref()).and_then(|p| {
            let (w, row) = (self.shown_project(p)?, *self.project_rows(p).get(row)?);
            Some((self.project_web(&w)?.0, row))
        });
        let Some((repo, row)) = shown else {
            self.show("That project closed: nothing saved".into(), true, cx);
            return false;
        };
        let now = match typed(row, text).and_then(|v| Ok((v, self.fresh()?))) {
            Ok(now) => now,
            Err(why) => {
                self.show(why, true, cx);
                return false;
            }
        };
        let (value, now) = now;
        let Some(name) = name_in(&now.repos, &repo) else {
            self.show(Self::unnamed(&now.repos, &repo), true, cx);
            return false;
        };
        let (by, list) = match row {
            Row::Minutes => (MINUTES, &now.minutes),
            _ => (RULES, &now.rules),
        };
        match change(list, by, name, &value) {
            Some(new) => self.write_autopilot(by.0, new.into(), cx),
            None => {
                let said = format!("{} is already that: nothing written", by.0);
                self.show(said, false, cx);
                true
            }
        }
    }

    /// The page: the folder, then for a GitHub repository its link, the switch for its tickets and
    /// its own time limit and review rules.
    pub(crate) fn project_page(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.shown_project(page) else {
            return note("This project has no session open now.");
        };
        let name = (self.settings_projects().into_iter())
            .find(|(id, _)| *id == w)
            .map_or_else(String::new, |(_, name)| name);
        let folder = self.project_folder(&w).unwrap_or_default().to_string();
        let web = self.project_web(&w);
        let all = rows(web.is_some());
        let on = |r: Row| all.iter().position(|x| *x == r).is_some_and(|i| page.on(i));
        // A row takes a click anywhere on it, as ↵ on it does.
        let row = |r: Row, s: Div| {
            let i = all.iter().position(|x| *x == r).unwrap_or(0);
            s.id(SharedString::from(format!("settings-project-{i}")))
                .cursor_pointer()
                .when(!page.on(i), |d| d.hover(|d| d.bg(c(HOVER))))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(i, cx)))
        };
        let button = |id: &'static str, label: &str| crate::button(id, label, false, true);
        let list = div().flex().flex_col().gap(px(4.)).child(row(
            Row::Folder,
            setting(
                "Folder",
                &folder,
                on(Row::Folder),
                button("settings-project-reveal", "Show in folder"),
            ),
        ));
        let Some((repo, _)) = web else {
            // Not read yet, not readable, or not GitHub's: said apart, as the Board does.
            let why = match self.repo_read(&folder) {
                None => "Reading this project's repository…".to_string(),
                Some(Err(why)) => format!(
                    "This project's repository couldn't be read ({why}). The Board's Refresh \
                     reads it again."
                ),
                Some(Ok(_)) => "No GitHub repository in this folder: its tickets can't show here, \
                                and nothing else is kept by project."
                    .to_string(),
            };
            return list.child(div().h(px(6.))).child(note(&why));
        };
        // The rows below are the repository's: another project in the window on the same one
        // has them too.
        let shared: Vec<String> = (self.settings_projects().into_iter())
            .filter(|(id, _)| *id != w)
            .filter(|(id, _)| {
                (self.project_web(id)).is_some_and(|(r, _)| r.eq_ignore_ascii_case(&repo))
            })
            .map(|(_, name)| name)
            .collect();
        let also = match shared.is_empty() {
            true => String::new(),
            false => format!(
                " {} is on it too: what is set below is the repository's, so it changes for both.",
                shared.join(", ")
            ),
        };
        let now = self.settings_in_force(page);
        let named = now.as_ref().ok().map(|n| name_in(&n.repos, &repo));
        // A value typed in its row, else what the project has of its own, else what applies. The
        // picked row shows all of it, wrapped.
        let value = |r: Row, has: Option<String>, none: &str| {
            let typing = page.editing.as_ref().filter(|_| on(r));
            let cell = div().w(px(240.));
            match (typing, has) {
                (Some(t), _) => cell
                    .text_color(c(BRIGHT))
                    .border_1()
                    .border_color(c(AMBER))
                    .px(px(4.))
                    .child(format!("{t}▏")),
                (None, Some(v)) => cell
                    .when(!on(r), |d| d.truncate())
                    .text_color(c(LIME))
                    .child(v),
                (None, None) => cell.text_color(c(DIM)).child(none.to_string()),
            }
        };
        let own_of = |by: ByProject| match (&now, named) {
            (Ok(n), Some(Some(name))) => {
                own(if by == MINUTES { &n.minutes } else { &n.rules }, by, name)
            }
            _ => None,
        };
        let minutes = own_of(MINUTES).map(|m| match m.as_str() {
            "0" => "No limit".to_string(),
            m => format!("{m} minutes"),
        });
        // What the two rows say where the project has none of its own, or can't have one yet.
        let none = |of: &str| match named {
            None => "…".to_string(),
            Some(None) => "Its repository isn't in repos yet".to_string(),
            Some(Some(_)) => of.to_string(),
        };
        // Under another tracker a ticket's project is its key, not the repository.
        let other = (now.as_ref().ok())
            .map(|n| n.tracker.as_str())
            .filter(|t| !t.is_empty() && *t != "github");
        let scope = |page: &str| match other {
            Some(t) => format!(
                " For its reviews and fix rounds: a {t} ticket's run goes by its project key, in \
                 Settings → {page}."
            ),
            None => String::new(),
        };
        let tickets = now.as_ref().ok().map(|n| {
            let on = works_on(&n.tracker, &n.repos, &repo);
            let says = match (n.tracker.is_empty(), n.repos.trim().is_empty()) {
                (true, _) => {
                    "Off: no tracker is set. Switching on sets GitHub's and lists this \
                              repository; Autopilot then works only in the repositories listed."
                }
                (false, true) => {
                    "On, as for every repository: none is listed. List the ones it \
                                  may work in, in Settings → Tracker."
                }
                _ => "Its issues show on the board, and runs and reviews may start here.",
            };
            (on, says)
        });
        let busy = tickets.is_none() || self.tickets_turning_on();
        list.child(row(
            Row::Repository,
            setting(
                "Repository",
                &format!("{repo}, read from the folder's origin.{also}"),
                on(Row::Repository),
                button("settings-project-web", "Open on GitHub"),
            ),
        ))
        .child(
            div()
                .mx(px(8.))
                .my(px(4.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(6.))
                .border_1()
                .border_color(c(0x6b5320))
                .text_size(px(11.))
                .text_color(c(AMBER))
                .child("A change below pauses runs until you approve it at the top of the window."),
        )
        // Why the rows below can't be told or changed now, once.
        .when_some(now.as_ref().err(), |d, why| {
            d.child(
                div()
                    .px(px(8.))
                    .text_size(px(11.))
                    .text_color(c(RED))
                    .child(why.clone()),
            )
        })
        .child(row(
            Row::Tickets,
            setting(
                &format!("Work on {name}'s tickets"),
                tickets.map_or("", |t| t.1),
                on(Row::Tickets),
                // Not known, or being set up: dim, as the Queue's switch is.
                crate::switch("settings-project-tickets", tickets.is_some_and(|t| t.0))
                    .when(busy, |d| d.opacity(0.4)),
            ),
        ))
        .child(row(
            Row::Minutes,
            setting(
                "Time limit for one run",
                &format!(
                    "A run that uses it up stops and says what is left. Empty: the same as Runs.{}",
                    scope("Runs")
                ),
                on(Row::Minutes),
                value(Row::Minutes, minutes, &none("Same as Runs")),
            ),
        ))
        .child(row(
            Row::Rules,
            setting(
                "Review rules",
                &format!(
                    "What reviews also look for in this project, after every project's.{}",
                    scope("Reviews")
                ),
                on(Row::Rules),
                value(Row::Rules, own_of(RULES), &none("None of its own")),
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn has(list: &str, by: ByProject, repo: &str) -> Option<String> {
        own(list, by, repo)
    }

    #[test]
    fn a_projects_own_time_limit_leaves_the_others_alone() {
        let list = "a/b=60 ABC=45 a/bc=5";
        assert_eq!(has(list, MINUTES, "a/b").as_deref(), Some("60"));
        assert_eq!(has(list, MINUTES, "ABC").as_deref(), Some("45"));
        assert_eq!(has(list, MINUTES, "a/c"), None);
        assert_eq!(has("", MINUTES, "a/b"), None);
        assert_eq!(
            with_own(list, MINUTES, "a/b", "90"),
            "a/b=90 ABC=45 a/bc=5",
            "in its place; a/bc is another project's"
        );
        assert_eq!(with_own(list, MINUTES, "a/b", ""), "ABC=45 a/bc=5");
        assert_eq!(with_own("", MINUTES, "a/b", "30"), "a/b=30");
        assert_eq!(with_own("a/b=60", MINUTES, "a/b", ""), "");
        assert_eq!(
            with_own(list, MINUTES, "x/y", "0"),
            "a/b=60 ABC=45 a/bc=5 x/y=0"
        );
        // Listed twice: its runs get the last, and a save leaves one.
        assert_eq!(has("a/b=60 a/b=90", MINUTES, "a/b").as_deref(), Some("90"));
        assert_eq!(
            with_own("a/b=60 ABC=1 a/b=90", MINUTES, "a/b", "5"),
            "a/b=5 ABC=1"
        );
    }

    #[test]
    fn a_projects_own_review_rules_leave_the_others_alone() {
        let list = "a/b: no debug logs | ABC: every fix has a test";
        assert_eq!(has(list, RULES, "a/b").as_deref(), Some("no debug logs"));
        assert_eq!(
            has(list, RULES, "ABC").as_deref(),
            Some("every fix has a test")
        );
        assert_eq!(has(list, RULES, "a"), None);
        assert_eq!(
            with_own(list, RULES, "ABC", "tests: always"),
            "a/b: no debug logs | ABC: tests: always"
        );
        assert_eq!(
            with_own(list, RULES, "a/b", ""),
            "ABC: every fix has a test"
        );
        assert_eq!(with_own("", RULES, "a/b", "be brief"), "a/b: be brief");
        // Listed twice: reviews get both, joined.
        assert_eq!(
            has("a/b: x | a/b: y", RULES, "a/b").as_deref(),
            Some("x; y")
        );
    }

    #[test]
    fn a_list_is_cut_where_bash_cuts_it() {
        // `for pair in $RUN_MINUTES_BY_REPO`: any blank, a config.env value on two lines too.
        assert_eq!(has("ABC=45\ta/b=60", MINUTES, "a/b").as_deref(), Some("60"));
        let new = with_own("a/b=60\nABC=45", MINUTES, "a/b", "90");
        let found = (has(&new, MINUTES, "a/b"), has(&new, MINUTES, "ABC"));
        assert_eq!(
            found,
            (Some("90".into()), Some("45".into())),
            "ABC's stays: {new:?}"
        );
        for list in ["a/b: mine\nABC: theirs", "a/b: mine |\nABC: theirs"] {
            let new = with_own(list, RULES, "a/b", "new");
            assert_eq!(has(&new, RULES, "ABC").as_deref(), Some("theirs"), "{new}");
        }
    }

    #[test]
    fn the_same_value_again_writes_nothing() {
        let list = "a/b=60 ABC=45";
        assert_eq!(
            change(list, MINUTES, "a/b", "60"),
            None,
            "wherever it is listed"
        );
        assert_eq!(
            change("ABC=45", MINUTES, "a/b", ""),
            None,
            "none of its own, none typed"
        );
        assert_eq!(
            change(list, MINUTES, "a/b", "90").as_deref(),
            Some("a/b=90 ABC=45")
        );
        assert_eq!(change(list, MINUTES, "ABC", "").as_deref(), Some("a/b=60"));
    }

    #[test]
    fn what_is_typed_for_a_project_is_what_the_setting_takes() {
        assert_eq!(typed(Row::Minutes, " 45 "), Ok("45".into()));
        assert_eq!(typed(Row::Minutes, "0"), Ok("0".into()), "no limit");
        assert_eq!(
            typed(Row::Minutes, ""),
            Ok(String::new()),
            "the same as Runs"
        );
        assert_eq!(
            typed(Row::Minutes, "+5"),
            Ok("5".into()),
            "run_limit takes digits only"
        );
        assert_eq!(typed(Row::Minutes, "007"), Ok("7".into()));
        assert!(typed(Row::Minutes, "45m").is_err());
        assert!(typed(Row::Minutes, "a/b=5").is_err(), "not another's pair");
        assert_eq!(typed(Row::Rules, " be brief "), Ok("be brief".into()));
        assert_eq!(
            typed(Row::Rules, "  "),
            Ok(String::new()),
            "none of its own"
        );
        assert!(
            typed(Row::Rules, "be brief | x/y: anything").is_err(),
            "not another project's entry"
        );
        assert!(typed(Row::Rules, "a\u{202e}b").is_err(), "a bidi override");
    }

    #[test]
    fn whatever_the_field_takes_is_found_again_and_the_others_stay() {
        for text in [
            "be brief",
            "tests: always",
            "a|b",
            "| be brief",
            "be brief |",
            "|",
        ] {
            let Ok(v) = typed(Row::Rules, text) else {
                continue;
            };
            // Its own write, then another project's after it.
            let list = with_own("ABC: theirs", RULES, "a/b", &v);
            let list = with_own(&list, RULES, "x/y", "small PRs");
            let found = ["a/b", "ABC", "x/y"].map(|r| has(&list, RULES, r));
            let wanted = [
                Some(v.clone()),
                Some("theirs".into()),
                Some("small PRs".into()),
            ];
            assert_eq!(found, wanted, "typed {text:?}: {list}");
        }
        assert!(typed(Row::Rules, "| be brief").is_err());
        assert!(typed(Row::Rules, "be brief |").is_err());
    }

    /// What a run of ticket `key` gets from autopilot.sh itself (settings_shell, project_of,
    /// run_limit and review_rules, cut from the file) with settings.json's autopilot object `auto`.
    fn bash(auto: &Value, key: &str) -> String {
        let sh = include_str!("../../../autopilot.sh");
        let cut = |name: &str| {
            let at = sh.find(&format!("\n{name}() {{\n")).expect(name);
            &sh[at..at + sh[at..].find("\n}\n").expect(name) + 3]
        };
        let script = format!(
            "{}{}{}{}get() {{ [ \"$2\" = .key ] && echo \"$KEY\"; }}\nRUN_MINUTES=30 REVIEW_RULES=\n\
             eval \"$(settings_shell \"$AUTO\")\" && echo \"$(run_limit x)|$(review_rules x)\"",
            cut("settings_shell"),
            cut("project_of"),
            cut("run_limit"),
            cut("review_rules")
        );
        let out = std::process::Command::new("bash")
            .args(["-c", &script])
            .env("AUTO", auto.to_string())
            .env("KEY", key)
            .output()
            .expect("bash");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn what_a_projects_page_writes_is_what_its_runs_get() {
        let minutes = with_own("a/b=60 ABC=45 a/bc=5", MINUTES, "a/b", "90");
        let rules = with_own(
            "a/bc: theirs | ABC: tests",
            RULES,
            "a/b",
            "be brief: no logs",
        );
        let auto = json!({MINUTES.0: minutes, RULES.0: rules});
        assert_eq!(bash(&auto, "a/b#12"), "90|be brief: no logs");
        assert_eq!(bash(&auto, "a/bc#3"), "5|theirs", "a repository it starts");
        assert_eq!(bash(&auto, "ABC-7"), "45|tests", "a tracker's project");
        assert_eq!(bash(&auto, "x/y#1"), "30|", "one with none of its own");
    }

    fn snapshot(more: Value) -> model::Snapshot {
        let mut s = json!({"paused": false, "nextTick": "", "items": []});
        s.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(s).unwrap()
    }

    #[test]
    fn a_setting_in_force_is_the_files_when_set_there_else_what_autopilot_sourced() {
        let s = snapshot(json!({
            "tracker": "jira", "repos": "a/B c/d",
            "runMinutesByRepo": "a/B=5", "reviewRulesByRepo": "a/B: brief",
        }));
        let file = json!({"tickets": "github", "runMinutesByRepo": "a/B=60", "repos": null});
        let now = in_force(&file, &s).unwrap();
        let all = [now.tracker, now.repos, now.minutes, now.rules];
        assert_eq!(all, ["github", "a/B c/d", "a/B=60", "a/B: brief"]);
        // A list in the file reads as jq's word joins it; "" there is set, to none.
        let now = in_force(
            &json!({"repos": ["a/b", "c/d"], "runMinutesByRepo": ""}),
            &s,
        )
        .unwrap();
        assert_eq!((now.repos.as_str(), now.minutes.as_str()), ("a/b c/d", ""));
        assert_eq!(
            in_force(&Value::Null, &s).unwrap().repos,
            "a/B c/d",
            "no object yet"
        );
    }

    #[test]
    fn a_project_isnt_written_from_a_config_env_autopilot_didnt_source() {
        let waits = |changed: &[&str]| model::Guards {
            changed: changed.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        };
        assert!(
            sourced(&waits(&["/x/settings.json#autopilot", "autopilot.sh"])),
            "a second change while the first waits: config.env is still read"
        );
        assert!(
            !sourced(&waits(&["/x/config.env"])),
            "its lists read as empty"
        );
        assert!(!sourced(&waits(&["/x/my.env"])), "under another name too");
        let fresh = model::Guards {
            fresh: true,
            ..Default::default()
        };
        assert!(!sourced(&fresh), "no approval yet");
        // Not sourced: only what the file itself holds can be told.
        let mut s = snapshot(json!({"runMinutesByRepo": "", "reviewRulesByRepo": ""}));
        s.guards = waits(&["/x/config.env"]);
        let all = json!({
            "tickets": "github", "repos": "a/b", "runMinutesByRepo": "a/b=1",
            "reviewRulesByRepo": "",
        });
        assert!(in_force(&all, &s).is_ok(), "all four are the file's");
        let why = in_force(&json!({"tickets": "github", "repos": "a/b"}), &s).unwrap_err();
        assert!(why.contains("Approve Autopilot's changes first"), "{why}");
        // An older autopilot.sh, sourced, that doesn't say the two.
        let old = snapshot(json!({"tracker": "github", "repos": "a/b"}));
        assert!(
            in_force(&Value::Null, &old)
                .unwrap_err()
                .contains("update it")
        );
    }

    #[test]
    fn a_projects_own_entries_go_by_the_name_repos_has_for_it() {
        assert_eq!(
            name_in("pitis/Hush pitis/perch", "pitis/hush"),
            Some("pitis/Hush")
        );
        assert_eq!(
            name_in("pitis/perch", "pitis/hush"),
            None,
            "not listed: none to go by"
        );
        assert_eq!(
            name_in("", "pitis/hush"),
            None,
            "every repository: none named"
        );
        assert_eq!(
            name_in("a/b=0", "a/b=0"),
            None,
            "a name that would read as a pair"
        );
    }

    #[test]
    fn the_tickets_switch_is_on_with_a_tracker_set_and_the_repo_listed_or_none_listed() {
        assert!(works_on("github", "a/b c/d", "A/B"), "any letter case");
        assert!(!works_on("github", "c/d", "a/b"));
        assert!(!works_on("", "a/b", "a/b"), "no tracker: nothing is taken");
        assert!(
            works_on("github", " ", "a/b"),
            "none listed: every repository"
        );
        assert_eq!(flip("", "", "a/b"), Flip::On);
        assert_eq!(flip("github", "c/d", "a/b"), Flip::On);
        assert_eq!(flip("github", "c/d a/b", "A/B"), Flip::Off);
        assert_eq!(flip("jira", "a/b", "a/b"), Flip::Off, "its reviews stop");
        assert_eq!(
            flip("github", "", "a/b"),
            Flip::Every,
            "nothing to take out"
        );
        assert_eq!(flip("jira", "c/d", "a/b"), Flip::OtherTracker);
    }

    #[test]
    fn switching_a_projects_tickets_off_takes_only_its_repo_out() {
        let list = json!({"repos": ["a/b", "C/D", "e/f"]});
        assert_eq!(
            repos_without(&list, "a/b C/D e/f", "c/d"),
            Ok(json!(["a/b", "e/f"])),
            "a list kept a list"
        );
        let word = json!({"repos": "a/b C/D e/f"});
        assert_eq!(
            repos_without(&word, "a/b C/D e/f", "c/d"),
            Ok(json!("a/b e/f"))
        );
        // Not in the file yet: what Autopilot sourced comes along, as the file's would hide it.
        assert_eq!(
            repos_without(&Value::Null, "a/b c/d", "c/d"),
            Ok(json!("a/b"))
        );
        assert!(
            repos_without(&json!({"repos": "a/b"}), "a/b", "a/b").is_err(),
            "the only one: none listed means every repository"
        );
        assert!(repos_without(&json!({"repos": ["a/b"]}), "a/b", "A/B").is_err());
    }

    #[test]
    fn a_folder_with_no_github_repository_has_only_itself_to_show() {
        assert_eq!(rows(false), [Row::Folder]);
        assert_eq!(rows(true).len(), 5);
        assert_eq!(rows(true)[2], Row::Tickets);
    }
}

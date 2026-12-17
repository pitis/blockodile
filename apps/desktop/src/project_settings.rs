//! A project's own page in Settings (#154): its folder, its repository, where its tickets come from
//! (#6), and its own time limit and review rules. Nothing new is stored: each row reads and writes a
//! setting of Autopilot's that is kept by project (`trackerByRepo`, `repos`, `runMinutesByRepo`,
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
    /// Tickets from: GitHub, Jira, Linear or Off.
    Source,
    /// Its Jira project's or Linear team's key.
    Key,
    Minutes,
    Rules,
    /// The skills its reviews run (#16), from the ones Claude Code has installed.
    Skills,
}

/// The page's rows: a folder with no GitHub repository has only itself to show. A new project's
/// sheet (`setup`) asks only where its tickets come from.
pub(crate) fn rows(github: bool, setup: bool) -> &'static [Row] {
    match github {
        true if setup => &[Row::Source, Row::Key],
        true => &[
            Row::Folder,
            Row::Repository,
            Row::Source,
            Row::Key,
            Row::Minutes,
            Row::Rules,
            Row::Skills,
        ],
        false => &[Row::Folder],
    }
}

/// What `autopilot.sh check` said of a tracker about to be saved: asking or saving, saved with what
/// it read, or why it couldn't read or save it (then nothing is saved).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Check {
    /// Read, then saved: for which project and choice, and what's said meanwhile.
    Busy {
        repo: String,
        choice: String,
        says: String,
    },
    Saved(String),
    Failed(String),
}

/// Tickets from's chips: the word trackerByRepo has for each, and its label.
pub(crate) const SOURCES: [(&str, &str); 4] = [
    ("github", "GitHub"),
    ("jira", "Jira"),
    ("linear", "Linear"),
    ("off", "Off"),
];

/// The chip lit for a project whose tickets come from `tracker` (`model::project_tracker`): its
/// tracker's word, or off where none comes. GitHub's are read from the repos listed only.
fn source_of<'a>(tracker: &'a str, repos: &str, repo: &str) -> &'a str {
    match tracker.split(':').next().unwrap_or("") {
        "github" if !model::listed(repos, repo) => "off",
        t @ ("github" | "jira" | "linear") => t,
        _ => "off",
    }
}

/// Where row `r` is on a GitHub project's page, or its sheet.
fn row_at(setup: bool, r: Row) -> usize {
    rows(true, setup).iter().position(|x| *x == r).unwrap_or(0)
}

/// ↵ on Tickets from: the chip after `now`, round again.
fn next_source(now: &str) -> &'static str {
    let at = SOURCES.iter().position(|s| s.0 == now).unwrap_or(0);
    SOURCES[(at + 1) % SOURCES.len()].0
}

/// A by-project setting: its key, what its entries are joined with, and the mark between a
/// project and its value, as autopilot.sh's `run_limit` and `review_rules` read them
/// (`owner/repo=60 ABC=45`, `owner/repo: no debug logs | ABC: every fix has a test`).
type ByProject = (&'static str, &'static str, &'static str);
const MINUTES: ByProject = ("runMinutesByRepo", " ", "=");
const RULES: ByProject = ("reviewRulesByRepo", " | ", ": ");
/// As autopilot.sh's `review_skills` reads them: `owner/repo=review-pr,toolkit:deep-review`.
const SKILLS: ByProject = ("reviewSkillsByRepo", " ", "=");

const WORKER: ByProject = ("ticketModelByRepo", " ", "=");
const SOURCE_LIMITS: ByProject = ("ticketSourcesByRepo", " ", "=");
const DEFAULT_SOURCES: &str = "auto,8,2,window,24";
type SourceField = (&'static str, &'static [(&'static str, &'static str, &'static str)]);
const SOURCE_FIELDS: [SourceField; 5] = [
    ("Source context per request", &[("src-auto","auto","Automatic"), ("src-250","250","250 KB"), ("src-400","400","400 KB"), ("src-650","650","650 KB"), ("src-900","900","900 KB")]),
    ("Maximum source cache", &[("cache-2","2","2 MB"), ("cache-4","4","4 MB"), ("cache-8","8","8 MB"), ("cache-16","16","16 MB")]),
    ("Retries after an oversized read", &[("retry-0","0","Off"), ("retry-1","1","1"), ("retry-2","2","2"), ("retry-4","4","4")]),
    ("Large files", &[("src-window","window","Automatic chunking"), ("src-full","full","Whole files only")]),
    ("Source turns per phase", &[("turns-14","14","14"), ("turns-24","24","24"), ("turns-36","36","36")]),
];

pub(crate) fn source_list(file: &Value) -> Result<&str, String> {
    let list = match file.get(SOURCE_LIMITS.0) {
        None | Some(Value::Null) => "",
        Some(Value::String(s)) => s.as_str(),
        _ => return Err("Invalid ticketSourcesByRepo setting".into()),
    };
    for pair in list.split(' ').filter(|s| !s.is_empty()) {
        let (repo, values) = pair.split_once('=').ok_or("Missing source limits")?;
        let mut parts = values.split(',');
        if !model::tracker_pair(&format!("{repo}=github")) || repo.contains("/.")
            || !SOURCE_FIELDS.iter().all(|(_, options)| {
                let v = parts.next();
                options.iter().any(|o| Some(o.1) == v)
            }) || parts.next().is_some() {
            return Err("Invalid ticketSourcesByRepo limits. Check settings.json.".into());
        }
    }
    Ok(list)
}

fn source_change(file: &Value, repo: &str, index: usize, value: &str) -> Result<Option<String>, String> {
    let list = source_list(file)?;
    if !model::tracker_pair(&format!("{repo}=github")) || repo.contains("/.")
        || !SOURCE_FIELDS.get(index).is_some_and(|(_, choices)| choices.iter().any(|c| c.1 == value)) {
        return Err("Invalid project or source limit".into());
    }
    let old = own(list, SOURCE_LIMITS, repo).unwrap_or_else(|| DEFAULT_SOURCES.into());
    let mut parts = old.split(',').collect::<Vec<_>>();
    parts[index] = value;
    let new = parts.join(",");
    Ok(change(list, SOURCE_LIMITS, repo, if new == DEFAULT_SOURCES { "" } else { &new }))
}

const HELPER: ByProject = ("codexHelperByRepo", " ", "=");
const HELPERS: [(&str, &str); 2] = [
    ("gpt-6-luna", "GPT-6 Luna · low effort"),
    ("worker", "Same as implementation"),
];
const DELIVERY: &str = "ticketPrRepos";
const WORKERS: [(&str, &str); 3] = [
    ("claude", "Claude"),
    ("codex", "Codex"),
    ("gpt-6.3-astra", "Codex · GPT-6.3-Astra medium"),
];

pub(crate) fn valid_helpers(list: &str) -> bool {
    list.split(' ').filter(|s| !s.is_empty()).all(|pair| {
        pair.split_once('=').is_some_and(|(repo, helper)| {
            model::tracker_pair(&format!("{repo}=github"))
                && !repo.contains("/.")
                && HELPERS.iter().any(|(name, _)| *name == helper)
        })
    })
}

fn workflow_list(file: &Value, key: &str) -> Result<String, String> {
    // Helper preferences exist only in the desktop settings, so first save is safe.
    if key == HELPER.0 {
        let list = match file.get(key) {
            None | Some(Value::Null) => return Ok(String::new()),
            Some(Value::String(list)) => list,
            _ => return Err("Invalid Codex helper settings".into()),
        };
        if valid_helpers(list) && !crate::modules::hides(list) {
            return Ok(list.clone());
        }
        return Err("Invalid Codex helper settings".into());
    }
    // A missing or null key inherits the entire config.env list. The desktop snapshot
    // doesn't expose these two lists, so there is no safe baseline for a first write.
    let Some(value) = file.get(key).filter(|v| !v.is_null()) else {
        return Err(format!(
            "Inherited {key} unavailable. Set the complete list, including other repositories, in Settings → Runs first."
        ));
    };
    let list = word(Some(value));
    let valid_repo =
        |repo: &str| model::tracker_pair(&format!("{repo}=github")) && !repo.contains("/.");
    let valid = match key {
        "ticketModelByRepo" => list.split(' ').filter(|s| !s.is_empty()).all(|pair| {
            pair.split_once('=').is_some_and(|(repo, worker)| {
                valid_repo(repo) && WORKERS.iter().any(|(name, _)| *name == worker)
            })
        }),
        DELIVERY => list.split(' ').filter(|s| !s.is_empty()).all(valid_repo),
        _ => false,
    };
    if !valid || crate::modules::hides(&list) {
        return Err(format!(
            "Check {key} in Settings → Runs before editing it here"
        ));
    }
    Ok(list)
}

fn workflow_change(
    file: &Value,
    repo: &str,
    key: &str,
    choice: &str,
) -> Result<Option<String>, String> {
    let list = workflow_list(file, key)?;
    if !model::tracker_pair(&format!("{repo}=github")) || repo.contains("/.") {
        return Err("Invalid project repository".into());
    }
    match key {
        "ticketModelByRepo" if WORKERS.iter().any(|(name, _)| *name == choice) => {
            Ok(change(&list, WORKER, repo, choice))
        }
        "codexHelperByRepo" if HELPERS.iter().any(|(name, _)| *name == choice) => {
            Ok(change(&list, HELPER, repo, choice))
        }
        DELIVERY if matches!(choice, "on" | "off") => {
            let present = name_in(&list, repo).is_some();
            if present == (choice == "on") {
                return Ok(None);
            }
            let mut names: Vec<_> = list
                .split_whitespace()
                .filter(|name| !name.eq_ignore_ascii_case(repo))
                .collect();
            if choice == "on" {
                names.push(repo);
            }
            Ok(Some(names.join(" ")))
        }
        _ => Err("Unsupported workflow choice".into()),
    }
}

fn worker_details(file: &Value, worker: Option<&str>) -> String {
    match worker {
        Some("gpt-6.3-astra") => "Codex · gpt-6.3-astra · medium effort".into(),
        Some("codex") => "Codex · CLI default model and effort".into(),
        Some("claude") => {
            let effective = |key: &str, kind: &str| {
                let overrides = word(file.get(format!("{key}ByKind")));
                own(&overrides, WORKER, kind)
                    .or_else(|| {
                        file.get(key)
                            .filter(|v| !v.is_null())
                            .map(|v| word(Some(v)))
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "inherited".into())
            };
            format!(
                "Claude · ticket model {} · effort {} · bug model {} · effort {}",
                effective("runModel", "ticket"),
                effective("runEffort", "ticket"),
                effective("runModel", "bug"),
                effective("runEffort", "bug")
            )
        }
        _ => "No saved override · inherited worker, model and effort unavailable here".into(),
    }
}

/// What `repo`'s reviews go by, as Autopilot has them in force: its own review rules, and the
/// skills chosen for it (the Changes tab shows both, #16).
pub(crate) fn review_of(s: &model::Snapshot, repo: &str) -> (Option<String>, Option<String>) {
    let of = |list: &Option<String>, by| list.as_deref().and_then(|l| own(l, by, repo));
    (
        of(&s.review_rules_by_repo, RULES),
        of(&s.review_skills_by_repo, SKILLS).map(|s| s.replace(',', ", ")),
    )
}

/// The setting's entries, cut where bash cuts them: pairs at any blank, rules at " | " and at a
/// line's end (a config.env value on two lines).
fn entries(list: &str, by: ByProject) -> Vec<&str> {
    match by.1 == " " {
        true => list.split_whitespace().collect(),
        false => (list.lines().flat_map(|l| l.split(by.1)))
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .collect(),
    }
}

/// An entry's value when it is `repo`'s.
fn value_of<'a>(entry: &'a str, by: ByProject, repo: &str) -> Option<&'a str> {
    if by == HELPER {
        let (name, value) = entry.split_once('=')?;
        return name.eq_ignore_ascii_case(repo).then_some(value);
    }
    entry.strip_prefix(repo)?.strip_prefix(by.2)
}

/// `repo`'s own value in a by-project setting, as its runs get it: of a project listed twice the
/// last time limit, and its rules joined.
fn own(list: &str, by: ByProject, repo: &str) -> Option<String> {
    let mine: Vec<&str> = (entries(list, by).into_iter())
        .filter_map(|e| value_of(e, by, repo))
        .collect();
    match by.1 == " " {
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

/// settings.json's `autopilot` without `repo` (Remove project and delete its tickets): off `repos`, and
/// its tracker, time limit and review rules gone, the other projects' as they are. Only the settings
/// that change are written, from what is in force (`now`). None: nothing to change. The bool: `repo`
/// stays in `repos`, as no `repos` is every repository's: the last one listed (or none listed) stays,
/// its tickets `off`, and its review requests still come.
pub(crate) fn forgotten(
    file: &Value,
    now: &InForce,
    repo: &str,
) -> Result<Option<(Value, bool)>, String> {
    let Some(mut auto) = (match file {
        Value::Null => Some(serde_json::Map::new()),
        Value::Object(o) => Some(o.clone()),
        _ => None,
    }) else {
        return Err("settings.json: autopilot isn't an object: fix it by hand first".into());
    };
    let words = |list: &str| list.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name_in(&now.repos, repo).unwrap_or(repo);
    let others: Vec<&str> = (now.repos.split_whitespace())
        .filter(|r| !r.eq_ignore_ascii_case(repo))
        .collect();
    let stays = others.is_empty();
    let its = |e: &&str| {
        e.split_once('=')
            .is_some_and(|(r, _)| r.eq_ignore_ascii_case(repo))
    };
    let mut trackers: Vec<String> = (now.trackers.split_whitespace())
        .filter(|e| !its(e))
        .map(String::from)
        .collect();
    if stays {
        trackers.push(format!("{name}=off"));
    }
    let mut changes = vec![("trackerByRepo", words(&now.trackers), trackers.join(" "))];
    if !stays {
        changes.push(("repos", words(&now.repos), others.join(" ")));
    }
    // A time limit or rules of its own: written without them.
    for (by, list) in [
        (MINUTES, &now.minutes),
        (RULES, &now.rules),
        (SKILLS, &now.skills),
    ] {
        if own(list, by, name).is_some() {
            changes.push((by.0, String::new(), with_own(list, by, name, "")));
        }
    }
    let mut wrote = false;
    for (key, was, new) in changes {
        if was != new
            || matches!(
                key,
                "runMinutesByRepo" | "reviewRulesByRepo" | "reviewSkillsByRepo"
            )
        {
            auto.insert(key.into(), new.into());
            wrote = true;
        }
    }
    Ok(wrote.then_some((Value::Object(auto), stays)))
}

/// Whether Autopilot sourced config.env for its snapshot: not before the first approval, nor while
/// config.env itself waits for one (the guard's only absolute path beside the settings' own line).
/// Its values read as empty then, and a write from them would hide config.env's other projects.
fn sourced(g: &model::Guards) -> bool {
    !g.fresh && !(g.changed.iter()).any(|c| c.starts_with('/') && !c.ends_with("#autopilot"))
}

/// The settings a project's page goes by, each as it is in force.
#[derive(Debug, PartialEq)]
pub(crate) struct InForce {
    tracker: String,
    pub(crate) repos: String,
    minutes: String,
    rules: String,
    skills: String,
    pub(crate) trackers: String,
}

/// Each of them as it is in force: settings.json's where it is set there (approved or still
/// waiting), else what Autopilot sourced from config.env. An error where that can't be told.
pub(crate) fn in_force(autopilot: &Value, s: &model::Snapshot) -> Result<InForce, String> {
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
        // An Autopilot from before #16 doesn't say them, and has none in config.env either.
        skills: read(
            SKILLS.0,
            Some(s.review_skills_by_repo.as_deref().unwrap_or("")),
        )?,
        trackers: read("trackerByRepo", s.tracker_by_repo.as_deref())?,
    })
}

impl InForce {
    /// Where `repo`'s tickets come from: its own tracker, else the Mac's.
    fn tracker_of(&self, repo: &str) -> &str {
        model::project_tracker(&self.tracker, &self.trackers, repo)
    }
}

/// The name a project's own entries go by: `repos`'s spelling of `repo`, where it is listed.
/// Autopilot matches a project letter for letter against GitHub's own name, which a clone's
/// remote needn't have (a rename, another letter case); choosing where its tickets come from writes
/// GitHub's.
// shortcut: a `repos` typed by hand in another letter case than GitHub's is taken as it is;
// compare without case in autopilot.sh's run_limit and review_rules if that bites.
fn name_in<'a>(repos: &'a str, repo: &str) -> Option<&'a str> {
    let plain = |r: &&str| (r.chars()).all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c));
    (repos.split_whitespace())
        .find(|r| r.eq_ignore_ascii_case(repo))
        .filter(plain)
}

/// What is typed for a project's row, as the setting takes it: whole minutes (0: no limit), rules
/// on one line that can't be read as the separator (empty: none of its own), or a Jira project's or
/// Linear team's key, in capitals.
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
        Row::Key => model::key_in(t).ok_or_else(|| {
            "Its key (ABC in ABC-12), or a link to its board or one of its tickets".into()
        }),
        _ => Ok(t.to_string()),
    }
}

impl Desktop {
    /// Remove project and delete its tickets, once project `label` is removed: `repo` leaves
    /// Autopilot's settings first (`forgotten`), which stops it until that's approved at the top,
    /// so no scan brings the tickets back; then Autopilot deletes `repo`'s tickets that aren't done,
    /// stopping one that runs (`autopilot.sh forget-repo`). Done ones stay, as Usage counts them;
    /// worktrees stay on disk. One message says what was done, and what wasn't.
    pub(crate) fn forget_project(&mut self, repo: String, label: String, cx: &mut Context<Self>) {
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = repo.clone();
            let done = (cx.background_executor())
                .spawn(async move {
                    let out_of =
                        |why: String| format!("Removed {label}, but its tickets are kept: {why}");
                    let s = cli.autopilot_snapshot().map_err(out_of)?;
                    let file = read_autopilot().map_err(out_of)?;
                    let auto = forgotten(&file, &in_force(&file, &s).map_err(out_of)?, &r)
                        .map_err(out_of)?;
                    let settings = match auto {
                        None => String::new(),
                        Some((auto, stays)) => {
                            crate::settings::set(&crate::settings::path(), &["autopilot"], auto)
                                .map_err(out_of)?;
                            match stays {
                                false => format!(
                                    ", and {r} is out of Autopilot's settings: approve that at the top"
                                ),
                                // Out of repos, none would be listed: every repository's.
                                true => format!(
                                    ", and {r}'s tickets are off in Autopilot's settings (approve that \
                                     at the top); its review requests still come, as repos lists no \
                                     other project"
                                ),
                            }
                        }
                    };
                    match cli.autopilot(&["forget-repo".to_string(), r.clone()]) {
                        Ok(said) => Ok(format!("Removed {label}: {}{settings}", said.trim())),
                        Err(why) => Err(format!(
                            "Removed {label}{settings}, but couldn't delete its tickets: {why}"
                        )),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(said) => this.show(said, false, cx),
                    Err(why) => this.show(why, true, cx),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn workflow_repo(&self, w: &str, file: &Value) -> Result<String, String> {
        let folder = self.project_folder(w).ok_or("Project folder unavailable")?;
        if self.gone.contains_key(folder) {
            return Err("Project folder unavailable".into());
        }
        let (repo, _) = self
            .project_web(w)
            .ok_or("Refresh the Board for a GitHub origin")?;
        if let Some(why) = &self.autopilot_error {
            return Err(why.clone());
        }
        let snapshot = self.autopilot.as_ref().ok_or("Waiting for Autopilot")?;
        let repos = match file.get("repos").filter(|v| !v.is_null()) {
            Some(v) => word(Some(v)),
            None if sourced(&snapshot.guards) => snapshot.repos.clone(),
            None => return Err("Approve Autopilot's configuration before editing".into()),
        };
        name_in(&repos, &repo)
            .map(String::from)
            .ok_or_else(|| Self::unnamed(&repos, &repo))
    }

    pub(crate) fn workflow_settings(&self, w: &str, delivery: bool, cx: &mut Context<Self>) -> Div {
        let key = if delivery { DELIVERY } else { WORKER.0 };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(if delivery {
                "Delivery · automatic Astra draft PR"
            } else {
                "Development · ticket worker"
            })
            .child(note(if delivery {
                "Astra publication requires a GitHub issue, enabled Codex review on main and these checks: pnpm format, git diff --check and make check. A changed main or conflicting remote branch stops publication. Resolve conflicts and recheck against current main. A person must merge."
            } else {
                "This repository's implementation worker is independent of the Board's ticket drafting model. Codex defaults come from the CLI. Inherited settings may come from config.env."
            }));
        let loaded = read_autopilot().and_then(|file| {
            let repo = self.workflow_repo(w, &file)?;
            let list = workflow_list(&file, key)?;
            Ok((file, repo, list))
        });
        let (file, repo, list) = match loaded {
            Ok(values) => values,
            Err(why) => return body.child(div().text_color(c(RED)).child(why)),
        };
        let current = if delivery {
            if name_in(&list, &repo).is_some() {
                Some("on".to_string())
            } else {
                Some("off".to_string())
            }
        } else {
            own(&list, WORKER, &repo)
        };
        let choices: &[(&str, &str)] = if delivery {
            &[("off", "Local handoff"), ("on", "Automatic draft PR")]
        } else {
            &WORKERS
        };
        let chips = |key: &'static str, choices: &[(&'static str, &str)], active: Option<&str>| {
            let controls = choices.iter().map(|&(value, label)| {
                let selected = active == Some(value);
                let repo = repo.clone();
                let workspace = w.to_string();
                self.workflow_button(value, label, selected, !selected, cx, move |this, cx| {
                    let next = read_autopilot().and_then(|file| {
                        if this.page_project() != Some(workspace.as_str())
                            || this.workflow_repo(&workspace, &file)? != repo
                        {
                            return Err("Project changed. Reopen Workflow.".into());
                        }
                        workflow_change(&file, &repo, key, value)
                    });
                    match next {
                        Ok(Some(next)) => {
                            this.write_autopilot(key, next.into(), cx);
                        }
                        Ok(None) => this.show("Already saved".into(), false, cx),
                        Err(why) => this.show(why, true, cx),
                    }
                })
            });
            div().flex().flex_wrap().gap(px(6.)).children(controls)
        };
        body = body
            .child(repo.clone())
            .child(chips(key, choices, current.as_deref()));
        if !delivery {
            body = body.child(worker_details(&file, current.as_deref()));
            if matches!(current.as_deref(), Some("codex" | "gpt-6.3-astra")) {
                let helpers = match workflow_list(&file, HELPER.0) {
                    Ok(list) => list,
                    Err(why) => return body.child(div().text_color(c(RED)).child(why)),
                };
                let active = own(&helpers, HELPER, &repo).unwrap_or_else(|| "gpt-6-luna".into());
                body = body
                    .child("Ticket screening and review classification")
                    .child(chips(HELPER.0, &HELPERS, Some(&active)))
                    .child(note("Luna handles these short tasks by default. Implementation and fixes share one Codex session. Code review runs separately."));
                body = body.child("Advanced · source limits").child(note(
                    "Automatic uses 650 KB for Astra and 400 KB for default Codex. Chunking keeps complete files locally and sends focused excerpts. Source turns include reads and edits. Review runs once."
                ));
                let list = match source_list(&file) {
                    Ok(list) => list,
                    Err(why) => return body.child(div().text_color(c(RED)).child(why)),
                };
                let limits = own(list, SOURCE_LIMITS, &repo).unwrap_or_else(|| DEFAULT_SOURCES.into());
                for (idx, ((title, options), active)) in SOURCE_FIELDS.iter().zip(limits.split(',')).enumerate() {
                    let mut row = div().flex().flex_wrap().gap(px(6.));
                    for &(id, value, label) in *options {
                        let workspace = w.to_string();
                        let name = repo.clone();
                        row = row.child(self.workflow_button(id, label, value == active, value != active, cx, move |this, cx| {
                            let next = read_autopilot().and_then(|file| {
                                if this.page_project() != Some(workspace.as_str()) || this.workflow_repo(&workspace, &file)? != name {
                                    return Err("Project changed. Reopen Workflow.".into());
                                }
                                source_change(&file, &name, idx, value)
                            });
                            match next {
                                Ok(Some(next)) => { this.write_autopilot(SOURCE_LIMITS.0, next.into(), cx); }
                                Ok(None) => this.show("Already saved".into(), false, cx),
                                Err(why) => this.show(why, true, cx),
                            }
                        }));
                    }
                    body = body.child(*title).child(row);
                }
            }

        }
        body.child(note(
            "Changes apply to this repository on this Mac after approval at the top of the window. Saving never starts a ticket.",
        ))
    }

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

    /// A new project's page, on where its tickets come from (#6).
    pub(crate) fn ask_tickets(
        &mut self,
        w: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.open_project_settings(w, window, cx);
        if let Some(page) = self.settings.as_mut() {
            page.setup = true;
            (page.row, page.inside) = (row_at(true, Row::Source), true);
        }
        cx.notify();
    }

    /// The project page shown is of a project still in the window: its workspace.
    fn shown_project(&self, page: &Page) -> Option<String> {
        let w = page.project.as_ref()?;
        (self.settings_projects().iter().any(|(id, _)| id == w)).then(|| w.clone())
    }

    /// The rows of the project page shown: none for a project that left the window.
    pub(crate) fn project_rows(&self, page: &Page) -> &'static [Row] {
        match self.shown_project(page) {
            Some(w) => rows(self.project_web(&w).is_some(), page.setup),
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
        let setup = self.settings.as_ref().is_some_and(|p| p.setup);
        let Some(&row) = rows(web.is_some(), setup).get(row) else {
            return;
        };
        match (row, web) {
            (Row::Folder, _) => match self.project_folder(&w).map(String::from) {
                Some(folder) => self.reveal(folder, cx),
                None => self.show("Its folder isn't known yet".into(), true, cx),
            },
            (Row::Repository, Some((_, url))) => self.open_web(&url, cx),
            // The chip after the one lit, or after the one last picked for its key.
            (Row::Source, Some((repo, _))) => {
                let lit = (self.fresh().ok())
                    .map(|n| source_of(n.tracker_of(&repo), &n.repos, &repo).to_string());
                let picked = (self.settings.as_ref()).and_then(|p| p.picking.map(String::from));
                self.pick_source(next_source(&picked.or(lit).unwrap_or_default()), cx)
            }
            (Row::Key, Some((repo, _))) => self.type_key(&repo, None, cx),
            // Picked from the list below, by a click. Typed only when that list couldn't be read.
            (Row::Skills, Some(_))
                if (self.settings.as_ref()).is_some_and(|p| p.skills_unread.is_none()) =>
            {
                self.show(
                    "Click a skill below to choose it, or to take it out".into(),
                    false,
                    cx,
                )
            }
            (_, Some((repo, _))) => self.type_own(row, &repo, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The project page shown: its repository and folder, while it's still in the window.
    fn shown_repo(&self) -> Option<(String, String)> {
        let w = (self.settings.as_ref()).and_then(|p| self.shown_project(p))?;
        let (repo, _) = self.project_web(&w)?;
        Some((
            repo,
            self.project_folder(&w).unwrap_or_default().to_string(),
        ))
    }

    /// A tracker is being read or saved from the page: one at a time, as a second would race it.
    fn checking(&self) -> bool {
        (self.settings.as_ref()).is_some_and(|p| matches!(p.check, Some(Check::Busy { .. })))
    }

    /// A chip of Tickets from, clicked or ↵'d: GitHub and Off are read and written at once
    /// (`check_then_set`), on the sheet only picked for Save and approve; Jira and Linear open the
    /// field of the key.
    pub(crate) fn pick_source(&mut self, choice: &'static str, cx: &mut Context<Self>) {
        let Some((repo, folder)) = self.shown_repo() else {
            return;
        };
        if self.checking() {
            return self.show("Still reading the last one: a moment".into(), true, cx);
        }
        let Some(page) = self.settings.as_mut() else {
            return;
        };
        // Typed in another row: its text would go unsaved.
        if page.editing.is_some() && page.row != row_at(page.setup, Row::Key) {
            let why = "↵ saves what you're typing, Esc leaves it";
            return self.show(why.into(), true, cx);
        }
        if choice == "jira" || choice == "linear" {
            return self.type_key(&repo, Some(choice), cx);
        }
        (page.row, page.inside, page.editing, page.picking) =
            (row_at(page.setup, Row::Source), true, None, None);
        if page.setup {
            (page.picking, page.check) = (Some(choice), None);
            return cx.notify();
        }
        // One at a time: a second would be dropped by `set_tracker` with nothing said.
        if self.tickets_turning_on() {
            let why = "Still setting up the last one: try again in a moment";
            return self.show(why.into(), true, cx);
        }
        self.check_then_set(repo, folder, choice.into(), cx);
        cx.notify();
    }

    /// Saves where `repo`'s tickets come from (`set_tracker`) once `autopilot.sh check` has read
    /// what that tracker would put on its Board: how many can start, how many of them are yours,
    /// said on the page. One it can't read isn't saved, and the page says why. Off is saved at once.
    /// A read the page no longer waits for (Later, another page, another project) saves nothing.
    fn check_then_set(
        &mut self,
        repo: String,
        folder: String,
        choice: String,
        cx: &mut Context<Self>,
    ) {
        let from = crate::ticket_board::from_words(&choice);
        let busy = |repo: &str, choice: &str, says: String| Check::Busy {
            repo: repo.into(),
            choice: choice.into(),
            says,
        };
        let says = |this: &mut Self, check| {
            if let Some(p) = this.settings.as_mut() {
                p.check = Some(check);
            }
        };
        if choice == "off" {
            let check = busy(
                &repo,
                &choice,
                format!("{repo}'s tickets come from nowhere now."),
            );
            says(self, check);
            let approve = self.settings.as_ref().is_some_and(|p| p.setup);
            return self.set_tracker(repo, folder, choice, approve, cx);
        }
        // Autopilot reads no tracker while an approval waits, and a command it refuses pauses it:
        // saved unread then, as before the check.
        if self.approval().is_some() {
            let says_ =
                format!("{from}, saved unread: its tickets show once you approve at the top.");
            says(self, busy(&repo, &choice, says_));
            return self.set_tracker(repo, folder, choice, false, cx);
        }
        let asked = busy(&repo, &choice, format!("Reading {from}…"));
        says(self, asked.clone());
        let (cli, args) = (
            self.cli.clone(),
            ["check", &choice, &repo].map(String::from),
        );
        cx.spawn(async move |this, cx| {
            let read = (cx.background_executor())
                .spawn(async move { cli.autopilot(&args) })
                .await
                .and_then(|out| model::checked(&out));
            let _ = this.update(cx, |this, cx| {
                let page = this.settings.as_ref();
                if page.and_then(|p| p.check.as_ref()) != Some(&asked) {
                    return;
                }
                let approve = page.is_some_and(|p| p.setup);
                let check = match read {
                    Err(why) => Check::Failed(format!("{from} couldn't be read: {why}")),
                    Ok(_) if this.tickets_turning_on() => {
                        Check::Failed("Still setting up the last one: try again in a moment".into())
                    }
                    Ok((todo, mine)) => busy(
                        &repo,
                        &choice,
                        format!("{from}: {todo} to do, {mine} of them yours."),
                    ),
                };
                let save = matches!(check, Check::Busy { .. });
                says(this, check);
                if save {
                    this.set_tracker(repo, folder, choice, approve, cx);
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// A new project's Save and approve: once a snapshot shows what it wrote waiting, approves it
    /// where that is all that waits and the file still holds it (`model::approvable`); else the
    /// strip at the top asks, as for any change.
    pub(crate) fn approve_own(&mut self, cx: &mut Context<Self>) {
        if self.approval().is_none() {
            return;
        }
        let Some(wrote) = self.tickets.approve_own.take() else {
            return;
        };
        let Some(g) = self.approval() else {
            return;
        };
        let file = crate::settings::path().display().to_string();
        let now = crate::settings_view::read_autopilot();
        let ok = now.is_ok_and(|now| model::approvable(g, &file, &wrote, &now));
        let sum = g.sum.clone();
        match ok {
            true => self.act(crate::model::Action::TrustGuards, Some(sum), cx),
            false => {
                let why = "Saved. Approve it at the top: what waits there is more than this change";
                self.show(why.into(), false, cx)
            }
        }
    }

    /// The sheet's Save and approve: the key typed is saved as ↵ saves it, GitHub or Off as picked.
    fn save_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.settings.as_ref() else {
            return;
        };
        match (p.editing.clone(), p.picking) {
            (Some(text), _) => {
                if self.save_own(row_at(true, Row::Key), &text, cx)
                    && let Some(p) = self.settings.as_mut()
                {
                    p.editing = None;
                }
            }
            (None, Some(choice @ ("github" | "off"))) => {
                let Some((repo, folder)) = self.shown_repo() else {
                    return;
                };
                if self.checking() || self.tickets_turning_on() {
                    return self.show("Still saving the last one: a moment".into(), true, cx);
                }
                self.check_then_set(repo, folder, choice.into(), cx);
            }
            _ => self.show("Choose where its tickets come from first".into(), true, cx),
        }
        cx.notify();
    }

    /// Opens the field of the key for `choice` (jira or linear), else for the tracker the project's
    /// tickets come from, on the key it has.
    fn type_key(&mut self, repo: &str, choice: Option<&'static str>, cx: &mut Context<Self>) {
        let now = self.fresh().ok();
        let tracker = now.as_ref().map_or("", |n| n.tracker_of(repo));
        let has = match tracker.split(':').next() {
            Some("jira") => Some("jira"),
            Some("linear") => Some("linear"),
            _ => None,
        };
        let Some(choice) = choice.or(has) else {
            let why = "Choose Jira or Linear in Tickets from first";
            return self.show(why.into(), true, cx);
        };
        let key = (tracker.strip_prefix(choice))
            .and_then(|k| k.strip_prefix(':'))
            .unwrap_or_default()
            .to_string();
        if let Some(page) = self.settings.as_mut() {
            (page.row, page.inside) = (row_at(page.setup, Row::Key), true);
            (page.editing, page.picking, page.check) = (Some(key), Some(choice), None);
        }
        let what = match choice {
            "jira" => "its Jira project's key (ABC in ABC-12) or paste its board's link",
            _ => "its Linear team's key (ENG in ENG-12) or paste its link",
        };
        self.show(format!("Type {what}, then ↵"), false, cx);
    }

    /// Why a project's own time limit and rules can't be set while `repos` doesn't name it.
    fn unnamed(repos: &str, repo: &str) -> String {
        match repos.trim().is_empty() {
            true => format!(
                "List {repo} in Settings → Tracker's repos first: its own settings go by the name \
                 it has there"
            ),
            false => "Choose GitHub, Jira or Linear in Tickets from first: its own settings go \
                       by the name repos has for it"
                .into(),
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
            Row::Skills => own(&now.skills, SKILLS, name),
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
            Some((self.project_web(&w)?.0, row, w))
        });
        let Some((repo, row, w)) = shown else {
            self.show("That project closed: nothing saved".into(), true, cx);
            return false;
        };
        if row == Row::Key {
            let Some(kind) = self.settings.as_ref().and_then(|p| p.picking) else {
                let why = "Choose Jira or Linear in Tickets from first";
                self.show(why.into(), true, cx);
                return true;
            };
            let key = match typed(row, text) {
                Ok(key) => key,
                Err(why) => {
                    self.show(why, true, cx);
                    return false;
                }
            };
            if self.tickets_turning_on() || self.checking() {
                let why = "Still setting up the last one: try again in a moment";
                self.show(why.into(), true, cx);
                return false;
            }
            if let Some(p) = self.settings.as_mut() {
                p.picking = None;
            }
            let folder = self.project_folder(&w).unwrap_or_default().to_string();
            self.check_then_set(repo, folder, format!("{kind}:{key}"), cx);
            return true;
        }
        // Skills are typed only when the installed ones couldn't be listed: checked by their shape.
        let checked = typed(row, text).and_then(|v| match row {
            Row::Skills => crate::skills::chosen(&v),
            _ => Ok(v),
        });
        let now = match checked.and_then(|v| Ok((v, self.fresh()?))) {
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
            Row::Skills => (SKILLS, &now.skills),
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

    /// A click on an installed skill under Review skills: chosen for the project's reviews, or no
    /// longer (`reviewSkillsByRepo`, the other projects' kept as they are).
    fn toggle_skill(&mut self, skill: String, cx: &mut Context<Self>) {
        let Some((repo, _)) = self.shown_repo() else {
            return;
        };
        let now = match self.fresh() {
            Ok(now) => now,
            Err(why) => return self.show(why, true, cx),
        };
        let Some(name) = name_in(&now.repos, &repo) else {
            return self.show(Self::unnamed(&now.repos, &repo), true, cx);
        };
        let has = own(&now.skills, SKILLS, name).unwrap_or_default();
        let new = with_own(
            &now.skills,
            SKILLS,
            name,
            &crate::skills::toggled(&has, &skill),
        );
        self.write_autopilot(SKILLS.0, new.into(), cx);
    }

    /// The page: the folder, then for a GitHub repository its link, where its tickets come from
    /// (and its Jira project or Linear team), and its own time limit and review rules.
    pub(crate) fn project_page(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let Some(w) = self.shown_project(page) else {
            return note("This project has no session open now.");
        };
        let name = (self.settings_projects().into_iter())
            .find(|(id, _)| *id == w)
            .map_or_else(String::new, |(_, name)| name);
        let folder = self.project_folder(&w).unwrap_or_default().to_string();
        let web = self.project_web(&w);
        let all = rows(web.is_some(), page.setup);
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
                let list = match by.0 {
                    "runMinutesByRepo" => &n.minutes,
                    "reviewSkillsByRepo" => &n.skills,
                    _ => &n.rules,
                };
                own(list, by, name)
            }
            _ => None,
        };
        // Review skills' list to pick from: each skill Claude Code has installed, lit when chosen.
        let chosen = own_of(SKILLS).unwrap_or_default();
        let skills = match (&page.skills_unread, page.skills.is_empty()) {
            (None, true) => note(
                "Claude Code has no skill installed on this Mac (its skills folder and its \
                 plugins were read when Settings opened).",
            ),
            _ => div().pl(px(12.)).child(
                div()
                    .id("settings-project-skills")
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .children(page.skills.iter().enumerate().map(|(i, s)| {
                        let name = s.clone();
                        crate::button(
                            SharedString::from(format!("settings-project-skill-{i}")),
                            s,
                            chosen.split(',').any(|c| c == s),
                            true,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| this.toggle_skill(name.clone(), cx),
                        ))
                    })),
            ),
        };
        // Not "none installed": the list is what could be read, and the rest can be typed.
        let skills = match &page.skills_unread {
            Some(why) => div().child(skills).child(note(&format!(
                "Not every skill Claude Code has installed could be listed ({why}): ↵ on Review \
                 skills to type their names."
            ))),
            None => skills,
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
        let tracker = now.as_ref().ok().map(|n| n.tracker_of(&repo));
        let lit = now
            .as_ref()
            .ok()
            .map(|n| source_of(n.tracker_of(&repo), &n.repos, &repo));
        // Under the Mac's whole Jira or Linear a ticket's project is its key, not the repository.
        let other = tracker.filter(|t| matches!(*t, "jira" | "linear"));
        let scope = |page: &str| match other {
            Some(t) => format!(
                " For its reviews and fix rounds: a {t} ticket's run goes by its project key, in \
                 Settings → {page}."
            ),
            None => String::new(),
        };
        let source = now.as_ref().ok().map_or(String::new(), |n| {
            let t = n.tracker_of(&repo);
            match (
                source_of(t, &n.repos, &repo),
                model::own_tracker(&n.trackers, &repo),
            ) {
                ("off", _) if t == "github" => format!(
                    "GitHub's, which are the issues of the repositories in repos only, and {repo} \
                     isn't one: GitHub lists it."
                ),
                (_, Some(_)) => "This project's own: the other projects keep theirs.".into(),
                _ if t.is_empty() => "None yet. Choosing one gives this project its own: the \
                                      other projects keep theirs."
                    .into(),
                _ => "Settings → Tracker's, as for every project without its own. Choosing one \
                      gives this project its own."
                    .into(),
            }
        });
        // Choosing GitHub lists the repository (`model::tracker_on`): the first listed narrows them.
        let source = match now.as_ref().ok() {
            Some(n) if n.repos.trim().is_empty() && lit != Some("github") => format!(
                "{source} GitHub lists {repo} in repos: Autopilot then works only in the \
                 repositories listed."
            ),
            _ => source,
        };
        // While its field is open, the key typed is for the tracker picked: its chip is lit, and
        // nothing changes until ↵.
        let typing_key = page.editing.is_some() && on(Row::Key);
        let picked = page.picking.filter(|_| typing_key || page.setup);
        let source = match picked.filter(|p| Some(*p) != lit) {
            Some("linear") => "Linear's, once ↵ saves its team below.".to_string(),
            Some("jira") => "Jira's, once ↵ saves its project below.".to_string(),
            Some("github") => format!("GitHub's: the issues of {repo}, once saved."),
            Some(_) => "None, once saved.".to_string(),
            None => source,
        };
        let lit = picked.or(lit);
        let busy = now.is_err() || self.tickets_turning_on() || self.checking();
        let chips = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .children((SOURCES.iter().enumerate()).map(|(n, &(word, label))| {
                let id = SharedString::from(format!("settings-project-source-{n}"));
                crate::button(id, label, lit == Some(word), true)
                    .when(busy, |d| d.opacity(0.4))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_source(word, cx)),
                    )
            }));
        let kind = lit.filter(|l| matches!(*l, "jira" | "linear"));
        let (key_name, key_says) = match kind {
            Some("linear") => (
                "Linear team",
                "Its key (ENG in ENG-12), or paste a link to the team or one of its issues.",
            ),
            Some(_) => (
                "Jira project",
                "Its key (ABC in ABC-12), or paste its board's link or a ticket's.",
            ),
            None => (
                "Jira project or Linear team",
                "Choose Jira or Linear in Tickets from first.",
            ),
        };
        let key = (tracker.and_then(|t| t.split_once(':'))).map(|(_, k)| k.to_string());
        let no_key = match kind {
            Some(_) => "None: Settings → Tracker's whole board",
            None => "—",
        };
        let error = now.as_ref().err().map(|why| {
            div()
                .px(px(8.))
                .text_size(px(11.))
                .text_color(c(RED))
                .child(why.clone())
        });
        // A row of chips takes no click of its own (each chip does), as Settings' others.
        let source_row = setting(
            &format!("{name}'s tickets from"),
            &source,
            on(Row::Source),
            chips,
        );
        let key_row = row(
            Row::Key,
            setting(
                key_name,
                key_says,
                on(Row::Key),
                value(Row::Key, key, no_key),
            ),
        );
        let checked = page.check.as_ref().map(|check| {
            let (color, says) = match check {
                Check::Busy { says, .. } => (DIM, says.clone()),
                Check::Saved(s) => (LIME, format!("✓ {s}")),
                Check::Failed(s) => (RED, s.clone()),
            };
            div()
                .px(px(8.))
                .text_size(px(11.))
                .text_color(c(color))
                .child(says)
        });
        if page.setup {
            return self.project_sheet(&name, page, error, source_row, key_row, checked, cx);
        }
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
        .children(error)
        .child(source_row)
        .child(key_row)
        .children(checked)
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
        .child(row(
            Row::Skills,
            setting(
                "Review skills",
                &format!(
                    "Choose Claude, Codex or Both in the project’s Processes tab. These local Claude skills \
                     apply when the project has no shared skill list.{}",
                    scope("Reviews")
                ),
                on(Row::Skills),
                value(
                    Row::Skills,
                    own_of(SKILLS).map(|s| s.replace(',', ", ")),
                    &none("None"),
                ),
            ),
        ))
        .child(skills)
    }

    /// The sheet New project opens: where the project's tickets come from, and nothing else. Once
    /// saved, its Board is a click away, and the rest of its page.
    #[allow(clippy::too_many_arguments)]
    fn project_sheet(
        &self,
        name: &str,
        page: &Page,
        error: Option<Div>,
        source: Div,
        key: gpui::Stateful<Div>,
        checked: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let saved = matches!(page.check, Some(Check::Saved(_)));
        let button =
            |id: &'static str, label: &'static str, lit: bool| crate::button(id, label, lit, true);
        let buttons = match saved {
            false => [
                button("settings-sheet-later", "Later", false).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.close_settings(window, cx)),
                ),
                button("settings-sheet-save", "Save and approve", true)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_sheet(cx))),
            ],
            true => [
                button("settings-sheet-more", "More settings", false).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        if let Some(p) = this.settings.as_mut() {
                            (p.setup, p.row, p.inside, p.check) = (false, 0, false, None);
                            (p.picking, p.editing) = (None, None);
                        }
                        cx.notify()
                    },
                )),
                button("settings-sheet-board", "Open its Board", true).on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| {
                        this.close_settings(window, cx);
                        this.show_ticket_board(true, window, cx);
                    },
                )),
            ],
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .px(px(8.))
                    .pb(px(4.))
                    .text_color(c(BRIGHT))
                    .child(format!("New project: {name}")),
            )
            .children(error)
            .child(source)
            .child(key)
            .children(checked)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .px(px(8.))
                    .pt(px(8.))
                    .children(buttons),
            )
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
    fn source_limits_are_scoped_validated_and_resettable() {
        let file = serde_json::json!({"ticketSourcesByRepo":"a/bc=400,4,0,full,14"});
        let next = source_change(&file, "a/b", 4, "36").unwrap().unwrap();
        assert_eq!(own(&next, SOURCE_LIMITS, "a/b").as_deref(), Some("auto,8,2,window,36"));
        assert_eq!(own(&next, SOURCE_LIMITS, "a/bc").as_deref(), Some("400,4,0,full,14"));
        let changed = serde_json::json!({"ticketSourcesByRepo":next});
        assert_eq!(source_change(&changed, "a/b", 4, "24").unwrap().as_deref(), Some("a/bc=400,4,0,full,14"));
        assert!(source_change(&file, "a/b", 1, "999").is_err());
        assert!(source_list(&serde_json::json!({"ticketSourcesByRepo":"a/b=650,2"})).is_err());
    }

    #[test]
    fn workflow_never_replaces_an_unknown_inherited_list() {
        for file in [
            Value::Null,
            json!({}),
            json!({"ticketModelByRepo":null,"ticketPrRepos":null}),
        ] {
            for (key, choice) in [(WORKER.0, "codex"), (DELIVERY, "off"), (DELIVERY, "on")] {
                let why = workflow_change(&file, "a/b", key, choice).unwrap_err();
                assert!(why.contains(key) && why.contains("Settings → Runs"));
            }
        }
        let file = json!({"ticketModelByRepo":"", "ticketPrRepos":[]});
        assert_eq!(
            workflow_change(&file, "a/b", WORKER.0, "claude"),
            Ok(Some("a/b=claude".into()))
        );
        assert_eq!(workflow_change(&file, "a/b", DELIVERY, "off"), Ok(None));
        assert_eq!(
            workflow_change(&file, "a/b", DELIVERY, "on"),
            Ok(Some("a/b".into()))
        );
    }

    #[test]
    fn codex_helpers_are_local_to_a_repository() {
        let save = |file: &Value, choice| workflow_change(file, "a/b", HELPER.0, choice);
        assert_eq!(save(&json!({}), "worker"), Ok(Some("a/b=worker".into())));
        let file = json!({"codexHelperByRepo":"A/B=worker a/bc=worker"});
        assert_eq!(
            save(&file, "gpt-6-luna"),
            Ok(Some("a/b=gpt-6-luna a/bc=worker".into()))
        );
        assert_eq!(save(&file, "worker"), Ok(None));
        assert!(save(&file, "unknown").is_err());
        assert!(save(&json!({"codexHelperByRepo":"other/app=bad"}), "worker").is_err());
    }

    #[test]
    fn workflow_changes_only_one_repository_and_keeps_delivery_explicit() {
        let file = json!({
            "ticketModelByRepo": "a/b=codex a/bc=claude",
            "ticketPrRepos": ["a/b", "a/bc"],
            "unknown": true
        });
        let update = |key, value| workflow_change(&file, "a/b", key, value).unwrap();
        assert_eq!(update(WORKER.0, "codex"), None);
        assert_eq!(
            update(WORKER.0, "gpt-6.3-astra").as_deref(),
            Some("a/b=gpt-6.3-astra a/bc=claude")
        );
        assert_eq!(update(DELIVERY, "off").as_deref(), Some("a/bc"));
        assert_eq!(update(DELIVERY, "on"), None);
        assert_eq!(file["unknown"], true);
        assert_eq!(
            workflow_change(&json!({"ticketPrRepos":"a/b"}), "a/b", DELIVERY, "off"),
            Ok(Some(String::new()))
        );
        assert!(workflow_change(&file, "a/b", WORKER.0, "unknown").is_err());
        assert!(workflow_change(&file, "a/b x/y", DELIVERY, "on").is_err());
        assert!(workflow_list(&json!({"ticketModelByRepo":"x/y=bad"}), WORKER.0).is_err());
        let claude = json!({"runModel":"opus", "runEffortByKind":"ticket=high"});
        assert!(worker_details(&claude, Some("claude")).contains("opus · effort high"));
        assert!(worker_details(&claude, Some("gpt-6.3-astra")).contains("medium"));
    }

    #[test]
    fn a_projects_review_skills_leave_the_others_alone() {
        let list = "a/b=tidy,toolkit:review-pr c/d=tidy";
        assert_eq!(
            has(list, SKILLS, "a/b").as_deref(),
            Some("tidy,toolkit:review-pr")
        );
        assert_eq!(has(list, SKILLS, "x/y"), None);
        assert_eq!(with_own(list, SKILLS, "a/b", "tidy"), "a/b=tidy c/d=tidy");
        assert_eq!(
            with_own(list, SKILLS, "a/b", ""),
            "c/d=tidy",
            "none: no entry"
        );
        // The Changes tab's line: what Autopilot has in force for the PR's repository.
        let s = snapshot(json!({
            "reviewRulesByRepo": "a/b: brief | c/d: tests", "reviewSkillsByRepo": list,
        }));
        assert_eq!(
            review_of(&s, "a/b"),
            (Some("brief".into()), Some("tidy, toolkit:review-pr".into()))
        );
        assert_eq!(review_of(&s, "x/y"), (None, None));
        assert_eq!(
            review_of(&snapshot(json!({})), "a/b"),
            (None, None),
            "an older Autopilot"
        );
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
    fn a_removed_project_leaves_autopilots_settings_and_only_it() {
        let s = snapshot(json!({
            "tracker": "github", "repos": "a/B c/d e/f",
            "runMinutesByRepo": "a/B=5 c/d=9", "reviewRulesByRepo": "a/B: brief | c/d: tests",
            "reviewSkillsByRepo": "a/B=tidy,toolkit:review-pr c/d=tidy",
            "trackerByRepo": "a/B=jira:AB c/d=github",
        }));
        // Its name in any case; what isn't in settings.json comes from what's in force.
        let file = json!({"tickets": "github", "maxTickets": 2});
        let now = in_force(&file, &s).unwrap();
        let (auto, stays) = forgotten(&file, &now, "a/b").unwrap().unwrap();
        assert!(!stays);
        assert_eq!(
            auto,
            json!({
                "tickets": "github", "maxTickets": 2, "repos": "c/d e/f",
                "trackerByRepo": "c/d=github", "runMinutesByRepo": "c/d=9",
                "reviewRulesByRepo": "c/d: tests", "reviewSkillsByRepo": "c/d=tidy",
            })
        );
        // Only what had it changes: e/f has no tracker, time limit or rules of its own.
        let (auto, _) = forgotten(&file, &now, "e/f").unwrap().unwrap();
        assert_eq!(
            auto,
            json!({"tickets": "github", "maxTickets": 2, "repos": "a/B c/d"})
        );
        assert!(forgotten(&json!("odd"), &now, "a/b").is_err());
    }

    #[test]
    fn the_last_project_listed_stays_listed_with_its_tickets_off() {
        // No repos is every repository's: emptying it would take in every repo's tickets and reviews.
        let file = json!({});
        let s = snapshot(
            json!({"tracker": "github", "runMinutesByRepo": "", "reviewRulesByRepo": "", "repos": "a/b", "trackerByRepo": "a/b=jira:AB"}),
        );
        let now = in_force(&file, &s).unwrap();
        let (auto, stays) = forgotten(&file, &now, "a/b").unwrap().unwrap();
        assert!(stays);
        assert_eq!(auto, json!({"trackerByRepo": "a/b=off"}));
        // None listed (every repository's): one never named there is turned off, once.
        let s = snapshot(
            json!({"tracker": "github", "runMinutesByRepo": "", "reviewRulesByRepo": "", "repos": "", "trackerByRepo": ""}),
        );
        let now = in_force(&file, &s).unwrap();
        let (auto, stays) = forgotten(&file, &now, "x/y").unwrap().unwrap();
        assert!(stays);
        assert_eq!(auto, json!({"trackerByRepo": "x/y=off"}));
        let s = snapshot(
            json!({"tracker": "github", "runMinutesByRepo": "", "reviewRulesByRepo": "", "repos": "", "trackerByRepo": "x/y=off"}),
        );
        let now = in_force(&file, &s).unwrap();
        assert_eq!(forgotten(&file, &now, "x/y").unwrap(), None);
    }

    #[test]
    fn a_setting_in_force_is_the_files_when_set_there_else_what_autopilot_sourced() {
        let s = snapshot(json!({
            "tracker": "jira", "repos": "a/B c/d",
            "runMinutesByRepo": "a/B=5", "reviewRulesByRepo": "a/B: brief",
            "trackerByRepo": "a/B=jira:AB",
        }));
        let file = json!({"tickets": "github", "runMinutesByRepo": "a/B=60", "repos": null});
        let now = in_force(&file, &s).unwrap();
        let all = [now.tracker, now.repos, now.minutes, now.rules, now.trackers];
        assert_eq!(
            all,
            ["github", "a/B c/d", "a/B=60", "a/B: brief", "a/B=jira:AB"]
        );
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
        let mut s = snapshot(json!({
            "runMinutesByRepo": "", "reviewRulesByRepo": "", "trackerByRepo": "",
        }));
        s.guards = waits(&["/x/config.env"]);
        let all = json!({
            "tickets": "github", "repos": "a/b", "runMinutesByRepo": "a/b=1",
            "reviewRulesByRepo": "", "reviewSkillsByRepo": "", "trackerByRepo": "a/b=off",
        });
        assert!(in_force(&all, &s).is_ok(), "all six are the file's");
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
    fn the_chip_lit_is_where_the_projects_tickets_come_from() {
        assert_eq!(source_of("jira:LS", "", "a/b"), "jira");
        assert_eq!(source_of("linear:ENG", "c/d", "a/b"), "linear");
        assert_eq!(source_of("jira", "", "a/b"), "jira", "the Mac's whole Jira");
        assert_eq!(source_of("github", "c/d A/B", "a/b"), "github");
        assert_eq!(
            source_of("github", "c/d", "a/b"),
            "off",
            "GitHub's issues are the listed repos' only"
        );
        assert_eq!(source_of("github", "", "a/b"), "off");
        assert_eq!(source_of("off", "a/b", "a/b"), "off");
        assert_eq!(source_of("", "a/b", "a/b"), "off", "no tracker");
        let all: Vec<&str> = SOURCES.iter().map(|s| s.0).collect();
        assert_eq!(all, ["github", "jira", "linear", "off"]);
        assert_eq!(next_source("github"), "jira");
        assert_eq!(next_source("off"), "github", "round again");
    }

    #[test]
    fn a_jira_project_or_linear_team_is_its_key_in_capitals() {
        assert_eq!(typed(Row::Key, " ls "), Ok("LS".into()));
        assert_eq!(typed(Row::Key, "ABC_2"), Ok("ABC_2".into()));
        assert!(typed(Row::Key, "").is_err());
        assert_eq!(
            typed(Row::Key, "abc-12"),
            Ok("ABC".into()),
            "a ticket's: its project's"
        );
        assert!(typed(Row::Key, "2AB").is_err());
    }

    #[test]
    fn a_board_s_or_a_ticket_s_link_gives_its_key() {
        for (link, key) in [
            (
                "https://acme.atlassian.net/jira/software/projects/ABC/boards/",
                "ABC",
            ),
            (
                "https://acme.atlassian.net/jira/software/c/projects/ABC/boards/7?selectedIssue=XY-1",
                "ABC",
            ),
            ("https://acme.atlassian.net/browse/ABC-12", "ABC"),
            ("https://linear.app/acme/team/ENG/active", "ENG"),
            ("https://linear.app/acme/issue/ENG-123/fix-2", "ENG"),
        ] {
            assert_eq!(typed(Row::Key, link), Ok(key.into()), "{link}");
        }
        assert!(typed(Row::Key, "https://acme.atlassian.net/jira/your-work").is_err());
        for (link, key) in [
            ("https://linear.app/acme-2/issue/ENG-1/fix", "ENG"),
            (
                "https://acme.atlassian.net/secure/RapidBoard.jspa?rapidView=7&projectKey=ABC",
                "ABC",
            ),
            (
                "https://acme.atlassian.net/jira/software/c/projects/ABC/issues?jql=x#top",
                "ABC",
            ),
        ] {
            assert_eq!(typed(Row::Key, link), Ok(key.into()), "{link}");
        }
        assert!(
            typed(
                Row::Key,
                "https://acme.atlassian.net/jira/projects?selectedProjectType=software"
            )
            .is_err(),
            "the list of projects, not one"
        );
    }

    #[test]
    fn a_folder_with_no_github_repository_has_only_itself_to_show() {
        assert_eq!(rows(false, false), [Row::Folder]);
        assert_eq!(rows(true, false).len(), 7);
        assert_eq!(rows(true, false)[2..4], [Row::Source, Row::Key]);
    }

    #[test]
    fn a_new_project_s_sheet_asks_only_where_its_tickets_come_from() {
        assert_eq!(rows(true, true), [Row::Source, Row::Key]);
        assert_eq!(
            rows(false, true),
            [Row::Folder],
            "no repository: nothing to ask"
        );
    }
}

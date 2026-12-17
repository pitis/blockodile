//! Settings: mod+comma (⌘K Open settings) opens it, Escape closes it. Its pages are a list on the
//! left, grouped by what a setting applies to, and each page says its scope under its title (#152;
//! blockodile.dev's docs have tabs General, Keyboard, Connections and Launchers: a deliberate
//! difference). While it is open the window takes the keys: on the list ↑↓ change page and Tab goes
//! into the page, where ↑↓ pick a row, ↵ chooses it and Tab goes back.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnimationExt, ClickEvent, Context, Div, ElementId, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgba,
};

use crate::install;
use crate::launchers;
use crate::settings::{self, Overlay};
use crate::setup;
use crate::{AMBER, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, LINE2, RED, SEL, c};

/// A page of Settings. Launchers shows as Agents and Connections as Other machines; the last four
/// hold Autopilot's settings (`AUTOPILOT`), each on one of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    General,
    Keyboard,
    Launchers,
    Connections,
    Extension,
    Tracker,
    Runs,
    Reviews,
    Safety,
    /// One project's page (`Page::project` says whose): `project_settings.rs`. Not in `TABS`: the
    /// list has one for each project in the window, after the others.
    Project,
}

/// The pages every window has, in the list's order.
pub const TABS: [Tab; 9] = [
    Tab::General,
    Tab::Keyboard,
    Tab::Launchers,
    Tab::Connections,
    Tab::Extension,
    Tab::Tracker,
    Tab::Runs,
    Tab::Reviews,
    Tab::Safety,
];

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Keyboard => "Keyboard",
            Tab::Launchers => "Agents",
            Tab::Connections => "Other machines",
            Tab::Extension => "Browser extension",
            Tab::Tracker => "Tracker",
            Tab::Runs => "Runs",
            Tab::Reviews => "Reviews",
            Tab::Safety => "Safety",
            // Its title and its row in the list are the project's name.
            Tab::Project => "Project",
        }
    }

    /// Whether it holds Autopilot's settings: a change on it waits for the owner's approval.
    fn autopilot(self) -> bool {
        matches!(self, Tab::Tracker | Tab::Runs | Tab::Reviews | Tab::Safety)
    }

    /// Its group in the list: what its settings apply to.
    fn group(self) -> &'static str {
        match self {
            Tab::Project => "Projects",
            t if t.autopilot() => "Tickets and runs",
            _ => "This Mac",
        }
    }
}

/// Under every page's title: no setting is one project's yet.
const SCOPE: &str = "This Mac, every project";

/// What one of Autopilot's settings is, as `autopilot.sh`'s `settings_shell` checks it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A string (a number, or an array of them, space-joined, is read too).
    Word,
    /// A whole number from this one up, below 1e9.
    Count(u64),
    Flag,
    /// Absolute, or starting `~/`.
    Path,
    /// An array of strings, typed comma-separated.
    List,
    /// A word that is one of a few, a chip each; `true`: another can be typed (the Other chip).
    Pick(&'static [&'static str], bool),
    /// `kind=effort` pairs, space separated: one of `RUN_KINDS` and one of Claude Code's efforts.
    Efforts,
    /// `owner/repo=tracker` pairs, space separated: a project's own (`model::tracker_pair`).
    Trackers,
    /// `owner/repo=<folder>` pairs, space separated: a project's wiki folder (`wiki::pair`).
    WikiDirs,
    /// `kind=model` pairs, space separated: one of `RUN_KINDS` and a model's name (`MODEL_WORD`).
    Models,
    TicketSources,
    TicketModels,
    CodexHelpers,
    /// `owner/repo=skill,skill` pairs, space separated: a project's review skills (`skills::named`).
    Skills,
}

impl Kind {
    /// Its name in `settings_shell`'s table.
    #[cfg(test)]
    fn jq(self) -> &'static str {
        match self {
            Kind::Word | Kind::Pick(..) => "word",
            Kind::Count(0) => "count0",
            Kind::Count(_) => "count60",
            Kind::Flag => "flag",
            Kind::Path => "path",
            Kind::List => "list",
            Kind::Efforts => "efforts",
            Kind::Trackers => "trackers",
            Kind::WikiDirs => "wikidirs",
            Kind::Models => "models",
            Kind::TicketSources => "sources",
            Kind::TicketModels => "ticketmodels",
            Kind::CodexHelpers => "helpers",
            Kind::Skills => "skills",
        }
    }
}

/// Claude Code's aliases for each family's latest model (`chat::MODELS`, held to it by a test): the
/// chips of Runs' model. Hush#157 stopped on `opus-5.5`, typed.
const MODELS: [&str; 4] = ["fable", "opus", "sonnet", "haiku"];

/// A model's name in `runModelByKind`, as autopilot.sh's `MODEL_PAIR` and `models` take it (a test
/// holds them to it), then an optional `[1m]` (1M context): never an option, since it reaches
/// claude's command line. A Bedrock id has `:`, a Vertex one `@`.
#[cfg(test)]
const MODEL_WORD: &str = "[A-Za-z0-9][A-Za-z0-9._:@/-]{0,99}";
fn model_word(m: &str) -> bool {
    let m = m.strip_suffix("[1m]").unwrap_or(m);
    let mut c = m.chars();
    c.next().is_some_and(|f| f.is_ascii_alphanumeric())
        && m.len() <= 100
        && c.all(|x| x.is_ascii_alphanumeric() || "._:@/-".contains(x))
}

/// The kinds of run `runEffortByKind` and `runModelByKind` name (autopilot.sh's `by_kind`); `bug`: a Bug ticket.
const RUN_KINDS: [&str; 8] = [
    "ticket", "bug", "review", "fix", "ci", "mention", "findings", "wiki",
];

/// One of Autopilot's settings: its key, what it does, what it is.
type Setting = (&'static str, &'static str, Kind);

/// Autopilot's settings in settings.json's "autopilot" object (#38), as `autopilot.sh` reads them (a
/// test holds the two to the same keys and kinds), what each does (config.example.env), and the
/// page it is on, in the page's order (#153).
const AUTOPILOT: [(&str, &str, Kind, Tab); 53] = [
    (
        "tickets",
        "Where the tickets are",
        Kind::Pick(&["jira", "linear", "github"], false),
        Tab::Tracker,
    ),
    (
        "codeHost",
        "Where the code is",
        Kind::Pick(&["github", "gitlab", "gitea", "bitbucket"], false),
        Tab::Tracker,
    ),
    (
        "repos",
        "Repositories it may work in (owner/repo, space separated)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "trackerByRepo",
        "A project's own tracker (owner/repo=jira:ABC, linear:ENG, github or off; its page sets it)",
        Kind::Trackers,
        Tab::Tracker,
    ),
    (
        "tickEvery",
        "Seconds between checks, 60+ (after autopilot.sh install)",
        Kind::Count(60),
        Tab::Tracker,
    ),
    (
        "githubIssuesQuery",
        "GitHub: which issues are yours (search query)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubProject",
        "GitHub: Projects boards (owner/number, space separated)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubProjectStatus",
        "GitHub: the board's column to take from",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubStartStatus",
        "GitHub: status when a run starts",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubReviewStatus",
        "GitHub: status when its PR is up",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubMergedStatus",
        "GitHub: status once its PRs are merged (unset: Done)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubStartLabel",
        "GitHub: label when a run starts",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "githubReviewLabel",
        "GitHub: label when its PR is up",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "jiraJql",
        "Jira: which tickets are yours (JQL)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "jiraBoard",
        "Jira: the Board tab's board (its number)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "jiraStartStatus",
        "Jira: status when a run starts",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "jiraReviewStatus",
        "Jira: status when its PR is up",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "jiraMergedStatus",
        "Jira: status once its PRs are merged (unset: it stays)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "linearFilter",
        "Linear: which tickets are yours (IssueFilter JSON)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "linearTeam",
        "Linear: the Board tab's team key",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "linearStartStatus",
        "Linear: status when a run starts",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "linearReviewStatus",
        "Linear: status when its PR is up",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "linearMergedStatus",
        "Linear: status once its PRs are merged (unset: it stays)",
        Kind::Word,
        Tab::Tracker,
    ),
    (
        "runModel",
        "Claude Code's model",
        Kind::Pick(&MODELS, true),
        Tab::Runs,
    ),
    (
        "runModelByKind",
        "A kind of run's own model (ci=sonnet mention=sonnet by default; bug: a Bug ticket, ci: a red CI's fix round)",
        Kind::Models,
        Tab::Runs,
    ),
    (
        "runEffort",
        "Claude Code's effort",
        Kind::Pick(&crate::chat::EFFORTS, false),
        Tab::Runs,
    ),
    (
        "runEffortByKind",
        "A kind of run's own effort (fix=high mention=high; bug: a Bug ticket, ci: a red CI's fix round)",
        Kind::Efforts,
        Tab::Runs,
    ),
    (
        "runMinutes",
        "How long a run may go, in minutes (30 by default, 0: no limit)",
        Kind::Count(0),
        Tab::Runs,
    ),
    (
        "runMinutesByRepo",
        "A project's own limit (owner/repo=60, space separated)",
        Kind::Word,
        Tab::Runs,
    ),
    (
        "wikiDirByRepo",
        "A project's wiki folder when it isn't .blockodile/wiki (owner/repo=docs/vault, space separated)",
        Kind::WikiDirs,
        Tab::Runs,
    ),
    (
        "branchPrefix",
        "Its branches' prefix",
        Kind::Word,
        Tab::Runs,
    ),
    ("workspace", "Where the clones live", Kind::Path, Tab::Runs),
    (
        "contextWindowTokens",
        "Context window, in tokens",
        Kind::Count(0),
        Tab::Runs,
    ),
    (
        "maxTickets",
        "Tickets at once, until the limit above is clicked: it wins from then on",
        Kind::Count(0),
        Tab::Runs,
    ),
    (
        "talk",
        "How it tells you about your held work: here, or a note on its ticket or PR that your reply answers",
        Kind::Pick(&["terminal", "comments"], false),
        Tab::Runs,
    ),
    (
        "ticketSourcesByRepo",
        "Source limits · use Workflow → Development → Advanced or enter owner/repo=auto,8,2,window,24 (view KB, cache MB, retries, handling, turns)",
        Kind::TicketSources,
        Tab::Runs,
    ),
    (
        "ticketModelByRepo",
        "Set owner/repo=gpt-6.3-astra for tickets and Codex reviews at medium effort. Use codex for default Codex tickets or claude for Claude tickets.",
        Kind::TicketModels,
        Tab::Runs,
    ),
    (
        "codexHelperByRepo",
        "Codex screening and review classification. Use owner/repo=gpt-6-luna (default) or owner/repo=worker to reuse the implementation model.",
        Kind::CodexHelpers,
        Tab::Runs,
    ),
    (
        "ticketPrRepos",
        "Allow Astra to open a draft PR after project checks (owner/repo, space separated)",
        Kind::Word,
        Tab::Runs,
    ),
    (
        "reviewAuthors",
        "Review these authors' PRs without asking",
        Kind::Word,
        Tab::Reviews,
    ),
    (
        "reviewers",
        "Reviewers its PRs request (comma separated)",
        Kind::Word,
        Tab::Reviews,
    ),
    (
        "reviewRules",
        "What reviews also look for, in every project",
        Kind::Word,
        Tab::Reviews,
    ),
    (
        "reviewRulesByRepo",
        "A project's own review rules (owner/repo: the rules | other/repo: the rules)",
        Kind::Word,
        Tab::Reviews,
    ),
    (
        "reviewSkillsByRepo",
        "A project's review skills (owner/repo=skill,skill; its page picks them)",
        Kind::Skills,
        Tab::Reviews,
    ),
    (
        "reviewRounds",
        "Fix rounds the review of a PR Autopilot opened may start (0: its findings are only listed)",
        Kind::Count(0),
        Tab::Reviews,
    ),
    (
        "reviewPriority",
        "The lowest priority a review's finding is kept at (P0 is the worst)",
        Kind::Pick(&["P0", "P1", "P2"], false),
        Tab::Reviews,
    ),
    (
        "prScreenshots",
        "Before and after screenshots on a PR that changes what you see (on unless switched off here)",
        Kind::Flag,
        Tab::Reviews,
    ),
    (
        "githubOwner",
        "GitHub: review requests and my PRs in this org or user only",
        Kind::Word,
        Tab::Reviews,
    ),
    (
        "maxReviews",
        "Reviews at once, until the limit above is clicked: it wins from then on",
        Kind::Count(0),
        Tab::Reviews,
    ),
    (
        "permissionMode",
        "Claude Code's permission mode",
        Kind::Pick(&["auto", "acceptEdits"], true),
        Tab::Safety,
    ),
    (
        "extraAllowedTools",
        "More tools runs may use (comma separated)",
        Kind::List,
        Tab::Safety,
    ),
    (
        "extraDeniedTools",
        "Tools runs may not use (comma separated)",
        Kind::List,
        Tab::Safety,
    ),
    (
        "screenWithClaude",
        "Screen tickets and PRs with a small model call",
        Kind::Flag,
        Tab::Safety,
    ),
];

/// Page `tab`'s settings, top to bottom.
fn settings_of(tab: Tab) -> Vec<Setting> {
    (AUTOPILOT.iter().filter(|s| s.3 == tab))
        .map(|&(key, says, kind, _)| (key, says, kind))
        .collect()
}

/// Where Autopilot's setting `key` is: its page and its row there.
fn page_of(key: &str) -> Option<(Tab, usize)> {
    let tab = AUTOPILOT.iter().find(|s| s.0 == key)?.3;
    let row = settings_of(tab).iter().position(|s| s.0 == key)?;
    Some((tab, row))
}

/// What a click or ↵ asks of one of Autopilot's settings.
#[derive(Clone, PartialEq)]
enum Do {
    /// ↵, or a click on its row: a switch's next state, else the field, holding the value in
    /// force. Never a chip's next choice: a stray ↵ would change the tracker, the model or the
    /// permission mode, and stop runs for an approval nobody meant to ask for.
    Next,
    /// A click on a chip: this value (null: config.env's again).
    Set(serde_json::Value),
    /// A click on Other: the field, empty unless what is set was typed there.
    Type,
}

/// What a row of chips shows for `v`: the chip that is lit (the file holds its word, as a click
/// writes it), or what is set that is no chip's (another word, an array, a number, ""). Neither:
/// it isn't set, and config.env's is lit.
fn chip_of(
    choices: &'static [&'static str],
    v: Option<&serde_json::Value>,
) -> (Option<&'static str>, Option<String>) {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return (None, None);
    };
    match v.as_str().and_then(|w| choices.iter().find(|c| **c == w)) {
        Some(c) => (Some(c), None),
        None => match autopilot_text(Kind::Word, Some(v)) {
            t if t.is_empty() => (None, Some("\"\"".into())),
            t => (None, Some(t)),
        },
    }
}

/// What a write of `key` says: what it is now, and that Autopilot waits for the approval.
fn saved(key: &str, value: &serde_json::Value) -> String {
    use serde_json::Value;
    let is = match value {
        Value::Null => "config.env's again".to_string(),
        Value::String(s) if s.is_empty() => "empty now".to_string(),
        Value::Bool(on) => format!("{} now", if *on { "on" } else { "off" }),
        v => format!("{} now", autopilot_text(Kind::Word, Some(v))),
    };
    format!("{key} is {is}. Autopilot stops until you approve the change")
}

/// Whether `key` is `value` already in settings.json's "autopilot" object (an absent key is null):
/// the same value again writes nothing, as a write changes the hash Autopilot's guard holds.
fn unchanged(autopilot: &serde_json::Value, key: &str, value: &serde_json::Value) -> bool {
    autopilot.get(key).unwrap_or(&serde_json::Value::Null) == value
}

/// What `typed` is as a setting of `kind`, checked as `settings_shell` checks it, so a value the
/// window writes never stops Autopilot's read: empty is null (config.env's value applies).
fn autopilot_value(kind: Kind, typed: &str) -> Result<serde_json::Value, String> {
    let t = typed.trim();
    if crate::modules::hides(t) {
        return Err("Plain characters on one line only".into());
    }
    if t.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    match kind {
        // Typed where no other can be: one of the chips' words, as a click would write.
        Kind::Pick(choices, false) if !choices.contains(&t) => {
            Err(format!("One of {}", choices.join(", ")))
        }
        Kind::Word | Kind::Pick(..) => Ok(t.into()),
        Kind::Flag => Err("A flag is switched with ↵, not typed".into()),
        Kind::Count(min) => match t.parse::<u64>() {
            Ok(n) if n >= min && n < 1_000_000_000 => Ok(n.into()),
            _ => Err(format!("A whole number, {min} or more")),
        },
        Kind::Path if t.starts_with('/') || t.starts_with("~/") => Ok(t.into()),
        Kind::Path => Err("An absolute path, or one starting ~/".into()),
        Kind::List => Ok((t.split(',').map(str::trim))
            .filter(|s| !s.is_empty())
            .map(serde_json::Value::from)
            .collect::<Vec<_>>()
            .into()),
        Kind::Efforts
            if (t.split(' ').filter(|p| !p.is_empty())).all(|p| {
                p.split_once('=').is_some_and(|(k, e)| {
                    RUN_KINDS.contains(&k) && crate::chat::EFFORTS.contains(&e)
                })
            }) =>
        {
            Ok(t.into())
        }
        Kind::TicketSources => {
            crate::project_settings::source_list(&serde_json::json!({"ticketSourcesByRepo":t}))?;
            Ok(t.into())
        }
        Kind::CodexHelpers => {
            if !crate::project_settings::valid_helpers(t) {
                return Err("Use space-separated owner/repo=gpt-6-luna or owner/repo=worker".into());
            }
            Ok(t.into())
        }
        Kind::TicketModels => {
            for pair in t.split(' ').filter(|p| !p.is_empty()) {
                if !pair.split_once('=').is_some_and(|(repo, model)| {
                    crate::model::tracker_pair(&format!("{repo}=github"))
                        && !repo.contains("/.")
                        && matches!(model, "claude" | "codex" | "gpt-6.3-astra")
                }) {
                    return Err("Use space-separated owner/repo=gpt-6.3-astra, owner/repo=codex or owner/repo=claude".into());
                }
            }
            Ok(t.into())
        }
        Kind::Models
            if (t.split(' ').filter(|p| !p.is_empty())).all(|p| {
                p.split_once('=')
                    .is_some_and(|(k, m)| RUN_KINDS.contains(&k) && model_word(m))
            }) =>
        {
            Ok(t.into())
        }
        Kind::Models => Err(format!(
            "kind=model pairs, space separated: kinds {}; a model's name (sonnet, claude-opus-5-5)",
            RUN_KINDS.join(", ")
        )),
        Kind::Trackers if t.split(' ').filter(|p| !p.is_empty()).all(crate::model::tracker_pair) => {
            Ok(t.into())
        }
        Kind::WikiDirs if t.split(' ').filter(|p| !p.is_empty()).all(crate::wiki::pair) => {
            Ok(t.into())
        }
        Kind::WikiDirs => Err(
            "owner/repo=<folder> pairs, space separated: a folder inside the repository, as \
             docs/vault (no / at either end, no .., only .blockodile/wiki may start with a dot)"
                .into(),
        ),
        Kind::Trackers => Err(
            "owner/repo=tracker pairs, space separated: github, off, jira:KEY or linear:KEY (KEY in \
             capitals, as in ABC-12)"
                .into(),
        ),
        Kind::Skills
            if (t.split(' ').filter(|p| !p.is_empty())).all(|p| {
                p.split_once('=').is_some_and(|(repo, names)| {
                    crate::model::tracker_pair(&format!("{repo}=github"))
                        && names.split(',').all(crate::skills::named)
                })
            }) =>
        {
            Ok(t.into())
        }
        Kind::Skills => Err(
            "owner/repo=skill,skill pairs, space separated: a project's page picks them from the \
             ones installed"
                .into(),
        ),
        Kind::Efforts => Err(format!(
            "kind=effort pairs, space separated: kinds {}; efforts {}",
            RUN_KINDS.join(", "),
            crate::chat::EFFORTS.join(", ")
        )),
    }
}

/// A setting's value as its row shows it and its field starts from: lists comma-joined, a word's
/// array space-joined (as jq joins it), a flag on or off; empty when it isn't set.
fn autopilot_text(kind: Kind, v: Option<&serde_json::Value>) -> String {
    use serde_json::Value;
    let join = |a: &[Value], by: &str| {
        let words: Vec<String> = (a.iter())
            .map(|v| v.as_str().map_or_else(|| v.to_string(), String::from))
            .collect();
        words.join(by)
    };
    match v {
        None | Some(Value::Null) => String::new(),
        Some(v) if kind == Kind::Flag => (if *v == Value::Bool(true) || *v == 1 {
            "on"
        } else {
            "off"
        })
        .into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => join(a, if kind == Kind::List { ", " } else { " " }),
        Some(v) => v.to_string(),
    }
}

/// A word setting's value as text (an array space-joined, as jq joins it); empty when not set.
pub(crate) fn word(v: Option<&serde_json::Value>) -> String {
    autopilot_text(Kind::Word, v)
}

fn autopilot_shown(kind: Kind, v: Option<&serde_json::Value>) -> String {
    match autopilot_text(kind, v) {
        t if t.is_empty() && v.is_none_or(|v| v.is_null()) => "config.env's".into(),
        t => t,
    }
}

/// ↵ on a flag: on, off, then config.env's again.
fn next_flag(now: Option<&serde_json::Value>) -> serde_json::Value {
    use serde_json::Value;
    match now {
        Some(v) if *v == Value::Bool(true) || *v == 1 => false.into(),
        Some(v) if *v == Value::Bool(false) || *v == 0 => Value::Null,
        _ => true.into(),
    }
}

/// The row a pick on `tab`'s row `row` lands on, with `launchers` launchers: a Launchers row past
/// the list is its + row (drawn after them).
fn choice(tab: Tab, row: usize, launchers: usize) -> usize {
    if tab == Tab::Launchers {
        row.min(launchers)
    } else {
        row
    }
}

/// settings.json's "autopilot" object (null without one), or why the file can't be read.
pub(crate) fn read_autopilot() -> Result<serde_json::Value, String> {
    match std::fs::read_to_string(settings::path()) {
        Ok(json) => {
            let path = settings::path();
            match serde_json::from_str::<serde_json::Value>(&json).map(|v| v["autopilot"].clone()) {
                Ok(a) if a.is_null() || a.is_object() => Ok(a),
                // Autopilot can't read it either, and a write would refuse it: said here, not
                // drawn as 38 settings left to config.env.
                Ok(_) => Err(format!(
                    "{}: autopilot isn't an object: fix it by hand first",
                    path.display()
                )),
                Err(e) => Err(format!(
                    "{} isn't valid JSON ({e}): fix it by hand first",
                    path.display()
                )),
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Value::Null),
        Err(e) => Err(format!("{}: {e}", settings::path().display())),
    }
}

/// The choices for `mod` (the docs: "Cmd/Super, Ctrl, or both"), as General's Shortcut key has them.
const MODIFIERS: [(Overlay, &str); 3] = [
    (Overlay::Cmd, "⌘ Cmd"),
    (Overlay::Ctrl, "⌃ Ctrl"),
    (Overlay::Both, "Both"),
];

/// ↵ on the Shortcut key: the next of its three choices, round again.
fn after(o: Overlay) -> Overlay {
    let at = MODIFIERS.iter().position(|m| m.0 == o).unwrap_or(0);
    MODIFIERS[(at + 1) % MODIFIERS.len()].0
}

/// A command as Keyboard lists it: id, name and chord as shown (`Keys::catalog`).
type Command = (String, &'static str, Option<String>);

/// Keyboard's rows: the commands whose name or id holds `find`, in any case.
fn found(all: Vec<Command>, find: &str) -> Vec<Command> {
    let find = find.trim().to_lowercase();
    (all.into_iter())
        .filter(|(id, name, _)| {
            name.to_lowercase().contains(&find) || id.to_lowercase().contains(&find)
        })
        .collect()
}

/// A long page shows this many rows at a time, around the picked one.
const SHOWN: usize = 12;

/// Settings while it is open: the page and the row picked in it.
pub struct Page {
    pub tab: Tab,
    pub row: usize,
    /// The keys are on the page's rows (after Tab, or a click on one), not on the list of pages.
    pub inside: bool,
    /// Keyboard: what is typed in its search.
    pub find: String,
    /// A project's page: its workspace.
    pub project: Option<String>,
    /// Keyboard: the picked row's command takes the next keystroke (Escape unbinds it).
    pub recording: bool,
    /// Autopilot: what is typed for the picked row's setting (↵ writes it, Esc leaves it).
    pub editing: Option<String>,
    /// Launchers: the launcher the field was opened on (none: the + row); a save lands only on it.
    pub launcher: Option<launchers::Launcher>,
    /// A project's page: the tracker picked on Tickets from whose key is typed (jira or linear).
    pub picking: Option<&'static str>,
    /// A project's page as the sheet New project opens: only where its tickets come from, and a
    /// save there is approved too where nothing else waits (`Guards::only_settings`).
    pub setup: bool,
    /// A project's page: what `autopilot.sh check` said of the tracker last saved there.
    pub check: Option<crate::project_settings::Check>,
    /// Autopilot: settings.json's "autopilot" object as read when Settings opened and after each
    /// write, or why the file can't be read.
    pub autopilot: Result<serde_json::Value, String>,
    /// A project's page: the skills Claude Code has installed, read when Settings opened (#16),
    /// and why not all of them could be listed, when so.
    pub skills: Vec<String>,
    pub skills_unread: Option<String>,
    /// Which opening this is: the fade-in runs once per opening.
    pub opened: u64,
}

/// What a key does in Settings.
#[derive(Debug, PartialEq)]
pub enum Step {
    Close,
    /// ↵ on row n of the tab.
    Choose(usize),
    Moved,
    Nothing,
}

impl Page {
    /// Picks row `row` for ↵ or a click: false on the row being typed in (the typing goes on); any
    /// other pick ends the typing, which the next ↵ would write into that row's setting.
    pub fn pick(&mut self, row: usize) -> bool {
        if self.editing.is_some() && self.row == row {
            return false;
        }
        (self.row, self.editing, self.inside) = (row, None, true);
        true
    }

    /// Whether row `i` is the one the keys are on (none while they are on the list).
    pub(crate) fn on(&self, i: usize) -> bool {
        self.inside && self.row == i
    }

    /// Shows page `tab` from its top, the keys on the list.
    fn open(&mut self, tab: Tab) {
        (self.tab, self.row, self.inside) = (tab, 0, false);
        (self.recording, self.editing, self.project) = (false, None, None);
        (self.picking, self.setup, self.check) = (None, false, None);
        self.find.clear();
    }

    /// Shows project `w`'s page.
    pub(crate) fn open_project(&mut self, w: String) {
        self.open(Tab::Project);
        self.project = Some(w);
    }

    /// ↑↓ on the list where it reaches the projects' pages (`projects`: their workspaces, in the
    /// list's order), which `step` doesn't know. True when it took the key.
    fn walk(&mut self, key: &str, projects: &[String]) -> bool {
        if self.inside || !matches!(key, "up" | "down") {
            return false;
        }
        let at = (self.project.as_ref()).and_then(|p| projects.iter().position(|x| x == p));
        let to = match (self.tab, key, at) {
            (Tab::Safety, "down", _) => projects.first(),
            (Tab::Project, "down", Some(at)) => projects.get(at + 1),
            (Tab::Project, "up", Some(at)) if at > 0 => projects.get(at - 1),
            // Up from the first project, or from one that left the window.
            (Tab::Project, "up", _) => {
                self.open(Tab::Safety);
                return true;
            }
            (Tab::Project, ..) => None,
            _ => return false,
        };
        if let Some(w) = to {
            self.open_project(w.clone());
        }
        true
    }

    /// Takes key `key` (gpui's name) with `rows` rows in the page. On the list ↑↓ change page and
    /// Tab or ↵ go into the page; in it ↑↓ pick a row and Tab goes back. Both stop at their ends.
    pub fn step(&mut self, key: &str, rows: usize) -> Step {
        let at = TABS.iter().position(|t| *t == self.tab).unwrap_or(0);
        match (key, self.inside) {
            ("escape", _) => return Step::Close,
            ("enter", true) if self.row < rows => return Step::Choose(self.row),
            ("down", true) if self.row + 1 < rows => self.row += 1,
            ("up", true) if self.row > 0 => self.row -= 1,
            ("tab", true) => self.inside = false,
            ("down", false) if at + 1 < TABS.len() => self.open(TABS[at + 1]),
            ("up", false) if at > 0 => self.open(TABS[at - 1]),
            ("tab" | "enter", false) if self.enters(rows) => {
                (self.inside, self.row) = (true, self.row.min(rows.saturating_sub(1)));
            }
            _ => return Step::Nothing,
        }
        Step::Moved
    }

    /// Whether Tab goes into the page, with `rows` rows: one with nothing to pick has nothing to
    /// go into, but Keyboard always has its search (which may have found nothing).
    fn enters(&self, rows: usize) -> bool {
        rows > 0 || self.tab == Tab::Keyboard
    }

    /// Keyboard's search takes what is typed on its page (`typed`: none with ⌘ or Ctrl held), from
    /// the list too, and the keys are in the page from then on. Not the keys that move, which are
    /// `step`'s. True when it took the key.
    fn search(&mut self, key: &str, typed: Option<&str>) -> bool {
        if self.tab != Tab::Keyboard {
            return false;
        }
        let was = self.find.len();
        match (key, typed) {
            ("up" | "down" | "enter" | "tab" | "escape", _) => return false,
            ("backspace", _) => {
                self.find.pop();
            }
            (_, Some(t)) => self.find.push_str(t),
            _ => return false,
        }
        self.inside = true;
        // Other commands are found now: the top of them.
        if self.find.len() != was {
            self.row = 0;
        }
        true
    }

    /// Keyboard's picked command among `all`: a row of what the search found, not of the catalog.
    fn command(&self, all: Vec<Command>) -> Option<Command> {
        found(all, &self.find).into_iter().nth(self.row)
    }
}

/// Safety's Lock row, after its settings: its label and what it does.
const LOCK: (&str, &str) = (
    "Lock with admin password",
    "Puts the policy hook where nothing running as you can remove it. macOS asks for your \
     password, and again after an update.",
);

/// The Lock row's place on Safety: after its settings.
fn lock_row() -> usize {
    settings_of(Tab::Safety).len()
}

/// The Lock row's button and line.
fn lock_says(lock: install::Lock) -> (&'static str, &'static str) {
    match lock {
        install::Lock::Off => ("Lock", LOCK.1),
        install::Lock::On => ("Unlock", "Locked. Unlock asks for your password again."),
        install::Lock::Stale => (
            "Lock again",
            "Locked by an older build: Lock again puts this one's hook in its place. macOS asks \
             for your password.",
        ),
    }
}

/// Why Install or the Lock waits for Approve, if it does: Install trusts every guard file (`agent
/// install`) and the Lock runs your installed CLI as root, so a change you never saw would pass
/// unseen. A Mac with no approval yet may still Install, which gives the first. `guards`: the
/// snapshot's, None without one (for the Lock, without a current one).
fn unapproved(guards: Option<&crate::model::Guards>, lock: bool) -> Option<&'static str> {
    let Some(g) = guards else {
        return lock.then_some(
            "Autopilot's state can't be read yet, so nothing says its files were approved: try again in a moment",
        );
    };
    (g.waiting() && (lock || !g.changed.is_empty())).then_some(
        "Autopilot's files changed since you last approved them: look at them and Approve first",
    )
}

/// The rows of `len` to show, `SHOWN` at most, so that `row` is among them.
fn window(row: usize, len: usize) -> std::ops::Range<usize> {
    let start = row.saturating_sub(SHOWN - 1).min(len.saturating_sub(SHOWN));
    start..len.min(start + SHOWN)
}

impl Desktop {
    /// How many rows the page has to pick from.
    fn tab_rows(&self, page: &Page) -> usize {
        match page.tab {
            // The Shortcut key, Open at login, Check again, and herdr's fix when it's missing (the
            // docs: a failing row carries the button that fixes it).
            Tab::General => {
                3 + usize::from(matches!(self.setup_herdr, Some(Err(_))))
                    + usize::from(self.install_row().is_some())
            }
            Tab::Keyboard => found(self.keys.catalog(), &page.find).len(),
            Tab::Connections => 0,
            // Copy the folder.
            Tab::Extension => 1,
            // Each launcher, then Add a launcher.
            Tab::Launchers => self.launchers.len() + 1,
            // Safety's settings, then its Lock row.
            Tab::Safety => lock_row() + 1,
            Tab::Tracker | Tab::Runs | Tab::Reviews => settings_of(page.tab).len(),
            Tab::Project => self.project_rows(page).len(),
        }
    }

    /// Health's checks (blockodile.dev's /docs/troubleshooting): herdr's version, run off the UI
    /// thread; the Terminal server and Ticket runner rows are what the poll last found. `say`: the
    /// footer tells what they found (Check again, ⌘K Check health again).
    pub(crate) fn check_setup(&mut self, say: bool, cx: &mut Context<Self>) {
        // Asked for: its row says Checking until herdr answers, not its last answer.
        if say {
            self.setup_herdr = None;
            cx.notify();
        }
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let (out, status, older) = (cx.background_executor())
                .spawn(async move {
                    (
                        cli.herdr_command().arg("--version").output(),
                        installed_status(),
                        install::outdated(),
                    )
                })
                .await;
            let printed = (out.ok().filter(|o| o.status.success()))
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
            let _ = this.update(cx, |this, cx| {
                this.setup_herdr = Some(setup::herdr(printed.as_deref()));
                this.setup_policy = Some(install::health(&status, older));
                this.setup_lock = install::lock(&status);
                if say {
                    let rows = this.setup_rows();
                    let waiting = rows.iter().find(|(_, r)| r.is_none()).map(|(n, _)| *n);
                    let bad = (rows.into_iter()).find_map(|(n, r)| r?.err().map(|e| (n, e)));
                    match (bad, waiting) {
                        (Some((name, why)), _) => {
                            this.show(format!("Health: {name}: {why}"), true, cx)
                        }
                        (None, Some(name)) => {
                            this.show(format!("Health: still checking {name}"), false, cx)
                        }
                        (None, None) => this.show("Health: all good".into(), false, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Health's rows: what Blockodile needs on this Mac (herdr, its server, Autopilot), and what
    /// was found or what's wrong (none: still checking).
    fn setup_rows(&self) -> [(&'static str, Option<Result<String, String>>); 4] {
        let found = |e: &Option<String>, ok: &str| Some(e.clone().map_or(Ok(ok.to_string()), Err));
        [
            ("Terminals", self.setup_herdr.clone()),
            ("Terminal server", found(&self.herdr_error, "Running")),
            (
                "Ticket runner",
                // Before the poll's first read nothing is known yet: checking, not answering.
                found(&self.autopilot_error, "Answering")
                    .filter(|_| self.autopilot.is_some() || self.autopilot_error.is_some()),
            ),
            ("Policy hook", self.setup_policy.clone()),
        ]
    }

    /// The Install row's place in General, after herdr's fix: shown while Install would end what
    /// Health found (`install::offers`).
    fn install_row(&self) -> Option<usize> {
        let herdr = usize::from(matches!(self.setup_herdr, Some(Err(_))));
        (self.setup_policy.as_ref())
            .filter(|h| install::offers(h))
            .map(|_| 3 + herdr)
    }

    /// Installs Blockodile (#196): `apply` as you, no password, with this app's CLI (run from a
    /// checkout: the one it built) and the Node on your PATH; then the repo copy's queue and config moved in (`agent install --from`)
    /// and the window switched to the installed engine.
    pub(crate) fn install_blockodile(&mut self, cx: &mut Context<Self>) {
        if self.installing {
            return;
        }
        // As Open at login: the demo's paths go when it quits, and Install changes the real Mac.
        if std::env::var_os("BLOCKODILE_DEMO").is_some() {
            let why = "The demo's paths go when it quits: install from a window of your own";
            return self.show(why.into(), true, cx);
        }
        if let Some(why) = unapproved(self.autopilot.as_ref().map(|s| &s.guards), false) {
            return self.show(why.into(), true, cx);
        }
        // `agent_path` (the login shell's PATH, which `apply` runs on) is None until its read lands.
        let Some(path) = self.agent_path.clone() else {
            let why = "Still reading your PATH: try Install again in a moment";
            return self.show(why.into(), true, cx);
        };
        let Some(node) = install::on_path("node", &path) else {
            let why = "Installing needs Node 24 or newer on your PATH: install it from nodejs.org";
            return self.show(why.into(), true, cx);
        };
        let bundle = install::bundle();
        if !bundle.exists() {
            let why = format!("No CLI built at {}: run make app", bundle.display());
            return self.show(why, true, cx);
        }
        // The repo copy this window drives moves in; an installed one has nothing to move.
        let from = self.cli.repo_copy();
        self.installing = true;
        self.show("Installing Blockodile…".into(), false, cx);
        cx.spawn(async move |this, cx| {
            let ran = (cx.background_executor())
                .spawn(async move { run_install(&node, &bundle, &path, from.as_deref()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.installing = false;
                match ran {
                    Ok((health, notes)) => {
                        this.cli = std::sync::Arc::new(crate::cli::Cli::after_install());
                        let mut said = install::done(&health, &notes);
                        // Open at login pinned the copy it moved in from.
                        if crate::login::starts().is_some() {
                            let dir =
                                (this.cli.autopilot.parent()).unwrap_or(std::path::Path::new("/"));
                            if let Err(e) = crate::login::set(true, this.agent_path.as_deref(), dir)
                            {
                                said = format!(
                                    "{said} · Open at login still starts the old copy: {e}"
                                );
                            }
                        }
                        this.show(said, health.is_err(), cx);
                    }
                    Err(why) => this.show(why, true, cx),
                }
                // Whatever got as far as it did: Health says what's on the Mac now.
                this.check_setup(false, cx);
            });
        })
        .detach();
    }

    /// Safety's Lock row (`apply --lock`, or `--unlock` when locked) as root behind macOS's own
    /// password dialog, with your installed CLI and its own Node (so the Lock is the build you
    /// have, and root runs nothing outside the folder Autopilot's guards watch). A cancel says
    /// nothing; then Health is read again.
    fn lock_blockodile(&mut self, cx: &mut Context<Self>) {
        if self.installing {
            return;
        }
        if std::env::var_os("BLOCKODILE_DEMO").is_some() {
            let why = "The demo's paths go when it quits: lock from a window of your own";
            return self.show(why.into(), true, cx);
        }
        let current = (self.autopilot.as_ref())
            .filter(|_| self.autopilot_error.is_none())
            .map(|s| &s.guards);
        if let Some(why) = unapproved(current, true) {
            return self.show(why.into(), true, cx);
        }
        let Some(path) = self.agent_path.clone() else {
            let why = "Still reading your PATH: try again in a moment";
            return self.show(why.into(), true, cx);
        };
        let (node, bundle) = (
            install::dir().join("node"),
            install::dir().join("lib/blockodile.mjs"),
        );
        if !node.exists() || !bundle.exists() {
            let why = "Install Blockodile first: Settings → General → Install";
            return self.show(why.into(), true, cx);
        }
        let Some(user) = install::user_name() else {
            return self.show("This account has no name to lock for".into(), true, cx);
        };
        // SAFETY: getuid has no failure.
        let who = (user, unsafe { libc::getuid() });
        let (args, prompt, doing, done) = match self.setup_lock {
            install::Lock::Off | install::Lock::Stale => (
                "apply --lock",
                "Blockodile locks its policy hook for your coding agents.",
                "Locking Blockodile's policy hook…",
                "Blockodile's policy hook is locked",
            ),
            install::Lock::On => (
                "apply --unlock",
                "Blockodile removes the lock on its policy hook.",
                "Unlocking Blockodile's policy hook…",
                "Blockodile's policy hook is unlocked",
            ),
        };
        self.installing = true;
        self.show(doing.into(), false, cx);
        cx.spawn(async move |this, cx| {
            let ran = (cx.background_executor())
                .spawn(async move { run_as_root(&node, &bundle, &who, &path, args, prompt) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.installing = false;
                match ran {
                    Ok(()) => this.show(done.into(), false, cx),
                    Err(None) => cx.notify(),
                    Err(Some(why)) => this.show(why, true, cx),
                }
                this.check_setup(false, cx);
            });
        })
        .detach();
    }

    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.check_setup(false, cx);
        // A number half typed before mod+comma would jump behind Settings, as with the palette.
        self.digits.clear();
        self.palettes += 1;
        // The launchers as their file has them now, not as the last ⌘K found them; and the login
        // item (its file may have gone, or been rewritten, since).
        self.launchers_read(cx);
        self.start_at_login = crate::login::starts();
        let (skills, skills_unread) = crate::skills::installed(&crate::chat::config_dir());
        self.settings = Some(Page {
            tab: Tab::General,
            row: 0,
            inside: false,
            find: String::new(),
            project: None,
            recording: false,
            editing: None,
            launcher: None,
            picking: None,
            setup: false,
            check: None,
            autopilot: read_autopilot(),
            skills,
            skills_unread,
            opened: self.palettes,
        });
        self.focus.focus(window);
        cx.notify();
    }

    /// Settings opened on Autopilot's setting `key`, in its page (the panel's Trust authors opens
    /// reviewAuthors, an empty board tickets).
    pub(crate) fn open_setting(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(window, cx);
        if let (Some(page), Some((tab, row))) = (self.settings.as_mut(), page_of(key)) {
            (page.tab, page.row, page.inside) = (tab, row, true);
        }
    }

    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.focus_block(window, cx);
    }

    /// A key while Settings is open (the palette, opened over it, takes them first).
    pub(crate) fn settings_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        if self.settings.as_ref().is_some_and(|p| p.recording) {
            return self.record(k, cx);
        }
        if self.settings.as_ref().is_some_and(|p| p.editing.is_some()) {
            // A held ↵ doesn't save the field it has just opened.
            if !(e.is_held && k.key == "enter") {
                self.edit_key(k, cx);
            }
            return;
        }
        if self.keys.get(k) == Some(settings::Key::Palette) {
            return self.open_palette(window, cx);
        }
        let Some(rows) = self.settings.as_ref().map(|p| self.tab_rows(p)) else {
            return;
        };
        let projects: Vec<String> = (self.settings_projects().into_iter())
            .map(|(w, _)| w)
            .collect();
        let Some(page) = self.settings.as_mut() else {
            return;
        };
        // ⌘V types the clipboard's first line, as in the fields.
        let pasted = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let typed = match &pasted {
            Some(t) => t.lines().next(),
            None => {
                (k.key_char.as_deref()).filter(|_| !k.modifiers.platform && !k.modifiers.control)
            }
        };
        if page.search(&k.key, typed) || page.walk(&k.key, &projects) {
            return cx.notify();
        }
        match page.step(&k.key, rows) {
            Step::Close => self.close_settings(window, cx),
            // A held ↵ would choose again at each repeat: the Shortcut key round and round, the
            // login item on and off.
            Step::Choose(row) if !e.is_held => self.choose(row, cx),
            Step::Moved => cx.notify(),
            Step::Choose(_) | Step::Nothing => {}
        }
    }

    /// ↵ or a click on a row of the page shown.
    pub(crate) fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.settings.as_ref().map(|p| p.tab) else {
            return;
        };
        if tab == Tab::Launchers {
            // The file as it is now: a hand edit since Settings opened counts.
            self.launchers_read(cx);
        }
        // A shorter list now: the row is the + row (it's drawn).
        let install_row = self.install_row();
        let launcher = self.launchers.get(row).cloned();
        let row = choice(tab, row, self.launchers.len());
        let line = launcher.as_ref().map_or_else(String::new, launchers::line);
        let Some(page) = self.settings.as_mut() else {
            return;
        };
        // A project's row clicked while another is typed in: its text would go unsaved under
        // whatever the click does (a switch, a folder opened).
        if page.tab == Tab::Project && page.editing.is_some() && page.row != row {
            let why = "↵ saves what you're typing, Esc leaves it";
            return self.show(why.into(), true, cx);
        }
        if !page.pick(row) {
            return;
        }
        match page.tab {
            Tab::General if row == 0 => self.pick_modifier(after(self.keys.overlay()), cx),
            Tab::General if row == 1 => self.toggle_login(cx),
            Tab::General if row == 2 => self.check_setup(true, cx),
            Tab::General if Some(row) == install_row => self.install_blockodile(cx),
            // The one fix Health offers: herdr's install command, to paste into a terminal.
            Tab::General => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(setup::INSTALL_HERDR.into()));
                let says = format!(
                    "Copied {}: paste it into a terminal, then Check again",
                    setup::INSTALL_HERDR
                );
                self.show(says, false, cx);
            }
            Tab::Keyboard => page.recording = true,
            Tab::Connections => {}
            Tab::Extension => {
                let folder = install::extension_dir().display().to_string();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(folder));
                let says = "Copied the folder: in Load unpacked, press ⌘⇧G and paste it";
                self.show(says.into(), false, cx);
            }
            Tab::Launchers => (page.editing, page.launcher) = (Some(line), launcher),
            Tab::Safety if row == lock_row() => self.lock_blockodile(cx),
            Tab::Tracker | Tab::Runs | Tab::Reviews | Tab::Safety => {
                return self.setting(row, Do::Next, cx);
            }
            Tab::Project => return self.choose_project(row, cx),
        }
        cx.notify();
    }

    /// ↵ or a click on row `row` of a page of Autopilot's settings, or a click on one of its chips:
    /// a switch takes its next state and a chip writes its word; anything else opens the field.
    fn setting(&mut self, row: usize, what: Do, cx: &mut Context<Self>) {
        let Some(page) = self.settings.as_mut() else {
            return;
        };
        let Some(&(key, _, kind)) = settings_of(page.tab).get(row) else {
            return;
        };
        // A chip clicked while another row is typed in: its text would go unsaved under a write
        // that says "saved" (a click on a row gets here with that typing ended, as before).
        if page.editing.is_some() && page.row != row {
            let why = "↵ saves what you're typing, Esc leaves it";
            return self.show(why.into(), true, cx);
        }
        (page.row, page.inside) = (row, true);
        // The file as it is now: a hand edit since Settings opened counts (as `record`'s).
        page.autopilot = read_autopilot();
        let values = match &page.autopilot {
            Ok(v) => v,
            Err(why) => {
                let why = why.clone();
                return self.show(why, true, cx);
            }
        };
        let now = values.get(key);
        let other = what == Do::Type;
        let what = match (what, kind) {
            (Do::Next, Kind::Flag) => Do::Set(next_flag(now)),
            (Do::Next, _) => Do::Type,
            (what, _) => what,
        };
        if let Do::Set(v) = what {
            self.write_autopilot(key, v, cx);
            return;
        }
        // Typed comma-separated, an item holding a comma would come back as two.
        let items = now.and_then(|v| v.as_array());
        if (items.into_iter().flatten()).any(|i| i.as_str().is_some_and(|i| i.contains(','))) {
            let path = settings::path();
            let why = format!(
                "An item of {key} holds a comma: edit {} by hand",
                path.display()
            );
            return self.show(why, true, cx);
        }
        // Other, clicked on a chip's value: another is wanted, so its field starts empty.
        let text = autopilot_text(kind, now);
        let chip = matches!(kind, Kind::Pick(choices, _) if choices.contains(&text.as_str()));
        page.editing = Some(if other && chip { String::new() } else { text });
        cx.notify();
    }

    /// A key while an Autopilot setting is typed in: ↵ writes it once it's what Autopilot would
    /// take, Esc leaves the setting as it was.
    fn edit_key(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) {
        let paste = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let Some(page) = self.settings.as_mut() else {
            return;
        };
        let (row, Some(text)) = (page.row, page.editing.as_mut()) else {
            return;
        };
        match k.key.as_str() {
            "escape" => page.editing = None,
            // gpui gives Tab a "\t" to type: not a value's.
            "tab" => {}
            "enter" if page.tab == Tab::Launchers => {
                // Checked first: a line that isn't one stays in the field, its reason in the footer.
                let parsed = match launchers::parse(text) {
                    Ok(l) => l,
                    Err(why) => return self.show(why, true, cx),
                };
                let was = page.launcher.clone();
                return self.save_launcher(row, was, parsed, cx);
            }
            "enter" if page.tab == Tab::Project => {
                let text = text.clone();
                if self.save_own(row, &text, cx)
                    && let Some(p) = self.settings.as_mut()
                {
                    p.editing = None;
                }
                return cx.notify();
            }
            "enter" => {
                let Some(&(key, _, kind)) = settings_of(page.tab).get(row) else {
                    page.editing = None;
                    return cx.notify();
                };
                let value = match autopilot_value(kind, text) {
                    Ok(v) => v,
                    Err(why) => return self.show(why, true, cx),
                };
                // A save that fails keeps the field, with what was typed, as a launcher's does.
                if self.write_autopilot(key, value, cx)
                    && let Some(p) = self.settings.as_mut()
                {
                    p.editing = None;
                }
                return cx.notify();
            }
            "backspace" => {
                text.pop();
            }
            "v" if k.modifiers.platform => {
                if let Some(t) = paste {
                    text.push_str(t.lines().next().unwrap_or_default());
                }
            }
            _ if !k.modifiers.platform && !k.modifiers.control => {
                if let Some(ch) = &k.key_char {
                    text.push_str(ch);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Writes one of Autopilot's settings; false when the file couldn't be written. The object is a
    /// guard (#38): a run can write this file, so Autopilot stops at its next command until the
    /// owner approves the change (`approval_strip`).
    pub(crate) fn write_autopilot(
        &mut self,
        key: &str,
        value: serde_json::Value,
        cx: &mut Context<Self>,
    ) -> bool {
        // The same value again changes nothing but the file's hash, which would stop Autopilot.
        let now = (self.settings.as_ref()).and_then(|p| p.autopilot.as_ref().ok());
        if now.is_some_and(|a| unchanged(a, key, &value)) {
            self.show(format!("{key} is already that: nothing written"), false, cx);
            cx.notify();
            return true;
        }
        let done = saved(key, &value);
        let written = self.write_setting(&["autopilot", key], value, done, cx);
        if let Some(p) = self.settings.as_mut() {
            p.autopilot = read_autopilot();
        }
        cx.notify();
        written
    }

    /// Launcher `row`, the field opened on `was` (none: the + row), becomes `l` (none: removed):
    /// launchers.json is read again and written whole. Refused while the file has a problem (a save
    /// would drop what `read` left out) or when the row isn't `was` any more; the field stays open
    /// with what was typed until a save works.
    fn save_launcher(
        &mut self,
        row: usize,
        was: Option<launchers::Launcher>,
        l: Option<launchers::Launcher>,
        cx: &mut Context<Self>,
    ) {
        self.launchers_read(cx);
        if let Some(why) = self.launchers_said.clone() {
            return self.show(format!("{why}: fix it by hand first"), true, cx);
        }
        let saved = launchers::apply(&self.launchers, row, was.as_ref(), l).and_then(|done| {
            let Some((list, said)) = done else {
                return Ok(None);
            };
            launchers::write(&launchers::path(), &list).map(|()| Some((list, said)))
        });
        match saved {
            Ok(done) => {
                if let Some((list, said)) = done {
                    self.launchers = list;
                    self.show(said, false, cx);
                }
                if let Some(p) = self.settings.as_mut() {
                    (p.editing, p.launcher) = (None, None);
                }
            }
            Err(why) => self.show(why, true, cx),
        }
        cx.notify();
    }

    /// The keystroke the picked command records: Escape unbinds it (the docs), anything else becomes
    /// its chord unless `Keys::check` refuses it. Either way recording ends.
    fn record(&mut self, k: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(page) = self.settings.as_mut() else {
            return;
        };
        page.recording = false;
        // The file as it is now: a hand edit since the window opened (another modifier, a chord
        // taken) decides what this keystroke means and whether it's free.
        let (keys, _) = settings::Keys::read(&settings::path());
        let Some((id, name, _)) = page.command(keys.catalog()) else {
            return;
        };
        let done = match settings::recorded(&keys, &id, k) {
            Ok(serde_json::Value::String(w)) => {
                let shown = keys.symbols(&w).unwrap_or_else(|| w.clone());
                (w.into(), format!("{name} is {shown} now"))
            }
            Ok(v) => (v, format!("{name} is unbound")),
            Err(why) => return self.show(why, true, cx),
        };
        self.write_setting(&["keybindings", &id], done.0, done.1, cx);
    }

    /// Writes `overlayModifier` and puts the chords it gives in force at once. Written even when it
    /// is already in force: a value the window didn't take ("super") read as Both.
    fn pick_modifier(&mut self, o: Overlay, cx: &mut Context<Self>) {
        let value = match o {
            Overlay::Cmd => "cmd",
            Overlay::Ctrl => "ctrl",
            Overlay::Both => "both",
        };
        self.write_setting(
            &["overlayModifier"],
            value.into(),
            format!("mod is {value} now"),
            cx,
        );
    }

    /// Writes one field of settings.json and puts the chords the file now gives in force, the
    /// terminals' too, saying `done` or what in the file was refused. False: nothing was written.
    fn write_setting(
        &mut self,
        field: &[&str],
        value: serde_json::Value,
        done: String,
        cx: &mut Context<Self>,
    ) -> bool {
        // What the file got wrong before is said already: only a refusal this write brought counts.
        let (_, before) = settings::Keys::read(&settings::path());
        match settings::set(&settings::path(), field, value) {
            Ok(json) => {
                let (keys, wrong) = settings::Keys::from_json(&json);
                self.keys = keys.clone();
                cx.set_global(keys);
                match wrong.iter().find(|w| !before.contains(w)) {
                    Some(why) => self.show(why.clone(), true, cx),
                    None => self.show(done, false, cx),
                }
                true
            }
            Err(why) => {
                self.show(why, true, cx);
                false
            }
        }
    }

    /// Over the whole window like the palette: the list of pages, the page shown, the keys that
    /// drive whichever of the two they are on.
    pub(crate) fn settings_view(&self, page: &Page, cx: &mut Context<Self>) -> impl IntoElement {
        // The list and the page each scroll where the panel can't be as tall as they are.
        let mut list = div()
            .id("settings-list")
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(170.))
            .px(px(8.))
            .py(px(6.))
            .gap(px(1.))
            .bg(c(0x0f0f0f))
            .border_r_1()
            .border_color(c(LINE));
        let mut group = "";
        for t in TABS {
            if t.group() != group {
                group = t.group();
                list = list.child(
                    div()
                        .px(px(8.))
                        .pt(px(8.))
                        .pb(px(3.))
                        .text_size(px(11.))
                        .text_color(c(DIM))
                        .child(group),
                );
            }
            let on = t == page.tab;
            // The lime bar: the keys are on the list.
            let bar: gpui::Hsla = match on && !page.inside {
                true => c(LIME).into(),
                false => gpui::transparent_black(),
            };
            list = list.child(
                div()
                    .id(SharedString::from(format!("settings-page-{}", t.name())))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .border_l_2()
                    .border_color(bar)
                    .cursor_pointer()
                    .when(on, |d| d.bg(c(SEL)).text_color(c(LIME)))
                    .when(!on, |d| d.text_color(c(FG)).hover(|d| d.bg(c(HOVER))))
                    .child(t.name())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(p) = this.settings.as_mut() {
                            p.open(t);
                        }
                        cx.notify();
                    })),
            );
        }
        // Then a page for each project in the window.
        let projects = self.settings_projects();
        if !projects.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .pt(px(8.))
                    .pb(px(3.))
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(Tab::Project.group()),
            );
        }
        for (i, (w, name)) in projects.iter().enumerate() {
            let on = page.tab == Tab::Project && page.project.as_ref() == Some(w);
            let bar: gpui::Hsla = match on && !page.inside {
                true => c(LIME).into(),
                false => gpui::transparent_black(),
            };
            let w = w.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("settings-project-page-{i}")))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .border_l_2()
                    .border_color(bar)
                    .cursor_pointer()
                    .truncate()
                    .when(on, |d| d.bg(c(SEL)).text_color(c(LIME)))
                    .when(!on, |d| d.text_color(c(FG)).hover(|d| d.bg(c(HOVER))))
                    .child(name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(p) = this.settings.as_mut() {
                            p.open_project(w.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        // A project's page is named for it, and says it is only its own.
        let project = (page.project.as_ref())
            .and_then(|w| projects.iter().find(|(id, _)| id == w))
            .map(|(_, name)| name.clone());
        let title = project.clone().unwrap_or_else(|| page.tab.name().into());
        let scope = match &project {
            Some(name) => format!("Only {name}"),
            None => SCOPE.into(),
        };
        let body = match page.tab {
            Tab::General => self.general(page, cx),
            Tab::Keyboard => self.keyboard(page, cx),
            Tab::Connections => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(row_text(
                    "● This Mac",
                    "the terminal server this window drives",
                    true,
                ))
                .child(note(
                    "Sessions on another machine over SSH aren't built yet.",
                )),
            Tab::Extension => self.extension_tab(page, cx),
            Tab::Launchers => self.launchers_tab(page, cx),
            Tab::Tracker | Tab::Runs | Tab::Reviews | Tab::Safety => self.autopilot_tab(page, cx),
            Tab::Project => self.project_page(page, cx),
        };
        let shown = div()
            .id("settings-shown")
            .overflow_y_scroll()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .p(px(16.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c(BRIGHT))
                    .child(title),
            )
            // In a row of its own: a column would stretch the pill to the page's width.
            .child(
                div().flex().mt(px(5.)).mb(px(12.)).child(
                    div()
                        .px(px(8.))
                        .py(px(1.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(c(if project.is_some() { 0x4c6417 } else { LINE2 }))
                        .text_size(px(11.))
                        .text_color(c(if project.is_some() { LIME } else { FG }))
                        .child(scope),
                ),
            )
            .child(body);
        let panel = div()
            .mt(px(70.))
            .w(px(860.))
            // A window narrower than the panel: the page gives way, the list keeps its width.
            .max_w(gpui::relative(0.96))
            // About General's own height: the short pages don't make the panel jump, and none needs
            // a taller window than General did as a tab.
            .min_h(px(340.))
            // Within the window, under its top margin: taller pages and a long list of projects
            // scroll inside it, and the footer stays in sight.
            .max_h(gpui::relative(0.8))
            .flex()
            .flex_col()
            .bg(c(0x141414))
            .border_1()
            .border_color(c(LINE2))
            .rounded(px(7.))
            .shadow_lg()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Grows to the panel's least height, so the list's ground and the footer reach the bottom.
            .child(
                div()
                    .flex()
                    .flex_grow()
                    .min_h_0()
                    .child(list)
                    .child(shown),
            )
            .child(
                div()
                    .px(px(12.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(c(LINE))
                    .text_size(px(11.))
                    .text_color(c(DIM))
                    .child(if page.recording {
                        "The next keys become the shortcut · Esc unbinds it"
                    } else if page.editing.is_some() && page.tab == Tab::Launchers {
                        "Name = command · ↵ saves · Esc leaves it as it was · empty removes it"
                    } else if page.editing.is_some() && page.tab == Tab::Project {
                        "Type the value · ↵ saves · Esc leaves it as it was · empty: none of its own"
                    } else if page.editing.is_some() {
                        "Type the value · ↵ saves · Esc leaves it as it was · empty: config.env's"
                    } else if page.inside && page.tab == Tab::Keyboard {
                        "Type to search · ↑↓ rows · ↵ records · Tab back to the list · Esc closes"
                    } else if page.inside && page.tab == Tab::Extension {
                        "↵ copies the folder · Tab back to the list · Esc closes"
                    } else if page.inside {
                        "↑↓ rows · ↵ changes it · Tab back to the list · Esc closes"
                    } else if page.enters(self.tab_rows(page)) {
                        "↑↓ pages · Tab into the page · Esc closes"
                    } else {
                        "↑↓ pages · Esc closes"
                    }),
            );
        div()
            .id("settings")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(rgba(0x0000_0040))
            .flex()
            .justify_center()
            // A flex row stretches its child to the row's height by default: the panel is as tall as what
            // it shows.
            .items_start()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.close_settings(window, cx)),
            )
            .child(panel)
            .with_animation(
                ElementId::NamedInteger("settings".into(), page.opened),
                gpui::Animation::new(std::time::Duration::from_millis(140))
                    .with_easing(gpui::ease_out_quint()),
                |d, t| d.opacity(t),
            )
    }

    fn general(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let now = self.keys.overlay();
        let keys = MODIFIERS.iter().enumerate().map(|(i, &(o, name))| {
            let id = SharedString::from(format!("settings-mod-{i}"));
            crate::button(id, name, o == now, true).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    if let Some(p) = this.settings.as_mut() {
                        p.pick(0);
                    }
                    this.pick_modifier(o, cx);
                    cx.notify();
                },
            ))
        });
        let on = self.starts_at_login();
        let login = match &self.start_at_login {
            // Another build's login item: which one, as switching it on points it here.
            Some(other) if !on => format!(
                "Another copy opens at login now ({other}). Switch it on to open this one instead."
            ),
            _ => "Blockodile starts in the menu bar when you log in. Closing its window keeps it there."
                .to_string(),
        };
        // A row that does one thing takes a click anywhere on it, as ↵ on it does.
        let row = |i: usize, id: &'static str, s: Div| {
            s.id(id)
                .cursor_pointer()
                .when(!page.on(i), |d| d.hover(|d| d.bg(c(HOVER))))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(i, cx)))
        };
        let health = (self.setup_rows().into_iter()).map(|(name, found)| check(name, found));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(setting(
                "Shortcut key",
                "Held in every shortcut, and to show session numbers. Choose ⌘ only if your shell \
                 needs its Ctrl keys.",
                page.on(0),
                div().flex().gap(px(4.)).children(keys),
            ))
            .child(row(
                1,
                "settings-login",
                setting(
                    "Open at login",
                    &login,
                    page.on(1),
                    crate::switch("settings-login-switch", on),
                ),
            ))
            .child(row(
                2,
                "settings-check",
                setting(
                    "Health",
                    "What Blockodile needs on this Mac.",
                    page.on(2),
                    crate::button("settings-check-again", "Check again", false, true),
                ),
            ))
            .children(health)
            .when(matches!(self.setup_herdr, Some(Err(_))), |d| {
                d.child(row(
                    3,
                    "settings-fix-herdr",
                    setting(
                        "Install the terminals",
                        setup::INSTALL_HERDR,
                        page.on(3),
                        crate::button("settings-copy-herdr", "Copy the command", false, true),
                    ),
                ))
            })
            .when_some(self.install_row(), |d, i| {
                let label = if self.installing { "Installing…" } else { "Install" };
                d.child(row(
                    i,
                    "settings-install",
                    setting(
                        "Install Blockodile",
                        "Its policy hook for your coding agents, and the agent. No password: Settings → Safety can lock it.",
                        page.on(i),
                        crate::button("settings-install-button", label, false, true),
                    ),
                ))
            })
    }

    /// Where Chrome loads the extension from (Copy), whether `apply` registered its host, and how.
    fn extension_tab(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let folder = install::extension_dir();
        let built = (folder.is_dir())
            .then(|| "Built".to_string())
            .ok_or_else(|| "Not yet: run pnpm --filter @blockodile/extension build".to_string());
        let host = (install::chrome_host().exists())
            .then(|| "Registered".to_string())
            .ok_or_else(|| "Not registered: Install registers it".to_string());
        let steps = [
            "1. Open chrome://extensions and turn on Developer mode.",
            "2. Click Load unpacked, press ⌘⇧G and paste the folder.",
            "3. Pin Blockodile to the toolbar.",
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                setting(
                    "Folder",
                    &folder.display().to_string(),
                    page.on(0),
                    crate::button("settings-copy-extension", "Copy", false, true),
                )
                .id("settings-extension-folder")
                .cursor_pointer()
                .when(!page.on(0), |d| d.hover(|d| d.bg(c(HOVER))))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.choose(0, cx))),
            )
            .child(check("Built", Some(built)))
            .child(check("Chrome's host", Some(host)))
            .child(div().h(px(8.)))
            .children(steps.map(|s| div().px(px(8.)).py(px(2.)).text_color(c(FG)).child(s)))
    }

    fn keyboard(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let all = found(self.keys.catalog(), &page.find);
        let shown = window(page.row, all.len());
        let more = all.len() - shown.len();
        let none = all.is_empty();
        let rows = (all.into_iter().enumerate())
            .filter(|(i, _)| shown.contains(i))
            .map(|(i, (id, name, chord))| {
                let picked = page.on(i);
                let (chord, colour) = match chord {
                    _ if picked && page.recording => ("Press the new keys…".into(), AMBER),
                    Some(c) => (c, LIME),
                    None => ("unbound".into(), DIM),
                };
                div()
                    .id(SharedString::from(format!("settings-key-{i}")))
                    .cursor_pointer()
                    .when(!picked, |d| d.hover(|d| d.bg(c(HOVER))))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(i, cx)))
                    .flex()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .when(picked, |d| d.bg(c(SEL)))
                    .child(
                        div()
                            .flex_1()
                            .text_color(c(if picked { BRIGHT } else { FG }))
                            .child(name),
                    )
                    .child(div().text_size(px(11.)).text_color(c(DIM)).child(id))
                    .child(div().w(px(130.)).text_color(c(colour)).child(chord))
            });
        // The search: typed in while the keys are in the page; a click puts them there.
        let (typed, colour) = match (page.inside, page.find.is_empty()) {
            (true, _) => (format!("{}▏", page.find), BRIGHT),
            (false, true) => ("Search commands".to_string(), DIM),
            (false, false) => (page.find.clone(), FG),
        };
        let search = div()
            .id("settings-find")
            .mb(px(6.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(c(LINE2))
            .cursor_pointer()
            .text_color(c(colour))
            .child(typed)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                // A recording would take the first letter typed as its shortcut.
                if let Some(p) = this.settings.as_mut() {
                    (p.inside, p.recording) = (true, false);
                }
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .child(search)
            .children(rows)
            .when(none, |d| {
                d.child(note(&format!(
                    "No command has {:?} in its name.",
                    page.find.trim()
                )))
            })
            .when(more > 0, |d| d.child(more_note(more, page.inside)))
            .child(div().h(px(8.)))
            .child(note(
                "↵ or a click, then press the new keys. Esc unbinds it.",
            ))
    }
}

impl Desktop {
    /// Each launcher as `Name = command` (↵ edits it; empty removes it), then Add a launcher.
    fn launchers_tab(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let len = self.launchers.len() + 1;
        let shown = window(page.row, len);
        let more = len - shown.len();
        let rows = shown.map(|i| {
            let picked = page.on(i);
            let line = div()
                .id(SharedString::from(format!("settings-launcher-{i}")))
                .cursor_pointer()
                .when(!picked, |d| d.hover(|d| d.bg(c(HOVER))))
                .when(picked, |d| d.bg(c(SEL)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(i, cx)))
                .flex()
                .gap(px(10.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(4.));
            match (&page.editing, self.launchers.get(i)) {
                (Some(t), _) if picked => line.child(
                    div()
                        .flex_1()
                        .text_color(c(BRIGHT))
                        .border_1()
                        .border_color(c(AMBER))
                        .px(px(4.))
                        .child(format!("{t}▏")),
                ),
                (_, Some(l)) => line
                    .child(
                        div()
                            .w(px(140.))
                            .truncate()
                            .text_color(c(if picked { BRIGHT } else { FG }))
                            .child(format!("New: {}", l.name)),
                    )
                    // The picked row's command whole, wrapped: what runs is where the owner looks.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(!picked, |d| d.truncate())
                            .text_color(c(LIME))
                            .child(l.command.clone()),
                    )
                    .when(!launchers::trusted(l), |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(DIM))
                                .child("↵↵ in ⌘K"),
                        )
                    }),
                (_, None) => line.child(
                    div()
                        .text_color(c(if picked { BRIGHT } else { DIM }))
                        .child("+ Add an agent"),
                ),
            }
        });
        div()
            .flex()
            .flex_col()
            .child(note(
                "The agents a new terminal can start: ⌘K's New: rows open one in the selected \
                 session's project and type the command there. Type one as Name = command; an empty \
                 line removes it. A command that isn't one of the four defaults shows in ⌘K first \
                 (↵ twice).",
            ))
            // The file's path only now: it has a problem, and is fixed by hand.
            .when_some(self.launchers_said.as_ref(), |d, why| {
                let path = launchers::path().display().to_string();
                d.child(div().text_size(px(11.)).text_color(c(RED)).child(format!(
                    "{why}. Nothing is saved over it until {path} is fixed by hand (delete it for \
                     the four defaults)."
                )))
            })
            .child(div().h(px(6.)))
            .children(rows)
            .when(more > 0, |d| d.child(more_note(more, page.inside)))
    }

    /// The chips of row `row`'s setting: its choices, Other with `other` (showing a typed value), and
    /// config.env's; the one in force lit. A value that is no chip's, where none can be typed, shows
    /// before them.
    fn chips(
        &self,
        row: usize,
        choices: &'static [&'static str],
        other: bool,
        v: Option<&serde_json::Value>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (lit, odd) = chip_of(choices, v);
        let chip = |n: usize, label: &str, lit: bool, what: Do| {
            let id = SharedString::from(format!("settings-chip-{row}-{n}"));
            crate::button(id, label, lit, true).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.setting(row, what.clone(), cx)),
            )
        };
        let mut chips: Vec<_> = (choices.iter().enumerate())
            .map(|(n, c)| chip(n, c, lit == Some(*c), Do::Set((*c).into())))
            .collect();
        if other {
            let label = odd.as_deref().unwrap_or("Other…");
            chips.push(chip(choices.len(), label, odd.is_some(), Do::Type));
        }
        chips.push(chip(
            choices.len() + 1,
            "config.env's",
            lit.is_none() && odd.is_none(),
            Do::Set(serde_json::Value::Null),
        ));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .when_some(odd.filter(|_| !other), |d, odd| {
                d.child(div().text_color(c(AMBER)).child(odd))
            })
            .children(chips)
    }

    /// A page of Autopilot's settings (Tracker, Runs, Reviews, Safety), each with what it is set to
    /// here: a switch, chips, or its value, typed in place.
    fn autopilot_tab(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let all = settings_of(page.tab);
        let shown = window(page.row, all.len());
        let more = all.len() - shown.len();
        let values = page.autopilot.as_ref().ok();
        let rows: Vec<_> = (shown.map(|i| {
            let picked = page.on(i);
            let (key, says, kind) = all[i];
            let v = values.and_then(|v| v.get(key));
            let typing = page.editing.as_ref().filter(|_| picked);
            // A row of chips takes no click of its own (each chip does), so it doesn't light under
            // the pointer either.
            let clicked = typing.is_some() || !matches!(kind, Kind::Pick(..));
            let line = div()
                .id(SharedString::from(format!("settings-autopilot-{i}")))
                .when(!picked && clicked, |d| d.hover(|d| d.bg(c(HOVER))))
                .when(picked, |d| d.bg(c(SEL)))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(4.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(if picked { BRIGHT } else { FG }))
                        .child(says),
                )
                .child(div().text_size(px(11.)).text_color(c(DIM)).child(key));
            let choose = cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(i, cx));
            match (kind, typing) {
                (Kind::Pick(choices, other), None) => {
                    line.child(self.chips(i, choices, other, v, cx))
                }
                (Kind::Flag, _) => {
                    use serde_json::Value;
                    let set = v.filter(|v| !v.is_null());
                    let on = set.is_some_and(|v| *v == Value::Bool(true) || *v == 1);
                    // Set to what Autopilot takes for neither on nor off: said, not drawn as off.
                    let odd = set.filter(|v| !on && **v != Value::Bool(false) && **v != 0);
                    line.cursor_pointer().on_click(choose).child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.))
                            .when(set.is_none(), |d| {
                                d.child(div().text_color(c(DIM)).child("config.env's"))
                            })
                            .when_some(odd, |d, odd| {
                                d.child(div().text_color(c(AMBER)).child(odd.to_string()))
                            })
                            // Not set here: the window can't read config.env, so the switch
                            // is dim, not off (both of these are on unless switched off).
                            .child(
                                crate::switch(SharedString::from(format!("settings-flag-{i}")), on)
                                    .when(set.is_none(), |d| d.opacity(0.4)),
                            ),
                    )
                }
                (_, typing) => {
                    let value = match typing {
                        Some(t) => div()
                            .text_color(c(BRIGHT))
                            .border_1()
                            .border_color(c(AMBER))
                            .px(px(4.))
                            .child(format!("{t}▏")),
                        None => {
                            let set = v.is_some_and(|v| !v.is_null());
                            div()
                                .text_color(c(if set { LIME } else { DIM }))
                                .child(autopilot_shown(kind, v))
                        }
                    };
                    // The picked row shows all of it, wrapped (and the caret, typing): a cut end
                    // could hide an item, and this is where the owner looks before trusting.
                    line.cursor_pointer().on_click(choose).child(if picked {
                        value.w(px(220.))
                    } else {
                        value.w(px(220.)).truncate()
                    })
                }
            }
        }))
        .collect();
        // The Queue's own controls, which take effect at once: no approval is asked for them.
        let queue = match page.tab {
            Tab::Runs => Some(0),
            Tab::Reviews => Some(1),
            _ => None,
        }
        .map(|lane| {
            let limit = (self.autopilot.as_ref()).map(|s| self.at_once_row(lane, s, false, cx));
            div()
                .flex()
                .flex_col()
                .px(px(10.))
                .pb(px(6.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        // As of the last read that worked, while one fails (the Queue's rule).
                        .when(self.autopilot_error.is_some(), |d| d.opacity(crate::STALE))
                        .when(lane == 0, |d| d.child(self.start_row(cx)))
                        .children(limit),
                )
                .when_some(self.autopilot_error.as_ref(), |d, why| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .text_color(c(RED))
                            .child(why.clone()),
                    )
                })
        });
        let below = if queue.is_some() {
            "below"
        } else {
            "on this page"
        };
        div()
            .flex()
            .flex_col()
            .children(queue)
            .child(
                div()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(c(0x6b5320))
                    .text_size(px(11.))
                    .text_color(c(AMBER))
                    .child(format!(
                        "A change {below} pauses runs until you approve it at the top of the window."
                    )),
            )
            .when_some(page.autopilot.as_ref().err(), |d, why| {
                d.child(div().text_size(px(11.)).text_color(c(RED)).child(why.clone()))
            })
            .child(div().h(px(6.)))
            .children(rows)
            .when(more > 0, |d| d.child(more_note(more, page.inside)))
            .when(page.tab == Tab::Safety, |d| {
                let i = lock_row();
                let (button, line) = lock_says(self.setup_lock);
                let button = match (self.installing, self.setup_lock) {
                    (true, install::Lock::On) => "Unlocking…",
                    (true, _) => "Locking…",
                    _ => button,
                };
                d.child(div().h(px(6.))).child(
                    setting(
                        LOCK.0,
                        line,
                        page.on(i),
                        crate::button("settings-lock-button", button, false, true),
                    )
                    .id("settings-lock")
                    .cursor_pointer()
                    .when(!page.on(i), |d| d.hover(|d| d.bg(c(HOVER))))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(i, cx))),
                )
            })
            .when(page.tab == Tab::Tracker, |d| {
                d.child(div().h(px(6.))).child(note(
                    "Tokens, and the URLs and logins they go with, stay in config.env.",
                ))
            })
    }
}

/// Under a long page's rows: how many more there are, and the keys that reach them from where the
/// keys are (on the list ↑↓ change page).
fn more_note(more: usize, inside: bool) -> Div {
    note(&match inside {
        true => format!("↑↓ for {more} more"),
        false => format!("Tab, then ↑↓ for {more} more"),
    })
}

pub(crate) fn note(text: &str) -> Div {
    div()
        .text_size(px(11.))
        .text_color(c(DIM))
        .child(text.to_string())
}

/// One setting: its name over a line of help, its control at the right. `on`: the keys are on it.
pub(crate) fn setting(name: &str, help: &str, on: bool, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(8.))
        .py(px(7.))
        .rounded(px(6.))
        .when(on, |d| d.bg(c(SEL)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_color(c(BRIGHT)).child(name.to_string()))
                .child(note(help)),
        )
        .child(div().flex_none().child(control))
}

/// One check's row, as Health lists them: ✓ and what it found, ✗ and why, or Checking.
fn check(name: &str, found: Option<Result<String, String>>) -> Div {
    let (mark, colour, says) = match found {
        None => ("…", DIM, "Checking".to_string()),
        Some(Ok(s)) => ("✓", LIME, s),
        Some(Err(e)) => ("✗", RED, e),
    };
    div()
        .flex()
        .gap(px(10.))
        .px(px(8.))
        .py(px(2.))
        .child(div().w(px(14.)).text_color(c(colour)).child(mark))
        .child(div().w(px(120.)).text_color(c(FG)).child(name.to_string()))
        .child(div().flex_1().min_w_0().text_color(c(DIM)).child(says))
}

fn row_text(name: &str, says: &str, on: bool) -> Div {
    div()
        .flex()
        .gap(px(10.))
        .px(px(10.))
        .child(
            div()
                .text_color(c(if on { BRIGHT } else { FG }))
                .child(name.to_string()),
        )
        .child(div().text_color(c(DIM)).child(says.to_string()))
}

/// The last thing a command said: its stderr's last line, else its stdout's.
fn last_words(o: &std::process::Output) -> String {
    let last = |b: &[u8]| {
        let text = String::from_utf8_lossy(b).into_owned();
        (text.split(['\n', '\r']).map(str::trim))
            .rfind(|l| !l.is_empty())
            .map(String::from)
    };
    (last(&o.stderr).or_else(|| last(&o.stdout))).unwrap_or_default()
}

/// The installed CLI's `status --json`: Ok(None) with none installed, Err when it's there but its
/// status failed. Without the test root and home, as autopilot.sh asks it (`policy_status`).
fn installed_status() -> Result<Option<String>, String> {
    let bin = install::dir().join("bin/blockodile");
    if !bin.exists() {
        return Ok(None);
    }
    let out = (std::process::Command::new(&bin).args(["status", "--json"]))
        .env_remove("BLOCKODILE_HOME")
        .env_remove("BLOCKODILE_ROOT")
        .output()
        .map_err(|e| format!("{}: {e}", bin.display()))?;
    match out.status.success() {
        true => Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned())),
        false => Err(last_words(&out)),
    }
}

/// What an install left: the hook's state (`install::health`) and what was left alone or not
/// found (`install::notes`).
type Installed = (Result<String, String>, Vec<String>);

/// The Node binary `node` runs (a shim's own, found as you) and checked: 24 or newer.
fn real_node(node: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let said = (std::process::Command::new(node).args([
        "-e",
        "console.log(process.version + '\\n' + process.execPath)",
    ]))
    .output()
    .map_err(|e| format!("{}: {e}", node.display()))?;
    install::node_from(&String::from_utf8_lossy(&said.stdout))
}

/// What `lock_blockodile` runs, off the UI thread: `args` behind the password dialog saying
/// `prompt`. Err(None): cancelled.
fn run_as_root(
    node: &std::path::Path,
    bundle: &std::path::Path,
    (user, uid): &(String, u32),
    path: &str,
    args: &str,
    prompt: &str,
) -> Result<(), Option<String>> {
    // Before the password: an old Node would only fail behind it, and a shim only as you.
    let node = real_node(node).map_err(Some)?;
    let script = install::script(&node, bundle, user, *uid, path, args, prompt);
    let out = (std::process::Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output())
    .map_err(|e| Some(format!("osascript: {e}")))?;
    match out.status.success() {
        true => Ok(()),
        false => Err(install::failed(&String::from_utf8_lossy(&out.stderr))),
    }
}

/// What `install_blockodile` runs, off the UI thread, all as you: `apply` with the Node binary
/// found and checked, on the login shell's PATH (where it finds your agents), then `agent install`.
fn run_install(
    node: &std::path::Path,
    bundle: &std::path::Path,
    path: &str,
    from: Option<&std::path::Path>,
) -> Result<Installed, String> {
    use std::process::Command;
    let node = real_node(node)?;
    let out = (Command::new(&node).arg(bundle).arg("apply"))
        .env("PATH", path)
        .env_remove("BLOCKODILE_HOME")
        .env_remove("BLOCKODILE_ROOT")
        .output()
        .map_err(|e| format!("{}: {e}", node.display()))?;
    if !out.status.success() {
        return Err(last_words(&out));
    }
    let mut notes = install::notes(&String::from_utf8_lossy(&out.stdout));
    let state = (std::env::var("HOME").map(std::path::PathBuf::from))
        .unwrap_or_default()
        .join(".local/state/blockodile");
    // Made by this copy: then all it holds is this queue's, and safe to delete.
    let fresh = from.is_some() && !state.exists();
    let mut agent = Command::new(install::dir().join("bin/blockodile"));
    agent
        .args(["agent", "install"])
        .env_remove("BLOCKODILE_HOME")
        .env_remove("BLOCKODILE_ROOT");
    if let Some(from) = from {
        agent.arg("--from").arg(from);
    }
    let out = (agent.output()).map_err(|e| format!("blockodile agent install: {e}"))?;
    if !out.status.success() {
        let why = last_words(&out);
        // The copy is merged, never over what's there: a second try would start from this one.
        let advice = format!(
            ". {} holds this queue's copy: delete it before installing again, or the agent starts \
             from it",
            state.display()
        );
        return Err(format!(
            "Blockodile's hook is installed, but setting up the agent failed: {why}{}",
            if fresh { advice.as_str() } else { "" }
        ));
    }
    notes.extend(install::notes(&String::from_utf8_lossy(&out.stdout)));
    Ok((
        install::health(&installed_status(), install::outdated()),
        notes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_page_is_never_a_new_project_s_sheet() {
        let mut p = page(Tab::Project, 0);
        (p.setup, p.check) = (
            true,
            Some(crate::project_settings::Check::Failed("x".into())),
        );
        p.open_project("w2".into());
        assert!(!p.setup && p.check.is_none());
    }

    fn page(tab: Tab, row: usize) -> Page {
        Page {
            tab,
            row,
            inside: false,
            find: String::new(),
            project: None,
            recording: false,
            editing: None,
            launcher: None,
            picking: None,
            setup: false,
            check: None,
            autopilot: Ok(serde_json::Value::Null),
            skills: Vec::new(),
            skills_unread: None,
            opened: 0,
        }
    }

    #[test]
    fn the_list_is_grouped_by_what_a_setting_applies_to() {
        let listed: Vec<_> = TABS.iter().map(|t| (t.group(), t.name())).collect();
        assert_eq!(
            listed,
            [
                ("This Mac", "General"),
                ("This Mac", "Keyboard"),
                ("This Mac", "Agents"),
                ("This Mac", "Other machines"),
                ("This Mac", "Browser extension"),
                ("Tickets and runs", "Tracker"),
                ("Tickets and runs", "Runs"),
                ("Tickets and runs", "Reviews"),
                ("Tickets and runs", "Safety"),
            ]
        );
    }

    #[test]
    fn the_keys_move_between_pages_then_into_one() {
        let mut p = page(Tab::General, 0);
        assert_eq!(p.step("up", 3), Step::Nothing, "the first page");
        assert_eq!(p.step("down", 3), Step::Moved);
        assert_eq!((p.tab, p.inside), (Tab::Keyboard, false));
        assert_eq!(p.step("tab", 3), Step::Moved);
        assert!(p.inside, "Tab goes into the page");
        assert_eq!(p.step("down", 3), Step::Moved);
        assert_eq!(p.step("down", 3), Step::Moved);
        assert_eq!(p.step("down", 3), Step::Nothing, "the last row");
        assert_eq!((p.tab, p.row), (Tab::Keyboard, 2), "↑↓ are the page's now");
        assert_eq!(p.step("enter", 3), Step::Choose(2));
        assert_eq!(p.step("enter", 2), Step::Nothing, "a row that left");
        assert_eq!(p.step("tab", 3), Step::Moved);
        assert!(!p.inside, "Tab goes back to the list");
        assert_eq!(p.step("tab", 2), Step::Moved);
        assert_eq!(p.row, 1, "back in, on a row that is there");
        assert_eq!(p.step("tab", 2), Step::Moved);
        p.find = "x".into();
        assert_eq!(p.step("up", 3), Step::Moved);
        assert_eq!(
            (p.tab, p.row, p.find.as_str()),
            (Tab::General, 0, ""),
            "a new page starts at its top, with nothing searched"
        );
        assert_eq!(p.step("enter", 3), Step::Moved, "↵ goes in too");
        assert!(p.inside);
        assert_eq!(p.step("escape", 3), Step::Close);
        p.inside = false;
        p.tab = Tab::Safety;
        assert_eq!(p.step("down", 3), Step::Nothing, "the last page");
        assert_eq!(p.step("escape", 3), Step::Close);
        assert_eq!(p.step("x", 3), Step::Nothing);
        let mut p = page(Tab::Connections, 0);
        assert_eq!(p.step("tab", 0), Step::Nothing, "nothing to go into");
        assert_eq!(p.step("enter", 0), Step::Nothing);
        assert!(!p.enters(0), "and the footer doesn't offer it");
    }

    #[test]
    fn the_arrows_reach_the_projects_pages_after_the_others() {
        let projects = ["w1".to_string(), "w2".to_string()];
        let mut p = page(Tab::Reviews, 0);
        assert!(
            !p.walk("down", &projects),
            "Reviews to Safety is the fixed pages'"
        );
        p.tab = Tab::Safety;
        assert!(!p.walk("up", &projects));
        assert!(!p.walk("enter", &projects), "only the arrows");
        assert!(p.walk("down", &projects));
        assert_eq!((p.tab, p.project.as_deref()), (Tab::Project, Some("w1")));
        assert!(p.walk("down", &projects));
        assert_eq!(p.project.as_deref(), Some("w2"));
        assert!(
            p.walk("down", &projects),
            "the last page: taken, and it stays"
        );
        assert_eq!((p.tab, p.project.as_deref()), (Tab::Project, Some("w2")));
        assert!(p.walk("up", &projects));
        assert_eq!(p.project.as_deref(), Some("w1"));
        p.inside = true;
        assert!(!p.walk("up", &projects), "in the page ↑↓ are its rows'");
        p.inside = false;
        assert!(p.walk("up", &projects));
        assert_eq!((p.tab, p.project.as_deref()), (Tab::Safety, None));
        // Its project left the window while its page showed: up still leaves it.
        p.open_project("gone".into());
        assert!(p.walk("up", &projects));
        assert_eq!((p.tab, p.project.as_deref()), (Tab::Safety, None));
        // No project in the window: Safety is the last page.
        assert!(p.walk("down", &[]));
        assert_eq!(p.tab, Tab::Safety);
        // Another page clears whose page it was.
        p.open_project("w1".into());
        p.open(Tab::General);
        assert_eq!(p.project, None);
        assert_eq!(Tab::Project.group(), "Projects");
        assert!(
            !TABS.contains(&Tab::Project),
            "one for each project, not one"
        );
        // ↓ on the page of a project that left: taken, or `step` would open Keyboard.
        p.open_project("gone".into());
        assert!(p.walk("down", &projects));
        assert_eq!((p.tab, p.project.as_deref()), (Tab::Project, Some("gone")));
    }

    #[test]
    fn on_a_projects_page_tab_and_enter_go_into_it_and_escape_closes() {
        let projects = ["w1".to_string(), "w2".to_string()];
        let mut p = page(Tab::Runs, 3);
        (p.inside, p.editing) = (true, Some("45".into()));
        p.open_project("w1".into());
        assert_eq!(
            (p.row, p.inside, p.editing.as_deref()),
            (0, false, None),
            "what was typed for Runs isn't the project's to save"
        );
        for key in ["tab", "enter", "escape"] {
            assert!(!p.walk(key, &projects), "{key} isn't walk's");
        }
        assert_eq!(p.step("escape", 5), Step::Close);
        assert_eq!(p.step("tab", 5), Step::Moved);
        assert_eq!(p.step("down", 5), Step::Moved);
        assert_eq!(p.step("enter", 5), Step::Choose(1));
        assert_eq!(p.step("tab", 5), Step::Moved);
        assert_eq!(
            (p.tab, p.project.as_deref(), p.inside),
            (Tab::Project, Some("w1"), false)
        );
    }

    #[test]
    fn up_in_a_page_picks_the_row_above_and_stops_at_the_first() {
        let mut p = page(Tab::Keyboard, 1);
        p.inside = true;
        assert_eq!(p.step("up", 3), Step::Moved);
        assert_eq!(p.row, 0);
        assert_eq!(p.step("up", 3), Step::Nothing, "the first row");
        assert_eq!(
            (p.tab, p.inside),
            (Tab::Keyboard, true),
            "not the page above"
        );
    }

    #[test]
    fn tab_goes_back_into_a_search_that_found_nothing() {
        let mut p = page(Tab::Keyboard, 0);
        p.find = "zzz".into();
        assert_eq!(
            p.step("tab", 0),
            Step::Moved,
            "its search is there to go into"
        );
        assert!(p.inside);
        assert_eq!(p.step("enter", 0), Step::Nothing, "no row to record");
        assert!(p.search("backspace", None));
        assert_eq!(p.find, "zz");
    }

    #[test]
    fn another_page_ends_the_typing_and_the_recording() {
        // A click in the list while a field is open: its text is not the next page's to save.
        let mut p = page(Tab::Launchers, 1);
        (p.inside, p.editing, p.recording) = (true, Some("Claude = claude".into()), true);
        p.open(Tab::Tracker);
        assert_eq!(
            p.editing, None,
            "↵ would write it into Autopilot's first setting"
        );
        assert!(!p.recording, "the next key would become a shortcut");
        assert!(!p.inside, "the keys are on the list");
    }

    #[test]
    fn recording_takes_the_picked_row_of_what_the_search_found() {
        let all = || -> Vec<Command> {
            vec![
                ("palette.open".to_string(), "Open command palette", None),
                ("settings.open".to_string(), "Open settings", None),
            ]
        };
        let mut p = page(Tab::Keyboard, 0);
        assert!(p.search("s", Some("settings")));
        let (id, ..) = p.command(all()).expect("a command found");
        assert_eq!(id, "settings.open");
        assert_ne!(id, all()[0].0, "not the catalog's row of that number");
        p.find = "no such command".into();
        assert_eq!(p.command(all()), None, "nothing found, nothing recorded");
    }

    #[test]
    fn keyboards_search_takes_what_is_typed_on_its_page() {
        let mut p = page(Tab::Keyboard, 4);
        assert!(p.search("p", Some("p")), "from the list too");
        assert!(p.inside, "and the keys are in the page from then on");
        assert!(p.search("space", Some(" ")));
        assert_eq!(
            (p.find.as_str(), p.row),
            ("p ", 0),
            "the top of what it found"
        );
        for moves in ["up", "down", "enter", "tab", "escape"] {
            assert!(
                !p.search(moves, Some("\t")),
                "{moves} moves, it isn't typed"
            );
        }
        assert!(
            !p.search("p", None),
            "with ⌘ or Ctrl held: a chord, not text"
        );
        assert!(p.search("backspace", None));
        assert_eq!(p.find, "p");
        assert!(p.search("v", Some("alette")), "⌘V's line, given as typed");
        assert_eq!(p.find, "palette");
        p.find.clear();
        p.row = 3;
        assert!(p.search("backspace", None));
        assert_eq!(
            p.row, 3,
            "nothing left to delete: the same commands, the same row"
        );
        p.tab = Tab::Runs;
        assert!(!p.search("p", Some("p")), "only Keyboard has a search");
    }

    #[test]
    fn keyboards_search_finds_a_command_by_its_name_or_id() {
        let all = || {
            vec![
                ("palette".to_string(), "Open the command palette", None),
                ("settings".to_string(), "Open settings", Some("⌘,".into())),
                ("newTerminal".to_string(), "New terminal", None),
            ]
        };
        let ids = |find: &str| -> Vec<String> {
            found(all(), find).into_iter().map(|(id, ..)| id).collect()
        };
        assert_eq!(ids(""), ["palette", "settings", "newTerminal"]);
        assert_eq!(ids(" OPEN "), ["palette", "settings"], "any case, by name");
        assert_eq!(ids("newterm"), ["newTerminal"], "by id");
        assert!(ids("⌘,").is_empty(), "not by its keys");
    }

    #[test]
    fn enter_on_the_shortcut_key_takes_the_next_of_its_three_choices() {
        assert_eq!(after(Overlay::Cmd), Overlay::Ctrl);
        assert_eq!(after(Overlay::Ctrl), Overlay::Both);
        assert_eq!(after(Overlay::Both), Overlay::Cmd);
    }

    #[test]
    fn autopilot_settings_are_the_keys_and_kinds_autopilot_reads() {
        let src = include_str!("../../../autopilot.sh");
        let start = src.find("| {tickets:").expect("settings_shell's table");
        let table = &src[start..start + src[start..].find("}\n").unwrap()];
        assert_eq!(
            table.matches(": [\"").count(),
            AUTOPILOT.len(),
            "every key it reads, no other"
        );
        for (key, _, kind, _) in AUTOPILOT {
            let at = table
                .find(&format!("{key}: ["))
                .unwrap_or_else(|| panic!("{key}"));
            let entry = &table[at..at + table[at..].find(']').unwrap()];
            // The one choice autopilot.sh checks by its values too: a wrong one would be kept as P2.
            let jq = match key {
                "reviewPriority" => "priority",
                _ => kind.jq(),
            };
            assert!(entry.ends_with(&format!("\"{jq}\"")), "{key}: {jq}");
        }
    }

    #[test]
    fn an_effort_by_kind_is_checked_against_the_kinds_and_efforts_autopilot_checks() {
        let src = include_str!("../../../autopilot.sh");
        let pair = format!(
            "({})=({})",
            RUN_KINDS.join("|"),
            crate::chat::EFFORTS.join("|")
        );
        assert_eq!(
            src.matches(&pair).count(),
            2,
            "settings_shell's and EFFORT_PAIR's"
        );
    }

    #[test]
    fn ticket_models_are_scoped_to_repositories() {
        assert!(autopilot_value(Kind::CodexHelpers, "a/b=worker c/d=gpt-6-luna").is_ok());
        assert!(autopilot_value(Kind::CodexHelpers, "a/b=--help").is_err());
        let k = Kind::TicketModels;
        assert!(autopilot_value(k, "a/b=gpt-6.3-astra c/d=codex e/f=claude").is_ok());
        for bad in ["ticket=codex", "a/b=--help", "a/b=astra", "a/../b=codex"] {
            assert!(autopilot_value(k, bad).is_err());
        }
    }

    #[test]
    fn a_model_by_kind_is_checked_as_autopilot_checks_it() {
        let src = include_str!("../../../autopilot.sh");
        let pair = format!("({})={MODEL_WORD}", RUN_KINDS.join("|"));
        assert_eq!(
            src.matches(&pair).count(),
            2,
            "settings_shell's and MODEL_PAIR's"
        );
        // MODEL_NAME, an automation's own model, is the third copy of the word: none may drift.
        assert_eq!(src.matches(MODEL_WORD).count(), 3);
        assert_eq!(
            autopilot_value(Kind::Models, " fix=sonnet  mention=claude-haiku-5-5 "),
            Ok(serde_json::json!("fix=sonnet  mention=claude-haiku-5-5"))
        );
        let long = |n| format!("fix={}", "a".repeat(n));
        for good in [
            "ticket=opus[1m]".to_string(),
            "review=us.anthropic.claude-sonnet-4-5-20250929-v1:0".into(),
            "fix=claude-sonnet-4-5@20250929".into(),
            long(100),
        ] {
            assert!(autopilot_value(Kind::Models, &good).is_ok(), "{good}");
        }
        for bad in [
            "fix=--model".to_string(),
            "fixes=sonnet".into(),
            "fix=".into(),
            "fix=a b".into(),
            "fix=so;net".into(),
            "fix=[1m]".into(),
            "fix=opus[1m]x".into(),
            long(101),
        ] {
            assert!(autopilot_value(Kind::Models, &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_autopilot_setting_is_on_one_of_the_four_pages() {
        let pages = [Tab::Tracker, Tab::Runs, Tab::Reviews, Tab::Safety];
        let on: Vec<usize> = pages.iter().map(|t| settings_of(*t).len()).collect();
        assert_eq!(
            on.iter().sum::<usize>(),
            AUTOPILOT.len(),
            "none left on no page"
        );
        assert_eq!(on, [23, 16, 10, 4]);
        for t in TABS {
            assert_eq!(t.autopilot(), pages.contains(&t), "{t:?}");
            assert_eq!(settings_of(t).is_empty(), !t.autopilot(), "{t:?}");
        }
        // Where the window's messages and links send the owner.
        assert_eq!(page_of("tickets"), Some((Tab::Tracker, 0)));
        assert_eq!(page_of("repos"), Some((Tab::Tracker, 2)));
        assert_eq!(page_of("runModel"), Some((Tab::Runs, 0)));
        assert_eq!(page_of("runMinutes"), Some((Tab::Runs, 4)));
        assert_eq!(page_of("reviewAuthors"), Some((Tab::Reviews, 0)));
        assert_eq!(page_of("permissionMode"), Some((Tab::Safety, 0)));
    }

    #[test]
    fn each_row_of_a_page_is_one_key_and_a_key_is_on_one_row() {
        let mut rows = 0;
        for tab in TABS {
            for (row, (key, ..)) in settings_of(tab).into_iter().enumerate() {
                // A key on two rows: the second would be written under the first's name.
                assert_eq!(page_of(key), Some((tab, row)), "{key}");
                rows += 1;
            }
        }
        assert_eq!(rows, AUTOPILOT.len());
        // Row 0 of a later page is that page's key, not the table's first (tickets).
        assert_eq!(settings_of(Tab::Runs)[0].0, "runModel");
        assert_eq!(settings_of(Tab::Safety)[0].0, "permissionMode");
        assert!(settings_of(Tab::Safety).get(4).is_none(), "past the last");
    }

    #[test]
    fn the_tracker_and_code_host_chips_are_autopilots_providers() {
        // `provider` runs providers/<kind>/<name>.sh: a chip without one stops every read, and a
        // provider without a chip can't be chosen there.
        for (key, kind) in [("tickets", "tickets"), ("codeHost", "code")] {
            let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../providers");
            let mut there: Vec<String> = std::fs::read_dir(format!("{dir}/{kind}"))
                .unwrap()
                .filter_map(|f| {
                    let name = f.unwrap().file_name();
                    name.to_str()?.strip_suffix(".sh").map(String::from)
                })
                .collect();
            there.sort();
            let Kind::Pick(choices, other) = AUTOPILOT.iter().find(|s| s.0 == key).unwrap().2
            else {
                panic!("{key} has chips");
            };
            let mut chips = choices.to_vec();
            chips.sort();
            assert_eq!(chips, there, "{key}");
            assert!(!other, "{key}: no other can be typed");
        }
    }

    #[test]
    fn the_model_and_the_permission_mode_take_a_typed_word_too() {
        use serde_json::json;
        let aliases = crate::chat::MODELS.map(|(alias, _)| alias);
        assert_eq!(MODELS, aliases, "the models the chat's chip offers");
        let kind = |key: &str| AUTOPILOT.iter().find(|s| s.0 == key).unwrap().2;
        assert_eq!(kind("runModel"), Kind::Pick(&MODELS, true));
        assert_eq!(
            autopilot_value(kind("runModel"), " claude-opus-5-5 "),
            Ok(json!("claude-opus-5-5")),
            "a model's full name"
        );
        // config.example.env's two; bypassPermissions is typed, never one click.
        assert_eq!(
            kind("permissionMode"),
            Kind::Pick(&["auto", "acceptEdits"], true)
        );
        assert_eq!(kind("runEffort"), Kind::Pick(&crate::chat::EFFORTS, false));
    }

    #[test]
    fn a_word_typed_where_no_other_can_be_is_one_of_the_chips() {
        use serde_json::{Value, json};
        let tracker = Kind::Pick(&["jira", "linear", "github"], false);
        assert_eq!(autopilot_value(tracker, " github "), Ok(json!("github")));
        assert_eq!(
            autopilot_value(tracker, "githib"),
            Err("One of jira, linear, github".into()),
            "Hush#157 stopped on a word like this"
        );
        assert_eq!(
            autopilot_value(tracker, ""),
            Ok(Value::Null),
            "config.env's"
        );
        assert_eq!(tracker.jq(), "word", "what autopilot.sh checks it as");
    }

    #[test]
    fn a_row_of_chips_lights_only_the_word_a_click_writes() {
        use serde_json::{Value, json};
        let c: &[&str] = &["jira", "linear", "github"];
        assert_eq!(chip_of(c, Some(&json!("linear"))), (Some("linear"), None));
        assert_eq!(chip_of(c, None), (None, None), "config.env's");
        assert_eq!(chip_of(c, Some(&Value::Null)), (None, None));
        let odd = |v: Value| chip_of(c, Some(&v)).1;
        assert_eq!(odd(json!("trello")).as_deref(), Some("trello"));
        // Autopilot reads these as set: neither is config.env's, and a click on a chip is a change.
        assert_eq!(odd(json!("")).as_deref(), Some("\"\""), "tickets off");
        assert_eq!(odd(json!(["linear"])).as_deref(), Some("linear"));
        assert_eq!(chip_of(c, Some(&json!(["linear"]))).0, None);
    }

    #[test]
    fn no_setting_is_a_token_or_the_url_or_login_it_goes_with() {
        // A run may read settings.json: JIRA_TOKEN, LINEAR_API_KEY, GITLAB_URL, JIRA_EMAIL,
        // BITBUCKET_USER… stay in config.env.
        let ends = [
            "Token", "ApiKey", "Secret", "Password", "Url", "Email", "User",
        ];
        for (key, ..) in AUTOPILOT {
            assert!(!ends.iter().any(|e| key.ends_with(e)), "{key}");
        }
    }

    #[test]
    fn a_switch_goes_on_off_then_config_envs_again() {
        use serde_json::{Value, json};
        // From a key that isn't there, each step read back as the window wrote it.
        let mut now: Option<Value> = None;
        let mut written = Vec::new();
        for _ in 0..4 {
            now = Some(next_flag(now.as_ref()));
            written.extend(now.clone());
        }
        assert_eq!(
            written,
            [json!(true), json!(false), Value::Null, json!(true)]
        );
    }

    #[test]
    fn a_write_says_what_the_setting_is_now() {
        use serde_json::{Value, json};
        let waits = "Autopilot stops until you approve the change";
        assert_eq!(
            saved("runModel", &json!("opus")),
            format!("runModel is opus now. {waits}")
        );
        assert_eq!(
            saved("prScreenshots", &json!(false)),
            format!("prScreenshots is off now. {waits}")
        );
        assert_eq!(
            saved("tickets", &Value::Null),
            format!("tickets is config.env's again. {waits}")
        );
        assert_eq!(
            saved("runMinutesByRepo", &json!("")),
            format!("runMinutesByRepo is empty now. {waits}")
        );
    }

    #[test]
    fn the_same_value_again_writes_nothing() {
        use serde_json::{Value, json};
        let a = json!({"runModel": "opus", "prScreenshots": false});
        assert!(unchanged(&a, "runModel", &json!("opus")), "the lit chip");
        assert!(!unchanged(&a, "runModel", &json!("sonnet")));
        assert!(
            unchanged(&a, "runEffort", &Value::Null),
            "config.env's, unset"
        );
        assert!(!unchanged(&a, "prScreenshots", &Value::Null));
        assert!(
            unchanged(&Value::Null, "tickets", &Value::Null),
            "no autopilot object yet"
        );
        assert!(!unchanged(&Value::Null, "tickets", &json!("github")));
    }

    #[test]
    fn a_typed_autopilot_setting_is_checked_as_autopilot_checks_it() {
        use serde_json::{Value, json};
        assert_eq!(autopilot_value(Kind::Count(0), " 3 "), Ok(json!(3)));
        assert!(
            autopilot_value(Kind::Count(0), "2.0").is_err(),
            "#38: 2.0 slipped past the cap"
        );
        assert!(
            autopilot_value(Kind::Count(60), "30").is_err(),
            "tickEvery is at least 60"
        );
        assert!(
            autopilot_value(Kind::Count(0), "1000000000").is_err(),
            "jq's bound"
        );
        assert_eq!(autopilot_value(Kind::Path, "~/work"), Ok(json!("~/work")));
        assert!(
            autopilot_value(Kind::Path, "work").is_err(),
            "#38: a relative workspace"
        );
        assert_eq!(
            autopilot_value(Kind::List, "Bash(npm test*), Bash(git push*) ,"),
            Ok(json!(["Bash(npm test*)", "Bash(git push*)"]))
        );
        assert_eq!(
            autopilot_value(Kind::Word, " org/a org/b "),
            Ok(json!("org/a org/b"))
        );
        assert_eq!(
            autopilot_value(Kind::Word, "  "),
            Ok(Value::Null),
            "config.env's applies"
        );
        assert!(
            autopilot_value(Kind::Word, "a\u{202e}b").is_err(),
            "a bidi override"
        );
        assert_eq!(
            autopilot_value(
                Kind::Trackers,
                " a/b=jira:AB  c.d/e-f=off g/h=linear:ENG i/j=github "
            ),
            Ok(" a/b=jira:AB  c.d/e-f=off g/h=linear:ENG i/j=github "
                .trim()
                .into())
        );
        for bad in [
            "a/b=jira:ab",
            "a/b=jira:",
            "a=github",
            "a/b=trello",
            "a/b=jira:AB;id",
            "a/b",
        ] {
            assert!(autopilot_value(Kind::Trackers, bad).is_err(), "{bad}");
        }
        // A project's review skills: names only, since they reach a run's prompt.
        assert_eq!(
            autopilot_value(Kind::Skills, "a/b=tidy,toolkit:review-pr c/d=tidy"),
            Ok(json!("a/b=tidy,toolkit:review-pr c/d=tidy"))
        );
        for bad in [
            "tidy",
            "a/b=",
            "a/b=tidy,",
            "a/b=tidy now",
            "a/b=--model",
            "ABC=tidy",
        ] {
            assert!(autopilot_value(Kind::Skills, bad).is_err(), "{bad}");
        }
        assert_eq!(
            autopilot_value(Kind::WikiDirs, " a/b=docs/vault  c.d/e=wiki "),
            Ok(json!("a/b=docs/vault  c.d/e=wiki"))
        );
        for bad in [
            "a/b=docs/vault/",
            "a/b=../up",
            "a/b=/etc",
            "a/b=docs/.git",
            "a=docs",
            "a/b",
        ] {
            assert!(autopilot_value(Kind::WikiDirs, bad).is_err(), "{bad}");
        }
        assert_eq!(
            autopilot_value(Kind::Efforts, " fix=high  bug=medium "),
            Ok(json!("fix=high  bug=medium"))
        );
        assert!(
            autopilot_value(Kind::Efforts, "fix=--model").is_err(),
            "it reaches claude's command line"
        );
        assert!(
            autopilot_value(Kind::Efforts, "fixes=high").is_err(),
            "a kind of run Autopilot has"
        );
        assert!(
            autopilot_value(Kind::Efforts, "fix=high\u{a0}bug=high").is_err(),
            "plain spaces, as autopilot.sh splits them"
        );
        assert_eq!(
            autopilot_shown(Kind::List, Some(&json!(["a", "b"]))),
            "a, b"
        );
        assert_eq!(
            autopilot_shown(Kind::Word, Some(&json!(["a", 2]))),
            "a 2",
            "jq space-joins"
        );
        assert_eq!(autopilot_shown(Kind::Flag, Some(&json!(0))), "off");
        assert_eq!(autopilot_shown(Kind::Count(0), None), "config.env's");
        assert_eq!(autopilot_text(Kind::Word, None), "", "nothing to edit from");
        let flags: Vec<Value> = [json!(true), json!(0), Value::Null]
            .iter()
            .map(|v| next_flag(Some(v)))
            .collect();
        assert_eq!(
            flags,
            [json!(false), Value::Null, json!(true)],
            "on, off, config.env's"
        );
    }

    #[test]
    fn picking_another_row_ends_the_typing() {
        let mut p = page(Tab::Tracker, 2);
        (p.inside, p.editing) = (true, Some("~/work".into()));
        assert!(!p.pick(2), "a click on the row typed in keeps the typing");
        assert_eq!(p.editing.as_deref(), Some("~/work"));
        assert!(p.pick(0), "↵ there must not write the text");
        assert_eq!((p.row, p.editing.as_deref()), (0, None));
        assert!(
            autopilot_value(Kind::Flag, "~/work").is_err(),
            "a flag is never typed"
        );
        let mut p = page(Tab::General, 0);
        assert!(!p.on(0), "on the list no row is lit");
        assert!(p.pick(1));
        assert!(p.inside, "a click on a row puts the keys in the page");
        assert!(p.on(1) && !p.on(0));
    }

    #[test]
    fn install_and_the_lock_wait_for_approve_on_changed_files() {
        let fresh = crate::model::Guards {
            fresh: true,
            ..Default::default()
        };
        let changed = crate::model::Guards {
            changed: vec!["/h/.blockodile/rules.json".into()],
            ..Default::default()
        };
        let none = crate::model::Guards::default();
        assert_eq!(unapproved(Some(&none), true), None);
        assert_eq!(
            unapproved(None, false),
            None,
            "a Mac with no engine yet may Install"
        );
        assert!(
            unapproved(None, true).is_some(),
            "no current snapshot: nothing says the files root would run were approved"
        );
        assert_eq!(
            unapproved(Some(&fresh), false),
            None,
            "a first Install gives the first approval"
        );
        assert!(
            unapproved(Some(&changed), false).is_some(),
            "Install would trust them unseen"
        );
        assert!(
            unapproved(Some(&fresh), true).is_some(),
            "root would run a CLI nothing vouches for"
        );
    }

    #[test]
    fn the_safety_page_has_the_lock_row() {
        assert_eq!(
            lock_row(),
            settings_of(Tab::Safety).len(),
            "after its settings"
        );
        let label = |l| lock_says(l).0;
        use install::Lock::*;
        assert_eq!(
            [Off, On, Stale].map(label),
            ["Lock", "Unlock", "Lock again"]
        );
    }

    #[test]
    fn a_long_list_keeps_the_picked_row_shown() {
        assert_eq!(window(0, 22), 0..12);
        assert_eq!(window(11, 22), 0..12);
        assert_eq!(window(12, 22), 1..13);
        assert_eq!(window(21, 22), 10..22);
        assert_eq!(window(3, 5), 0..5);
    }

    #[test]
    fn only_the_launchers_rows_are_clamped_to_the_launchers() {
        assert_eq!(choice(Tab::Launchers, 7, 3), 3, "past the list: its + row");
        assert_eq!(choice(Tab::General, 3, 2), 3, "General's rows are its own");
        assert_eq!(choice(Tab::Keyboard, 9, 4), 9);
    }
}

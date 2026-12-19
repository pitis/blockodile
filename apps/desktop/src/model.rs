//! What `autopilot.sh json` and `board` say, and which block and which actions each item gets.
//! The window and its menu bar panel both read Autopilot through it. "The menu bar app" in comments
//! is Autopilot's Swift menu bar app, which this came from; #110 removed it
//! (`git show 7e3aaa3:menubar/AutopilotMenu.swift`).

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub paused: bool,
    /// Whether @mentions of you become mention items (`autopilot.sh mentions-on|mentions-off`,
    /// #119). An engine from before them doesn't say, and has none.
    #[serde(default)]
    pub mentions: bool,
    pub next_tick: String,
    pub items: Vec<Item>,
    /// My open PRs, newest update first (the code host's `mine`, read on each tick and refresh). An
    /// entry the window can't read is skipped, not the snapshot.
    #[serde(default, deserialize_with = "readable")]
    pub mine: Vec<MyPr>,
    /// When `mine` was read (HH:MM), and when a read last failed (empty while the last one worked).
    #[serde(default)]
    pub mine_at: String,
    #[serde(default)]
    pub mine_failed: String,
    /// How many tickets and how many reviews run at once (`at_once`, for `LIMITS`): read beside
    /// `autopilot.sh json`, which doesn't say.
    #[serde(skip)]
    pub at_once: [u32; 2],
    /// TICKETS and REPOS as autopilot.sh sourced them: what the Board's Show GitHub issues goes by
    /// (`issues_offered`). Bash reads config.env, so the window never parses it for a write.
    #[serde(default)]
    pub tracker: String,
    #[serde(default)]
    pub repos: String,
    /// RUN_MINUTES_BY_REPO and REVIEW_RULES_BY_REPO as sourced, the same way: what a project's
    /// Settings page writes its own entry into, so config.env's others come along (#154).
    /// None from an autopilot.sh that doesn't say them yet: a write would hide config.env's.
    #[serde(default)]
    pub run_minutes_by_repo: Option<String>,
    #[serde(default)]
    pub review_rules_by_repo: Option<String>,
    /// REVIEW_SKILLS_BY_REPO as sourced (#16): each project's review skills (`owner/repo=a,b`).
    #[serde(default)]
    pub review_skills_by_repo: Option<String>,
    /// TRACKER_BY_REPO as sourced: each project's own tracker (`owner/repo=jira:ABC`, `=linear:ENG`,
    /// `=github`, `=off`), which the Board and a project's Settings page go by. None, as above.
    #[serde(default)]
    pub tracker_by_repo: Option<String>,
    /// WIKI_DIR_BY_REPO as sourced: a project's wiki folder when it isn't `.blockodile/wiki`
    /// (`owner/repo=docs/vault`), which the Wiki tab reads (`wiki::dir_of`, #37).
    #[serde(default)]
    pub wiki_dir_by_repo: Option<String>,
    #[serde(default)]
    pub guards: Guards,
    /// What your own Claude Code sessions lack (autopilot.sh's `policy_warn`): a warning, never a
    /// wait, as runs carry the hook themselves.
    #[serde(default)]
    pub warn: Option<String>,
}

/// What waits for the owner's approval before Autopilot runs: its own files or settings changed
/// since the last one, or this machine never gave one (`autopilot.sh json`). `sum` goes back with
/// the approval, which is refused if anything changed since.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Guards {
    pub fresh: bool,
    pub changed: Vec<String>,
    pub sum: String,
    pub dropped: bool,
}

/// A new project's Save and approve may approve what waits: only `file`'s Autopilot settings
/// (autopilot.sh's `settings_sum` entry), nothing dropped, and they are still exactly what it
/// wrote (`wrote`, read back as `now`). A run's key beside them, or any other file, is left to the
/// strip at the top.
pub fn approvable(
    g: &Guards,
    file: &str,
    wrote: &serde_json::Value,
    now: &serde_json::Value,
) -> bool {
    !g.fresh && !g.dropped && g.changed == [format!("{file}#autopilot")] && wrote == now
}

/// The sum the Approve button sends: of what it first showed, kept across reads. The list can read
/// the same after a file on it changes again, and a click must be refused then, not approve the
/// newest version it never showed. The window drops it after a refusal, to take up what's there now.
pub fn approving(shown: Option<String>, guards: &Guards) -> Option<String> {
    guards
        .waiting()
        .then(|| shown.unwrap_or_else(|| guards.sum.clone()))
}

impl Guards {
    pub fn waiting(&self) -> bool {
        self.fresh || !self.changed.is_empty()
    }

    /// What the approval covers, all of it: a cut end could hide a file from the owner about to
    /// approve it.
    pub fn says(&self) -> String {
        if self.fresh {
            return "No approval on record. Approving trusts Autopilot's engine, prompts, providers, \
                    safety hook, config.env and settings as they are now. If you've approved on this \
                    machine before, something removed the record: find out what first."
                .into();
        }
        let names: Vec<String> = (self.changed.iter())
            .map(|c| {
                // The settings' line is the only absolute path ending so; a run can name a file in
                // hooks/ anything, this too, or with characters that hide part of the name.
                if c.starts_with('/') && c.ends_with("#autopilot") {
                    "your Autopilot settings".into()
                } else if crate::modules::hides(c) {
                    c.escape_debug().to_string()
                } else {
                    c.clone()
                }
            })
            .collect();
        let changed = format!("Changed since your last approval: {}.", names.join(", "));
        if self.dropped {
            return format!(
                "{changed} Your Autopilot settings are gone or can't be read: approving runs \
                 Autopilot without them, including any tools you denied."
            );
        }
        changed
    }
}

/// The entries of a list that parse as `T`; the others are dropped.
fn readable<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let v = Value::deserialize(d)?;
    let entries = v.as_array().into_iter().flatten();
    Ok(entries
        .filter_map(|e| serde_json::from_value(e.clone()).ok())
        .collect())
}

/// The at-once limits, tickets' then reviews' (`autopilot.sh`'s names), and their settings.json keys.
pub const LIMITS: [(&str, &str); 2] =
    [("MAX_TICKETS", "maxTickets"), ("MAX_REVIEWS", "maxReviews")];

/// How many of `key` (`MAX_TICKETS`) autopilot.sh runs at once, as it reads them: `limits.env`'s
/// single digit (the menu bar's, now the Queue's; at most 3), else settings.json's `autopilot`
/// value, else config.env's, else its default, 1.
pub fn at_once(key: &str, limits: &str, settings: &Value, config: &str) -> u32 {
    let digit = |l: &str| {
        let v = l.strip_prefix(key)?.strip_prefix('=')?;
        (v.len() == 1).then(|| v.parse::<u32>().ok()).flatten()
    };
    // By '\n', not `lines()`: sed's `[0-9]$` doesn't match before a '\r'.
    if let Some(n) = limits.split('\n').rev().find_map(digit) {
        return n.min(3);
    }
    let name = LIMITS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or("", |(_, n)| *n);
    // jq's `count`: any whole number, 2.0 too.
    let whole = settings[name]
        .as_f64()
        .filter(|n| *n >= 0. && n.fract() == 0.);
    (whole.map(|n| n as u32))
        .or_else(|| config_value(key, config)?.parse().ok())
        .unwrap_or(1)
}

/// Whether repos (space separated) has `repo`, in any letter case, as `ticket_in_repo` matches.
pub fn listed(repos: &str, repo: &str) -> bool {
    repos
        .split_whitespace()
        .any(|r| r.eq_ignore_ascii_case(repo))
}

/// Whether the project's GitHub issues still need setting up: no tracker, or GitHub's without `repo`
/// in repos, so ▶ couldn't start one (the provider's `key`). Another tracker's board isn't GitHub's.
pub fn issues_off(tracker: &str, repos: &str, repo: &str) -> bool {
    tracker.is_empty() || (tracker == "github" && !listed(repos, repo))
}

/// Whether the Board shows Show GitHub issues for the project's `repo` (on GitHub: `github`) in place
/// of its columns: the setup is missing, nothing of the repo is on the board, and nothing else is to
/// be said first: an approval or a read `waiting`, the first read, or a read that failed for another
/// reason than a missing setting.
/// `tracker`: the project's (`project_tracker`), `trackers`: every project's own.
pub fn issues_offered(
    board: &Option<Result<Vec<BoardTicket>, String>>,
    repo: &str,
    github: bool,
    waiting: bool,
    tracker: &str,
    repos: &str,
    trackers: &str,
) -> bool {
    let shown = match board {
        Some(Ok(t)) => t.iter().any(|t| ticket_in_repo(t, Some(repo), trackers)),
        Some(Err(e)) => board_unset(e).is_none(),
        None => true,
    };
    github && !shown && !waiting && issues_off(tracker, repos, repo)
}

/// settings.json's `autopilot` object (`now`) with `repo`'s tickets from `choice` (github, off,
/// jira:KEY or linear:KEY), given the trackers and repos Autopilot reads (`autopilot.sh json`): its
/// own entry in trackerByRepo, once, in its place, and `repo` added to repos where a list says where
/// Autopilot works, and for GitHub's always (its Board reads the repos listed: with none, Autopilot
/// then works only there), a list kept a list. What Autopilot reads comes
/// along, as settings.json's would hide config.env's, so another's entry it can't read is refused:
/// written on, it would stop Autopilot. The Mac's tracker and the other projects' stay as they are.
/// None: nothing to change.
pub fn tracker_on(
    now: &Value,
    trackers: &str,
    repos: &str,
    repo: &str,
    choice: &str,
) -> Result<Option<Value>, String> {
    let mut auto = match now {
        Value::Null => serde_json::Map::new(),
        Value::Object(o) => o.clone(),
        _ => return Err("settings.json: autopilot isn't an object: fix it by hand first".into()),
    };
    let entry = format!("{repo}={choice}");
    let (mut placed, mut list) = (false, Vec::new());
    for e in trackers.split_whitespace() {
        let mine = (e.split_once('=')).is_some_and(|(r, _)| r.eq_ignore_ascii_case(repo));
        match mine {
            false if !tracker_pair(e) => {
                return Err(format!(
                    "Autopilot can't read {e} in its projects' trackers: fix TRACKER_BY_REPO in config.env first"
                ));
            }
            false => list.push(e),
            true if !placed => {
                placed = true;
                list.push(&entry);
            }
            // A second entry of its own goes: Autopilot goes by the first.
            true => {}
        }
    }
    if !placed {
        list.push(&entry);
    }
    let new = list.join(" ");
    // GitHub's Board reads the repos listed: none listed, it lists this one (the page says so).
    let unlisted =
        choice != "off" && !listed(repos, repo) && (choice == "github" || !repos.trim().is_empty());
    if new == trackers.split_whitespace().collect::<Vec<_>>().join(" ") && !unlisted {
        return Ok(None);
    }
    auto.insert("trackerByRepo".into(), new.into());
    if unlisted {
        let list = match &now["repos"] {
            Value::Array(a) => a.iter().cloned().chain([repo.into()]).collect(),
            _ => format!("{repos} {repo}").trim_start().into(),
        };
        auto.insert("repos".into(), list);
    }
    Ok(Some(auto.into()))
}

/// The menu bar icon's colours, where the menu bar app drew them: black on yellow while something
/// needs you, white on green once everything is done. Otherwise it follows the menu bar's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tint {
    Yellow,
    Green,
}

/// The menu bar icon (the menu bar app's `symbol` and `symbolPalette`): an SF Symbol's name, and
/// its colours. `error`: the last read of Autopilot failed.
pub fn bar_icon(s: Option<&Snapshot>, error: bool) -> (&'static str, Option<Tint>) {
    let Some(s) = s.filter(|_| !error) else {
        return (
            if error {
                "exclamationmark.triangle"
            } else {
                "circle.dotted"
            },
            None,
        );
    };
    let has = |status: &str| s.items.iter().any(|i| i.status == status);
    if !needs_you(&s.items).is_empty() || s.guards.waiting() {
        ("exclamationmark.circle.fill", Some(Tint::Yellow))
    } else if s.paused {
        ("pause.circle", None)
    } else if has("running") {
        ("airplane.departure", None)
    } else if has("queued") {
        ("airplane", None)
    } else {
        ("checkmark.circle.fill", Some(Tint::Green))
    }
}

/// The icon's tooltip and the panel's state line (the menu bar app's `stateText`).
pub fn state_text(s: Option<&Snapshot>, error: bool) -> String {
    let Some(s) = s else {
        return (if error {
            "Status unknown"
        } else {
            "Loading…"
        })
        .into();
    };
    let running = s.items.iter().filter(|i| i.status == "running").count();
    let mut parts = vec![match (s.paused, running) {
        (true, _) => "Stopped".to_string(),
        (false, 0) => format!("Idle · next check {}", s.next_tick),
        (false, n) => format!("Working on {n}"),
    }];
    match needs_you(&s.items).len() {
        0 => {}
        1 => parts.push("1 needs you".into()),
        n => parts.push(format!("{n} need you")),
    }
    if s.guards.waiting() {
        parts.push("needs your approval".into());
    }
    // Said when nothing else needs you: then it's the one thing to do.
    if let (1, Some(warn)) = (parts.len(), &s.warn) {
        parts.push(warn.clone());
    }
    parts.join(" · ")
}

/// Now, in seconds since 1970.
pub fn now() -> i64 {
    // SAFETY: time(NULL) only returns the time.
    unsafe { libc::time(std::ptr::null_mut()) }
}

/// Whether `i` is in lane `lane`: tickets 0, reviews 1 (`LIMITS`' order). An automation's run is in
/// neither: it takes no ticket's place.
pub fn in_lane(i: &Item, lane: usize) -> bool {
    i.kind != "automation" && usize::from(i.is_review()) == lane
}

/// How many run in `i`'s lane now, and how many may: tickets and reviews by their at-once limit,
/// automations one at a time (the engine's `lane_of` and `start`).
fn lane_room(i: &Item, s: &Snapshot) -> (usize, usize) {
    let auto = i.kind == "automation";
    let lane = usize::from(i.is_review());
    let with = |x: &&Item| match auto {
        true => x.kind == "automation",
        false => in_lane(x, lane),
    };
    let running = (s.items.iter()).filter(|x| x.status == "running" && with(x));
    let max = if auto { 1 } else { s.at_once[lane] as usize };
    (running.count(), max)
}

/// Whether the menu bar panel lists `i` on tab `tab` (Tickets 0, Reviews 1): its lane's, and on
/// Tickets an automation's run too, which is in neither lane but must show somewhere.
pub fn on_tab(i: &Item, tab: usize) -> bool {
    in_lane(i, tab) || (tab == 0 && i.kind == "automation")
}

/// Whether `i` is done with: done, cancelled or skipped.
pub fn finished(i: &Item) -> bool {
    FINISHED.contains(&i.status.as_str())
}

/// Whether a run has its ticket's card to itself. A ticket stopped behind main has none going: you may
/// well merge its finished PR yourself, and its card follows the tracker then.
pub fn run_going(i: &Item) -> bool {
    !finished(i) && i.status != "behind"
}

/// How long a run has gone, from `started` to `now` (seconds since 1970), as the menu bar app says
/// it: `12m`, `1h 5m`.
pub fn elapsed(started: i64, now: i64) -> String {
    let m = (now - started).max(0) / 60;
    if m < 60 {
        format!("{m}m")
    } else {
        format!("{}h {}m", m / 60, m % 60)
    }
}

/// A running ticket's line on its card: how long it's gone against its limit, and what it's doing.
pub fn run_line(i: &Item, now: i64) -> String {
    let gone = i
        .started
        .as_deref()
        .and_then(epoch)
        .map(|t| elapsed(t, now));
    let time = match (gone, i.limit.filter(|l| *l > 0)) {
        (Some(gone), Some(limit)) => Some(format!("{gone} of {limit}m")),
        (gone, _) => gone,
    };
    match (time, i.doing.as_deref().filter(|d| !d.is_empty())) {
        (Some(time), Some(doing)) => format!("{time} · {doing}"),
        (Some(time), None) => format!("Claude working {time}"),
        (None, Some(doing)) => doing.to_string(),
        (None, None) => "Claude working".to_string(),
    }
}

/// A run's step bar (the menu bar app's `StepBar`): each step done (✓), the one it's on by name,
/// or still to come (·). `at`: the step it's on, 1 the first (0 while starting, past the last once
/// all are done).
pub fn step_marks(steps: &[String], at: usize) -> Vec<(String, Mark)> {
    let on = at.max(1);
    (steps.iter().enumerate())
        .map(|(i, name)| match i + 1 {
            n if n == on && at < steps.len() => (name.clone(), Mark::Working),
            n if n < on || at >= steps.len() => ("✓".into(), Mark::Done),
            _ => ("·".into(), Mark::Idle),
        })
        .collect()
}

/// The item `autopilot.sh next` takes: the first queued one, of any kind (`up_next`'s order, its own).
fn next(items: &[Item]) -> Option<&Item> {
    up_next(items).into_iter().find(|i| i.status == "queued")
}

/// The lane of the item `autopilot.sh next` takes; none for an automation's run, which is in neither.
pub fn next_lane(items: &[Item]) -> Option<usize> {
    (0..2).find(|lane| next(items).is_some_and(|i| in_lane(i, *lane)))
}

/// Whether `autopilot.sh next` would start something: it refuses while the first queued item's
/// kind runs its at-once limit already.
pub fn next_fits(s: &Snapshot) -> bool {
    next(&s.items).is_some_and(|i| {
        let (running, max) = lane_room(i, s);
        running < max
    })
}

/// Why the engine holds a queued run now (its snapshot's `wait`, never an old "Waiting: " note),
/// up to its first clause: the item's page has the whole sentence, with what to run.
pub fn engine_wait(i: &Item) -> Option<String> {
    let why = i.wait.as_deref().filter(|_| i.status == "queued")?;
    let end = [" (", ": ", ", "].iter().filter_map(|s| why.find(s)).min();
    Some(format!("Waiting: {}", &why[..end.unwrap_or(why.len())]))
}

/// "Runs wait: …" while the engine holds runs: one reason for all, so any held item's.
pub fn runs_wait(s: &Snapshot) -> Option<String> {
    let why = s.items.iter().find_map(engine_wait)?;
    Some(why.replacen("Waiting: ", "Runs wait: ", 1))
}

/// Why a queued item isn't starting: the engine holding every run, an approval waiting, its lane's
/// at-once limit, or starting by itself off for one you didn't start. None when nothing holds it,
/// or it isn't queued.
pub fn held(i: &Item, s: &Snapshot) -> Option<String> {
    if i.status != "queued" {
        return None;
    }
    if let Some(why) = engine_wait(i) {
        return Some(why);
    }
    let what = match i.kind.as_str() {
        "automation" => "automations",
        _ if i.is_review() => "reviews",
        _ => "tickets",
    };
    let (running, max) = lane_room(i, s);
    if s.guards.waiting() {
        // Nothing starts until its changed files are approved (`continue_queue`).
        Some("Waiting: Autopilot needs your approval".into())
    } else if max == 0 {
        Some(format!("Waiting: {what} at once is Off"))
    } else if running >= max {
        Some(format!(
            "Waiting: {running} of {max} running · {what} at once"
        ))
    } else if s.paused && !i.manual {
        Some("Waiting: starting by itself is off (the Queue's switch, or Start now)".into())
    } else {
        None
    }
}

/// What a ticket's card says of a run that isn't going: why a queued one waits (`held`), else its
/// status.
pub fn held_says(i: &Item, s: &Snapshot) -> String {
    held(i, s).unwrap_or_else(|| format!("Blockodile: {}", i.status))
}

/// `limits.env`'s `text` with `key` set to `n`: its line rewritten where it is, else one added (the
/// menu bar app's `setting`).
pub fn set_limit(text: &str, key: &str, n: u32) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let line = format!("{key}={n}");
    match lines
        .iter()
        .rposition(|l| l.starts_with(&format!("{key}=")))
    {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    lines.join("\n") + "\n"
}

/// autopilot.sh's UTC time (`2026-11-03T20:15:00Z`, `date -u +%FT%TZ`) in seconds since 1970.
pub fn epoch(iso: &str) -> Option<i64> {
    (iso.get(19..) == Some("Z")).then_some(())?;
    let n = |at: std::ops::Range<usize>| iso.get(at)?.parse::<i32>().ok();
    // SAFETY: a plain C struct, all zeros a valid value; timegm only reads and normalises it.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (tm.tm_year, tm.tm_mon, tm.tm_mday) = (n(0..4)? - 1900, n(5..7)? - 1, n(8..10)?);
    (tm.tm_hour, tm.tm_min, tm.tm_sec) = (n(11..13)?, n(14..16)?, n(17..19)?);
    Some(unsafe { libc::timegm(&mut tm) })
}

/// Seconds since 1970 on this Mac's clock: its (year, month, day) and (hour, minute).
pub fn local(t: i64) -> ((i32, i32, i32), (i32, i32)) {
    // SAFETY: as in `epoch`; localtime_r writes only `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    let day = (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    (day, (tm.tm_hour, tm.tm_min))
}

/// Today on this Mac's clock, for `when` and `today_done`.
pub fn today() -> (i32, i32, i32) {
    local(now()).0
}

/// When an item finished, as the Done tab says it (the menu bar app's): `21:05` on `today`, else
/// `2 Nov 21:05`; and whether it was today.
pub fn when(iso: &str, today: (i32, i32, i32)) -> Option<(String, bool)> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (day, (h, m)) = local(epoch(iso)?);
    let time = format!("{h:02}:{m:02}");
    if day == today {
        return Some((time, true));
    }
    let month = MONTHS.get(day.1 as usize - 1)?;
    Some((format!("{} {month} {time}", day.2), false))
}

/// The Done tab's Today line (the menu bar app's): how many finished done or cancelled today, and
/// the cost of those that finished today (each item's last run: autopilot.sh resets it per start).
pub fn today_done(items: &[Item], today: (i32, i32, i32)) -> (usize, f64) {
    let on = |i: &&Item| {
        (i.finished.as_deref())
            .and_then(|f| when(f, today))
            .is_some_and(|w| w.1)
    };
    let finished: Vec<&Item> = items.iter().filter(on).collect();
    let done = (finished.iter())
        .filter(|i| ["done", "cancelled"].contains(&i.status.as_str()))
        .count();
    (done, finished.iter().filter_map(|i| i.cost).sum())
}

/// A ticket on the team's board (`autopilot.sh board`), Autopilot's or not: the tracker's record, not an `Item`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct BoardTicket {
    pub key: String,
    pub title: String,
    /// What ▶ gives `autopilot.sh run`: its provider reads the key from it.
    pub url: String,
    pub status: String,
    /// Empty when nobody has it.
    pub assignee: String,
    /// The tracker's labels or its type, as one line.
    #[serde(default, rename = "type")]
    pub labels: String,
    /// In the status ▶ starts from.
    #[serde(default)]
    pub ready: bool,
    /// Finished, whatever the tracker calls that.
    #[serde(default)]
    pub done: bool,
    /// Assigned to you; none from an engine that doesn't say.
    #[serde(default)]
    pub mine: Option<bool>,
    /// Linked PRs supplied by the tracker, including GitHub Projects cards.
    #[serde(default)]
    pub prs: Vec<String>,
    /// The project whose own Jira project or Linear team it is from (autopilot.sh's `tagged`).
    #[serde(default)]
    pub repo: Option<String>,
}

/// On the Board's Mine: assigned to you, or Autopilot has it (you started it), or the engine doesn't say.
pub fn yours(t: &BoardTicket, items: &[Item]) -> bool {
    t.mine != Some(false) || holding(items, &t.key).is_some()
}

pub fn parse_board(json: &str) -> Result<Vec<BoardTicket>, String> {
    serde_json::from_str(json).map_err(|e| format!("autopilot.sh board: {e}"))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub key: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub note: Option<String>,
    /// What a fix round is on: `findings` for a review's own (#16), `ci`, `conflict`, or none for a
    /// reviewer's change request.
    pub followup: Option<String>,
    /// Why the engine holds this queued run now (`policy_why`), from its snapshot (`json`).
    pub wait: Option<String>,
    pub queued: Option<String>,
    /// You started it (▶ Start, resume): with the switch off it still takes the next free slot.
    #[serde(default)]
    pub manual: bool,
    pub finished: Option<String>,
    pub repo: Option<String>,
    pub number: Option<u64>,
    pub rank: Option<i64>,
    /// `null` once a run finished without opening a PR.
    pub prs: Option<Vec<String>>,
    pub author: Option<String>,
    /// Set once a run has started; a failed item with one can continue where it stopped.
    pub session: Option<String>,
    /// The run's stream-json log.
    pub log: Option<String>,
    /// The process that holds it: a run's, or the shell of a session you took over.
    pub pid: Option<u64>,
    /// What its last run cost, in dollars: autopilot.sh clears it at each start.
    pub cost: Option<f64>,
    /// A run's: what it's doing now, its workflow's steps and the one it's on (1 the first), its
    /// last log lines with when each came (`HH:MM:SS · how long it took`), and when it started.
    pub doing: Option<String>,
    pub steps: Option<Vec<String>>,
    pub step: Option<usize>,
    pub recent: Option<Vec<String>>,
    #[serde(rename = "recentAt")]
    pub recent_at: Option<Vec<String>>,
    pub started: Option<String>,
    /// How many minutes this run may go; 0 has no limit.
    pub limit: Option<u64>,
    /// `merged` or `closed` once the PR a finished item made or reviewed is over.
    #[serde(rename = "prEnded")]
    pub pr_ended: Option<String>,
    /// Its ticket was closed while its run waited, so the engine dropped it (#201): over, as one
    /// whose PR ended.
    #[serde(default, rename = "ticketClosed")]
    pub ticket_closed: bool,
    /// What a ticket's run asked before any work (#158), in order: you answer them in its text.
    #[serde(default)]
    pub questions: Vec<String>,
    /// A review or fix round on its pull request is going, waits, or stopped (`mark_rounds`): it
    /// isn't ready for you yet (`ready_for_you`).
    #[serde(skip)]
    pub rounds_pending: bool,
}

const NEEDS_YOU: [&str; 5] = ["handoff", "behind", "blocked", "failed", "flagged"];
const FINISHED: [&str; 3] = ["done", "cancelled", "skipped"];

/// What a row's mark says, each with a symbol of its own (colours alone said too little), but the
/// docs' two dots: a spinner working, ? waiting on you, ‖ paused, ✕ failed, ! needs approval, a
/// green ● done and a blue ● answered unseen (told apart by colour, as the docs draw them), ○
/// queued, – skipped or cancelled, nothing idle; and the pull request icon for a finished ticket's
/// open pull request (the sidebar's rows only, `row_mark`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Working,
    /// An agent that finished while another terminal was shown (the docs' blue dot).
    Answered,
    Waiting,
    Paused,
    Failed,
    Approval,
    Done,
    /// A finished ticket whose pull request is open: yours to review (`ready_for_you`).
    Review,
    Queued,
    Off,
    Idle,
}

impl Item {
    /// A pull request's item: a review of someone's, a fix round on one of mine (#117), an answer
    /// to a mention of me on a PR or issue (#119), or a Review now for the Changes tab (#156). All
    /// are in the reviews' lane, its at-once limit and its tab.
    pub fn is_review(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "review" | "fix" | "mention" | "findings"
        )
    }

    /// What it is, in a sentence: "review", "fix round", "mention" or "ticket".
    pub fn noun(&self) -> &'static str {
        match self.kind.as_str() {
            "review" => "review",
            "fix" => "fix round",
            "mention" => "mention",
            "findings" => "review for you",
            "automation" => "automation",
            _ => "ticket",
        }
    }

    /// "web #61" for a review, the ticket key otherwise.
    pub fn label(&self) -> String {
        if let (true, Some(repo), Some(n)) = (self.is_review(), &self.repo, self.number) {
            return format!("{} #{n}", repo.rsplit('/').next().unwrap_or(repo));
        }
        self.key.clone().unwrap_or_else(|| self.id.clone())
    }

    /// Whether its Autopilot tab is shown as its terminal: while it runs, or while you drive it after a
    /// take over. A finished run's tab lingers a while; its summary shows instead.
    pub fn shows_tab(&self) -> bool {
        self.status == "running" || self.pid.is_some()
    }

    /// The note without its DONE/BLOCKED/BEHIND/FAILED word and links (those show as PR links).
    pub fn summary(&self) -> Option<String> {
        let mut n = self.note.as_deref()?;
        for word in ["DONE", "BLOCKED", "BEHIND", "FAILED"] {
            n = n.strip_prefix(word).unwrap_or(n);
        }
        let n = n
            .split_whitespace()
            .filter(|w| !w.starts_with("http://") && !w.starts_with("https://"))
            .collect::<Vec<_>>()
            .join(" ");
        let n = n.trim_matches(|c| " —-,".contains(c));
        (!n.is_empty()).then(|| n.to_string())
    }

    pub fn prs(&self) -> &[String] {
        self.prs.as_deref().unwrap_or_default()
    }

    /// A run of it started, so it has a chat: its session is written once the run's agent starts,
    /// and it is running from a moment before. One that never ran is on the Queue only, and a
    /// project's ticket on its Board too.
    pub fn has_run(&self) -> bool {
        self.session.is_some() || self.status == "running"
    }

    /// Finished, and its PR merged or closed: nothing is left to do on it.
    pub fn is_over(&self) -> bool {
        FINISHED.contains(&self.status.as_str()) && (self.pr_ended.is_some() || self.ticket_closed)
    }

    pub fn mark(&self) -> Mark {
        match self.status.as_str() {
            "running" => Mark::Working,
            "handoff" | "blocked" | "behind" => Mark::Waiting,
            "paused" => Mark::Paused,
            "failed" => Mark::Failed,
            "flagged" => Mark::Approval,
            "done" => Mark::Done,
            "queued" => Mark::Queued,
            "cancelled" | "skipped" => Mark::Off,
            _ => Mark::Idle,
        }
    }
}

/// The conversations of the sidebar (`threads`), tickets', then pull requests' and mentions', each
/// newest first (the order `json` gives): the order they keep under their project and in "Other
/// tickets" (`Desktop::rows`). Only those where a run started (`Item::has_run`), as their chats. Those
/// whose every item is finished with its PR over are left out unless `all`.
pub fn sidebar(items: &[Item], all: bool) -> Vec<Vec<&Item>> {
    let shown = (threads(items).into_iter())
        .filter(|t| t.iter().any(|i| i.has_run()) && (all || !t.iter().all(|i| i.is_over())));
    let (reviews, tickets): (Vec<_>, Vec<_>) = shown.partition(|t| t[0].is_review());
    tickets.into_iter().chain(reviews).collect()
}

/// A pull request's identity: the host and its repository's whole path in lower case (a GitLab subgroup's
/// `g/s/r`, not `pr_repo`'s last two names) and its number, from its link (`pr_repo`'s hosts). The
/// last route followed by a number: a repository may be named `pull`.
pub fn pr_id(url: &str) -> Option<(String, u64)> {
    let path = url.split_once("://")?.1.split(['?', '#']).next()?;
    ["/pull/", "/pulls/", "/-/merge_requests/", "/pull-requests/"]
        .iter()
        .filter_map(|word| {
            let (repo, after) = path.rsplit_once(word)?;
            let digits = after.split('/').next()?;
            if !repo.contains('/') || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some((repo.to_ascii_lowercase(), digits.parse().ok()?))
        })
        .max_by_key(|(repo, _)| repo.len())
}

/// The pull request a review or fix round is on, from its link as a ticket's `prs` are, else its
/// `repo` and `number` (not a mention: it answers someone, on a PR or an issue, and keeps its own
/// chat).
fn round_pr(i: &Item) -> Option<(String, u64)> {
    matches!(i.kind.as_str(), "review" | "fix" | "findings").then_some(())?;
    (i.url.as_deref().and_then(pr_id))
        .or_else(|| Some((i.repo.as_deref()?.to_ascii_lowercase(), i.number?)))
}

/// One conversation per pull request: a ticket's run with the reviews and fix rounds on each pull
/// request it opened (`prs`), else a pull request's own rounds; every other item alone. The first
/// item is the conversation's (its id is the sidebar's selection), the rest follow by when they
/// started. The runs stay items of their own: only the window puts them together. Tickets come
/// first, in the order given, then the pull requests no ticket here opened.
pub fn threads(items: &[Item]) -> Vec<Vec<&Item>> {
    let mut threads: Vec<Vec<&Item>> = Vec::new();
    // A round without a link can join only when the host is unambiguous.
    let mut hosts = HashMap::new();
    for (full, n) in items
        .iter()
        .flat_map(|i| i.prs().iter().chain(i.url.iter()))
        .filter_map(|u| pr_id(u))
    {
        let Some((_, repo)) = full.split_once('/') else {
            continue;
        };
        let entry = hosts
            .entry((repo.to_owned(), n))
            .or_insert_with(|| Some(full.clone()));
        if entry.as_ref() != Some(&full) {
            *entry = None;
        }
    }
    let mut by_pr: HashMap<(String, u64), usize> = HashMap::new();
    for i in items.iter().filter(|i| round_pr(i).is_none()) {
        // A mention lists the PR it answers on, not one it opened: the ticket's rounds aren't its.
        let opened = if i.kind == "mention" {
            &[][..]
        } else {
            i.prs()
        };
        for pr in opened.iter().filter_map(|u| pr_id(u)) {
            by_pr.entry(pr).or_insert(threads.len());
        }
        threads.push(vec![i]);
    }
    for i in items {
        let Some(mut pr) = round_pr(i) else { continue };
        if i.url.as_deref().and_then(pr_id).is_none() {
            if let Some(Some(full)) = hosts.get(&pr) {
                pr.0 = full.clone();
            } else {
                pr.0.insert(0, '/');
            }
        }
        let at = *by_pr.entry(pr).or_insert_with(|| {
            threads.push(Vec::new());
            threads.len() - 1
        });
        threads[at].push(i);
    }
    let when = |i: &&Item| i.started.clone().or_else(|| i.queued.clone());
    for t in &mut threads {
        let from = usize::from(round_pr(t[0]).is_none());
        t[from..].sort_by_key(when);
    }
    threads
}

/// The conversation an item is in (`threads`), found by any of its items' ids.
pub fn thread_of<'a>(items: &'a [Item], id: &str) -> Option<Vec<&'a Item>> {
    threads(items)
        .into_iter()
        .find(|t| t.iter().any(|i| i.id == id))
}

/// A conversation's runs in the order its chat shows them: by when each last started, so a run
/// resumed in its ticket's session (sending findings) reads last, where the chat scrolls.
pub fn chat_order<'a>(thread: &[&'a Item]) -> Vec<&'a Item> {
    let mut runs = thread.to_vec();
    runs.sort_by_key(|i| {
        (
            i.shows_tab(),
            i.started.clone().or_else(|| i.queued.clone()),
        )
    });
    runs
}

/// The item a conversation is about now: what its status, chip, chat and actions are: a run going
/// or held in its tab (a ticket taken over), else one that stopped for you (a real blocker), else
/// one waiting to start, else its ticket (its pull request ready for you, or over), else its latest
/// round. Of equals, the latest.
pub fn thread_active<'a>(thread: &[&'a Item]) -> &'a Item {
    let rank = |i: &Item| match i.status.as_str() {
        // A done ticket taken over keeps its tab (`shows_tab`): a round queued meanwhile waits.
        _ if i.shows_tab() => 0,
        s if NEEDS_YOU.contains(&s) => 1,
        "queued" | "paused" => 2,
        _ if round_pr(i).is_none() => 3,
        _ => 4,
    };
    (thread.iter().rev())
        .min_by_key(|i| rank(i))
        .copied()
        .unwrap_or(thread[0])
}

/// Marks each ticket whose pull request has a review or fix round going, waiting or stopped
/// (`rounds_pending`): it reads as ready for you only once they are over.
pub fn mark_rounds(items: &mut [Item]) {
    let pending: Vec<String> = (threads(items).into_iter())
        .filter(|t| (t[1..].iter()).any(|i| !FINISHED.contains(&i.status.as_str())))
        .map(|t| t[0].id.clone())
        .collect();
    for i in items {
        i.rounds_pending = pending.contains(&i.id);
    }
}

/// A run's header in its conversation's chat (`threads`): what it is and how it went, as its row
/// says it (`row_says`): `Review · Stopped: …`, `Fix round · Fixes pushed`.
pub fn round_title(i: &Item, now: i64) -> String {
    let what = match (i.kind.as_str(), i.followup.as_deref()) {
        ("findings", _) | ("review", _) => "Review",
        ("fix", Some("ci")) => "Fix round on red CI",
        ("fix", Some("conflict")) => "Fix round on a conflict",
        ("fix", _) => "Fix round",
        ("ticket", _) => "Ticket run",
        _ => i.noun(),
    };
    format!("{what} · {}", row_says(i, now))
}

/// A conversation's row's first line: its ticket's (`row_name`) with its pull request
/// (`#56 Show disk use · PR #67`), or a pull request's own (`PR #67 Title`; a review of someone's,
/// `Review #61 Title`).
pub fn thread_name(thread: &[&Item], in_project: bool) -> String {
    let head = thread[0];
    if round_pr(head).is_some() && head.kind != "review" {
        let n = head.number.map_or(String::new(), |n| format!(" #{n}"));
        let what = match in_project {
            true => format!("PR{n}"),
            false => format!("{}{n}", head.repo.as_deref().unwrap_or("PR")),
        };
        let title = head.title.as_deref().unwrap_or_default();
        return format!("{what} {title}").trim_end().to_string();
    }
    let name = row_name(head, in_project);
    match head.prs() {
        [] => name,
        [pr] => format!("{name} · {}", pr_label(pr)),
        prs => format!("{name} · {} PRs", prs.len()),
    }
}

/// The repository a ticket, review or fix round is in: a pull request's own, else the one a GitHub
/// key names (`owner/repo#12`), else its first pull request's (`pr_repo`), which is all a Jira or
/// Linear ticket has to say so: one with no pull request yet names none.
pub fn item_repo(i: &Item) -> Option<&str> {
    let keyed = || Some(i.key.as_deref()?.split_once('#')?.0);
    (i.repo.as_deref())
        .or_else(keyed)
        .or_else(|| pr_repo(i.prs().first()?))
}

/// The repository a pull request's link is in: what is between its host and the code host's word for
/// a pull request (GitHub's `/pull/`, Gitea's `/pulls/`, GitLab's `/-/merge_requests/`, Bitbucket's
/// `/pull-requests/`), cut to its last two names as a remote's is (`branch::repo_of_remote`).
pub fn pr_repo(url: &str) -> Option<&str> {
    let path = url.split_once("://")?.1.split_once('/')?.1;
    let repo = ["/pull/", "/pulls/", "/-/merge_requests/", "/pull-requests/"]
        .iter()
        .find_map(|word| Some(path.split_once(word)?.0))?;
    let cut = repo.rmatch_indices('/').nth(1).map_or(0, |(at, _)| at + 1);
    Some(&repo[cut..])
}

/// The project an item shows under in the sidebar, of `(id, its folder's repository)`: the first
/// whose repository is the item's (compared without letter case, as `ticket_in_repo`), so of two
/// clones of one repository the first takes its tickets. None goes in the sidebar's last group,
/// "Other tickets".
pub fn item_project<'a>(i: &Item, projects: &[(&'a str, Option<&str>)]) -> Option<&'a str> {
    let repo = item_repo(i)?;
    (projects.iter())
        .find(|(_, r)| r.is_some_and(|r| r.eq_ignore_ascii_case(repo)))
        .map(|(id, _)| *id)
}

/// A ticket's run finished and its pull request is open: it waits on you, to review and merge. Open
/// as far as the last check knows (`pr_ended`, `autopilot.sh ended`): one merged since reads as open
/// until the next. A review or a fix round doesn't wait on you: its pull request waits on its author
/// or its reviewers.
pub fn ready_for_you(i: &Item) -> bool {
    !i.is_review()
        && i.status == "done"
        && !i.prs().is_empty()
        && i.pr_ended.is_none()
        && !i.rounds_pending
}

/// What a sidebar row asks of you, at its end: an answer, a look at its pull request, or the action
/// that carries a stopped run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    Reply,
    Review,
    Do(Action),
    /// Held until Blockodile is installed (or its build is older than the engine): the window
    /// installs it (#196).
    Install,
}

impl Needs {
    pub fn label(self) -> &'static str {
        match self {
            Needs::Reply => "Reply",
            Needs::Review => "Review",
            Needs::Do(a) => a.label(),
            Needs::Install => "Install",
        }
    }
}

/// A sidebar row's first line, then its title: under its project `#17` (a Jira or Linear ticket's
/// whole key), or `Review #61` / `Fix #61` for a pull request's; in "Other tickets" its whole label
/// (`acme/web#17`, `BLK-142`, `web #61`).
pub fn row_name(i: &Item, in_project: bool) -> String {
    let what = match (in_project, i.kind.as_str(), i.number) {
        (true, "review", Some(n)) => format!("Review #{n}"),
        (true, "fix", Some(n)) => format!("Fix #{n}"),
        (true, "mention", Some(n)) => format!("Mention #{n}"),
        (true, _, _) => ticket_short(&i.label()),
        (false, _, _) => i.label(),
    };
    let title = i.title.as_deref().unwrap_or_default();
    format!("{what} {title}").trim_end().to_string()
}

/// What a row's chip asks: a reply from a blocked run, a review of a finished ticket's open pull
/// request, and from a run that failed or is behind main the action its page offers first
/// (`needs_you_actions`: Continue while there is a session to carry on, else Retry). A flagged
/// ticket gets none: Approve comes after reading what was flagged, on its page.
pub fn row_needs(i: &Item) -> Option<Needs> {
    match i.status.as_str() {
        "blocked" => Some(Needs::Reply),
        "failed" | "behind" => needs_you_actions(i).first().map(|a| Needs::Do(*a)),
        "queued" if i.wait.as_deref().is_some_and(crate::install::fixes) => Some(Needs::Install),
        _ => ready_for_you(i).then_some(Needs::Review),
    }
}

/// The mark of a sidebar row: the item's own, but a finished ticket whose pull request is open says so.
pub fn row_mark(i: &Item) -> Mark {
    match ready_for_you(i) {
        true => Mark::Review,
        false => i.mark(),
    }
}

/// A sidebar row's second line: what its ticket, review or fix round is doing, in words, claiming
/// no more than the item's record says. Why a run stopped is short here: its page says it in full
/// once its log is read (`why_stopped`), and a run that left no reason says to look there.
pub fn row_says(i: &Item, now: i64) -> String {
    let note = i.note.as_deref().unwrap_or_default();
    match i.status.as_str() {
        "running" => run_line(i, now),
        "handoff" => note.into(),
        "blocked" => "Waiting for your answer".into(),
        "behind" => "Main moved: waits for your go".into(),
        "flagged" => "Flagged: read it before it runs".into(),
        "failed" if note == "worker died" => "Stopped: its process ended".into(),
        "failed" if note.starts_with("no result marker") => "Stopped: open it to see why".into(),
        "failed" => match i.summary() {
            Some(why) => format!("Stopped: {why}"),
            None => "Stopped: open it to see why".into(),
        },
        "paused" => "Paused".into(),
        "queued" => engine_wait(i).unwrap_or_else(|| "Queued".into()),
        "done" => match (i.pr_ended.as_deref(), i.prs().first()) {
            (Some(ended), _) => format!("PR {ended}"),
            // Of a ticket's several PRs, which one's round is pending isn't kept here.
            (None, Some(_)) if !i.is_review() && i.rounds_pending && i.prs().len() > 1 => {
                "A PR is under review".into()
            }
            (None, Some(pr)) if !i.is_review() && i.rounds_pending => {
                format!("{} is under review", pr_label(pr))
            }
            (None, Some(pr)) if !i.is_review() => format!("{} is ready for you", pr_label(pr)),
            (None, _) if i.kind == "review" => "Reviewed".into(),
            (None, _) if i.kind == "fix" => "Fixes pushed".into(),
            (None, _) if i.kind == "mention" => "Answered".into(),
            (None, _) => "Done".into(),
        },
        "cancelled" => "Cancelled".into(),
        "skipped" if i.ticket_closed => "Skipped: its ticket is closed".into(),
        "skipped" => "Skipped".into(),
        other => other.to_string(),
    }
}

/// A ticket's text for its Spec panel: its task items (`- [ ]`, `- [x]`; `*`, `+` and `1.` too, at
/// any indent) as checks, each ticked or not, and the rest as its text. `text` is what
/// `autopilot.sh ticket-text` prints: `# title`, the body, then each comment under `--- comment by
/// …`. The title line goes (the panel has it), and only the body's task items are checks: not a
/// comment's (anyone can write one, and the run posts its own), nor one quoted in a code fence.
pub fn spec_checks(text: &str) -> (String, Checks) {
    let (mut rest, mut checks) = (Vec::new(), Vec::new());
    let (mut fenced, mut comments) = (false, false);
    for (n, line) in text.lines().enumerate() {
        if n == 0 && line.starts_with("# ") {
            continue;
        }
        comments |= line.starts_with("--- comment by ");
        let fence = line.trim_start().starts_with("```");
        let check = (!fenced && !comments && !fence)
            .then(|| task_item(line))
            .flatten();
        fenced ^= fence;
        match check {
            Some(check) => checks.push(check),
            None => rest.push(line),
        }
    }
    (rest.join("\n").trim().to_string(), checks)
}

/// A markdown task item as (ticked, its words), by GitHub's rule: a bullet or a number, a space,
/// the box, a space, then words. A box with nothing after it stays text.
fn task_item(line: &str) -> Option<(bool, String)> {
    let line = line.trim_start();
    let numbered = || {
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
        (rest.len() < line.len())
            .then(|| rest.strip_prefix(['.', ')']))
            .flatten()
    };
    let item = line.strip_prefix(['-', '*', '+']).or_else(numbered)?;
    let boxed = item.strip_prefix(char::is_whitespace)?.trim_start();
    let (ticked, words) = match boxed.strip_prefix("[ ]") {
        Some(words) => (false, words),
        None => (
            true,
            boxed
                .strip_prefix("[x]")
                .or_else(|| boxed.strip_prefix("[X]"))?,
        ),
    };
    let words = words.strip_prefix(char::is_whitespace)?.trim();
    (!words.is_empty()).then(|| (ticked, words.to_string()))
}

/// A ticket's task items: each ticked or not, and its words.
pub type Checks = Vec<(bool, String)>;

/// A ticket's text as its Spec panel holds it (`ticket_spec.rs`).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SpecRead {
    /// The last read that worked: its text and checks (`spec_checks`, taken apart once), and when.
    pub spec: Option<(String, Checks, i64)>,
    /// Why the last read failed; none after one that worked. What was read before stays.
    pub failed: Option<String>,
    pub reading: bool,
    /// The ticket's status when its text was last asked for (`spec_due`).
    pub status: String,
}

impl SpecRead {
    /// A read landed at `now`.
    pub fn landed(&mut self, read: Result<String, String>, now: i64) {
        self.reading = false;
        match read {
            Ok(text) => {
                let (text, checks) = spec_checks(&text);
                (self.spec, self.failed) = (Some((text, checks, now)), None);
            }
            Err(why) => self.failed = Some(why),
        }
    }
}

/// Whether to read a ticket's text now: only with its panel `open` (each read asks the tracker),
/// never while Autopilot's files wait for an approval (autopilot.sh would refuse, and switch itself
/// off), one read at a time. Then once, again when the ticket's `status` changes (a run that
/// stopped may have ticked its boxes), and when asked (`force`: Read again, a failed one too). So
/// the 2 s poll never asks twice for the same thing.
pub fn spec_due(
    open: bool,
    approval: bool,
    read: Option<&SpecRead>,
    status: &str,
    force: bool,
) -> bool {
    open && !approval
        && match read {
            None => true,
            Some(r) => !r.reading && (force || r.status != status),
        }
}

/// Whether the Specs panel opens by itself now: beside the first `ticket` picked where the panel
/// can be seen, once (`offered`), and never over one that is `open` (it would close it).
pub fn offers_spec(ticket: bool, offered: &mut bool, open: bool) -> bool {
    ticket && !std::mem::replace(offered, true) && !open
}

/// A ticket's pull request chip: what it says, how it reads, and the link a click opens. Its first
/// pull request's, with how many more its run named. `prs` is what the run's last line named: a
/// run that named none may still have opened one, so it says "reported", not "opened".
pub fn pr_chip(i: &Item) -> (String, Tone, Option<&str>) {
    let Some(first) = i.prs().first() else {
        let says = match i.status.as_str() {
            "done" => "None reported",
            _ => "Not opened yet",
        };
        return (says.into(), Tone::Over, None);
    };
    let label = match i.prs().len() {
        1 => pr_label(first),
        n => format!("{} +{}", pr_label(first), n - 1),
    };
    let (says, tone) = match i.pr_ended.as_deref() {
        // Merged or closed: nothing waits on anyone, as its step line says it.
        Some(ended) => (format!("{label} {ended}"), Tone::Over),
        // Open as far as the last check knows, which looks only at finished runs' (`autopilot.sh ended`).
        None if i.status == "done" => (label, Tone::Yours),
        None => (label, Tone::Going),
    };
    (says, tone, Some(first))
}

/// The steps a ticket goes through, as its step line names them.
pub const STEPS: [&str; 5] = ["Spec", "Work", "Pull request", "Review", "Merged"];

/// How the step a ticket is on reads: going by itself, waiting on you, yours to do, or over (it
/// left the road: nothing waits on anyone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Going,
    Waits,
    Yours,
    Over,
}

/// One of a ticket's `STEPS` on its step line: behind it, the one it is on (in words), or ahead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Done(&'static str),
    Now(String, Tone),
    Todo(&'static str),
}

/// Where a ticket stands between its spec and its merge: the steps behind it, the one it is on with
/// what is going on there, and the ones ahead. A merged one has every step behind it, however its
/// run ended. A run that stopped after naming its pull request has that step ticked too, ahead of
/// the work it is still on. A review or a fix round has no such line: its pull request is someone
/// else's road.
pub fn steps(i: &Item, now: i64) -> Vec<Step> {
    // Whether a run of it ever started: before, it is still at its spec.
    let ran = usize::from(i.session.is_some());
    let (at, says, tone) = match (i.status.as_str(), i.pr_ended.as_deref()) {
        // Continue on a ticket whose pull request you merged yourself marks it skipped.
        (_, Some("merged")) => (STEPS.len(), String::new(), Tone::Going),
        // Queued again once it worked (a reply, Continue, a retry after an API error).
        ("queued", _) if ran == 1 => (1, "queued to carry on".into(), Tone::Going),
        ("queued", _) => (0, "queued".into(), Tone::Going),
        ("flagged", _) => (0, "flagged, read it before it runs".into(), Tone::Waits),
        ("running", _) => (1, run_line(i, now), Tone::Going),
        ("handoff", _) => (1, "local handoff · unpublished".into(), Tone::Waits),
        ("blocked", _) => (1, "waiting for your answer".into(), Tone::Waits),
        ("failed", _) => (1, "stopped".into(), Tone::Waits),
        ("behind", _) => (1, "main moved, waits for your go".into(), Tone::Waits),
        ("paused", _) => (ran, "paused".into(), Tone::Waits),
        ("done", Some(_)) => (2, "closed".into(), Tone::Over),
        ("done", None) if i.prs().is_empty() => (2, "none reported".into(), Tone::Over),
        ("done", None) => (3, "your turn".into(), Tone::Yours),
        // Skipped or cancelled, it left the road where it was; a status the window doesn't know
        // is said as it is.
        (other, _) => (ran, other.to_string(), Tone::Over),
    };
    let has_pr = !i.prs().is_empty();
    let step = |(n, name): (usize, &&'static str)| match n.cmp(&at) {
        std::cmp::Ordering::Less => Step::Done(name),
        std::cmp::Ordering::Equal => Step::Now(format!("{name}: {says}"), tone),
        std::cmp::Ordering::Greater if n == 2 && has_pr => Step::Done(name),
        std::cmp::Ordering::Greater => Step::Todo(name),
    };
    STEPS.iter().enumerate().map(step).collect()
}

pub fn needs_you(items: &[Item]) -> Vec<&Item> {
    items
        .iter()
        .filter(|i| NEEDS_YOU.contains(&i.status.as_str()))
        .collect()
}

/// The Queue page's groups (#150), in the order it lists them: what waits on you first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Answer,
    Review,
    Stopped,
    Running,
    Next,
    Done,
}

/// The Queue page's group for an item: exactly one, whatever its status. A finished ticket whose
/// pull request is open is yours to review (`ready_for_you`), not done. What failed, fell behind
/// main or was flagged is Stopped, and so is a status the window doesn't know: there it is seen.
pub fn queue_group(i: &Item) -> Group {
    match i.status.as_str() {
        "blocked" => Group::Answer,
        "running" => Group::Running,
        "queued" | "paused" => Group::Next,
        _ if ready_for_you(i) => Group::Review,
        s if FINISHED.contains(&s) => Group::Done,
        _ => Group::Stopped,
    }
}

/// Whether an item waits on you: an answer, a review, or a run that stopped.
pub fn waits(i: &Item) -> bool {
    matches!(
        queue_group(i),
        Group::Answer | Group::Review | Group::Stopped
    )
}

/// What a ticket's record said when it was taken off the list: its status, when it was queued
/// (a review's or a fix round's record is made anew under the same id for each round) and its
/// last run's times, so a new run, a new round or a new status reads as news (`hidden`).
pub fn hide_stamp(i: &Item) -> String {
    let at = [&i.queued, &i.started, &i.finished].map(|t| t.as_deref().unwrap_or_default());
    format!("{} {}", i.status, at.join(" "))
}

/// Whether a run of it is going or about to: queued (Autopilot starts it by itself), running, or
/// a session you took over. Such a ticket is never off the list: its run would go on unseen.
fn going(i: &Item) -> bool {
    i.status == "queued" || i.shows_tab()
}

/// Whether a ticket taken off the list (`off`: its id, with its `hide_stamp` then) stays off it.
/// It comes back when it has news: a run of it is going or about to (`going`), or it waits on you
/// and its record moved since. So a stopped ticket you removed stays gone, and shows again when
/// it is retried, or a later run of it stops or asks.
pub fn hidden(i: &Item, off: &BTreeMap<String, String>) -> bool {
    (off.get(&i.id)).is_some_and(|then| !going(i) && (*then == hide_stamp(i) || !waits(i)))
}

/// The tickets taken off the list that have news in this read (`hidden` no longer holds): back on
/// it for good, so they don't go again once the news is old. One the read doesn't list is kept.
pub fn back(items: &[Item], off: &BTreeMap<String, String>) -> Vec<String> {
    (items.iter())
        .filter(|i| off.contains_key(&i.id) && !hidden(i, off))
        .map(|i| i.id.clone())
        .collect()
}

/// What a row of a ticket's menu does (the Board's picked card, the sidebar's selected ticket).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardRow {
    Start,
    Details,
    Open,
    Copy,
    /// To the column of this name.
    Move(String),
}

/// A board card's rows, as ⌘K and its right-click menu name them: Start while it can start (in To
/// do, and Autopilot not on it: `held`), its details, its link in the browser and on the
/// clipboard, and each column it can be moved to (`moves`).
pub fn card_rows(t: &BoardTicket, held: bool, lanes: &[Lane]) -> Vec<(String, CardRow)> {
    let key = ticket_short(&t.key);
    let mut rows = Vec::new();
    if t.ready && !held {
        rows.push((format!("Start · {key}"), CardRow::Start));
    }
    rows.push((format!("Open details · {key}"), CardRow::Details));
    if t.url.starts_with("https://") {
        rows.push((format!("Open ticket · {key}"), CardRow::Open));
        rows.push((format!("Copy link · {key}"), CardRow::Copy));
    }
    let column = |(label, column)| (label, CardRow::Move(column));
    rows.extend(moves(&t.key, lanes).into_iter().map(column));
    rows
}

/// Move to <column>, as (its row's name, the column's), for each column the card of ticket `key`
/// isn't in and a drop can name (one that holds several of the tracker's statuses has no one
/// name to move to); none for a ticket the board doesn't show. Pass no columns for a ticket a run
/// is going on: Blockodile moves its card itself, and a move would be refused.
pub fn moves(key: &str, lanes: &[Lane]) -> Vec<(String, String)> {
    let on = |l: &Lane| l.tickets.iter().any(|t| t.key == key);
    if !lanes.iter().any(on) {
        return Vec::new();
    }
    (lanes.iter())
        .filter(|l| !on(l) && !l.status.is_empty())
        .map(|l| {
            let label = format!("Move to {} · {}", l.name, ticket_short(key));
            (label, l.name.clone())
        })
        .collect()
}

/// Remove project's row for a project Herdr has: its name, and what closes with it, its sessions
/// and the shells of their blocks (a dev server left running there goes too).
pub fn remove_project_says(label: &str, sessions: usize, shells: usize) -> String {
    let count = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("its {one}")),
        n => Some(format!("its {n} {many}")),
    };
    let closes: Vec<String> = [
        count(sessions, "session", "sessions"),
        count(shells, "shell", "shells"),
    ]
    .into_iter()
    .flatten()
    .collect();
    match closes.is_empty() {
        true => format!("Remove project: {label}"),
        false => format!("Remove project: {label} (closes {})", closes.join(" and ")),
    }
}

/// ⌘K's rows, each command once: the first of each stays. A pick is told apart by its command,
/// and the Board's picked card and the selected ticket can be the same ticket.
pub fn once<T, C: PartialEq>(rows: Vec<T>, command: impl Fn(&T) -> &C) -> Vec<T> {
    let mut kept: Vec<T> = Vec::new();
    for row in rows {
        if !kept.iter().any(|k| command(k) == command(&row)) {
            kept.push(row);
        }
    }
    kept
}

/// Why a ticket can't be taken off the list now, if it can't: its run would go on, or start,
/// unseen.
pub fn hide_refused(i: &Item) -> Option<&'static str> {
    match i.status.as_str() {
        "queued" => Some("It's up next: skip it first, or remove it once it stops"),
        _ if i.status == "running" => Some("It's running: stop it first, then remove it"),
        _ if i.shows_tab() => Some("You took its session over: finish there, then remove it"),
        _ => None,
    }
}

/// A Queue row's line: why the item is in its group. A blocked run's question as it asked it, why
/// a queued one waits (`held`), a finished one's time, cost and what it said it did; else the
/// sidebar row's (`row_says`). A review also names whose pull request it is.
pub fn queue_says(i: &Item, s: &Snapshot, now: i64) -> String {
    let done = queue_group(i) == Group::Done;
    let says = match i.status.as_str() {
        "blocked" => question(i).map_or_else(|| row_says(i, now), String::from),
        // What was flagged, in the screen's own words.
        "flagged" => i.summary().unwrap_or_else(|| row_says(i, now)),
        "queued" => held(i, s).unwrap_or_else(|| row_says(i, now)),
        _ if done => {
            let at = (i.finished.as_deref()).and_then(|f| when(f, local(now).0));
            // A run with no result line is recorded at 0: not a cost. What a skipped or cancelled
            // one last said was of a run that didn't finish: its status says more.
            let what =
                (i.summary().filter(|_| i.status == "done")).unwrap_or_else(|| row_says(i, now));
            (at.map(|w| w.0).into_iter())
                .chain(i.cost.filter(|c| *c > 0.).map(|c| format!("${c:.2}")))
                .chain([what])
                .collect::<Vec<_>>()
                .join(" · ")
        }
        _ => row_says(i, now),
    };
    match &i.author {
        Some(a) if i.kind == "review" && !done => format!("{says} · PR by {a}"),
        _ => says,
    }
}

/// A Now card's buttons, as #31's mock-up has them: the one that opens it, named for why you
/// would (Reply, Review, or Read it for a flagged one), and of its actions (`item_actions`) what
/// carries it on and Skip, or a run's Pause. Take over stays on its page and in ⌘K, and so does
/// Retry unless it is the only way on. Approve is on a flagged card, beside why it was flagged:
/// the engine then asks again, in a dialog that shows what was flagged (`confirm_approval`).
pub fn queue_buttons(i: &Item) -> (Option<&'static str>, Vec<Action>) {
    let open = match row_needs(i) {
        Some(needs @ (Needs::Reply | Needs::Review)) => Some(needs.label()),
        _ if i.status == "flagged" => Some("Read it"),
        _ => None,
    };
    let mut actions = item_actions(i);
    let on = [
        Action::Approve,
        Action::Continue,
        Action::Run,
        Action::Unpause,
    ];
    let way = open.is_some() || actions.iter().any(|a| on.contains(a));
    actions.retain(|a| match a {
        Action::TakeOver => false,
        Action::Retry => !way,
        _ => true,
    });
    (open, actions)
}

/// How many wait on you: questions (blocked runs, and the `asking` sessions whose agent asks in its
/// terminal), finished tickets whose pull request is open, and stopped runs. The Queue's first
/// three groups.
pub fn waiting<'a>(items: impl Iterator<Item = &'a Item>, asking: usize) -> [usize; 3] {
    let mut n = [asking, 0, 0];
    for i in items {
        match queue_group(i) {
            Group::Answer => n[0] += 1,
            Group::Review => n[1] += 1,
            Group::Stopped => n[2] += 1,
            _ => {}
        }
    }
    n
}

/// What the sidebar's Queue row and the footer say when no item waits on you: only of a state that
/// was read (`error`: the last read failed), and not while Autopilot's files wait for approval or
/// the engine holds every run ("Runs wait").
pub fn nothing_waits(s: Option<&Snapshot>, error: bool) -> &'static str {
    match s {
        None if error => "Status unknown",
        None => "Loading…",
        Some(s) if s.guards.waiting() => "Needs your approval",
        Some(s) if runs_wait(s).is_some() => "Runs wait",
        Some(_) => "Nothing needs you",
    }
}

/// The footer's left: what waits on you, and while it is so, that nothing starts by itself (the
/// title bar's "Autopilot · Stopped" until #150). With whether it calls for you (amber).
pub fn footer_says(s: Option<&Snapshot>, error: bool, waiting: [usize; 3]) -> (String, bool) {
    let held = s.and_then(runs_wait);
    let says = waits_on_you(waiting);
    let loud = held.is_some() || says.is_some() || s.is_some_and(|s| s.guards.waiting());
    let says = match (held, says) {
        (Some(held), Some(says)) => format!("{held} · {says}"),
        // "Needs your approval" stays beside it; "Runs wait" would only say it twice.
        (Some(held), None) if !s.is_some_and(|s| s.guards.waiting()) => held,
        (Some(held), None) => format!("{held} · {}", nothing_waits(s, error)),
        (None, says) => says.unwrap_or_else(|| nothing_waits(s, error).into()),
    };
    match s.is_some_and(|s| s.paused) {
        true => (format!("{says} · starting by itself is off"), loud),
        false => (says, loud),
    }
}

/// What waits on you, as the footer and the sidebar's Queue row say it: "1 question, 4 pull
/// requests to review, 2 stopped", leaving out what there is none of. None when nothing waits.
pub fn waits_on_you([questions, reviews, stopped]: [usize; 3]) -> Option<String> {
    let some = |n: usize, one: &str, many: &str| {
        (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
    };
    let parts: Vec<String> = [
        some(questions, "question", "questions"),
        some(reviews, "pull request to review", "pull requests to review"),
        some(stopped, "stopped", "stopped"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The ticket Autopilot holds for a board ticket's key: by its key, since its id is the key made safe
/// for a file name (`acme/web#4` is `acme-web-4`).
pub fn holding<'a>(items: &'a [Item], key: &str) -> Option<&'a Item> {
    items.iter().find(|i| i.key.as_deref() == Some(key))
}

/// The ticket a start is followed to, by its key: ▶ on a board card (`Run` with the card's link, as
/// the board read it) while a project's page shows (`page`). From a session's Board tab nothing is
/// followed (you may be starting several), nor is the Queue's Start now, which runs an item by its
/// id.
pub fn started(
    action: Action,
    page: bool,
    id: Option<&str>,
    board: &[BoardTicket],
) -> Option<String> {
    let url = id.filter(|_| page && action == Action::Run)?;
    Some(board.iter().find(|t| t.url == url)?.key.clone())
}

/// The board's tickets ▶ can start that Autopilot has no record of: the panel's Tickets tab lists
/// them under its own. One it finished or you skipped stays out: a GitHub issue with no card stays
/// open after its run until its PR closes it, and ▶ would run it again. The window's Board tab still
/// shows those.
pub fn board_waiting<'a>(tickets: &'a [BoardTicket], items: &[Item]) -> Vec<&'a BoardTicket> {
    tickets
        .iter()
        .filter(|t| t.ready && holding(items, &t.key).is_none())
        .collect()
}

/// A column of the window's Board tab.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lane {
    pub name: String,
    /// What a card dropped here is moved to: the tracker's own name for it, once a ticket showed it.
    /// Empty when the column holds several and a drop can't know which.
    pub status: String,
    pub tickets: Vec<BoardTicket>,
    pub ready: bool,
    pub done: bool,
}

/// A Jira project's or Linear team's key, as autopilot.sh's settings_shell takes it: ABC in ABC-12.
pub fn tracker_key(k: &str) -> bool {
    let mut c = k.chars();
    c.next().is_some_and(|f| f.is_ascii_uppercase())
        && k.len() <= 20
        && c.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// What `autopilot.sh check` read: how many tickets can start, how many of them are yours.
pub fn checked(out: &str) -> Result<(u64, u64), String> {
    let v: serde_json::Value = serde_json::from_str(out.trim())
        .map_err(|_| format!("autopilot.sh check said {}", out.trim()))?;
    match (v["todo"].as_u64(), v["mine"].as_u64()) {
        (Some(todo), Some(mine)) => Ok((todo, mine)),
        _ => Err(format!("autopilot.sh check said {v}")),
    }
}

/// A Jira project's or Linear team's key from what's typed or pasted: the key (ABC), a ticket's
/// (ABC-12), or a link to its board or one of its tickets (…/projects/ABC/boards/7,
/// …/browse/ABC-12, linear.app/…/team/ENG/…, …/issue/ENG-123/…).
pub fn key_in(text: &str) -> Option<String> {
    let t = text.trim();
    let ticket = |w: &str| {
        let (k, n) = w.rsplit_once('-')?;
        (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| k.to_string())
    };
    let k = match t.split_once("://") {
        None => ticket(t).unwrap_or_else(|| t.to_string()),
        // A link: the segment after projects/team in its path, else its projectKey, else the
        // ticket after browse/issue or in selectedIssue. Never its host or workspace.
        Some((_, rest)) => {
            let rest = rest.split('#').next().unwrap_or_default();
            let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
            let path: Vec<&str> = path.split('/').collect();
            let after = |names: &[&str]| {
                (path.windows(2))
                    .find(|w| names.contains(&w[0]) && !w[1].is_empty())
                    .map(|w| w[1])
            };
            let param = |name: &str| {
                (query.split('&')).find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
            };
            (after(&["projects", "team"]).or_else(|| param("projectKey")))
                .map(String::from)
                .or_else(|| after(&["browse", "issue"]).and_then(ticket))
                .or_else(|| param("selectedIssue").and_then(ticket))?
        }
    };
    let k = k.to_ascii_uppercase();
    tracker_key(&k).then_some(k)
}

/// One entry of TRACKER_BY_REPO as settings_shell takes it: owner/repo=github, off, jira:KEY or
/// linear:KEY.
pub fn tracker_pair(p: &str) -> bool {
    let name = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    let Some((repo, t)) = p.split_once('=') else {
        return false;
    };
    let repo_ok = repo
        .split_once('/')
        .is_some_and(|(o, n)| name(o) && name(n));
    let t_ok = match t.split_once(':') {
        Some(("jira" | "linear", k)) => tracker_key(k),
        Some(_) => false,
        None => matches!(t, "github" | "off"),
    };
    repo_ok && t_ok
}

/// A project's own tracker in TRACKER_BY_REPO (`trackers`): github, off, jira:ABC or linear:ENG.
pub fn own_tracker<'a>(trackers: &'a str, repo: &str) -> Option<&'a str> {
    (trackers.split_whitespace())
        .filter_map(|p| p.split_once('='))
        .find(|(r, _)| r.eq_ignore_ascii_case(repo))
        .map(|(_, t)| t)
}

/// Where a project's tickets come from: its own tracker, else the Mac's (TICKETS).
pub fn project_tracker<'a>(tracker: &'a str, trackers: &'a str, repo: &str) -> &'a str {
    own_tracker(trackers, repo).unwrap_or(tracker)
}

/// Whether a ticket belongs to the Board's project's repository: the project whose own Jira project
/// or Linear team it is in (the ticket's `repo`, as the engine tags it), else its GitHub key's
/// (owner/repo#123, GitHub's letter case against
/// the remote's). The Mac's Jira or Linear tickets belong to none: they show in every project
/// without a tracker of its own in `trackers`.
pub fn ticket_in_repo(t: &BoardTicket, repo: Option<&str>, trackers: &str) -> bool {
    let of = (t.repo.as_deref()).or_else(|| t.key.split_once('#').map(|(of, _)| of));
    match of {
        Some(of) => repo.is_some_and(|r| of.eq_ignore_ascii_case(r)),
        None => repo.is_none_or(|r| own_tracker(trackers, r).is_none()),
    }
}

/// A key without what the board already says: #123, or Jira's and Linear's whole ABC-123.
pub fn ticket_short(key: &str) -> String {
    match key.split_once('#') {
        Some((_, n)) => format!("#{n}"),
        None => key.to_string(),
    }
}

/// How many of the project's tickets aren't finished.
pub fn board_open_count(tickets: &[BoardTicket], repo: Option<&str>, trackers: &str) -> usize {
    (tickets.iter())
        .filter(|t| !t.done && ticket_in_repo(t, repo, trackers))
        .count()
}

/// The project's tickets in columns, in the tracker's order within each: its other statuses (Needs
/// decision), then To do, In Progress, In Review and Done, which always show. What can start is To do
/// and what's finished is Done, whatever the tracker calls them. Only a locally running ticket
/// advances from To do to In Progress. `find` keeps the matches, and the columns stay.
// shortcut: a tracker's other statuses all come first, in the order tickets show them: QA before To
// do. Read each tracker's own column order when a team needs it.
pub fn board_lanes(
    tickets: &[BoardTicket],
    items: &[Item],
    repo: Option<&str>,
    find: &str,
    trackers: &str,
) -> Vec<Lane> {
    let lane = |name: &str, status: &str, ready, done| Lane {
        name: name.into(),
        status: status.into(),
        ready,
        done,
        ..Lane::default()
    };
    let mut lanes = vec![
        lane("To do", "Todo", true, false),
        lane("In Progress", "In Progress", false, false),
        lane("In Review", "In Review", false, false),
        lane("Done", "Done", false, true),
    ];
    // The tracker's statuses behind To do and Done.
    let mut seen: [Vec<String>; 2] = Default::default();
    let mut extra = 0;
    let find = find.trim().to_lowercase();
    for t in tickets.iter().filter(|t| ticket_in_repo(t, repo, trackers)) {
        let on = t.ready
            && !t.done
            && holding(items, &t.key).is_some_and(|i| i.kind == "ticket" && i.status == "running");
        let at = if t.done {
            extra + 3
        } else if on {
            extra + 1
        } else if t.ready {
            extra
        } else if let Some(i) = (lanes.iter()).position(|l| l.name.eq_ignore_ascii_case(&t.status))
        {
            i
        } else {
            lanes.insert(extra, lane(&t.status, &t.status, false, false));
            extra += 1;
            extra - 1
        };
        if !on && (t.ready || t.done) && !seen[usize::from(t.done)].contains(&t.status) {
            seen[usize::from(t.done)].push(t.status.clone());
        }
        let text = format!("{} {} {}", t.key, t.title, t.labels).to_lowercase();
        if find.is_empty() || text.contains(&find) {
            lanes[at].tickets.push(t.clone());
        }
    }
    lanes[extra].status = lane_status(&seen[0], &["Todo", "To Do"], "Todo");
    lanes[extra + 3].status = lane_status(&seen[1], &["Done"], "Done");
    lanes
}

/// What a card dropped on To do or Done is moved to, of the tracker's statuses seen there: the one
/// named for the column; else the only one; with several, nothing, as a drop can't know which.
fn lane_status(seen: &[String], own: &[&str], none: &str) -> String {
    let named = seen
        .iter()
        .find(|s| own.iter().any(|o| s.eq_ignore_ascii_case(o)));
    match (named, seen) {
        (Some(s), _) => s.clone(),
        (None, []) => none.into(),
        (None, [one]) => one.clone(),
        _ => String::new(),
    }
}

/// The key after an arrow key from `picked`, among the columns with cards: nothing picked picks the
/// first; across, the same height or the column's last; it stops at the edges.
pub fn board_step(lanes: &[Lane], picked: Option<&str>, dx: i32, dy: i32) -> Option<String> {
    let cols: Vec<&Vec<BoardTicket>> = (lanes.iter())
        .filter(|l| !l.tickets.is_empty())
        .map(|l| &l.tickets)
        .collect();
    let first = cols.first()?.first()?.key.clone();
    let at = picked.and_then(|p| {
        (cols.iter().enumerate()).find_map(|(x, l)| Some((x, l.iter().position(|t| t.key == p)?)))
    });
    let Some((x, y)) = at else {
        return Some(first);
    };
    let x = (x as i32 + dx).clamp(0, cols.len() as i32 - 1) as usize;
    let last = cols[x].len() as i32 - 1;
    let y = (y as i32 + dy).clamp(0, last) as usize;
    Some(cols[x][y].key.clone())
}

/// What a board nobody set up says (`autopilot.sh board`: "<who>: set <what>…"), as a hint: a board
/// is optional, and Autopilot reads its tickets without one, so it's no failed read.
pub fn board_unset(error: &str) -> Option<&str> {
    let (_, rest) = error.split_once(": ")?;
    rest.starts_with("set ").then_some(rest)
}

/// What the Board tab and the panel's To do say in place of tickets, and whether it's a failure. A
/// failed read is only worth showing while it's still the truth: not with an approval waiting,
/// which has one answer, nor while a new read runs, as one does right after an approval.
pub fn board_says(
    board: &Option<Result<Vec<BoardTicket>, String>>,
    reading: bool,
    approval: bool,
) -> Option<(String, bool)> {
    let read = || Some(("Reading your tickets…".to_string(), false));
    match board {
        None => read(),
        Some(Ok(_)) => None,
        Some(Err(_)) if approval => Some((
            "Approve Autopilot's changes to see your tickets".into(),
            false,
        )),
        Some(Err(_)) if reading => read(),
        Some(Err(e)) => Some(match board_unset(e) {
            Some(hint) => (format!("To list your tickets here, {hint}"), false),
            None => (format!("Couldn't read your tickets: {e}"), true),
        }),
    }
}

/// One read costs about 100 of GitHub's 5,000 GraphQL points an hour, shared with everything else
/// using that account. So nothing polls the board, and a read nobody clicked for waits this long
/// after the last one: at most 30 an hour.
const BOARD_GAP: Duration = Duration::from_secs(120);

/// Whether a read that's wanted can go now.
pub fn board_due(wanted: bool, since_last: Option<Duration>) -> bool {
    wanted && since_last.is_none_or(|since| since >= BOARD_GAP)
}

/// Where a read lands. A failed one leaves tickets on screen, as a rate limit or a dropped connection
/// says nothing about them, and returns what to say instead. No tracker any more does: its tickets go.
pub fn board_landed(
    board: &mut Option<Result<Vec<BoardTicket>, String>>,
    read: Result<Vec<BoardTicket>, String>,
) -> Option<String> {
    match read {
        Err(e) if matches!(board, Some(Ok(_))) && board_unset(&e).is_none() => {
            Some(format!("Couldn't read your tickets: {e}"))
        }
        read => {
            *board = Some(read);
            None
        }
    }
}

/// How long `autopilot.sh board all` may take before it's stopped (about 20 s is usual).
pub const BOARD_LIMIT: Duration = Duration::from_secs(3 * 60);

/// What a read whose answer didn't come at all says (#19): the window gives it up 30 s after the
/// engine's stop (`BOARD_GIVE_UP`), so neither that answer nor the engine's state is known.
pub fn board_given_up() -> String {
    format!(
        "nothing came back in {}, though the engine is stopped at {}, so the read was given up: \
         Refresh to try again",
        in_words(BOARD_GIVE_UP),
        in_words(BOARD_LIMIT)
    )
}

/// A limit in words: "3 minutes", "3½ minutes", "1 second".
pub fn in_words(limit: Duration) -> String {
    let s = limit.as_secs();
    let count = |n: u64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match (s / 60, s % 60) {
        (m, 0) if m > 0 => count(m, "minute"),
        (m, 30) if m > 0 => format!("{m}½ minutes"),
        _ => count(s, "second"),
    }
}

/// When the window gives a read up: 30 s after the engine's own stop, whose words say more.
pub const BOARD_GIVE_UP: Duration = Duration::from_secs(3 * 60 + 30);

/// The Board's reads, each by its number (#19): whichever of its answer and its limit comes first
/// ends it, so a read whose answer never comes can't keep the Board reading, and a late one is
/// dropped. One asked for during a read follows it.
#[derive(Default)]
pub struct BoardReads {
    running: Option<u64>,
    last: u64,
    /// Asked for during the running read: its answer may predate what's asked for now.
    again: bool,
}

/// How a read ended (`BoardReads::ended`).
#[derive(Debug, PartialEq)]
pub enum Ended {
    /// Not the read running: given up already, or answered already.
    Dropped,
    /// Another read follows it: a good answer, which may predate a move, is dropped; a failure lands.
    Again,
    Lands,
}

impl BoardReads {
    pub fn reading(&self) -> bool {
        self.running.is_some()
    }

    /// A read is asked for: its number, or None while one runs, which one more then follows.
    pub fn start(&mut self) -> Option<u64> {
        if self.running.is_some() {
            self.again = true;
            return None;
        }
        self.last += 1;
        self.running = Some(self.last);
        Some(self.last)
    }

    /// Tickets moved: a read under way started before, so its answer would put the card back.
    pub fn again(&mut self) {
        self.again |= self.running.is_some();
    }

    /// Read `id` answered, or reached its limit.
    pub fn ended(&mut self, id: u64) -> Ended {
        if self.running != Some(id) {
            return Ended::Dropped;
        }
        self.running = None;
        match std::mem::take(&mut self.again) {
            true => Ended::Again,
            false => Ended::Lands,
        }
    }
}

/// Where a read that ended lands (`board_landed`), and what the footer says. One another read
/// follows drops a good answer, which may predate a move, but still says a failure, on a first load
/// too: a read that hangs each time, clicked during each, would otherwise never say why.
pub fn board_ended(
    board: &mut Option<Result<Vec<BoardTicket>, String>>,
    read: Result<Vec<BoardTicket>, String>,
    again: bool,
) -> Option<String> {
    if again && read.is_ok() {
        return None;
    }
    let said = (read.as_ref().err())
        .filter(|e| again && board_unset(e).is_none())
        .map(|e| format!("Couldn't read your tickets: {e}"));
    board_landed(board, read).or(said)
}

/// The spinner's frames, a tenth of a second each.
pub const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The Board's Refresh keeps its name while it reads, the spinner turning before it (#19: a grey
/// "Reading…" read as the button gone).
pub fn refresh_label(reading: bool, frame: usize) -> String {
    match reading {
        true => format!("{} Refresh", SPINNER[frame % SPINNER.len()]),
        false => "Refresh".into(),
    }
}

/// The tracker's PRs first, then any additional links reported by the ticket run.
pub fn ticket_prs(ticket: &BoardTicket, run: Option<&Item>) -> Vec<String> {
    let mut prs = ticket.prs.clone();
    for pr in run.map(Item::prs).unwrap_or_default() {
        if !prs.contains(pr) {
            prs.push(pr.clone());
        }
    }
    prs
}

/// What a PR's link is called: `PR #39`, from the number at its end.
pub fn pr_label(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    match !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
        true => format!("PR #{last}"),
        false => "PR".to_string(),
    }
}

/// Puts a ticket on the board as read in (status, ready, done), returning where it was, for a move
/// shown before the tracker has it.
pub fn place_ticket(
    board: &mut Option<Result<Vec<BoardTicket>, String>>,
    key: &str,
    to: (String, bool, bool),
) -> Option<(String, bool, bool)> {
    let Some(Ok(all)) = board else {
        return None;
    };
    let t = all.iter_mut().find(|t| t.key == key)?;
    let was = (std::mem::take(&mut t.status), t.ready, t.done);
    (t.status, t.ready, t.done) = to;
    Some(was)
}

/// Whether a ticket's run started, finished or went: Autopilot moves its ticket then.
pub fn tickets_moved(before: &[Item], now: &[Item]) -> bool {
    runs_moved("ticket", before, now)
}

/// Whether a run of `kind` started, finished or went between two reads.
pub fn runs_moved(kind: &str, before: &[Item], now: &[Item]) -> bool {
    let runs = |items: &[Item]| -> Vec<(String, String)> {
        (items.iter())
            .filter(|i| i.kind == kind)
            .map(|i| (i.id.clone(), i.status.clone()))
            .collect()
    };
    runs(before) != runs(now)
}

/// Up next, in the order Autopilot starts them (queued time, then rank, as `ids_where` sorts); a
/// paused one keeps its place (#31).
pub fn up_next(items: &[Item]) -> Vec<&Item> {
    let mut next: Vec<&Item> = (items.iter())
        .filter(|i| i.status == "queued" || i.status == "paused")
        .collect();
    // As the engine orders them: queued time, rank, then id (a scan's reviews share a second).
    next.sort_by(|a, b| {
        (&a.queued, a.rank.unwrap_or(0), &a.id).cmp(&(&b.queued, b.rank.unwrap_or(0), &b.id))
    });
    next
}

/// How many places (down positive) a queued row dropped on `to` moves in `next` (`up_next`'s
/// order). Paused rows don't count, as they keep theirs: dropped on one, it lands beside it, on the
/// side it came from.
pub fn places_to(next: &[&Item], from: &str, to: &str) -> i64 {
    let queued: Vec<&str> = (next.iter())
        .filter(|i| i.status == "queued")
        .map(|i| i.id.as_str())
        .collect();
    let (Some(a), Some(b)) = (
        queued.iter().position(|i| *i == from),
        next.iter().position(|i| i.id == to),
    ) else {
        return 0;
    };
    let at = queued.iter().position(|i| *i == to).unwrap_or_else(|| {
        let above = next[..b].iter().filter(|i| i.status == "queued").count();
        if above > a { above - 1 } else { above }
    });
    at as i64 - a as i64
}

/// The Queue panel's line (#31's mock-up), top to bottom: Earlier (what ran, oldest first: over,
/// stopped, or a PR for your review), Now (what runs, then what's held on you: a question, a
/// flagged ticket, main moved, or a status the window doesn't know) and Up next (`up_next`).
pub fn timeline(items: &[Item]) -> [Vec<&Item>; 3] {
    let now = |i: &Item| match queue_group(i) {
        Group::Running | Group::Answer => true,
        Group::Stopped => i.status != "failed",
        _ => false,
    };
    let mut earlier: Vec<&Item> = (items.iter())
        .filter(|i| !now(i) && queue_group(i) != Group::Next)
        .collect();
    earlier.sort_by(|a, b| a.finished.cmp(&b.finished));
    let mut held: Vec<&Item> = items.iter().filter(|i| now(i)).collect();
    held.sort_by_key(|i| i.status != "running");
    [earlier, held, up_next(items)]
}

/// Earlier's rows: the newest `shown` that are over, and every one that waits on you (a stopped
/// run, a PR for your review) however old, so none is folded away; and how many are folded.
pub fn earlier_shown<'a>(earlier: &[&'a Item], shown: usize) -> (Vec<&'a Item>, usize) {
    let folded = (earlier.iter().filter(|i| !waits(i)).count()).saturating_sub(shown);
    let mut fold = folded;
    let rows = (earlier.iter().copied())
        .filter(|i| match fold > 0 && !waits(i) {
            true => {
                fold -= 1;
                false
            }
            false => true,
        })
        .collect();
    (rows, folded)
}

/// What came of an Earlier row, which colors its mark and its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    Over,
    Stopped,
    Yours,
}

/// An Earlier row's result, as the mock-up says it: "merged as PR #49", "PR #55 waits for your
/// review", "stopped: its tests failed twice", or what the run said it did.
pub fn earlier_says(i: &Item) -> (String, Came) {
    let pr = i.prs().first().map(|p| pr_label(p));
    let (says, came) = match (i.status.as_str(), i.pr_ended.as_deref(), pr) {
        ("failed", ..) => (row_says(i, 0), Came::Stopped),
        ("done", Some("merged"), Some(pr)) if !i.is_review() => {
            (format!("merged as {pr}"), Came::Over)
        }
        ("done", Some(ended), Some(pr)) => (format!("{pr} {ended}"), Came::Over),
        (_, _, Some(pr)) if ready_for_you(i) => {
            (format!("{pr} waits for your review"), Came::Yours)
        }
        ("done", ..) => (i.summary().unwrap_or_else(|| row_says(i, 0)), Came::Over),
        _ => (row_says(i, 0), Came::Over),
    };
    // "Stopped: …" reads as "stopped: …" after the key; "PR #49" keeps its capitals.
    let mut c = says.chars();
    match (c.next(), c.clone().next()) {
        (Some(a), Some(b)) if a.is_uppercase() && b.is_lowercase() => {
            (a.to_lowercase().chain(c).collect(), came)
        }
        _ => (says, came),
    }
}

/// An item's key as a Queue row's small line says it: "storefront #41" for `acme/storefront#41`.
pub fn short_key(i: &Item) -> String {
    let key = i.label();
    match key.split_once('#') {
        Some((repo, n)) if repo.contains('/') => {
            format!("{} #{n}", repo.rsplit('/').next().unwrap_or(repo))
        }
        _ => key,
    }
}

/// A run's minutes against its limit ("12 of 30 min") and how much of it is used, none without a
/// limit; None before it started.
pub fn run_time(i: &Item, now: i64) -> Option<(String, Option<f32>)> {
    let m = (now - epoch(i.started.as_deref()?)?).max(0) / 60;
    Some(match i.limit.filter(|l| *l > 0) {
        Some(l) => (
            format!("{m} of {l} min"),
            Some((m as f32 / l as f32).min(1.)),
        ),
        None => (format!("{m} min"), None),
    })
}

/// When a row's run finished or started, in the line's gutter: `14:02` today, else its date.
pub fn gut_time(iso: &str, today: (i32, i32, i32)) -> String {
    match when(iso, today) {
        Some((at, true)) => at,
        Some((at, false)) => at
            .rsplit_once(' ')
            .map_or(at.clone(), |(day, _)| day.to_string()),
        None => String::new(),
    }
}

/// Newest first; ISO 8601 UTC times sort as text, and an item without a finish time goes last.
pub fn done(items: &[Item]) -> Vec<&Item> {
    let mut done: Vec<&Item> = items
        .iter()
        .filter(|i| FINISHED.contains(&i.status.as_str()))
        .collect();
    done.sort_by(|a, b| b.finished.cmp(&a.finished));
    done
}

/// One of my open PRs (`autopilot.sh json`'s `mine`): the menu bar app's `MyPR`, listed under the
/// Reviews tab's My open PRs.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MyPr {
    pub repo: String,
    pub number: u64,
    pub url: String,
    pub title: String,
    pub is_draft: bool,
    /// GitHub's review decision: `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED`, or empty.
    pub decision: String,
    /// The head commit's check rollup: `SUCCESS`, `FAILURE`, `PENDING`…, or empty.
    pub ci: String,
    pub mergeable: String,
    /// Who is asked to review and hasn't yet.
    pub requested: Vec<String>,
    /// Each reviewer's latest review.
    pub reviewers: Vec<Reviewer>,
    /// How many comment reviews others left.
    pub commented: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Reviewer {
    pub login: String,
    pub state: String,
}

/// Where a PR of mine stands, in the order My open PRs lists them (the menu bar app's
/// `decisionPill` and `stateRank`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrState {
    Approved,
    Conflicts,
    ChangesRequested,
    Commented,
    Waiting,
    NoReview,
    Draft,
}

impl PrState {
    pub fn label(self) -> &'static str {
        match self {
            PrState::Approved => "Approved",
            PrState::Conflicts => "Merge conflicts",
            PrState::ChangesRequested => "Changes requested",
            PrState::Commented => "Commented",
            PrState::Waiting => "Waiting for review",
            PrState::NoReview => "No review yet",
            PrState::Draft => "Draft",
        }
    }
}

/// "Approved" only when it could merge as it stands: approved, no conflicts, and no reviewer whose
/// latest review is a comment or a change request (a re-review after approving counts).
pub fn pr_state(pr: &MyPr) -> PrState {
    let has = |s: &str| pr.reviewers.iter().any(|r| r.state == s);
    if pr.is_draft {
        return PrState::Draft;
    }
    if pr.mergeable == "CONFLICTING" {
        return PrState::Conflicts;
    }
    if pr.decision == "CHANGES_REQUESTED" || has("CHANGES_REQUESTED") {
        return PrState::ChangesRequested;
    }
    let approved =
        pr.decision == "APPROVED" || (pr.decision != "REVIEW_REQUIRED" && has("APPROVED"));
    if approved && !has("COMMENTED") {
        PrState::Approved
    } else if has("COMMENTED") || pr.commented > 0 {
        PrState::Commented
    } else if pr.decision == "REVIEW_REQUIRED" {
        PrState::Waiting
    } else {
        PrState::NoReview
    }
}

/// My open PRs by repo: repos in the order of their most recently updated PR (`mine` comes newest
/// first), each repo's PRs by `PrState`, newest first within one.
pub fn repo_groups(mine: &[MyPr]) -> Vec<(&str, Vec<&MyPr>)> {
    let mut groups: Vec<(&str, Vec<&MyPr>)> = Vec::new();
    for pr in mine {
        match groups.iter_mut().find(|(repo, _)| *repo == pr.repo) {
            Some((_, prs)) => prs.push(pr),
            None => groups.push((&pr.repo, vec![pr])),
        }
    }
    for (_, prs) in &mut groups {
        prs.sort_by_key(|p| pr_state(p)); // stable: newest first within a state
    }
    groups
}

/// The fix round on one of my PRs that isn't over, if any: running, queued, paused, or waiting for
/// you (held or blocked). autopilot.sh starts no other while it lasts (#117).
pub fn fix_for<'a>(items: &'a [Item], pr: &MyPr) -> Option<&'a Item> {
    items.iter().find(|i| {
        i.kind == "fix"
            && i.repo.as_deref() == Some(pr.repo.as_str())
            && i.number == Some(pr.number)
            && matches!(
                i.status.as_str(),
                "running" | "queued" | "paused" | "flagged" | "blocked"
            )
    })
}

/// What a PR's checks say when it matters: failing, or still running.
pub fn ci_note(pr: &MyPr) -> Option<&'static str> {
    match pr.ci.as_str() {
        "FAILURE" | "ERROR" => Some("CI failing"),
        "PENDING" | "EXPECTED" => Some("CI running"),
        _ => None,
    }
}

/// How many reviewers approved, asked for changes and commented (their latest review each), and
/// how many are asked and haven't reviewed yet: the panel's counts beside a PR of mine.
pub fn reviewer_counts(pr: &MyPr) -> [usize; 4] {
    let with = |s: &str| pr.reviewers.iter().filter(|r| r.state == s).count();
    let approved = with("APPROVED");
    let changes = with("CHANGES_REQUESTED");
    [
        approved,
        changes,
        pr.reviewers.len() - approved - changes,
        pr.requested.len(),
    ]
}

/// Those reviewers by name, for the counts' tooltip: "mira requested changes, theo asked".
pub fn reviewer_names(pr: &MyPr) -> String {
    let reviewed = pr.reviewers.iter().map(|r| {
        let did = match r.state.as_str() {
            "APPROVED" => "approved",
            "CHANGES_REQUESTED" => "requested changes",
            _ => "commented",
        };
        format!("{} {did}", r.login)
    });
    let asked = pr.requested.iter().map(|l| format!("{l} asked"));
    reviewed.chain(asked).collect::<Vec<_>>().join(", ")
}

/// A title's leading ticket key and the rest: "[ABC-1103] — Rename" and "BLK-139: Rate-limit" give
/// the key and "Rename" / "Rate-limit". Without brackets the key needs a separator after it, so
/// "ABC-1 is broken" keeps its title.
pub fn split_key(title: &str) -> (Option<&str>, &str) {
    let t = title.trim_start();
    let (key, rest, bracketed) = match t.strip_prefix('[') {
        Some(r) => match r.split_once(']') {
            Some((k, rest)) => (k, rest, true),
            None => return (None, title),
        },
        None => {
            let end =
                (t.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))).unwrap_or(t.len());
            (&t[..end], &t[end..], false)
        }
    };
    let rest = rest.trim_start();
    // One separator, and a space after it: "BLK-1 -1 bug" has none.
    let mut next = rest.chars();
    let sep = next.next().filter(|c| [':', '—', '–', '-'].contains(c));
    let separated = sep.is_some() && next.next().is_some_and(char::is_whitespace);
    if !is_key(key) || !(bracketed || separated) {
        return (None, title);
    }
    let rest = match (separated, sep) {
        (true, Some(c)) => rest[c.len_utf8()..].trim_start(),
        _ => rest,
    };
    match rest.is_empty() {
        true => (None, title),
        false => (Some(key), rest),
    }
}

/// A tracker key: capitals and digits, a dash, a number (ABC-1103, BLK-139).
fn is_key(k: &str) -> bool {
    let Some((p, n)) = k.split_once('-') else {
        return false;
    };
    p.len() >= 2
        && p.starts_with(|c: char| c.is_ascii_uppercase())
        && p.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && !n.is_empty()
        && n.chars().all(|c| c.is_ascii_digit())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Approve,
    Continue,
    Retry,
    Skip,
    Run,
    Unpause,
    Pause,
    Resume,
    /// Carries a run's session on live, in a tab of its own (`autopilot.sh takeover`).
    TakeOver,
    /// Take over from the window's Open session and the chat's ↵, which act on the last read: a run
    /// that has started since goes on.
    OpenSession,
    /// Starts the next queued item now, even while Autopilot is off (the menu bar app's Run now).
    Next,
    /// Reads review requests, tickets and my PRs now (the menu bar app's Refresh).
    Refresh,
    /// A fix round on one of my PRs now (`autopilot.sh fix-pr <owner/repo>#<n>`, #117).
    Fix,
    /// What's typed in a run's reply box, as the next message of its own session (`autopilot.sh reply
    /// <id>`, the words on its stdin, #148).
    Reply,
    /// The owner's approval of Autopilot's changed files and settings (`Guards`). In the window,
    /// only its button: no key or palette entry. Not a wall: code running as the owner (a run's
    /// shell, a module's `shell.run`) can call `trust-guards` itself.
    TrustGuards,
    /// @mentions of you answered or flagged, or left alone (`autopilot.sh mentions-on|mentions-off`,
    /// #119): the panel's Reviews switch.
    MentionsOn,
    MentionsOff,
    /// A queued item one place earlier or later in the order runs start (`autopilot.sh order <id>
    /// up|down`, #31).
    MoveUp,
    MoveDown,
}

impl Action {
    /// Whether it waits while an approval does. What stops work never does, as autopilot.sh's own
    /// refusal lets it through: a run that changed something can't keep you from stopping one.
    pub fn waits_for_approval(self) -> bool {
        !matches!(
            self,
            Action::Pause
                | Action::Skip
                | Action::TrustGuards
                | Action::MentionsOff
                | Action::MoveUp
                | Action::MoveDown
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::Approve | Action::TrustGuards => "Approve",
            Action::Continue => "Continue",
            Action::Retry => "Retry",
            Action::Skip => "Skip",
            Action::Run => "Start now",
            Action::Unpause => "Unpause",
            Action::Pause => "Stop",
            Action::Resume => "Start",
            Action::TakeOver => "Take over",
            Action::OpenSession => "Open session",
            Action::Next => "Run now",
            Action::Refresh => "Check GitHub",
            Action::Fix => "Fix",
            Action::Reply => "Send",
            Action::MentionsOn => "Answer mentions",
            Action::MentionsOff => "Leave mentions",
            Action::MoveUp => "↑",
            Action::MoveDown => "↓",
        }
    }

    /// Its label on an item (a Queue row, ⌘K): `Pause` alone is Autopilot's Stop, and on an item
    /// it pauses the run.
    pub fn on_item(self) -> &'static str {
        match self {
            Action::Pause => "Pause",
            a => a.label(),
        }
    }

    /// `autopilot.sh` arguments: the command, then the item id for item commands.
    pub fn argv(self, id: Option<&str>) -> Vec<String> {
        let command = match self {
            Action::Approve => "approve",
            Action::Continue => "continue",
            Action::Retry => "retry",
            Action::Skip => "skip",
            Action::Run => "run",
            Action::Unpause => "unpause",
            Action::Pause => "pause",
            Action::Resume => "resume",
            Action::TakeOver | Action::OpenSession => "takeover",
            Action::Next => "next",
            Action::Refresh => "refresh",
            Action::Fix => "fix-pr",
            Action::Reply => "reply",
            Action::TrustGuards => "trust-guards",
            Action::MentionsOn => "mentions-on",
            Action::MentionsOff => "mentions-off",
            Action::MoveUp | Action::MoveDown => "order",
        };
        let after = match self {
            Action::OpenSession => Some("--if-idle"),
            Action::MoveUp => Some("up"),
            Action::MoveDown => Some("down"),
            _ => None,
        };
        std::iter::once(command)
            .chain(id)
            .chain(after)
            .map(String::from)
            .collect()
    }
}

/// Why a message from the window can't reach a ticket's run now (`autopilot.sh reply`), as its box
/// says it; none when it can. A reply resumes the run's own session, so one has to exist and nothing
/// may be driving it: not a run (it takes no input until it stops), nor you (`pid` while it isn't
/// running: a session you took over).
pub fn reply_closed(item: &Item) -> Option<&'static str> {
    Some(match () {
        _ if item.status == "running" => "It's running: it takes a message once it stops",
        // Waiting for its slot it has what to carry on with (a reply, Continue's go): not written over.
        _ if item.status == "queued" => "It's about to run: it takes a message once it stops",
        _ if item.pid.is_some() => "You took this session over: talk to it in its terminal",
        _ if item.session.is_none() => "Nothing to reply to yet: it hasn't run",
        _ if item.ticket_closed => "Its ticket is closed: nothing is left to carry on",
        _ if item.is_over() => "Its PR is over: nothing is left to carry on",
        _ => return None,
    })
}

/// What ↵ does in the chat view of a ticket nothing shows a terminal for.
#[derive(Debug, PartialEq, Eq)]
pub enum Enter {
    /// What's typed goes to its run as a reply (`autopilot.sh reply`), which resumes it headless.
    Reply,
    /// Its session opens live, yours to drive (`takeover`).
    Open,
    /// Neither: the box says why.
    Wait,
}

/// A ticket's ↵ in the chat view. `busy`: something is already in flight on it (its session
/// opening, a Continue just pressed), and a second command would race it: a headless reply beside a
/// take-over could close the tab being opened, or wait and fire after you leave the live session.
/// Else what's `typed` is a reply while one can reach the run, and with nothing typed the session
/// opens, as it did before the reply box.
pub fn chat_enter(item: &Item, in_tab: bool, busy: bool, typed: bool) -> Enter {
    match () {
        _ if busy => Enter::Wait,
        _ if typed && !in_tab && reply_closed(item).is_none() => Enter::Reply,
        _ if takes_over(item, in_tab) => Enter::Open,
        _ => Enter::Wait,
    }
}

/// A reply that couldn't be sent, back in its box: before whatever was typed there meanwhile, so
/// neither is lost.
pub fn restored(now: &str, sent: String) -> String {
    match now.trim().is_empty() {
        true => sent,
        false => format!("{sent}\n{now}"),
    }
}

/// What a ticket's run asked before it started (#158), while the ticket waits for your answer: you
/// answer in the ticket's text, then Start again runs on the new text. A run that stopped once under
/// way asks on its last line alone (`question`), and a reply carries the answer.
pub fn asked(item: &Item) -> Option<&[String]> {
    (item.kind == "ticket" && item.status == "blocked" && !item.questions.is_empty())
        .then_some(item.questions.as_slice())
}

/// What a blocked run asked, as it wrote it after `BLOCKED` on its last line.
pub fn question(item: &Item) -> Option<&str> {
    let note = item.note.as_deref().filter(|_| item.status == "blocked")?;
    let asked = note.strip_prefix("BLOCKED").unwrap_or(note).trim();
    (!asked.is_empty()).then_some(asked)
}

/// The menu bar app's Needs you actions. A blocked run gets no Continue: it would resume with the stock
/// message, and the answer the owner gives on the ticket would never reach the agent. Its reply box
/// carries the answer (`reply_closed`).
pub fn needs_you_actions(item: &Item) -> Vec<Action> {
    // Main moved after the work was done: Continue merges it and tests again, and Retry would start over.
    if item.status == "handoff" {
        return vec![Action::Skip];
    }
    if item.status == "behind" {
        return vec![Action::Continue, Action::Skip];
    }
    let mut actions = Vec::new();
    if item.status == "flagged" {
        actions.push(Action::Approve);
    }
    if item.status == "failed" && item.session.is_some() {
        actions.push(Action::Continue);
    }
    actions.extend([Action::Retry, Action::Skip]);
    actions
}

/// Whether a message can reach this item's session only once it's carried on (`takeover`): not while
/// Autopilot runs it or is about to, which that would pause, nor once it's in a tab.
pub fn takes_over(item: &Item, in_tab: bool) -> bool {
    item.session.is_some() && !in_tab && !matches!(item.status.as_str(), "running" | "queued")
}

/// What the ⌘K palette offers for the selected item: what carries on a run that needs you, what
/// starts a waiting one, or Pause while
/// it runs (`pause <id>` stops the run; Unpause takes it up again).
/// Any run with a session can also be taken over: carried on live by you.
pub fn item_actions(item: &Item) -> Vec<Action> {
    let mut actions = match item.status.as_str() {
        s if NEEDS_YOU.contains(&s) => needs_you_actions(item),
        "running" => vec![Action::Pause],
        _ => queue_actions(item),
    };
    if item.session.is_some() {
        actions.push(Action::TakeOver);
    }
    actions
}

pub fn queue_actions(item: &Item) -> Vec<Action> {
    match item.status.as_str() {
        "queued" => vec![Action::Run, Action::Skip],
        "paused" => vec![Action::Unpause, Action::Skip],
        _ => vec![],
    }
}

/// Actions in flight, so a double click runs a command once. An entry is kept until a state read
/// that started after its command finished has landed: the button never comes back before the
/// change it made shows.
#[derive(Default)]
pub struct Pending(HashMap<(Action, Option<String>), Option<u64>>);

impl Pending {
    /// False when the same action on the same item is already in flight.
    pub fn start(&mut self, action: Action, id: Option<&str>) -> bool {
        let key = (action, id.map(String::from));
        if self.0.contains_key(&key) {
            return false;
        }
        self.0.insert(key, None);
        true
    }

    /// The command finished; `next_read` is the number the next state read will get.
    pub fn finish(&mut self, action: Action, id: Option<&str>, next_read: u64) {
        self.0
            .insert((action, id.map(String::from)), Some(next_read));
    }

    /// State read number `read` landed.
    pub fn landed(&mut self, read: u64) {
        self.0.retain(|_, wait| wait.is_none_or(|n| n > read));
    }

    pub fn contains(&self, action: Action, id: Option<&str>) -> bool {
        self.0.contains_key(&(action, id.map(String::from)))
    }

    /// Whether any action on item `id` is in flight.
    pub fn busy(&self, id: &str) -> bool {
        self.0.keys().any(|(_, on)| on.as_deref() == Some(id))
    }
}

/// The end of a run's log: logs grow to tens of MB, and only the last lines are shown.
pub fn tail(path: &str, bytes: u64) -> Result<String, String> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(bytes)))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        Ok(buf)
    };
    read()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| format!("log unreadable: {path}: {e}"))
}

/// What a run's stream-json log says, for its page (`story`): the model it ran on, the folder it ran
/// in (the workspace), its own words with when each came, and its result line.
#[derive(Debug, Default, PartialEq)]
pub struct Story {
    pub codex: bool,
    pub model: Option<String>,
    pub cwd: Option<String>,
    /// (this Mac's `HH:MM`, its words on one line).
    pub said: Vec<(String, String)>,
    pub result: Option<String>,
    /// Claude's API status when the run ended on one (404: no such model).
    pub api_error: Option<u64>,
}

/// A run's log read for its page. Only the lines that can hold what's read are parsed: a tool's
/// output is most of a log's bytes (5.5 MB for one run, 2026-11-08).
pub fn story(log: &str) -> Story {
    let mut s = Story::default();
    let wanted = |l: &str| {
        l.contains(r#""type":"assistant""#)
            || l.contains(r#""subtype":"init""#)
            || l.contains(r#""type":"result""#)
    };
    for v in
        (log.lines().filter(|l| wanted(l))).filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => {
                // Review and helper processes log their own model. Keep the worker
                // on the run page even when classification is the last event.
                s.codex = v["provider"] == "codex";
                if s.codex && v["phase"] == "verdict" {
                    if s.cwd.is_none() {
                        s.cwd = v["cwd"].as_str().map(String::from);
                    }
                    continue;
                }
                s.model = v["model"].as_str().map(String::from);
                s.cwd = v["cwd"].as_str().map(String::from);
            }
            Some("assistant") => {
                // `2026-11-08T21:23:40.120Z`: `epoch` reads it to the second.
                let at = (v["timestamp"].as_str())
                    .and_then(|t| epoch(&format!("{}Z", t.get(..19)?)))
                    .map(|t| {
                        let (_, (h, m)) = local(t);
                        format!("{h:02}:{m:02}")
                    })
                    .unwrap_or_default();
                for c in v["message"]["content"].as_array().into_iter().flatten() {
                    let text = c["text"].as_str().filter(|_| c["type"] == "text");
                    let one = text.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
                    if let Some(one) = one.filter(|o| !o.is_empty()) {
                        s.said.push((at.clone(), one));
                    }
                }
            }
            Some("result") => {
                s.result = v["result"].as_str().map(String::from);
                s.api_error = v["api_error_status"].as_u64();
            }
            _ => {}
        }
    }
    s
}

/// What the selected run's page reads from disk, in the background at each poll: its last log lines
/// (the last 256 KiB's), its story (as far as 16 MiB back), and its worktrees with their branches.
/// The log and its length are what was read: a finished run's doesn't change, so the window reads it
/// again only when it's another log or it grew.
#[derive(Debug, Default)]
pub struct RunPage {
    pub log: String,
    pub len: u64,
    pub lines: Vec<String>,
    pub story: Story,
    pub worktrees: Worktrees,
}

/// A run's worktrees: each one's folder, and the branch it is on.
pub type Worktrees = Vec<(String, Option<String>)>;

/// `log`, item `id`'s, for its page; `repos` are those it may work in (their names), for its worktrees.
pub fn run_page(id: &str, log: &str, repos: &[&str], folders: &[String]) -> RunPage {
    let len = std::fs::metadata(log).map_or(0, |m| m.len());
    let lines = tail(log, 256 * 1024).map(|t| log_lines(&t, 12));
    let mut story = tail(log, 16 << 20).map(|t| story(&t)).unwrap_or_default();
    // Its `init` line (model, folder) is at the start: past 16 MiB, read there.
    if story.cwd.is_none()
        && let Ok(first) = head(log, 64 * 1024).map(|h| self::story(&h))
    {
        story.codex |= first.codex;
        (story.model, story.cwd) = (story.model.or(first.model), first.cwd);
    }
    let worktrees =
        (story.cwd.as_deref()).map_or_else(Vec::new, |w| worktrees(w, id, repos, folders));
    RunPage {
        log: log.to_string(),
        len,
        lines: lines.unwrap_or_else(|e| vec![e]),
        story,
        worktrees,
    }
}

/// A file's first `bytes`, as text.
fn head(path: &str, bytes: u64) -> std::io::Result<String> {
    let mut buf = Vec::new();
    std::fs::File::open(path)?
        .take(bytes)
        .read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Why a run stopped, in words, with what to do next: for each way it can stop (the owner,
/// 2026-11-09: "we need better logs, and also telling on what happens and why"). None for one that
/// didn't stop short.
pub fn why_stopped(item: &Item, story: Option<&Story>) -> Option<String> {
    let note = item.note.as_deref().unwrap_or_default();
    let pr = item.prs().first().map(|u| {
        let repo = u.split('/').nth(4).unwrap_or("PR");
        format!("{repo} #{}", u.rsplit('/').next().unwrap_or_default())
    });
    let minutes = item.limit.unwrap_or(30);
    Some(match item.status.as_str() {
        "handoff" => note.into(),
        "blocked" => format!(
            "It needs an answer, asked on the ticket: {}",
            note.strip_prefix("BLOCKED").unwrap_or(note).trim()
        ),
        "behind" => {
            let says = item.summary().map(|w| format!(" It says: {w}."));
            format!(
                "Main moved while it worked, with Autopilot off. Continue merges main in and tests again.{}",
                says.unwrap_or_default()
            )
        }
        "failed" => {
            // Its own words, its PR a link (`Item::summary`), ending as a sentence.
            let says = item.summary().map(|w| match w.ends_with(['.', '!', '?']) {
                true => w,
                false => format!("{w}."),
            });
            let api = (
                story.and_then(|s| s.api_error),
                story.and_then(|s| s.model.as_deref()),
            );
            match api {
                (Some(404), m) => format!(
                    "Claude Code doesn't know the model {}: pick Claude Code's model in Settings → Runs, then Retry.",
                    m.unwrap_or("it was given")
                ),
                (Some(code), _) => {
                    format!("Claude's API stopped it (error {code}). Continue tries again.")
                }
                _ if note == "worker died" => {
                    // Retry keeps the PRs a run before it opened: it may not be this run's.
                    let pr = pr.map(|p| format!(" Its PR {p} is open, so it may have finished."));
                    // Continue needs its session: one retried that died before it started has none.
                    let next = match item.session {
                        Some(_) => "Continue resumes it in its worktree and checks.",
                        None => "Retry starts it again.",
                    };
                    format!(
                        "Its process ended without saying how it went.{} {next}",
                        pr.unwrap_or_default()
                    )
                }
                // Told to wrap up, its line is `FAILED <PR> out of time — <done, left>`; or the wrap-up
                // itself didn't end.
                _ if note.starts_with("out of time")
                    || says
                        .as_deref()
                        .is_some_and(|w| w.starts_with("out of time")) =>
                {
                    let own = says
                        .filter(|_| note.starts_with("FAILED"))
                        .map(|w| format!(" It says: {w}"));
                    format!(
                        "It used its {minutes} minutes (How long a run may go, in Settings → Runs).{} Its worktree has what it got to: Continue gives it {minutes} more.",
                        own.unwrap_or_default()
                    )
                }
                _ if note.starts_with("no result marker") => {
                    let last = story.and_then(|s| s.said.last()).map(|(_, w)| {
                        let w: String = w.chars().take(200).collect();
                        format!(" Its last words: “{w}”.")
                    });
                    format!(
                        "It stopped without saying done, blocked or failed.{} Continue asks it to finish.",
                        last.unwrap_or_default()
                    )
                }
                _ if note.starts_with("FAILED") => format!(
                    "It gave up: {} Continue lets it try again from where it is; Retry starts over.",
                    says.unwrap_or_else(|| "it didn't say why.".into())
                ),
                _ if note.is_empty() => return None,
                _ => note.to_string(),
            }
        }
        _ => return None,
    })
}

/// Include project checkouts, CLI clones, and older shared worktrees.
/// Codex logs the actual worktree as its cwd, Claude logs the workspace.
pub fn worktrees(workspace: &str, id: &str, repos: &[&str], folders: &[String]) -> Worktrees {
    let ws = Path::new(workspace);
    let mut roots = vec![ws.join(".worktrees")];
    if let Some(parent) = ws.parent()
        && (parent.ends_with(".blockodile/worktrees") || parent.ends_with(".worktrees"))
    {
        roots.push(parent.to_path_buf());
    }
    let managed = if repos.is_empty() {
        std::fs::read_dir(ws).ok()
    } else {
        None
    };
    let clones = managed.into_iter().flatten().flatten().filter_map(|entry| {
        let path = entry.path();
        (entry.file_type().ok()?.is_dir() && path.join(".git").is_dir()).then_some(path)
    });
    for project in clones
        .chain(folders.iter().map(std::path::PathBuf::from))
        .chain(
            repos
                .iter()
                .filter(|r| !r.contains('/') && **r != "..")
                .map(|r| ws.join(r)),
        )
    {
        let local = project.join(".blockodile");
        if !project.is_symlink() && !local.is_symlink() {
            roots.push(local.join("worktrees"));
        }
    }
    roots.sort();
    roots.dedup();
    let mut found: Worktrees = roots
        .into_iter()
        .filter(|root| !root.is_symlink())
        .filter_map(|root| std::fs::read_dir(root).ok())
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let repo = n.strip_prefix(id).and_then(|r| r.strip_prefix('-'));
            let matches = n == id
                || repo.is_some_and(|r| {
                    repos.is_empty()
                        || repos.iter().any(|name| {
                            r == *name
                                || r.strip_prefix(name)
                                    .and_then(|s| s.strip_prefix('.'))
                                    .is_some_and(|s| {
                                        s.len() == 8 && s.bytes().all(|b| b.is_ascii_alphanumeric())
                                    })
                        })
                });
            matches && e.file_type().is_ok_and(|t| t.is_dir()) && e.path().join(".git").is_file()
        })
        .map(|e| {
            let path = e.path();
            let branch = std::fs::read_to_string(path.join(".git"))
                .ok()
                .and_then(|g| {
                    let git = g.trim().strip_prefix("gitdir: ")?.to_string();
                    let head = std::fs::read_to_string(path.join(git).join("HEAD")).ok()?;
                    Some(head.trim().strip_prefix("ref: refs/heads/")?.to_string())
                });
            (path.display().to_string(), branch)
        })
        .collect();
    found.sort();
    found
}

/// The last `n` lines of a run's stream-json log, as readable lines (the way `autopilot.sh tail` prints them).
pub fn log_lines(log: &str, n: usize) -> Vec<String> {
    let mut lines: Vec<String> = log.lines().flat_map(log_line).collect();
    lines.drain(..lines.len().saturating_sub(n));
    lines
}

fn log_line(line: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return vec![];
    };
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    match v["type"].as_str() {
        Some("assistant") => v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let input = &c["input"];
                let out = match (c["type"].as_str()?, c["name"].as_str().unwrap_or_default()) {
                    ("text", _) => format!("› {}", s(&c["text"])),
                    ("tool_use", "Bash") => match input["description"].as_str() {
                        Some(d) => format!("$ {d}"),
                        None => format!(
                            "$ {}",
                            s(&input["command"]).lines().next().unwrap_or_default()
                        ),
                    },
                    ("tool_use", "Edit" | "Write" | "MultiEdit") => {
                        format!("✎ {}", s(&input["file_path"]))
                    }
                    ("tool_use", "Read") => format!("▸ read {}", s(&input["file_path"])),
                    ("tool_use", name) => format!("· {name}"),
                    _ => return None,
                };
                Some(out.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .collect(),
        Some("result") => vec![format!(
            "■ {}",
            s(&v["result"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        )],
        _ => vec![],
    }
}

/// Copied text as one link for `autopilot.sh run`, whose ticket provider tells a ticket link from any other.
pub fn copied_link(text: &str) -> Option<String> {
    let t = text.trim();
    (t.starts_with("https://") && !t.contains(char::is_whitespace)).then(|| t.to_string())
}

/// The last `KEY=value` line for `key`, quotes and a trailing comment stripped, as bash leaves it after sourcing.
pub fn config_value(key: &str, text: &str) -> Option<String> {
    let line = text
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))?;
    let value = line.split(" #").next().unwrap_or_default();
    Some(value.trim_matches(|c| " \"'".contains(c)).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_s_questions_show_while_it_waits_for_your_answer() {
        let json =
            r#"{"id":"a","kind":"ticket","status":"blocked","questions":["Comma?","Quoted?"]}"#;
        let item: Item = serde_json::from_str(json).unwrap();
        assert_eq!(
            asked(&item),
            Some(&["Comma?".to_string(), "Quoted?".to_string()][..])
        );
        let without: Item =
            serde_json::from_str(r#"{"id":"a","kind":"ticket","status":"blocked"}"#).unwrap();
        assert_eq!(
            asked(&without),
            None,
            "a BLOCKED line alone: the reply box's"
        );
        for (kind, status) in [
            ("ticket", "running"),
            ("ticket", "done"),
            ("mention", "blocked"),
        ] {
            let other = Item {
                kind: kind.into(),
                status: status.into(),
                ..item.clone()
            };
            assert_eq!(asked(&other), None, "{kind} {status}");
        }
    }

    #[test]
    fn the_snapshot_reads_each_projects_own_settings() {
        let read = |more: &str| -> Snapshot {
            let json = format!(r#"{{"paused":false,"nextTick":"","items":[]{more}}}"#);
            serde_json::from_str(&json).unwrap()
        };
        let s = read(
            r#","runMinutesByRepo":"a/b=60","reviewRulesByRepo":"a/b: brief","trackerByRepo":"a/b=jira:AB","wikiDirByRepo":"a/b=docs/vault""#,
        );
        assert_eq!(s.run_minutes_by_repo.as_deref(), Some("a/b=60"));
        assert_eq!(s.tracker_by_repo.as_deref(), Some("a/b=jira:AB"));
        assert_eq!(s.review_rules_by_repo.as_deref(), Some("a/b: brief"));
        assert_eq!(s.wiki_dir_by_repo.as_deref(), Some("a/b=docs/vault"));
        assert_eq!(
            read(r#","reviewSkillsByRepo":"a/b=tidy""#)
                .review_skills_by_repo
                .as_deref(),
            Some("a/b=tidy")
        );
        // An older autopilot.sh: not said, which isn't the same as none.
        assert_eq!(read("").run_minutes_by_repo, None);
    }

    fn demo() -> Snapshot {
        serde_json::from_str(include_str!("../demo/snapshot.json"))
            .expect("the demo snapshot parses")
    }

    /// Each conversation's own id (`threads`).
    fn heads(threads: Vec<Vec<&Item>>) -> Vec<&str> {
        threads.iter().map(|t| t[0].id.as_str()).collect()
    }

    fn ids(items: Vec<&Item>) -> Vec<&str> {
        items.iter().map(|i| i.id.as_str()).collect()
    }

    #[test]
    fn the_approval_keeps_the_sum_of_what_it_first_showed() {
        let waits = |sum: &str| Guards {
            changed: vec!["prompts/ticket.md".into()],
            sum: sum.into(),
            ..Guards::default()
        };
        assert_eq!(approving(None, &waits("one")), Some("one".into()));
        assert_eq!(
            approving(Some("one".into()), &waits("two")),
            Some("one".into()),
            "changed while you read: the same name on the list, so the click must be refused"
        );
        assert_eq!(approving(Some("one".into()), &Guards::default()), None);
    }

    #[test]
    fn the_approval_warns_when_it_would_drop_the_settings() {
        let g = Guards {
            changed: vec!["/Users/o/.config/blockodile/settings.json#autopilot".into()],
            dropped: true,
            ..Guards::default()
        };
        assert!(
            g.says().contains("approving runs Autopilot without them"),
            "{}",
            g.says()
        );
    }

    #[test]
    fn a_file_name_cant_pass_for_the_settings_or_hide_itself() {
        let g = Guards {
            changed: vec!["hooks/decoy#autopilot".into(), "hooks/a\u{202e}b.sh".into()],
            ..Guards::default()
        };
        let says = g.says();
        assert!(says.contains("hooks/decoy#autopilot"), "{says}");
        assert!(!says.contains("your Autopilot settings"), "{says}");
        assert!(!says.contains('\u{202e}'), "{says}");
        assert!(says.contains("hooks/a\\u{202e}b.sh"), "{says}");
    }

    #[test]
    fn a_first_approval_says_all_it_covers() {
        let first = Guards {
            fresh: true,
            ..Guards::default()
        }
        .says();
        for kind in [
            "engine",
            "prompts",
            "providers",
            "safety hook",
            "config.env",
            "settings",
        ] {
            assert!(first.contains(kind), "{kind}: {first}");
        }
    }

    #[test]
    fn a_ticket_shows_its_prs_from_the_tracker_and_its_run() {
        let (pr, other) = ("https://g.co/r/pull/39", "https://g.co/r/pull/40");
        let t = BoardTicket {
            prs: vec![pr.to_string()],
            ..board_ticket("r#1", "In Review")
        };
        let run = Item {
            prs: Some(vec![pr.to_string(), other.to_string()]),
            ..Item::default()
        };
        assert_eq!(ticket_prs(&t, Some(&run)), [pr, other], "each once");
        assert_eq!(ticket_prs(&t, None), [pr]);
    }

    #[test]
    fn a_prs_link_is_named_by_its_number() {
        assert_eq!(pr_label("https://github.com/a/b/pull/39"), "PR #39");
        assert_eq!(
            pr_label("https://gitlab.com/a/b/-/merge_requests/7/"),
            "PR #7"
        );
        assert_eq!(pr_label("https://a.co/x"), "PR");
    }

    #[test]
    fn a_failed_move_can_put_the_card_back() {
        let mut board = Some(Ok(vec![board_ticket("r#1", "Open")]));
        let at = |board: &Option<Result<Vec<BoardTicket>, String>>| match board {
            Some(Ok(t)) => (t[0].status.clone(), t[0].ready, t[0].done),
            _ => panic!("no tickets"),
        };
        let was = place_ticket(&mut board, "r#1", ("Done".to_string(), false, true)).unwrap();
        assert_eq!(at(&board), ("Done".to_string(), false, true));
        place_ticket(&mut board, "r#1", was);
        assert_eq!(at(&board), ("Open".to_string(), true, false));
        let now = at(&board);
        assert_eq!(place_ticket(&mut board, "r#9", now), None, "gone since");
    }

    #[test]
    fn a_read_past_its_limit_ends_and_says_why() {
        let (mut reads, mut board) = (
            BoardReads::default(),
            Some(Ok(vec![board_ticket("r#1", "Open")])),
        );
        let id = reads.start().unwrap();
        assert!(reads.reading());
        // Its limit comes first: it lands as a failed read.
        assert_eq!(reads.ended(id), Ended::Lands);
        assert!(!reads.reading(), "the spinner stops");
        assert_eq!(
            board_ended(&mut board, Err(board_given_up()), false),
            Some(
                "Couldn't read your tickets: nothing came back in 3½ minutes, though the engine \
                 is stopped at 3 minutes, so the read was given up: Refresh to try again"
                    .to_string()
            )
        );
        assert!(
            matches!(&board, Some(Ok(t)) if t.len() == 1),
            "what's on screen stays"
        );
        // A first read given up says so in place of tickets, not "Reading your tickets…".
        let mut first = None;
        board_ended(&mut first, Err(board_given_up()), false);
        assert!(matches!(board_says(&first, false, false), Some((_, true))));
    }

    #[test]
    fn a_read_asked_for_during_one_follows_it_and_a_late_answer_is_dropped() {
        let mut reads = BoardReads::default();
        assert_eq!(reads.start(), Some(1));
        assert_eq!(reads.start(), None, "asked for during it: one more after");
        assert_eq!(reads.ended(1), Ended::Again);
        assert_eq!(reads.start(), Some(2));
        assert_eq!(
            reads.ended(1),
            Ended::Dropped,
            "its limit, after it answered"
        );
        assert_eq!(reads.ended(2), Ended::Lands);
        assert_eq!(
            reads.ended(2),
            Ended::Dropped,
            "its limit after it answered: nothing"
        );

        reads.again();
        assert_eq!(reads.start(), Some(3));
        assert_eq!(
            reads.ended(3),
            Ended::Lands,
            "a move with no read running asks for none"
        );
        assert_eq!(reads.start(), Some(4));
        reads.again();
        assert_eq!(
            reads.ended(4),
            Ended::Again,
            "a move during one: read again after"
        );
    }

    #[test]
    fn a_read_followed_by_another_still_says_its_failure() {
        let mut board = Some(Ok(vec![board_ticket("r#1", "Open")]));
        assert_eq!(
            board_ended(&mut board, Ok(vec![]), true),
            None,
            "a good answer that may predate a move is dropped"
        );
        assert!(matches!(&board, Some(Ok(t)) if t.len() == 1));
        assert_eq!(
            board_ended(&mut board, Err("stopped".into()), true),
            Some("Couldn't read your tickets: stopped".to_string())
        );
        assert!(
            matches!(&board, Some(Ok(t)) if t.len() == 1),
            "the tickets stay"
        );
        // On a first load the footer says it, as the Board says it's reading the next.
        let mut first = None;
        assert_eq!(
            board_ended(&mut first, Err("stopped".into()), true),
            Some("Couldn't read your tickets: stopped".to_string())
        );
        let unset = "github: set REPOS".to_string();
        assert_eq!(
            board_ended(&mut None, Err(unset), true),
            None,
            "no tracker: no failure"
        );
    }

    #[test]
    fn a_limit_reads_right_in_words() {
        let words = |s| in_words(Duration::from_secs(s));
        assert_eq!(words(180), "3 minutes");
        assert_eq!(words(210), "3½ minutes");
        assert_eq!(words(60), "1 minute");
        assert_eq!(words(90), "1½ minutes");
        assert_eq!(words(100), "100 seconds");
        assert_eq!(words(30), "30 seconds", "not \"0½ minutes\"");
        assert_eq!(words(1), "1 second");
    }

    #[test]
    fn refresh_keeps_its_name_while_it_reads() {
        assert_eq!(refresh_label(false, 3), "Refresh");
        assert_eq!(refresh_label(true, 0), "⠋ Refresh");
        assert_eq!(refresh_label(true, 11), "⠙ Refresh", "the spinner turns");
    }

    #[test]
    fn a_failed_read_leaves_the_tickets_on_screen() {
        let mut board = Some(Ok(vec![board_ticket("r#1", "Open")]));
        assert_eq!(
            board_landed(&mut board, Err("rate limited".into())),
            Some("Couldn't read your tickets: rate limited".to_string()),
            "said once, for the footer"
        );
        assert!(matches!(&board, Some(Ok(t)) if t.len() == 1), "still there");

        assert_eq!(board_landed(&mut board, Ok(vec![])), None);
        assert!(
            matches!(&board, Some(Ok(t)) if t.is_empty()),
            "a good read replaces it"
        );

        let mut first = None;
        assert_eq!(board_landed(&mut first, Err("rate limited".into())), None);
        assert!(
            matches!(first, Some(Err(_))),
            "nothing to keep: the board says it"
        );

        let mut unset = Some(Ok(vec![board_ticket("r#1", "Open")]));
        let none = "no ticket tracker: set TICKETS in config.env";
        assert_eq!(board_landed(&mut unset, Err(none.into())), None);
        assert!(
            matches!(unset, Some(Err(_))),
            "no tracker now: its old tickets don't stay"
        );
    }

    #[test]
    fn a_wanted_read_waits_out_the_gap() {
        let secs = Duration::from_secs;
        assert!(board_due(true, None), "never read");
        assert!(!board_due(true, Some(secs(119))));
        assert!(board_due(true, Some(secs(120))));
        assert!(
            !board_due(false, Some(secs(99_999))),
            "nothing asked for one"
        );
    }

    #[test]
    fn a_run_starting_or_finishing_moves_its_ticket() {
        let run = |kind: &str, id: &str, status: &str| Item {
            id: id.into(),
            kind: kind.into(),
            status: status.into(),
            ..Item::default()
        };
        let before = [run("ticket", "a", "queued"), run("review", "b", "queued")];
        assert!(tickets_moved(
            &before,
            &[run("ticket", "a", "running"), run("review", "b", "queued")]
        ));
        assert!(
            tickets_moved(&before, &[run("review", "b", "queued")]),
            "gone"
        );
        assert!(
            !tickets_moved(
                &before,
                &[run("ticket", "a", "queued"), run("review", "b", "done")]
            ),
            "a review moves no ticket"
        );
    }

    #[test]
    fn a_failed_read_says_what_is_true_now() {
        let says = |board, reading, approval| board_says(&board, reading, approval);
        let reading = Some(("Reading your tickets…".to_string(), false));
        let approve = Some((
            "Approve Autopilot's changes to see your tickets".to_string(),
            false,
        ));
        let refused = || {
            Some(Err(
                "settings aren't trusted: autopilot.sh trust-guards".to_string()
            ))
        };
        assert_eq!(says(refused(), false, true), approve, "while it waits");
        assert_eq!(
            says(refused(), true, false),
            reading,
            "just approved: the refusal is old news while the new read runs"
        );
        assert_eq!(
            says(refused(), false, false),
            Some((
                "Couldn't read your tickets: settings aren't trusted: autopilot.sh trust-guards"
                    .to_string(),
                true
            )),
            "a read that failed and isn't being retried"
        );
        assert_eq!(
            says(
                Some(Err(
                    "no ticket tracker: set TICKETS in config.env".to_string()
                )),
                false,
                false
            ),
            Some((
                "To list your tickets here, set TICKETS in config.env".to_string(),
                false
            ))
        );
        assert_eq!(says(None, true, false), reading, "the first read");
        assert_eq!(
            says(Some(Ok(vec![])), true, true),
            None,
            "tickets stay on screen"
        );
    }

    #[test]
    fn an_engine_that_says_nothing_of_approval_waits_for_none() {
        assert!(!demo().guards.waiting());
    }

    #[test]
    fn approval_waits_on_a_change_or_on_a_machine_that_never_gave_one() {
        let parsed = |json: &str| serde_json::from_str::<Guards>(json).unwrap();
        assert!(!parsed(r#"{"fresh":false,"changed":[],"sum":"s"}"#).waiting());
        assert!(parsed(r#"{"fresh":true,"changed":[],"sum":"s"}"#).waiting());
        assert!(parsed(r#"{"fresh":false,"changed":["autopilot.sh"],"sum":"s"}"#).waiting());
    }

    #[test]
    fn the_approval_names_everything_it_covers() {
        let g = Guards {
            changed: vec![
                "autopilot.sh".into(),
                "prompts/ticket.md".into(),
                "/Users/o/.config/blockodile/settings.json#autopilot".into(),
            ],
            ..Guards::default()
        };
        assert_eq!(
            g.says(),
            "Changed since your last approval: autopilot.sh, prompts/ticket.md, your Autopilot settings."
        );
        let first = Guards {
            fresh: true,
            ..Guards::default()
        };
        assert!(
            first.says().contains("No approval on record"),
            "{}",
            first.says()
        );
    }

    #[test]
    fn only_stopping_work_goes_ahead_of_the_approval() {
        use Action::*;
        for a in [Pause, Skip, TrustGuards, MentionsOff] {
            assert!(!a.waits_for_approval(), "{a:?}");
        }
        for a in [
            Approve,
            Continue,
            Retry,
            Run,
            Unpause,
            Resume,
            TakeOver,
            OpenSession,
            Next,
            Refresh,
            Fix,
            MentionsOn,
        ] {
            assert!(a.waits_for_approval(), "{a:?}");
        }
    }

    #[test]
    fn a_waiting_approval_shows_on_the_icon_and_the_state_line() {
        let mut s = demo();
        s.items.clear();
        s.paused = true;
        s.guards.changed = vec!["autopilot.sh".into()];
        assert_eq!(
            bar_icon(Some(&s), false).0,
            "exclamationmark.circle.fill",
            "not the quiet pause icon"
        );
        assert_eq!(state_text(Some(&s), false), "Stopped · needs your approval");
    }

    fn item(id: &str) -> Item {
        demo().items.into_iter().find(|i| i.id == id).unwrap()
    }

    #[test]
    fn a_run_s_story_is_its_model_folder_own_words_with_times_and_result() {
        let log = [
            r#"{"type":"system","subtype":"hook_started"}"#,
            r#"{"type":"system","subtype":"init","model":"claude-opus-5-5","cwd":"/u/autopilot-workspace"}"#,
            r#"{"type":"assistant","timestamp":"2026-11-08T21:23:40.120Z","message":{"content":[{"type":"text","text":"Worktree is set\n up."},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"{"type":"assistant"} printed by a tool"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-08T21:29:01.000Z","message":{"content":[{"type":"text","text":"All 44 tests pass."}]}}"#,
            r#"{"type":"result","result":"There's an issue with the selected model (opus-5.5).","api_error_status":404}"#,
        ]
        .join("\n");
        let s = story(&log);
        let hm = |iso: &str| {
            let (_, (h, m)) = local(epoch(iso).unwrap());
            format!("{h:02}:{m:02}")
        };
        assert_eq!(
            (s.model.as_deref(), s.cwd.as_deref()),
            (Some("claude-opus-5-5"), Some("/u/autopilot-workspace"))
        );
        assert_eq!(
            s.said,
            [
                (
                    hm("2026-11-08T21:23:40Z"),
                    "Worktree is set up.".to_string()
                ),
                (hm("2026-11-08T21:29:01Z"), "All 44 tests pass.".to_string())
            ],
            "its own words on one line each, at this Mac's time; a tool's output isn't one"
        );
        assert_eq!(
            (s.result.as_deref(), s.api_error),
            (
                Some("There's an issue with the selected model (opus-5.5)."),
                Some(404)
            )
        );
        assert_eq!(story(""), Story::default());
    }

    #[test]
    fn why_a_run_stopped_is_said_for_each_way_it_stops() {
        let at = |status: &str, note: &str| Item {
            status: status.into(),
            note: Some(note.into()),
            limit: Some(45),
            session: Some("s".into()),
            ..Item::default()
        };
        let model = Story {
            model: Some("opus-5.5".into()),
            api_error: Some(404),
            ..Story::default()
        };
        let why = |i: &Item, s: Option<&Story>| why_stopped(i, s).unwrap_or_default();
        assert!(why(&at("failed", "no result marker (rc=1)"), Some(&model)).contains(
            "Claude Code doesn't know the model opus-5.5: pick Claude Code's model in Settings → Runs, then Retry"
        ));
        let mut died = at("failed", "worker died");
        assert!(why(&died, None).contains("Its process ended without saying how it went"));
        assert!(why(&died, None).contains("Continue resumes it"));
        assert!(!why(&died, None).contains("PR"), "no PR, none named");
        died.prs = Some(vec!["https://github.com/pitis/perch/pull/29".into()]);
        assert!(why(&died, None).contains("Its PR perch #29 is open, so it may have finished"));
        died.session = None;
        let early = why(&died, None);
        assert!(
            early.contains("Retry starts it again") && !early.contains("Continue"),
            "no session (a retried run that died early): no Continue to offer: {early}"
        );
        let limit = "out of time, and it didn't finish up: its worktree has what it got to";
        assert!(why(&at("failed", limit), None).contains("It used its 45 minutes"));
        let wrapped = why(
            &at(
                "failed",
                "FAILED https://x/pull/9 out of time — the tests are left",
            ),
            None,
        );
        assert!(
            wrapped.contains("It used its 45 minutes"),
            "its wrap-up's own line: {wrapped}"
        );
        assert!(
            wrapped.contains("It says: out of time — the tests are left."),
            "{wrapped}"
        );
        assert!(!wrapped.contains("https://"), "its PR shows as a link");
        let quiet = Story {
            said: vec![
                ("22:10".into(), "Reading the ticket.".into()),
                ("22:30".into(), "Checking CI.".into()),
            ],
            ..Story::default()
        };
        let no_marker = why(&at("failed", "no result marker (rc=0)"), Some(&quiet));
        assert!(no_marker.contains("without saying done, blocked or failed"));
        assert!(no_marker.contains("“Checking CI.”"), "its last words");
        let gave_up = why(
            &at("failed", "FAILED Could not reproduce the spikes."),
            None,
        );
        assert!(
            gave_up.contains("It gave up: Could not reproduce the spikes. Continue"),
            "{gave_up}"
        );
        let plain = why(
            &at("failed", "FAILED https://x/pull/3 tests fail on main"),
            None,
        );
        assert!(
            plain.contains("It gave up: tests fail on main. "),
            "a period after its words: {plain}"
        );
        assert_eq!(
            why(&at("blocked", "BLOCKED Which colour?"), None),
            "It needs an answer, asked on the ticket: Which colour?"
        );
        let overloaded = Story {
            api_error: Some(529),
            ..Story::default()
        };
        assert!(
            why(&at("failed", "no result marker (rc=1)"), Some(&overloaded)).contains("error 529")
        );
        assert_eq!(
            why(&at("failed", "could not read the ticket or PR"), None),
            "could not read the ticket or PR",
            "autopilot.sh's own words, as they are"
        );
        let behind = why(
            &at(
                "behind",
                "BEHIND https://x/pull/1 — 3 commits, conflicts in a.ts",
            ),
            None,
        );
        assert!(behind.contains("Main moved"));
        assert!(
            behind.contains("It says: 3 commits, conflicts in a.ts."),
            "what moved: {behind}"
        );
        assert_eq!(
            why_stopped(&at("done", "DONE https://x/pull/1 — y"), None),
            None
        );
        assert_eq!(why_stopped(&at("failed", ""), None), None, "nothing to say");
    }

    #[test]
    fn codex_verdict_does_not_replace_the_implementation_model() {
        let resumed = story(
            r#"{"type":"system","subtype":"init","provider":"codex","phase":"verdict","model":"gpt-6-luna","cwd":"/tree"}"#,
        );
        assert_eq!(resumed.cwd.as_deref(), Some("/tree"));
        assert!(resumed.model.is_none());
        let run = story(concat!(
            r#"{"type":"system","subtype":"init","provider":"codex","phase":"implement","model":"gpt-6.3-astra","cwd":"/work"}"#,
            "\n",
            r#"{"type":"system","subtype":"init","provider":"codex","phase":"verdict","model":"gpt-6-luna"}"#,
        ));
        assert!(run.codex);
        assert_eq!(run.model.as_deref(), Some("gpt-6.3-astra"));
        assert_eq!(run.cwd.as_deref(), Some("/work"));
    }

    #[test]
    fn a_run_s_worktrees_are_its_own_with_their_branches() {
        let ws = std::env::temp_dir().join(format!("bk-wt-{}", std::process::id()));
        let wt = |name: &str, branch: &str| {
            let (dir, git) = (
                ws.join(".worktrees").join(name),
                ws.join("repo/.git/worktrees").join(name),
            );
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::create_dir_all(&git).unwrap();
            std::fs::write(dir.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
            std::fs::write(git.join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        };
        wt("pitis-perch-20-perch", "autopilot/pitis-perch-20-restore");
        wt("pitis-perch-2-perch", "autopilot/pitis-perch-2-x");
        // pitis/web-2#5's worktree, not pitis/perch#2's: no repo is named "5-web-2".
        wt("pitis-perch-2-5-web-2", "autopilot/other");
        wt("fix-pitis-perch-29", "feat/x");
        // git 2.48's worktree.useRelativePaths: a gitdir relative to the worktree.
        let rel = ws.join(".worktrees/pitis-perch-9-perch");
        std::fs::create_dir_all(&rel).unwrap();
        std::fs::create_dir_all(ws.join("repo/.git/worktrees/p9")).unwrap();
        std::fs::write(rel.join(".git"), "gitdir: ../../repo/.git/worktrees/p9\n").unwrap();
        std::fs::write(
            ws.join("repo/.git/worktrees/p9/HEAD"),
            "ref: refs/heads/b9\n",
        )
        .unwrap();
        let repos = ["perch", "web-2"];
        let at = |id: &str| worktrees(ws.to_str().unwrap(), id, &repos, &[]);
        assert_eq!(
            at("pitis-perch-9")[0].1.as_deref(),
            Some("b9"),
            "a relative gitdir is its folder's"
        );
        assert_eq!(
            at("pitis-perch-2").len(),
            1,
            "only <id>-<a repo it may work in>"
        );
        assert_eq!(
            at("pitis-perch-20"),
            [(
                ws.join(".worktrees/pitis-perch-20-perch")
                    .display()
                    .to_string(),
                Some("autopilot/pitis-perch-20-restore".to_string())
            )],
            "its own, not perch-2's"
        );
        assert_eq!(
            worktrees(ws.to_str().unwrap(), "pitis-perch-2", &[], &[]).len(),
            2,
            "no repos known: any <id>-<name>"
        );
        assert_eq!(
            at("fix-pitis-perch-29").len(),
            1,
            "a fix round's folder is its id"
        );
        let log = ws.join("run.jsonl");
        std::fs::write(
            &log,
            format!(
                r#"{{"type":"system","subtype":"init","cwd":"{}"}}"#,
                ws.display()
            ),
        )
        .unwrap();
        assert_eq!(
            run_page("pitis-perch-20", log.to_str().unwrap(), &repos, &[]).worktrees,
            at("pitis-perch-20"),
            "found in the folder it ran in"
        );
        let project = ws.join("personal checkout");
        let local = project.join(".blockodile/worktrees/pitis-perch-2-perch.aB234567");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join(".git"), "gitdir: missing").unwrap();
        let folders = [project.display().to_string()];
        let trees = worktrees(ws.to_str().unwrap(), "pitis-perch-2", &repos, &folders);
        assert_eq!(trees.len(), 2);
        assert!(trees.contains(&(local.display().to_string(), None)));
        assert_eq!(
            worktrees(local.to_str().unwrap(), "pitis-perch-2", &repos, &[]).len(),
            1
        );
        let managed = ws.join("repo/.blockodile/worktrees/issue-7-repo");
        std::fs::create_dir_all(&managed).unwrap();
        std::fs::write(managed.join(".git"), "gitdir: missing").unwrap();
        assert_eq!(
            run_page("issue-7", log.to_str().unwrap(), &[], &[]).worktrees,
            vec![(managed.display().to_string(), None)]
        );
        assert!(at("issue-7").is_empty());
        assert!(worktrees("/nowhere", "x", &repos, &[]).is_empty());
        std::fs::remove_dir_all(&ws).unwrap();
    }

    #[test]
    fn my_prs_read_as_the_menu_bar_app_showed_them() {
        let s = demo();
        let states: Vec<_> = s.mine.iter().map(|p| (p.number, pr_state(p))).collect();
        use PrState::*;
        assert_eq!(
            states,
            [
                (64, ChangesRequested),
                (66, Waiting),
                (57, Approved),
                (59, Draft)
            ]
        );
        let groups: Vec<(&str, Vec<u64>)> = (repo_groups(&s.mine).into_iter())
            .map(|(repo, prs)| (repo, prs.iter().map(|p| p.number).collect()))
            .collect();
        assert_eq!(
            groups,
            [
                ("acme/shop", vec![57, 64]),
                ("acme/storefront", vec![66, 59])
            ],
            "repos by their newest PR, then approved first"
        );
        assert_eq!(reviewer_counts(&s.mine[0]), [0, 1, 0, 1]);
        assert_eq!(
            reviewer_names(&s.mine[0]),
            "mira requested changes, theo asked"
        );
        assert_eq!(reviewer_counts(&s.mine[2]), [2, 0, 0, 0]);
        assert_eq!(reviewer_names(&s.mine[2]), "mira approved, theo approved");
        let ci: Vec<_> = s.mine.iter().map(ci_note).collect();
        assert_eq!(ci, [Some("CI failing"), Some("CI running"), None, None]);
        let without: Snapshot =
            serde_json::from_str(r#"{"paused":false,"nextTick":"10:00","items":[]}"#).unwrap();
        assert!(
            without.mine.is_empty(),
            "an autopilot.sh before `mine` still parses"
        );
        assert!(!without.mentions, "one before mentions (#119) has none");
        let with: Snapshot = serde_json::from_str(
            r#"{"paused":false,"mentions":true,"nextTick":"10:00","items":[{"id":"mention-acme-web-7","kind":"mention","status":"blocked","repo":"acme/web","number":7}]}"#,
        )
        .unwrap();
        assert!(with.mentions, "`json` says whether mentions are on");
        let m = &with.items[0];
        assert!(m.is_review(), "a mention runs in the reviews' lane");
        assert_eq!((m.noun(), m.label()), ("mention", "web #7".to_string()));
        let p = |repo: &str, number| MyPr {
            repo: repo.into(),
            number,
            ..Default::default()
        };
        let mixed = [p("z/web", 3), p("a/api", 2), p("z/web", 1)];
        let order: Vec<(&str, Vec<u64>)> = (repo_groups(&mixed).into_iter())
            .map(|(repo, prs)| (repo, prs.iter().map(|p| p.number).collect()))
            .collect();
        assert_eq!(
            order,
            [("z/web", vec![3, 1]), ("a/api", vec![2])],
            "repos by their newest PR, not by name; newest first within a state"
        );
        let odd: Snapshot = serde_json::from_str(
            r#"{"paused":false,"nextTick":"10:00","items":[],"mineAt":"10:01","mine":[
                {"repo":"a/b","number":1.5},
                {"repo":"a/b","number":2,"url":"https://x","title":"t","decision":null},
                {"repo":"a/b","number":3}]}"#,
        )
        .expect("an entry it can't read doesn't cost the snapshot");
        let kept: Vec<u64> = odd.mine.iter().map(|p| p.number).collect();
        assert_eq!(kept, [3], "it is skipped");
        assert_eq!(
            (odd.mine_at.as_str(), odd.mine_failed.as_str()),
            ("10:01", "")
        );
    }

    #[test]
    fn a_fix_round_is_in_the_reviews_lane_and_marks_its_pr() {
        let fix = |status: &str| Item {
            id: "fix-acme-api-91".into(),
            kind: "fix".into(),
            status: status.into(),
            repo: Some("acme/api".into()),
            number: Some(91),
            ..Item::default()
        };
        let i = fix("queued");
        assert!(
            in_lane(&i, 1),
            "the reviews' lane, as autopilot.sh counts it"
        );
        assert_eq!((i.label().as_str(), i.noun()), ("api #91", "fix round"));
        let pr = |repo: &str, number| MyPr {
            repo: repo.into(),
            number,
            ..Default::default()
        };
        let items = [fix("done"), fix("running")];
        assert_eq!(
            fix_for(&items, &pr("acme/api", 91)).map(|i| i.status.as_str()),
            Some("running")
        );
        assert!(
            fix_for(&items[..1], &pr("acme/api", 91)).is_none(),
            "a finished one isn't under way"
        );
        for status in ["paused", "flagged", "blocked"] {
            assert!(
                fix_for(&[fix(status)], &pr("acme/api", 91)).is_some(),
                "{status}: not over, so no Fix"
            );
        }
        assert!(
            fix_for(&items, &pr("acme/web", 91)).is_none(),
            "another repo's PR 91"
        );
    }

    #[test]
    fn a_title_gives_up_its_ticket_key_only_when_it_leads_it() {
        let cases = [
            (
                "[ABC-1103] — refactor(date): rename",
                (Some("ABC-1103"), "refactor(date): rename"),
            ),
            (
                "[ABC-968] - fix(search): log",
                (Some("ABC-968"), "fix(search): log"),
            ),
            ("[BLK-2] Dark mode", (Some("BLK-2"), "Dark mode")),
            (
                "BLK-139: Rate-limit checkout",
                (Some("BLK-139"), "Rate-limit checkout"),
            ),
            ("A1B-7 — Ok", (Some("A1B-7"), "Ok")),
            ("ABC-1 is broken", (None, "ABC-1 is broken")),
            ("[WIP] thing", (None, "[WIP] thing")),
            ("fix(x): y", (None, "fix(x): y")),
            ("[ABC-1]", (None, "[ABC-1]")),
            ("BLK-1 -1 bug", (None, "BLK-1 -1 bug")),
            ("BLK-1 — -1 bug", (Some("BLK-1"), "-1 bug")),
            ("Dark mode tokens", (None, "Dark mode tokens")),
        ];
        for (title, want) in cases {
            assert_eq!(split_key(title), want, "{title}");
        }
    }

    #[test]
    fn a_pr_reads_approved_only_when_it_could_merge_as_it_stands() {
        let pr = |decision: &str, mergeable: &str, reviews: &[(&str, &str)], commented| MyPr {
            decision: decision.into(),
            mergeable: mergeable.into(),
            reviewers: (reviews.iter())
                .map(|(l, s)| Reviewer {
                    login: (*l).into(),
                    state: (*s).into(),
                })
                .collect(),
            commented,
            ..Default::default()
        };
        use PrState::*;
        let ok = [("a", "APPROVED")];
        assert_eq!(pr_state(&pr("APPROVED", "MERGEABLE", &ok, 0)), Approved);
        let replies = pr("APPROVED", "MERGEABLE", &ok, 3);
        assert_eq!(
            pr_state(&replies),
            Approved,
            "thread replies don't hold it back"
        );
        let then_comment = [("a", "APPROVED"), ("b", "COMMENTED")];
        assert_eq!(
            pr_state(&pr("APPROVED", "MERGEABLE", &then_comment, 1)),
            Commented
        );
        assert_eq!(pr_state(&pr("APPROVED", "CONFLICTING", &ok, 0)), Conflicts);
        // A reviewer's change request counts where the repo requires no reviews (no decision).
        let asked = [("a", "CHANGES_REQUESTED")];
        assert_eq!(pr_state(&pr("", "MERGEABLE", &asked, 0)), ChangesRequested);
        // Without required reviews an approval is enough; with them, the decision decides.
        assert_eq!(pr_state(&pr("", "MERGEABLE", &ok, 0)), Approved);
        assert_eq!(
            pr_state(&pr("REVIEW_REQUIRED", "MERGEABLE", &ok, 0)),
            Waiting
        );
        assert_eq!(pr_state(&pr("", "MERGEABLE", &[], 2)), Commented);
        assert_eq!(pr_state(&pr("", "UNKNOWN", &[], 0)), NoReview);
        let draft = MyPr {
            is_draft: true,
            decision: "APPROVED".into(),
            ..Default::default()
        };
        assert_eq!(pr_state(&draft), Draft);
        assert_eq!(Action::Refresh.argv(None), ["refresh"]);
        assert_eq!(
            Action::Fix.argv(Some("acme/api#91")),
            ["fix-pr", "acme/api#91"]
        );
    }

    #[test]
    fn parses_the_json_command() {
        let s = demo();
        assert!(!s.paused);
        assert_eq!(s.next_tick.len(), 5, "HH:MM");
        assert_eq!(s.items.len(), 12);
        let running = item("BLK-142");
        assert_eq!(running.status, "running");
        let review = item("pr-acme-storefront-61");
        assert_eq!(
            (review.label().as_str(), review.number),
            ("storefront #61", Some(61))
        );
        assert_eq!(
            item("BLK-128").prs(),
            ["https://github.com/acme/shop/pull/57"]
        );
    }

    #[test]
    fn a_finished_item_whose_pr_ended_leaves_the_sidebar_until_finished_ones_are_shown() {
        let s: Snapshot = serde_json::from_str(
            r#"{"paused":false,"nextTick":"","items":[{"id":"A-1","kind":"ticket","status":"done","prEnded":"merged","session":"s1"},
                {"id":"A-2","kind":"ticket","status":"done","session":"s2"},
                {"id":"A-3","kind":"ticket","status":"queued","prEnded":"merged","session":"s3"},
                {"id":"R-1","kind":"review","status":"skipped","prEnded":"closed","session":"s4"}]}"#,
        )
        .unwrap();
        assert_eq!(
            heads(sidebar(&s.items, false)),
            ["A-2", "A-3"],
            "a retried one shows"
        );
        assert_eq!(heads(sidebar(&s.items, true)), ["A-1", "A-2", "A-3", "R-1"]);
    }

    /// The #56/#67 sequence (#68): ticket #56 opens PR #67, which is reviewed, fixed, reviewed again,
    /// fails a review, and is handed off. Each step is a snapshot of the engine's items.
    fn step(items: &str) -> Vec<Item> {
        let mut s: Snapshot = serde_json::from_str(&format!(
            r#"{{"paused":false,"nextTick":"","items":[{items}]}}"#
        ))
        .unwrap();
        mark_rounds(&mut s.items);
        s.items
    }

    const T56: &str = r#"{"id":"pitis-blockodile-56","kind":"ticket","key":"pitis/blockodile#56","title":"Show disk use","status":"done","session":"t","started":"2026-12-14T09:00:00Z","prs":["https://github.com/pitis/blockodile/pull/67"]}"#;

    fn round(id: &str, kind: &str, status: &str, at: &str) -> String {
        format!(
            r#"{{"id":"{id}","kind":"{kind}","repo":"Pitis/Blockodile","number":67,"title":"Show disk use","status":"{status}","session":"{id}-s","started":"2026-12-14T{at}Z","followup":"findings"}}"#
        )
    }

    #[test]
    fn a_ticket_its_reviews_and_fix_rounds_are_one_conversation_with_one_status() {
        let now = 0;
        let running = T56.replace(r#""status":"done""#, r#""status":"running""#);
        let running = running.replace(
            r#""prs":["https://github.com/pitis/blockodile/pull/67"]"#,
            r#""prs":[]"#,
        );
        let items = step(&running);
        let side = sidebar(&items, false);
        assert_eq!(heads(side.clone()), ["pitis-blockodile-56"]);
        assert_eq!(
            thread_name(&side[0], true),
            "#56 Show disk use",
            "no PR yet"
        );

        // The run opened PR #67, and its review waits to start: not ready for you yet.
        let rev = round(
            "findings-pitis-blockodile-67",
            "findings",
            "queued",
            "10:00:00",
        );
        let items = step(&format!("{T56},{rev}"));
        let side = sidebar(&items, false);
        assert_eq!(side.len(), 1, "one row through review, fixes and handoff");
        assert_eq!(thread_name(&side[0], true), "#56 Show disk use · PR #67");
        let active = thread_active(&side[0]);
        assert_eq!(
            (active.kind.as_str(), row_says(active, now).as_str()),
            ("findings", "Queued")
        );
        assert_eq!(
            row_needs(active),
            None,
            "no Review chip during automated work"
        );
        assert_eq!(
            waiting(items.iter(), 0),
            [0, 0, 0],
            "and nothing counted as waiting on you"
        );

        // The review found something; a fix round runs.
        let done = round(
            "findings-pitis-blockodile-67",
            "findings",
            "done",
            "10:00:00",
        );
        let fix = round("fix-pitis-blockodile-67", "fix", "running", "10:30:00");
        let items = step(&format!("{T56},{done},{fix}"));
        let side = sidebar(&items, false);
        assert_eq!(thread_active(&side[0]).kind, "fix");
        assert_eq!(row_mark(thread_active(&side[0])), Mark::Working);

        // Fixes pushed; the re-review runs (the same review item, queued anew).
        let fixed = round("fix-pitis-blockodile-67", "fix", "done", "10:30:00");
        let again = round(
            "findings-pitis-blockodile-67",
            "findings",
            "running",
            "11:00:00",
        );
        let items = step(&format!("{T56},{fixed},{again}"));
        let side = sidebar(&items, false);
        assert_eq!(
            thread_active(&side[0]).kind,
            "findings",
            "the re-review, not a stale ready"
        );
        assert_eq!(
            side[0].iter().map(|i| i.kind.as_str()).collect::<Vec<_>>(),
            ["ticket", "fix", "findings"],
            "its runs in the order they started"
        );
        assert_eq!(round_title(side[0][1], now), "Fix round · Fixes pushed");

        // The re-review failed: a real blocker, with the action that carries that run on.
        let failed = round(
            "findings-pitis-blockodile-67",
            "findings",
            "failed",
            "11:00:00",
        );
        let items = step(&format!("{T56},{fixed},{failed}"));
        let side = sidebar(&items, false);
        let active = thread_active(&side[0]);
        assert_eq!(active.id, "findings-pitis-blockodile-67");
        assert_eq!(row_needs(active), Some(Needs::Do(Action::Continue)));
        assert_eq!(
            waiting(items.iter(), 0),
            [0, 0, 1],
            "the stopped review, not a ready ticket too"
        );

        // Reviewed again and clean: handed off to you.
        let clean = round(
            "findings-pitis-blockodile-67",
            "findings",
            "done",
            "12:00:00",
        );
        let items = step(&format!("{T56},{fixed},{clean}"));
        let side = sidebar(&items, false);
        let active = thread_active(&side[0]);
        assert_eq!(active.id, "pitis-blockodile-56");
        assert_eq!(row_says(active, now), "PR #67 is ready for you");
        assert_eq!(row_needs(active), Some(Needs::Review));
        assert_eq!(waiting(items.iter(), 0), [0, 1, 0]);

        // Picked from the Queue or a Board by any of its runs, it is the same conversation.
        for id in [
            "fix-pitis-blockodile-67",
            "findings-pitis-blockodile-67",
            "pitis-blockodile-56",
        ] {
            assert_eq!(thread_of(&items, id).unwrap()[0].id, "pitis-blockodile-56");
        }
    }

    #[test]
    fn conversations_keep_other_tickets_prs_and_repositories_apart() {
        let other = r#"{"id":"pitis-blockodile-57","kind":"ticket","title":"Other","status":"running","session":"o"}"#;
        // PR #67 of another repository, no ticket here: a conversation of its own.
        let perch = r#"{"id":"findings-pitis-perch-67","kind":"findings","repo":"pitis/perch","number":67,"title":"Perch's","status":"done","session":"p"}"#;
        let perch_fix = r#"{"id":"fix-pitis-perch-67","kind":"fix","repo":"pitis/perch","number":67,"title":"Perch's","status":"queued"}"#;
        // A ticket with two PRs takes the rounds of both.
        let two = r#"{"id":"BLK-9","kind":"ticket","key":"BLK-9","title":"Both","status":"done","session":"b","prs":["https://github.com/pitis/hush/pull/3","https://github.com/pitis/hush/pull/4"]}"#;
        let fix4 = r#"{"id":"fix-pitis-hush-4","kind":"fix","repo":"pitis/hush","number":4,"status":"done","session":"f4"}"#;
        // A mention keeps its own chat, even on the ticket's PR.
        let mention = r#"{"id":"mention-1","kind":"mention","repo":"pitis/blockodile","number":67,"status":"done","session":"m"}"#;
        let items = step(&format!(
            "{T56},{other},{perch},{perch_fix},{two},{fix4},{mention}"
        ));
        let side = sidebar(&items, false);
        assert_eq!(
            heads(side.clone()),
            [
                "pitis-blockodile-56",
                "pitis-blockodile-57",
                "BLK-9",
                "mention-1",
                "findings-pitis-perch-67"
            ]
        );
        assert_eq!(side[2].len(), 2, "PR #4's fix round is BLK-9's");
        assert_eq!(thread_name(&side[2], true), "BLK-9 Both · 2 PRs");
        assert_eq!(thread_name(&side[4], true), "PR #67 Perch's");
        assert_eq!(thread_name(&side[4], false), "pitis/perch #67 Perch's");
        assert_eq!(
            thread_active(&side[4]).id,
            "fix-pitis-perch-67",
            "its waiting round"
        );
        assert!(ready_for_you(side[0][0]), "#56 isn't held by perch's #67");
        assert_eq!(
            pr_id("https://github.com/Pitis/Blockodile/pull/67/files"),
            Some(("github.com/pitis/blockodile".into(), 67))
        );
        assert_eq!(
            pr_id("https://gitlab.com/g/s/r/-/merge_requests/5"),
            Some(("gitlab.com/g/s/r".into(), 5))
        );
    }

    #[test]
    fn ambiguous_hosts_do_not_share_a_transcript() {
        let gitlab = T56
            .replace("github.com", "gitlab.com")
            .replace("/pull/", "/-/merge_requests/")
            .replace("pitis-blockodile-56", "other");
        let r = r#"{"id":"r","kind":"fix","repo":"pitis/blockodile","number":67,"status":"done"}"#;
        assert_eq!(threads(&step(&format!("{T56},{gitlab},{r}"))).len(), 3);
        assert_eq!(
            pr_id("https://gitlab.com/g/pull/123app/-/merge_requests/5"),
            Some(("gitlab.com/g/pull/123app".into(), 5))
        );
        assert_eq!(pr_id("https://github.com/g/r/pull/123app"), None);
    }

    #[test]
    fn gitlab_subgroups_and_mentions_dont_take_another_tickets_rounds() {
        // MR !5 in two GitLab projects with the same last two names; rounds carry the whole path
        // (`references.full`), one with its link and one without.
        let a = r#"{"id":"A","kind":"ticket","title":"A","status":"done","session":"a","started":"2026-12-14T09:00:00Z","prs":["https://gitlab.com/g/s/r/-/merge_requests/5"]}"#;
        let b = r#"{"id":"B","kind":"ticket","title":"B","status":"done","session":"b","started":"2026-12-14T09:00:00Z","prs":["https://gitlab.com/other/s/r/-/merge_requests/5"]}"#;
        let ra = r#"{"id":"findings-a","kind":"findings","repo":"g/s/r","number":5,"status":"running","session":"ra","started":"2026-12-14T10:00:00Z"}"#;
        let rb = r#"{"id":"fix-b","kind":"fix","repo":"other/s/r","number":5,"url":"https://gitlab.com/other/s/r/-/merge_requests/5","status":"done","session":"rb","started":"2026-12-14T10:00:00Z"}"#;
        // A mention on #56's PR after it opened comes first in the engine's list, with that PR in `prs`.
        let mention = r#"{"id":"mention-2","kind":"mention","repo":"pitis/blockodile","number":67,"status":"done","session":"m","prs":["https://github.com/pitis/blockodile/pull/67"]}"#;
        let fix = round("fix-pitis-blockodile-67", "fix", "running", "10:30:00");
        let items = step(&format!("{mention},{T56},{fix},{a},{b},{ra},{rb}"));
        let by = |id: &str| thread_of(&items, id).unwrap();
        assert_eq!(heads(vec![by("findings-a"), by("fix-b")]), ["A", "B"]);
        assert_eq!(by("mention-2").len(), 1, "a mention keeps its own chat");
        assert_eq!(by("fix-pitis-blockodile-67")[0].id, "pitis-blockodile-56");
        let t56 = by("pitis-blockodile-56")[0];
        assert!(!ready_for_you(t56), "its fix round runs");
        assert_eq!(row_says(t56, 0), "PR #67 is under review");
        assert_eq!(row_needs(t56), None);
        assert!(!ready_for_you(by("A")[0]), "A's own review runs");
        assert!(ready_for_you(by("B")[0]), "B isn't held by A's");
    }

    #[test]
    fn a_repository_named_pull_keeps_its_pr_route() {
        assert_eq!(
            pr_id("https://github.com/acme/pull/pull/67"),
            Some(("github.com/acme/pull".into(), 67))
        );
        assert_eq!(
            pr_id("https://gitlab.com/g/pull/-/merge_requests/5/diffs"),
            Some(("gitlab.com/g/pull".into(), 5))
        );
        let t = r#"{"id":"P-1","kind":"ticket","title":"P","status":"done","session":"t","prs":["https://github.com/acme/pull/pull/67"]}"#;
        let r = r#"{"id":"findings-acme-pull-67","kind":"findings","repo":"acme/pull","number":67,"status":"running","session":"r"}"#;
        let items = step(&format!("{t},{r}"));
        assert_eq!(
            thread_of(&items, "findings-acme-pull-67").unwrap()[0].id,
            "P-1"
        );
        assert!(!ready_for_you(&items[0]), "its review runs");
    }

    #[test]
    fn a_ticket_with_two_prs_doesnt_name_the_wrong_one_under_review() {
        let two = r#"{"id":"BLK-9","kind":"ticket","key":"BLK-9","title":"Both","status":"done","session":"b","prs":["https://github.com/pitis/hush/pull/3","https://github.com/pitis/hush/pull/4"]}"#;
        let fix4 = r#"{"id":"fix-pitis-hush-4","kind":"fix","repo":"pitis/hush","number":4,"status":"queued"}"#;
        let items = step(&format!("{two},{fix4}"));
        assert_eq!(row_says(&items[0], 0), "A PR is under review");
    }

    #[test]
    fn a_ticket_taken_over_stays_active_over_a_round_queued_meanwhile() {
        let held = T56.replace(r#""status":"done""#, r#""status":"done","pid":42"#);
        let queued = round(
            "findings-pitis-blockodile-67",
            "findings",
            "queued",
            "10:00:00",
        );
        let items = step(&format!("{held},{queued}"));
        let t = thread_of(&items, "pitis-blockodile-56").unwrap();
        assert_eq!(chat_order(&t).last().unwrap().kind, "ticket");
        assert_eq!(
            thread_active(&t).id,
            "pitis-blockodile-56",
            "its tab is live"
        );
    }

    #[test]
    fn a_ticket_resumed_after_its_rounds_reads_last_in_the_chat() {
        let resumed = T56.replace("09:00:00", "13:00:00");
        let fix = round("fix-pitis-blockodile-67", "fix", "done", "10:30:00");
        let items = step(&format!("{resumed},{fix}"));
        let t = thread_of(&items, "pitis-blockodile-56").unwrap();
        assert_eq!(
            t[0].kind, "ticket",
            "the conversation is still the ticket's"
        );
        let order: Vec<_> = chat_order(&t).iter().map(|i| i.kind.as_str()).collect();
        assert_eq!(order, ["fix", "ticket"]);
    }

    #[test]
    fn a_ticket_shows_in_the_sidebar_once_its_run_started() {
        let s: Snapshot = serde_json::from_str(
            r#"{"paused":false,"nextTick":"","items":[{"id":"A-1","kind":"ticket","status":"queued"},
                {"id":"A-2","kind":"ticket","status":"flagged"},
                {"id":"A-3","kind":"ticket","status":"skipped"},
                {"id":"A-4","kind":"ticket","status":"queued","session":"s4"},
                {"id":"A-5","kind":"ticket","status":"blocked","session":"s5"},
                {"id":"A-6","kind":"ticket","status":"done","ticketClosed":true},
                {"id":"A-7","kind":"ticket","status":"running"},
                {"id":"A-8","kind":"ticket","status":"failed"}]}"#,
        )
        .unwrap();
        assert_eq!(
            heads(sidebar(&s.items, true)),
            ["A-4", "A-5", "A-7"],
            "one that never ran is on the Board and the Queue; a queued one with a session is a continued \
             run, a running one is listed before its session is written, one that failed before it isn't"
        );
    }

    #[test]
    fn a_null_prs_and_unknown_fields_parse() {
        let s: Snapshot = serde_json::from_str(
            r#"{"paused":true,"nextTick":"10:05","lastTick":"","items":[{"id":"A-1","kind":"ticket","status":"done","prs":null,"cost":1.5,"recentAt":[]}]}"#,
        )
        .unwrap();
        assert!(s.paused);
        assert!(s.items[0].prs().is_empty());
    }

    #[test]
    fn every_status_has_its_mark() {
        let marks: Vec<(String, Mark)> = demo()
            .items
            .iter()
            .map(|i| (i.status.clone(), i.mark()))
            .collect();
        for (status, mark) in [
            ("running", Mark::Working),
            ("blocked", Mark::Waiting),
            ("paused", Mark::Paused),
            ("failed", Mark::Failed),
            ("flagged", Mark::Approval),
            ("done", Mark::Done),
            ("queued", Mark::Queued),
            ("cancelled", Mark::Off),
            ("skipped", Mark::Off),
        ] {
            assert!(
                marks.contains(&(status.to_string(), mark)),
                "{status} → {mark:?}"
            );
        }
    }

    #[test]
    fn sidebar_lists_tickets_then_reviews_newest_first() {
        let s = demo();
        let side = heads(sidebar(&s.items, false));
        assert_eq!(
            side,
            [
                "BLK-142",
                "BLK-150",
                "BLK-139",
                "BLK-131",
                "BLK-128",
                "BLK-120",
                "pr-acme-shop-55"
            ]
        );
    }

    #[test]
    fn an_item_shows_under_the_project_whose_repository_is_its_own() {
        let ticket = |key: &str| Item {
            key: Some(key.into()),
            ..Default::default()
        };
        let review = Item {
            kind: "review".into(),
            repo: Some("acme/api".into()),
            number: Some(62),
            ..Default::default()
        };
        // A remote typed in another case, a folder with no repository, and a second clone.
        let projects = [
            ("w1", Some("Acme/Web")),
            ("w2", None),
            ("w3", Some("acme/web")),
        ];
        assert_eq!(item_project(&ticket("acme/web#4"), &projects), Some("w1"));
        assert_eq!(
            item_project(&review, &projects),
            None,
            "a repository no project has"
        );
        assert_eq!(
            item_project(&review, &[("w9", Some("acme/api"))]),
            Some("w9")
        );
        // A Jira or Linear key names no repository: its pull request does, once it has one.
        let mut jira = ticket("BLK-142");
        assert_eq!(item_project(&jira, &projects), None);
        jira.prs = Some(vec!["https://github.com/acme/web/pull/30".into()]);
        assert_eq!(item_project(&jira, &projects), Some("w1"));
        assert_eq!(item_project(&Item::default(), &projects), None);
    }

    #[test]
    fn a_pull_request_s_link_names_its_repository_as_a_remote_does() {
        for (url, repo) in [
            ("https://github.com/acme/web/pull/30", Some("acme/web")),
            ("https://git.example.com/acme/app/pulls/1", Some("acme/app")),
            (
                "https://gitlab.example.com/group/sub/app/-/merge_requests/7",
                Some("sub/app"),
            ),
            (
                "https://bitbucket.org/acme/web/pull-requests/3",
                Some("acme/web"),
            ),
            ("https://example.com/pull/9", None),
            ("https://github.com/acme/web/issues/4", None),
            ("not a link", None),
        ] {
            assert_eq!(pr_repo(url), repo, "{url}");
        }
    }

    #[test]
    fn a_row_is_named_by_what_its_project_doesn_t_already_say() {
        let ticket = Item {
            key: Some("acme/web#4".into()),
            title: Some("Sort the orders".into()),
            ..Default::default()
        };
        let review = Item {
            kind: "review".into(),
            repo: Some("acme/shop".into()),
            number: Some(62),
            title: Some("Rate-limit checkout".into()),
            ..Default::default()
        };
        let fix = Item {
            kind: "fix".into(),
            ..review.clone()
        };
        let jira = Item {
            key: Some("BLK-142".into()),
            ..Default::default()
        };
        assert_eq!(row_name(&ticket, true), "#4 Sort the orders");
        assert_eq!(row_name(&ticket, false), "acme/web#4 Sort the orders");
        assert_eq!(row_name(&review, true), "Review #62 Rate-limit checkout");
        assert_eq!(row_name(&review, false), "shop #62 Rate-limit checkout");
        assert_eq!(row_name(&fix, true), "Fix #62 Rate-limit checkout");
        assert_eq!(row_name(&fix, false), "shop #62 Rate-limit checkout");
        assert_eq!(row_name(&jira, true), "BLK-142");
    }

    #[test]
    fn only_a_finished_ticket_with_an_open_pr_waits_on_your_review() {
        let pr = "https://github.com/acme/web/pull/30".to_string();
        let item = |kind: &str, status: &str| Item {
            kind: kind.into(),
            status: status.into(),
            prs: Some(vec![pr.clone()]),
            ..Default::default()
        };
        assert!(ready_for_you(&item("ticket", "done")));
        // Continue and Retry keep `prs`, and a BEHIND, BLOCKED or FAILED line carries its link too.
        for status in [
            "queued",
            "running",
            "paused",
            "behind",
            "blocked",
            "failed",
            "flagged",
            "skipped",
            "cancelled",
        ] {
            let i = item("ticket", status);
            assert_eq!(row_mark(&i), i.mark(), "{status} keeps its own mark");
            assert_ne!(row_needs(&i), Some(Needs::Review), "{status}");
        }
        let fix = item("fix", "done");
        assert_eq!(
            (row_says(&fix, 0), row_needs(&fix), row_mark(&fix)),
            ("Fixes pushed".into(), None, Mark::Done),
            "a fix round's pull request is your own"
        );
    }

    #[test]
    fn a_row_says_what_its_item_is_doing_and_what_it_needs_from_you() {
        let pr = "https://github.com/acme/web/pull/30".to_string();
        let with = |status: &str, edit: fn(&mut Item)| {
            let mut i = Item {
                kind: "ticket".into(),
                status: status.into(),
                ..Default::default()
            };
            edit(&mut i);
            i
        };
        let row = |i: &Item| (row_says(i, 0), row_needs(i), row_mark(i));
        assert_eq!(
            row(&with("blocked", |_| {})),
            (
                "Waiting for your answer".into(),
                Some(Needs::Reply),
                Mark::Waiting
            )
        );
        let mut ready = with("done", |_| {});
        ready.prs = Some(vec![pr.clone()]);
        assert_eq!(
            row(&ready),
            (
                "PR #30 is ready for you".into(),
                Some(Needs::Review),
                Mark::Review
            ),
            "a finished ticket's open pull request is yours, not a green dot"
        );
        let mut merged = ready.clone();
        merged.pr_ended = Some("merged".into());
        assert_eq!(row(&merged), ("PR merged".into(), None, Mark::Done));
        let mut reviewed = ready.clone();
        reviewed.kind = "review".into();
        assert_eq!(
            row(&reviewed),
            ("Reviewed".into(), None, Mark::Done),
            "a review's pull request waits on its author"
        );
        assert_eq!(
            row(&with("done", |_| {})),
            ("Done".into(), None, Mark::Done),
            "its record has no link: it may still have opened one"
        );
        // A stopped run: what its page offers first, and why in a few words.
        let mut gave_up = with("failed", |i| i.session = Some("s".into()));
        gave_up.note = Some(format!("FAILED {pr} could not reproduce it"));
        gave_up.prs = Some(vec![pr.clone()]);
        assert_eq!(
            row(&gave_up),
            (
                "Stopped: could not reproduce it".into(),
                Some(Needs::Do(Action::Continue)),
                Mark::Failed
            )
        );
        let mut died = with("failed", |_| {});
        died.note = Some("worker died".into());
        assert_eq!(
            row(&died),
            (
                "Stopped: its process ended".into(),
                Some(Needs::Do(Action::Retry)),
                Mark::Failed
            ),
            "nothing to continue without a session"
        );
        let behind = with("behind", |i| i.session = Some("s".into()));
        assert_eq!(
            row(&behind),
            (
                "Main moved: waits for your go".into(),
                Some(Needs::Do(Action::Continue)),
                Mark::Waiting
            ),
            "the go is on the row"
        );
        // The chip is the first button of the run's page, whatever that comes to be.
        for i in [&gave_up, &died, &behind] {
            let first = needs_you_actions(i).first().copied();
            assert_eq!(row_needs(i), first.map(Needs::Do));
        }
        let mut silent = with("failed", |_| {});
        silent.note = Some("no result marker (rc=1)".into());
        assert_eq!(
            row_says(&silent, 0),
            "Stopped: open it to see why",
            "its log may say (a model Claude Code doesn't know): the row can't read it"
        );
        assert_eq!(
            row_says(&with("failed", |_| {}), 0),
            "Stopped: open it to see why"
        );
        for (status, says) in [
            ("queued", "Queued"),
            ("paused", "Paused"),
            ("flagged", "Flagged: read it before it runs"),
            ("skipped", "Skipped"),
            ("cancelled", "Cancelled"),
            ("running", "Claude working"),
        ] {
            let i = with(status, |_| {});
            assert_eq!((row_says(&i, 0), row_needs(&i)), (says.into(), None));
        }
        assert_eq!(Needs::Do(Action::Continue).label(), "Continue");
    }

    #[test]
    fn a_ticket_s_checkboxes_are_its_checks_and_the_rest_its_text() {
        let text = "**Not built.** Customize offers S, M and L.\n\n- [ ] Drag the gap between two cards\n  * [x] The widths persist\n- [X] Cards can't shrink too far\n+ [ ] With a plus\n1. [x] Numbered\n- a plain bullet\n- [] not a box\n\nSee #12.";
        let (rest, checks) = spec_checks(text);
        assert_eq!(
            checks,
            [
                (false, "Drag the gap between two cards".to_string()),
                (true, "The widths persist".to_string()),
                (true, "Cards can't shrink too far".to_string()),
                (false, "With a plus".to_string()),
                (true, "Numbered".to_string()),
            ]
        );
        assert_eq!(
            rest,
            "**Not built.** Customize offers S, M and L.\n\n- a plain bullet\n- [] not a box\n\nSee #12."
        );
        assert_eq!(spec_checks(""), (String::new(), vec![]));
        assert_eq!(
            spec_checks("- [ ] é\r\n- [x] done\r\n"),
            (
                String::new(),
                vec![(false, "é".into()), (true, "done".into())]
            ),
            "a CRLF body"
        );
        // Not task items, and nothing to cut a character in two: all of it stays text.
        let not = "-\n- ok\n***\n- éé\n- [x\n-é[ ]\n- [ ]\n- [x](https://x) a link\n- [x]word\n> - [ ] quoted\na box [x] in a sentence";
        assert_eq!(spec_checks(not), (not.to_string(), vec![]));
    }

    #[test]
    fn only_the_ticket_s_own_checkboxes_are_its_checks() {
        // As `autopilot.sh ticket-text` prints it: the title, the body, then each comment.
        let text = "# Resize cards\n\nBody\n- [ ] a\n```\n- [ ] in code\n```\n- [x] b\n\n--- comment by bob:\n- [x] not the ticket's\nthanks";
        let (rest, checks) = spec_checks(text);
        assert_eq!(
            checks,
            [(false, "a".to_string()), (true, "b".to_string())],
            "not a comment's (anyone writes those), nor one quoted in a fence"
        );
        assert_eq!(
            rest,
            "Body\n```\n- [ ] in code\n```\n\n--- comment by bob:\n- [x] not the ticket's\nthanks",
            "the title line goes (the panel has it); the rest is still there to read"
        );
        assert_eq!(
            spec_checks("# Only a title"),
            (String::new(), vec![]),
            "a ticket with no text"
        );
    }

    #[test]
    fn a_ticket_s_text_is_read_once_and_again_only_when_it_moved_or_you_ask() {
        let none = None::<&SpecRead>;
        assert!(spec_due(true, false, none, "queued", false), "never read");
        assert!(
            !spec_due(false, false, none, "queued", true),
            "its panel closed"
        );
        assert!(
            !spec_due(true, true, none, "queued", true),
            "Autopilot's files wait for approval: it would refuse, and switch itself off"
        );
        let mut read = SpecRead {
            reading: true,
            status: "queued".into(),
            ..SpecRead::default()
        };
        assert!(
            !spec_due(true, false, Some(&read), "running", true),
            "one read at a time, asked or not"
        );
        read.landed(Ok("# T\n\nBody\n- [x] a".into()), 100);
        assert_eq!(
            (read.spec.clone(), read.reading),
            (Some(("Body".into(), vec![(true, "a".into())], 100)), false)
        );
        assert!(
            !spec_due(true, false, Some(&read), "queued", false),
            "the poll never asks twice"
        );
        assert!(
            spec_due(true, false, Some(&read), "queued", true),
            "Read again"
        );
        assert!(
            spec_due(true, false, Some(&read), "running", false),
            "its run started or stopped: its boxes may have moved"
        );
        // A read that fails leaves what was read, and isn't tried again by the poll.
        read.landed(Err("HTTP 401".into()), 200);
        assert_eq!(read.failed.as_deref(), Some("HTTP 401"));
        assert_eq!(
            read.spec.as_ref().map(|s| s.2),
            Some(100),
            "as of the last one"
        );
        assert!(!spec_due(true, false, Some(&read), "queued", false));
        read.landed(Ok("# T".into()), 300);
        assert_eq!(read.failed, None, "one that worked clears it");
    }

    #[test]
    fn the_spec_panel_opens_beside_the_first_ticket_once() {
        let mut offered = false;
        assert!(!offers_spec(false, &mut offered, false));
        assert!(!offered, "a session, or a ticket under a page: not spent");
        assert!(offers_spec(true, &mut offered, false));
        assert!(
            !offers_spec(true, &mut offered, false),
            "closed, it stays closed"
        );
        let mut offered = false;
        assert!(
            !offers_spec(true, &mut offered, true),
            "already open: opening it again would close it"
        );
        assert!(offered);
    }

    #[test]
    fn a_ticket_s_pull_request_chip_says_what_its_record_has() {
        let with = |status: &str, prs: &[&str], ended: Option<&str>| Item {
            status: status.into(),
            prs: Some(prs.iter().map(|p| p.to_string()).collect()),
            pr_ended: ended.map(String::from),
            ..Default::default()
        };
        let (a, b) = (
            "https://github.com/acme/web/pull/30",
            "https://github.com/acme/api/pull/7",
        );
        let chip = |i: &Item| {
            let (says, tone, link) = pr_chip(i);
            (says, tone, link.map(String::from))
        };
        assert_eq!(
            chip(&with("running", &[], None)),
            ("Not opened yet".into(), Tone::Over, None)
        );
        assert_eq!(
            chip(&with("done", &[], None)),
            ("None reported".into(), Tone::Over, None),
            "its last line named none: it may still have opened one"
        );
        assert_eq!(
            chip(&with("done", &[a], None)),
            (pr_label(a), Tone::Yours, Some(a.into()))
        );
        assert_eq!(
            chip(&with("failed", &[a], None)).1,
            Tone::Going,
            "only a finished run's is checked for having ended: not said to be open"
        );
        assert_eq!(
            chip(&with("done", &[a, b], None)).0,
            format!("{} +1", pr_label(a))
        );
        assert_eq!(
            chip(&with("done", &[a], Some("merged"))),
            (
                format!("{} merged", pr_label(a)),
                Tone::Over,
                Some(a.into())
            )
        );
        assert_eq!(
            chip(&with("done", &[a], Some("closed"))),
            (
                format!("{} closed", pr_label(a)),
                Tone::Over,
                Some(a.into())
            ),
            "closed without a merge: nothing waits on anyone, as its step line says it"
        );
    }

    #[test]
    fn a_ticket_s_step_line_says_where_it_stands() {
        let pr = Some(vec!["https://github.com/acme/web/pull/30".to_string()]);
        let item = |status: &str, ran: bool, prs: &Option<Vec<String>>, ended: Option<&str>| Item {
            kind: "ticket".into(),
            status: status.into(),
            session: ran.then(|| "s".into()),
            prs: prs.clone(),
            pr_ended: ended.map(String::from),
            ..Default::default()
        };
        let at = |status: &str, ran: bool, prs: &Option<Vec<String>>, ended: Option<&str>| {
            let line = steps(&item(status, ran, prs, ended), 0);
            let done = line.iter().filter(|s| matches!(s, Step::Done(_))).count();
            let now = line.iter().find_map(|s| match s {
                Step::Now(says, tone) => Some((says.clone(), *tone)),
                _ => None,
            });
            (done, now)
        };
        let now = |says: &str, tone| Some((says.to_string(), tone));
        // The whole line once: each step by name, in order.
        assert_eq!(
            steps(&item("done", true, &pr, None), 0),
            [
                Step::Done("Spec"),
                Step::Done("Work"),
                Step::Done("Pull request"),
                Step::Now("Review: your turn".into(), Tone::Yours),
                Step::Todo("Merged"),
            ]
        );
        assert_eq!(
            at("queued", false, &None, None),
            (0, now("Spec: queued", Tone::Going))
        );
        assert_eq!(
            at("queued", true, &None, None),
            (1, now("Work: queued to carry on", Tone::Going)),
            "queued again by a reply or Continue: not back at its spec"
        );
        assert_eq!(
            at("flagged", false, &None, None),
            (0, now("Spec: flagged, read it before it runs", Tone::Waits))
        );
        assert_eq!(
            at("running", true, &None, None),
            (1, now("Work: Claude working", Tone::Going))
        );
        assert_eq!(
            at("blocked", true, &None, None),
            (1, now("Work: waiting for your answer", Tone::Waits))
        );
        assert_eq!(
            at("paused", true, &None, None),
            (1, now("Work: paused", Tone::Waits))
        );
        assert_eq!(
            at("paused", false, &None, None),
            (0, now("Spec: paused", Tone::Waits)),
            "paused before it ever ran"
        );
        // A stopped run that already named its PR is still at the work, with that step ticked.
        assert_eq!(
            steps(&item("failed", true, &pr, None), 0),
            [
                Step::Done("Spec"),
                Step::Now("Work: stopped".into(), Tone::Waits),
                Step::Done("Pull request"),
                Step::Todo("Review"),
                Step::Todo("Merged"),
            ]
        );
        assert_eq!(
            at("behind", true, &pr, None),
            (2, now("Work: main moved, waits for your go", Tone::Waits))
        );
        assert_eq!(
            at("failed", true, &Some(vec![]), None),
            (1, now("Work: stopped", Tone::Waits))
        );
        assert_eq!(
            at("done", true, &None, None),
            (2, now("Pull request: none reported", Tone::Over)),
            "its last line named none: no more is known"
        );
        assert_eq!(
            at("done", true, &pr, Some("closed")),
            (2, now("Pull request: closed", Tone::Over)),
            "nothing waits on anyone"
        );
        assert_eq!(
            at("done", true, &pr, Some("merged")),
            (5, None),
            "every step behind it"
        );
        assert_eq!(
            at("skipped", true, &pr, Some("merged")),
            (5, None),
            "merged by you, then Continue marked it skipped: still merged"
        );
        assert_eq!(
            at("skipped", true, &None, None),
            (1, now("Work: skipped", Tone::Over))
        );
        assert_eq!(
            at("cancelled", false, &None, None),
            (0, now("Spec: cancelled", Tone::Over)),
            "it never ran"
        );
        assert_eq!(
            at("new-word", true, &None, None),
            (1, now("Work: new-word", Tone::Over)),
            "a status the window doesn't know, as it is"
        );
        assert_eq!(steps(&Item::default(), 0).len(), STEPS.len());
    }

    #[test]
    fn only_a_ticket_started_from_a_project_s_page_is_followed_by_its_key() {
        let url = "https://github.com/acme/web/issues/4";
        let board = [BoardTicket {
            key: "acme/web#4".into(),
            url: url.into(),
            ..Default::default()
        }];
        let key = |action, page, id| started(action, page, id, &board);
        assert_eq!(
            key(Action::Run, true, Some(url)).as_deref(),
            Some("acme/web#4")
        );
        assert_eq!(
            key(Action::Run, false, Some(url)),
            None,
            "a session's Board tab: you may be starting several"
        );
        assert_eq!(key(Action::Retry, true, Some(url)), None);
        assert_eq!(
            key(Action::Run, true, Some("acme-web-4")),
            None,
            "an item's id (the Queue's Start now) isn't a card"
        );
        assert_eq!(key(Action::Run, true, None), None);
    }

    #[test]
    fn items_land_in_the_menu_bar_panel_s_lists() {
        let s = demo();
        assert_eq!(
            ids(needs_you(&s.items)),
            ["pr-acme-storefront-61", "BLK-139", "BLK-131"]
        );
        assert_eq!(
            ids(up_next(&s.items)),
            ["BLK-150", "BLK-145", "BLK-147", "pr-acme-shop-62"],
            "a paused one in its place"
        );
        assert_eq!(
            ids(done(&s.items)),
            ["pr-acme-shop-55", "BLK-128", "BLK-120", "BLK-118"]
        );
    }

    #[test]
    fn a_ticket_behind_main_follows_the_tracker_as_nothing_runs() {
        let run = Item {
            kind: "ticket".into(),
            key: Some("r#1".into()),
            status: "behind".into(),
            ..Item::default()
        };
        let in_lane = |status: &str| {
            let lanes = board_lanes(
                &[board_ticket("r#1", status)],
                std::slice::from_ref(&run),
                Some("r"),
                "",
                "",
            );
            let lane = lanes.iter().find(|l| !l.tickets.is_empty()).unwrap();
            lane.name.clone()
        };
        assert_eq!(in_lane("Done"), "Done", "its PR merged in the browser");
        assert_eq!(in_lane("In Review"), "In Review", "dragged there");
        assert!(!run_going(&run));
    }

    #[test]
    fn a_running_ticket_says_how_long_and_what_its_doing() {
        let run = |started: Option<&str>, limit: Option<u64>, doing: Option<&str>| Item {
            status: "running".into(),
            started: started.map(Into::into),
            limit,
            doing: doing.map(Into::into),
            ..Item::default()
        };
        let at = "1970-01-01T00:00:00Z";
        let line = |i: &Item| run_line(i, 720);
        assert_eq!(
            line(&run(Some(at), Some(30), Some("Run the checks"))),
            "12m of 30m · Run the checks"
        );
        assert_eq!(
            line(&run(Some(at), Some(30), None)),
            "Claude working 12m of 30m"
        );
        assert_eq!(
            line(&run(Some(at), Some(0), Some("Fix it"))),
            "12m · Fix it",
            "no limit"
        );
        assert_eq!(line(&run(Some(at), None, None)), "Claude working 12m");
        assert_eq!(line(&run(None, Some(30), None)), "Claude working");
        assert_eq!(
            line(&run(Some(at), Some(30), Some(""))),
            "Claude working 12m of 30m",
            "json says \"\" until its first step"
        );
        assert_eq!(line(&run(None, None, Some(""))), "Claude working");
    }

    #[test]
    fn a_ticket_behind_main_waits_for_your_go() {
        let behind = Item {
            status: "behind".into(),
            session: Some("s".into()),
            ..Item::default()
        };
        assert_eq!(behind.mark(), Mark::Waiting);
        assert!(NEEDS_YOU.contains(&behind.status.as_str()));
        assert_eq!(
            needs_you_actions(&behind),
            [Action::Continue, Action::Skip],
            "Continue merges main and tests again; Retry would throw the finished work away"
        );
    }

    #[test]
    fn opening_a_session_carries_on_only_what_nothing_is_driving() {
        let run = |status: &str, session: Option<&str>| Item {
            status: status.into(),
            session: session.map(Into::into),
            ..Item::default()
        };
        for finished in ["done", "failed", "blocked", "behind", "paused", "skipped"] {
            assert!(takes_over(&run(finished, Some("s")), false), "{finished}");
        }
        assert!(
            !takes_over(&run("done", Some("s")), true),
            "it's in its tab already"
        );
        assert!(
            !takes_over(&run("running", Some("s")), false),
            "taking over would pause it"
        );
        assert!(
            !takes_over(&run("queued", Some("s")), false),
            "taking over would pause what's about to start"
        );
        assert!(
            !takes_over(&run("done", None), false),
            "no session to resume"
        );
    }

    #[test]
    fn needs_you_offers_what_the_menu_app_offers() {
        use Action::*;
        assert_eq!(
            needs_you_actions(&item("pr-acme-storefront-61")),
            [Approve, Retry, Skip]
        );
        assert_eq!(needs_you_actions(&item("BLK-131")), [Continue, Retry, Skip]);
        assert_eq!(
            needs_you_actions(&item("BLK-139")),
            [Retry, Skip],
            "a blocked run waits for an answer on the ticket: Continue would resume without it"
        );
        let no_session = Item {
            status: "failed".into(),
            ..Item::default()
        };
        assert_eq!(needs_you_actions(&no_session), [Retry, Skip]);
        assert_eq!(queue_actions(&item("BLK-145")), [Run, Skip]);
        assert_eq!(queue_actions(&item("BLK-150")), [Unpause, Skip]);
        assert!(queue_actions(&item("BLK-128")).is_empty());
    }

    #[test]
    fn an_item_offers_what_its_status_allows() {
        use Action::*;
        assert_eq!(
            item_actions(&item("pr-acme-storefront-61")),
            [Approve, Retry, Skip],
            "Needs you's"
        );
        assert_eq!(
            item_actions(&item("BLK-142")),
            [Pause, TakeOver],
            "a run can be paused, or taken over"
        );
        assert_eq!(
            item_actions(&item("BLK-145")),
            [Run, Skip],
            "the Queue's: no session yet"
        );
        assert_eq!(
            item_actions(&item("BLK-128")),
            [TakeOver],
            "a done run's session can be carried on"
        );
        assert_eq!(
            item_actions(&item("BLK-139")),
            [Retry, Skip, TakeOver],
            "a blocked run answered live"
        );
    }

    #[test]
    fn a_board_ticket_is_matched_by_its_key_not_its_id() {
        let held = Item {
            id: "acme-web-4".into(),
            key: Some("acme/web#4".into()),
            status: "queued".into(),
            ..Item::default()
        };
        let items = [held];
        assert_eq!(
            holding(&items, "acme/web#4").map(|i| i.id.as_str()),
            Some("acme-web-4")
        );
        assert!(holding(&items, "acme-web-4").is_none());
        assert_eq!(
            holding(&demo().items, "BLK-142").map(|i| i.status.as_str()),
            Some("running")
        );
    }

    #[test]
    fn its_tab_shows_while_a_run_or_a_take_over_holds_it() {
        let it = |status: &str, pid: Option<u64>| Item {
            status: status.into(),
            pid,
            ..Item::default()
        };
        assert!(it("running", Some(7)).shows_tab());
        assert!(it("paused", Some(7)).shows_tab(), "taken over");
        assert!(
            !it("blocked", None).shows_tab(),
            "a finished run's tab lingering on leaves the summary"
        );
    }

    #[test]
    fn each_action_runs_its_command() {
        use Action::*;
        let id = Some("BLK-1");
        for (action, command) in [
            (Approve, "approve"),
            (Continue, "continue"),
            (Retry, "retry"),
            (Skip, "skip"),
            (Run, "run"),
            (Unpause, "unpause"),
            (TakeOver, "takeover"),
            (TrustGuards, "trust-guards"),
            (Reply, "reply"),
        ] {
            assert_eq!(action.argv(id), [command, "BLK-1"]);
        }
        assert_eq!(
            OpenSession.argv(id),
            ["takeover", "BLK-1", "--if-idle"],
            "a run started since the last read goes on"
        );
        assert_eq!(Pause.argv(None), ["pause"]);
        assert_eq!(Resume.argv(None), ["resume"]);
        assert_eq!(MentionsOn.argv(None), ["mentions-on"]);
        assert_eq!(MentionsOff.argv(None), ["mentions-off"]);
        assert_eq!(MoveUp.argv(id), ["order", "BLK-1", "up"]);
        assert_eq!(MoveDown.argv(id), ["order", "BLK-1", "down"]);
    }

    #[test]
    fn the_queue_panel_runs_down_one_line() {
        let s = demo();
        let [earlier, now, next] = timeline(&s.items);
        assert_eq!(
            ids(earlier),
            [
                "BLK-118",
                "BLK-120",
                "BLK-128",
                "pr-acme-shop-55",
                "BLK-131"
            ],
            "what ran, oldest first: a stopped run and a PR for your review too, as the mock-up has them"
        );
        assert_eq!(
            ids(now),
            ["BLK-142", "pr-acme-storefront-61", "BLK-139"],
            "what runs, then what's held on you"
        );
        assert_eq!(ids(next), ids(up_next(&s.items)));
    }

    #[test]
    fn what_waits_on_you_is_never_folded_behind_show_earlier() {
        let at = |id: &str, status: &str, finished: Option<&str>| Item {
            id: id.into(),
            status: status.into(),
            finished: finished.map(Into::into),
            ..Item::default()
        };
        let items = [
            at("failed-early", "failed", Some("2026-11-01T09:00:00Z")),
            at("d1", "done", Some("2026-11-01T10:00:00Z")),
            at("d2", "done", Some("2026-11-01T11:00:00Z")),
            at("d3", "done", Some("2026-11-01T12:00:00Z")),
            at("flag", "flagged", None),
            at("odd", "a-status-the-window-doesnt-know", None),
        ];
        let [earlier, now, _] = timeline(&items);
        assert_eq!(ids(earlier.clone()), ["failed-early", "d1", "d2", "d3"]);
        assert_eq!(
            ids(now),
            ["flag", "odd"],
            "held, or a status it doesn't know: in sight"
        );
        let (rows, folded) = earlier_shown(&earlier, 2);
        assert_eq!(
            (ids(rows), folded),
            (vec!["failed-early", "d2", "d3"], 1),
            "the oldest that's over folds; the stopped run stays, however old"
        );
        let (rows, folded) = earlier_shown(&earlier, 30);
        assert_eq!((rows.len(), folded), (4, 0));
    }

    #[test]
    fn an_earlier_row_says_what_came_of_it_in_its_tone() {
        let at = |status: &str, ended: Option<&str>, kind: &str| Item {
            id: "x".into(),
            kind: kind.into(),
            status: status.into(),
            pr_ended: ended.map(Into::into),
            prs: Some(vec!["https://github.com/acme/shop/pull/49".into()]),
            note: Some("DONE https://x — 2 findings posted".into()),
            ..Item::default()
        };
        let says = |i: Item| earlier_says(&i);
        assert_eq!(
            says(at("done", Some("merged"), "ticket")),
            ("merged as PR #49".into(), Came::Over)
        );
        assert_eq!(
            says(at("done", Some("closed"), "ticket")),
            ("PR #49 closed".into(), Came::Over)
        );
        assert_eq!(
            says(at("done", None, "ticket")),
            ("PR #49 waits for your review".into(), Came::Yours)
        );
        assert_eq!(
            says(at("done", Some("merged"), "review")).0,
            "PR #49 merged",
            "a review's PR is someone else's: it merged, not \"as\" it"
        );
        assert_eq!(
            says(at("done", None, "review")),
            ("2 findings posted".into(), Came::Over)
        );
        let failed = Item {
            note: Some("FAILED its tests failed twice".into()),
            ..at("failed", None, "ticket")
        };
        assert_eq!(
            says(failed),
            ("stopped: its tests failed twice".into(), Came::Stopped)
        );
        assert_eq!(
            says(at("cancelled", None, "ticket")),
            ("cancelled".into(), Came::Over)
        );
        let accented = Item {
            note: Some("DONE Éxported the CSV".into()),
            ..at("done", None, "review")
        };
        assert_eq!(
            says(accented).0,
            "éxported the CSV",
            "no byte slicing of a wide first letter"
        );
        let wide = Item {
            kind: "ticket".into(),
            status: "skipped".into(),
            ..Item::default()
        };
        assert_eq!(says(wide).0, "skipped");
    }

    #[test]
    fn a_queue_row_names_its_ticket_short_and_its_run_by_minutes() {
        let i = |key: &str| Item {
            key: Some(key.into()),
            ..Item::default()
        };
        assert_eq!(short_key(&i("acme/storefront#41")), "storefront #41");
        assert_eq!(short_key(&i("MAY-1155")), "MAY-1155");
        let start = epoch("2026-11-01T10:00:00Z").unwrap();
        let run = |limit: Option<u64>| Item {
            started: Some("2026-11-01T10:00:00Z".into()),
            limit,
            ..Item::default()
        };
        assert_eq!(
            run_time(&run(Some(30)), start + 12 * 60),
            Some(("12 of 30 min".into(), Some(0.4)))
        );
        assert_eq!(
            run_time(&run(Some(0)), start + 12 * 60),
            Some(("12 min".into(), None))
        );
        assert_eq!(
            run_time(&run(Some(30)), start + 45 * 60).unwrap().1,
            Some(1.),
            "full, not past it"
        );
        assert_eq!(run_time(&Item::default(), start), None);
        let today = local(start).0;
        assert_eq!(
            gut_time("2026-11-01T10:00:00Z", today).len(),
            5,
            "today: HH:MM"
        );
        assert!(
            !gut_time("2026-10-02T10:00:00Z", today).contains(':'),
            "another day: its date"
        );
    }

    #[test]
    fn up_next_breaks_a_tie_by_id_as_the_engine_does() {
        let q = |id: &str| Item {
            id: id.into(),
            status: "queued".into(),
            queued: Some("2026-11-09T00:00:09Z".into()),
            ..Item::default()
        };
        let items = [q("pr-b"), q("pr-a"), q("pr-c")];
        assert_eq!(ids(up_next(&items)), ["pr-a", "pr-b", "pr-c"]);
    }

    #[test]
    fn a_dragged_row_moves_past_queued_ones_only() {
        let with = |id: &str, status: &str| Item {
            id: id.into(),
            status: status.into(),
            ..Item::default()
        };
        let items = [
            ("a", "queued"),
            ("b", "queued"),
            ("p", "paused"),
            ("c", "queued"),
            ("d", "queued"),
        ]
        .map(|(id, st)| with(id, st));
        let next: Vec<&Item> = items.iter().collect();
        assert_eq!(places_to(&next, "d", "a"), -3);
        assert_eq!(places_to(&next, "a", "c"), 2);
        assert_eq!(
            places_to(&next, "a", "p"),
            1,
            "beside the paused one, above it"
        );
        assert_eq!(places_to(&next, "d", "p"), -1, "beside it, below");
        assert_eq!(places_to(&next, "p", "a"), 0, "a paused one doesn't move");
    }

    #[test]
    fn a_reply_reaches_a_run_only_while_nothing_drives_its_session() {
        let item = |status: &str, session: bool| Item {
            status: status.into(),
            session: session.then(|| "s".to_string()),
            ..Default::default()
        };
        // What stopped with a session takes one: a question, a failure, main moving, a finished run.
        for status in ["blocked", "failed", "behind", "done", "paused"] {
            assert_eq!(reply_closed(&item(status, true)), None, "{status}");
        }
        let says = |i: &Item| reply_closed(i).unwrap_or_default();
        assert!(says(&item("running", true)).starts_with("It's running"));
        assert!(
            says(&item("queued", true)).starts_with("It's about to run"),
            "a reply or Continue's go already waits there: not written over"
        );
        let mut yours = item("paused", true);
        yours.pid = Some(42);
        assert!(
            says(&yours).starts_with("You took this session over"),
            "a headless turn would run behind your back"
        );
        assert!(says(&item("flagged", false)).starts_with("Nothing to reply to yet"));
        let mut over = item("done", true);
        (over.prs, over.pr_ended) = (Some(vec!["https://x/pull/1".into()]), Some("merged".into()));
        assert!(says(&over).starts_with("Its PR is over"));

        // The question is what the run wrote after BLOCKED, and only a blocked run's.
        let mut asked = item("blocked", true);
        asked.note = Some("BLOCKED Keep one reminder, or skip the ones the rule covers?".into());
        assert_eq!(
            question(&asked),
            Some("Keep one reminder, or skip the ones the rule covers?")
        );
        asked.status = "failed".into();
        assert_eq!(question(&asked), None);
        let mut bare = item("blocked", true);
        bare.note = Some("BLOCKED".into());
        assert_eq!(question(&bare), None, "nothing after the word");
    }

    #[test]
    fn a_ticket_s_enter_in_the_chat_replies_opens_or_waits() {
        let item = |status: &str| Item {
            status: status.into(),
            session: Some("s".into()),
            ..Default::default()
        };
        let blocked = item("blocked");
        // (in a tab, something in flight on it, text typed)
        assert_eq!(chat_enter(&blocked, false, false, true), Enter::Reply);
        assert_eq!(
            chat_enter(&blocked, false, false, false),
            Enter::Open,
            "nothing typed: its session opens live, as before"
        );
        assert_eq!(
            chat_enter(&blocked, false, true, true),
            Enter::Wait,
            "typed while its session opens: a headless reply would race the take-over"
        );
        assert_eq!(chat_enter(&blocked, false, true, false), Enter::Wait);
        assert_eq!(
            chat_enter(&item("running"), false, false, true),
            Enter::Wait,
            "a run takes no input"
        );
        // Queued, a reply would write over what waits there, and there is nothing to open either.
        assert_eq!(chat_enter(&item("queued"), false, false, true), Enter::Wait);
        // Its PR over: no reply, but its session still opens.
        let mut over = item("done");
        (over.prs, over.pr_ended) = (Some(vec!["https://x/pull/1".into()]), Some("merged".into()));
        assert_eq!(chat_enter(&over, false, false, true), Enter::Open);

        let mut pending = Pending::default();
        assert!(!pending.busy("T-1"));
        pending.start(Action::OpenSession, Some("T-1"));
        assert!(pending.busy("T-1"), "any action in flight on it");
        assert!(!pending.busy("T-2"));
    }

    #[test]
    fn a_reply_that_failed_comes_back_before_what_was_typed_meanwhile() {
        assert_eq!(restored("", "use A".into()), "use A");
        assert_eq!(restored("  \n", "use A".into()), "use A");
        assert_eq!(
            restored("and B", "use A".into()),
            "use A\nand B",
            "typed during the send: neither is dropped"
        );
    }

    #[test]
    fn every_item_is_on_the_queue_s_line_once_in_one_group() {
        let s = demo();
        let line = timeline(&s.items);
        let listed: usize = line.iter().map(Vec::len).sum();
        assert_eq!(listed, s.items.len(), "none twice, none left out");
        for i in &s.items {
            let n = (line.iter()).filter(|part| part.iter().any(|x| x.id == i.id));
            assert_eq!(n.count(), 1, "{}", i.id);
        }
        let of = |g: Group| ids(s.items.iter().filter(|i| queue_group(i) == g).collect());
        assert_eq!(of(Group::Answer), ["BLK-139"]);
        assert_eq!(
            of(Group::Review),
            ["BLK-128"],
            "a finished ticket whose PR is open; a finished review isn't yours to review"
        );
        assert_eq!(of(Group::Stopped), ["pr-acme-storefront-61", "BLK-131"]);
        assert_eq!(of(Group::Running), ["BLK-142"]);
        // Whatever the record says, one group: a status the window doesn't know is seen, not filed away.
        let with = |status: &str, pr: bool, ended: Option<&str>| Item {
            status: status.into(),
            prs: pr.then(|| vec!["https://github.com/acme/web/pull/7".into()]),
            pr_ended: ended.map(String::from),
            ..Item::default()
        };
        assert_eq!(queue_group(&with("behind", true, None)), Group::Stopped);
        assert_eq!(queue_group(&with("failed", true, None)), Group::Stopped);
        assert_eq!(
            queue_group(&with("done", true, Some("merged"))),
            Group::Done
        );
        assert_eq!(queue_group(&with("done", false, None)), Group::Done);
        assert_eq!(queue_group(&with("skipped", true, None)), Group::Done);
        assert_eq!(queue_group(&with("new-word", false, None)), Group::Stopped);
    }

    #[test]
    fn a_queue_row_says_why_it_is_there() {
        let mut s = demo();
        (s.at_once, s.paused) = ([1, 1], true);
        let says =
            |s: &Snapshot, id: &str| queue_says(s.items.iter().find(|i| i.id == id).unwrap(), s, 0);
        assert_eq!(
            says(&s, "BLK-139"),
            question(s.items.iter().find(|i| i.id == "BLK-139").unwrap()).unwrap(),
            "what the run asked, not only that it waits"
        );
        assert_eq!(
            says(&s, "BLK-147"),
            "Waiting: 1 of 1 running · tickets at once"
        );
        assert_eq!(
            says(&s, "pr-acme-shop-62"),
            "Waiting: starting by itself is off (the Queue's switch, or Start now) · PR by mihai",
            "why it waits, and whose pull request a review is"
        );
        s.paused = false;
        assert_eq!(says(&s, "pr-acme-shop-62"), "Queued · PR by mihai");
        assert!(says(&s, "BLK-128").ends_with("is ready for you"));
        let done = says(&s, "pr-acme-shop-55");
        assert!(
            done.contains(" · $0.66 · ") && done.ends_with("a typo in the redaction message"),
            "when, what it cost, and what it said it did: {done}"
        );
        assert!(!done.contains("PR by"), "{done}");
        // A run with no result line cost nothing known; a skipped one's old note isn't what it did.
        let mut odd = s.items[8].clone();
        (odd.cost, odd.status) = (Some(0.), "skipped".into());
        assert!(
            queue_says(&odd, &s, 0).ends_with(" · Skipped")
                && !queue_says(&odd, &s, 0).contains('$'),
            "{}",
            queue_says(&odd, &s, 0)
        );
        // While Autopilot's files wait for approval, nothing queued starts.
        let mut held_back = demo();
        held_back.guards.fresh = true;
        assert!(held_back.guards.waiting());
        assert_eq!(
            says(&held_back, "BLK-147"),
            "Waiting: Autopilot needs your approval"
        );
        assert_eq!(says(&s, "BLK-118"), row_says(&s.items[11], 0));
        assert_eq!(
            says(&s, "pr-acme-storefront-61"),
            "Needs approval: a pull request contains: --no-verify · PR by ana",
            "what was flagged, not only that it was"
        );
    }

    #[test]
    fn a_now_card_has_its_mock_ups_buttons_and_no_more() {
        let s = demo();
        let buttons = |id: &str| queue_buttons(s.items.iter().find(|i| i.id == id).unwrap());
        assert_eq!(
            buttons("pr-acme-storefront-61"),
            (Some("Read it"), vec![Action::Approve, Action::Skip]),
            "flagged: Approve, Read it, Skip, as drawn; Retry is on its page"
        );
        assert_eq!(
            buttons("BLK-139"),
            (Some("Reply"), vec![Action::Skip]),
            "Retry and Take over are on its page"
        );
        let stopped = Item {
            status: "blocked".into(),
            ..Item::default()
        };
        assert!(
            queue_buttons(&stopped).1.contains(&Action::Retry)
                || queue_buttons(&stopped).0.is_some(),
            "never a card with no way on"
        );
        assert_eq!(buttons("BLK-128").0, Some("Review"));
        assert_eq!(
            buttons("BLK-147"),
            (None, vec![Action::Run, Action::Skip]),
            "the same list as ⌘K's"
        );
        assert_eq!(buttons("BLK-142"), (None, vec![Action::Pause]), "a run");
    }

    #[test]
    fn what_waits_on_you_is_the_first_three_groups_and_the_sessions_asking() {
        let s = demo();
        assert_eq!(waiting(s.items.iter(), 0), [1, 1, 2]);
        assert_eq!(waiting(s.items.iter(), 2), [3, 1, 2], "sessions asking");
        // Paused, a finished review, a finished ticket with no PR: nothing waits on you there.
        let quiet = |i: &&Item| matches!(i.status.as_str(), "paused" | "done" | "skipped");
        let n = waiting(s.items.iter().filter(quiet), 0);
        assert_eq!(n, [0, 1, 0], "only the ticket whose PR is open");
        let odd = Item {
            status: "new-word".into(),
            ..Item::default()
        };
        assert_eq!(waiting([&odd].into_iter(), 0), [0, 0, 1]);
    }

    #[test]
    fn nothing_needs_you_is_said_only_of_a_state_that_was_read() {
        let mut s = demo();
        assert_eq!(nothing_waits(None, false), "Loading…");
        assert_eq!(nothing_waits(None, true), "Status unknown");
        assert_eq!(nothing_waits(Some(&s), false), "Nothing needs you");
        s.paused = false;
        assert_eq!(
            footer_says(Some(&s), false, [0, 0, 0]),
            ("Nothing needs you".into(), false)
        );
        assert_eq!(
            footer_says(Some(&s), false, [1, 0, 2]),
            ("1 question, 2 stopped".into(), true)
        );
        s.paused = true;
        assert_eq!(
            footer_says(Some(&s), false, [0, 0, 0]).0,
            "Nothing needs you · starting by itself is off",
            "said where the title bar said Stopped"
        );
        s.guards.fresh = true;
        assert_eq!(
            footer_says(Some(&s), false, [0, 0, 0]),
            (
                "Needs your approval · starting by itself is off".into(),
                true
            )
        );
        assert_eq!(
            footer_says(None, true, [1, 0, 0]),
            ("1 question".into(), true)
        );
    }

    #[test]
    fn a_ticket_closed_while_held_says_so_and_leaves_the_list() {
        let closed = Item {
            status: "skipped".into(),
            note: Some("Ticket closed".into()),
            ticket_closed: true,
            ..Item::default()
        };
        assert_eq!(row_says(&closed, 0), "Skipped: its ticket is closed");
        let ran = Item {
            session: Some("s".into()),
            ..closed.clone()
        };
        assert_eq!(
            reply_closed(&ran),
            Some("Its ticket is closed: nothing is left to carry on"),
            "never a PR it may not have had"
        );
        assert!(closed.is_over(), "over, as one whose PR ended");
        let skipped = Item {
            status: "skipped".into(),
            ..Item::default()
        };
        assert_eq!(row_says(&skipped, 0), "Skipped");
        assert!(
            !skipped.is_over(),
            "a Skip of yours stays until its PR ends"
        );
    }

    #[test]
    fn a_run_held_until_blockodile_is_installed_offers_install() {
        let held = |why: &str| Item {
            status: "queued".into(),
            wait: Some(why.into()),
            ..Item::default()
        };
        let not_installed = "Blockodile isn't installed on this machine (/x): run blockodile apply";
        assert_eq!(row_needs(&held(not_installed)), Some(Needs::Install));
        assert_eq!(Needs::Install.label(), "Install");
        let locked = "Claude Code's managed settings switch off the hooks a run carries (allowManagedHooksOnly or disableAllHooks): change them, or run sudo blockodile apply --lock to put the default's in their place";
        assert_ne!(
            row_needs(&held(locked)),
            Some(Needs::Install),
            "a Lock's settings: Install, as you, can't change them"
        );
        let running = Item {
            status: "running".into(),
            ..held(not_installed)
        };
        assert_eq!(row_needs(&running), None);
    }

    #[test]
    fn a_run_the_engine_holds_says_why_on_its_row_its_card_and_the_footer() {
        // autopilot.sh's own reasons, read from policy_why: a reworded one must still cut right.
        let script = include_str!("../../../autopilot.sh");
        let body = script.split("\npolicy_why() {\n").nth(1).unwrap();
        let body = body.split("\n}\n").next().unwrap();
        let reasons: Vec<&str> = (body.lines())
            .filter_map(|l| l.split("echo \"").nth(1)?.strip_suffix('"'))
            .collect();
        let held = |why: &str| Item {
            status: "queued".into(),
            wait: Some(why.into()),
            ..Item::default()
        };
        assert_eq!(
            (reasons.iter().map(|r| engine_wait(&held(r)).unwrap())).collect::<Vec<_>>(),
            [
                "Blockodile isn't installed on this machine",
                "Blockodile's status can't be read",
                "the installed Blockodile is older than this check",
                "this machine's rules.json can't be read",
                "Claude Code's managed settings switch off the hooks a run carries",
            ]
            .map(|r| format!("Waiting: {r}")),
            "{reasons:?}"
        );
        let mut s = demo();
        s.paused = true;
        let why = "Blockodile isn't installed on this machine (/x): run it";
        let i = s.items.iter_mut().find(|i| i.id == "BLK-147").unwrap();
        // A run's own note (a reply resumed it) doesn't hide the wait.
        (i.wait, i.note) = (Some(why.into()), Some("BLOCKED which one?".into()));
        let i = i.clone();
        let says = "Waiting: Blockodile isn't installed on this machine";
        assert_eq!(row_says(&i, 0), says, "not only Queued");
        assert_eq!(held_says(&i, &s), says, "ahead of the window's own reasons");
        assert_eq!(queue_says(&i, &s, 0), says);
        assert_eq!(
            footer_says(Some(&s), false, [0, 0, 1]),
            (
                "Runs wait: Blockodile isn't installed on this machine · 1 stopped · starting by itself is off".into(),
                true
            )
        );
        assert_eq!(
            footer_says(Some(&s), false, [0, 0, 0]),
            (
                "Runs wait: Blockodile isn't installed on this machine · starting by itself is off"
                    .into(),
                true
            ),
            "never beside Nothing needs you"
        );
        assert_eq!(
            nothing_waits(Some(&s), false),
            "Runs wait",
            "the sidebar's Queue row"
        );
        s.guards.fresh = true;
        assert_eq!(
            footer_says(Some(&s), false, [0, 0, 0]).0,
            "Runs wait: Blockodile isn't installed on this machine · Needs your approval · starting by itself is off",
            "the approval still asked for"
        );
        // Only the engine's snapshot says a run waits: an old "Waiting: " note outlives the wait.
        let stale = Item {
            wait: None,
            note: Some(format!("Waiting: {why}")),
            ..i.clone()
        };
        assert_eq!(
            (engine_wait(&stale), row_says(&stale, 0)),
            (None, "Queued".into())
        );
        let running = Item {
            status: "running".into(),
            ..i.clone()
        };
        assert_eq!(engine_wait(&running), None);
    }

    #[test]
    fn a_ticket_taken_off_the_list_stays_off_until_it_has_news_for_you() {
        let item = |status: &str, started: &str, finished: &str| Item {
            id: "acme-web-4".into(),
            status: status.into(),
            queued: Some("08:00".into()),
            started: Some(started.into()),
            finished: Some(finished.into()),
            ..Item::default()
        };
        let failed = item("failed", "09:00", "09:30");
        let off = BTreeMap::from([(failed.id.clone(), hide_stamp(&failed))]);
        assert!(hidden(&failed, &off), "a stopped ticket can be removed");
        assert!(!hidden(&failed, &BTreeMap::new()));
        assert!(
            !hidden(&item("queued", "09:00", "09:30"), &off)
                && !hidden(&item("running", "10:00", ""), &off),
            "retried (the menu bar's Retry still reaches it): a run never goes on unseen"
        );
        let mut yours = item("failed", "09:00", "09:30");
        yours.pid = Some(7);
        assert!(!hidden(&yours, &off), "a session you took over");
        assert!(
            hidden(&item("paused", "09:00", "09:30"), &off)
                && hidden(&item("skipped", "10:00", "10:30"), &off),
            "it neither runs nor waits on you: still off"
        );
        assert!(
            !hidden(&item("failed", "10:00", "10:30"), &off),
            "it stopped again, in a later run: news"
        );
        assert!(
            !hidden(&item("failed", "09:00", "09:45"), &off),
            "by when it stopped alone: a worker that died starts nothing anew"
        );
        assert!(
            !hidden(&item("blocked", "09:00", "09:30"), &off),
            "the same times, another status: it asks"
        );
        // What waits on you is the Queue's first three groups: a finished ticket whose PR opened too.
        let mut done = item("done", "10:00", "10:30");
        assert!(hidden(&done, &off), "finished with nothing for you");
        done.prs = Some(vec!["https://github.com/acme/web/pull/7".into()]);
        assert!(!hidden(&done, &off), "its PR is ready for your review");
        assert!(!hidden(&item("new-word", "10:00", ""), &off));
        // A review's record is made anew for each round, under the same id.
        let mut round = item("flagged", "", "");
        round.started = None;
        round.finished = None;
        let off_round = BTreeMap::from([(round.id.clone(), hide_stamp(&round))]);
        round.queued = Some("11:00".into());
        assert!(!hidden(&round, &off_round), "a later round, flagged again");
        let other = Item {
            id: "acme-web-5".into(),
            ..item("failed", "09:00", "09:30")
        };
        assert!(!hidden(&other, &off), "by its id");

        // What has news is back for good; what the read doesn't list is kept.
        let read = [item("failed", "10:00", "10:30"), other.clone()];
        assert_eq!(back(&read, &off), ["acme-web-4"]);
        assert!(back(&[other], &off).is_empty());
        assert!(
            back(std::slice::from_ref(&failed), &off).is_empty(),
            "nothing new"
        );

        assert!(
            hide_refused(&item("running", "09:00", ""))
                .is_some_and(|w| w.starts_with("It's running")),
        );
        assert!(
            hide_refused(&item("queued", "", "")).is_some_and(|w| w.starts_with("It's up next")),
            "Autopilot would start it by itself"
        );
        assert!(hide_refused(&yours).is_some_and(|w| w.starts_with("You took")));
        assert_eq!(hide_refused(&failed), None);
        assert_eq!(
            hide_refused(&item("paused", "", "")),
            None,
            "only you start it"
        );
        // Every record of the demo stays off at the next identical read, but those a run is on.
        for i in &demo().items {
            let off = BTreeMap::from([(i.id.clone(), hide_stamp(i))]);
            assert_eq!(hidden(i, &off), hide_refused(i).is_none(), "{}", i.id);
        }
        assert_eq!(remove_project_says("web", 0, 0), "Remove project: web");
        assert_eq!(
            remove_project_says("web", 1, 0),
            "Remove project: web (closes its session)"
        );
        assert_eq!(
            remove_project_says("web", 3, 2),
            "Remove project: web (closes its 3 sessions and its 2 shells)",
            "all that closes, said before it does"
        );
        assert_eq!(
            remove_project_says("web", 0, 1),
            "Remove project: web (closes its shell)"
        );
        // ⌘K lists a command once, the first row of it.
        let rows = vec![
            ("Open ticket · #4", 1),
            ("Copy", 2),
            ("Open ticket · web#4", 1),
        ];
        assert_eq!(once(rows, |r| &r.1), [("Open ticket · #4", 1), ("Copy", 2)]);
    }

    #[test]
    fn a_board_card_s_menu_is_what_it_can_do_now() {
        let card = |key: &str, status: &str, ready: bool| BoardTicket {
            key: key.into(),
            title: "T".into(),
            url: format!("https://github.com/{}", key.replace('#', "/issues/")),
            status: status.into(),
            assignee: String::new(),
            labels: String::new(),
            ready,
            done: false,
            mine: None,
            prs: vec![],
            repo: None,
        };
        let (todo, doing) = (
            card("acme/web#4", "Todo", true),
            card("acme/web#5", "QA", false),
        );
        let lanes = board_lanes(
            &[todo.clone(), doing.clone()],
            &[],
            Some("acme/web"),
            "",
            "",
        );
        let labels = |rows: Vec<(String, CardRow)>| -> Vec<String> {
            rows.into_iter().map(|(label, _)| label).collect()
        };
        assert_eq!(
            labels(card_rows(&todo, false, &lanes)),
            [
                "Start · #4",
                "Open details · #4",
                "Open ticket · #4",
                "Copy link · #4",
                "Move to QA · #4",
                "Move to In Progress · #4",
                "Move to In Review · #4",
                "Move to Done · #4",
            ],
            "every column but its own"
        );
        assert_eq!(
            card_rows(&todo, false, &lanes)[4].1,
            CardRow::Move("QA".into())
        );
        let held = labels(card_rows(&todo, true, &lanes));
        assert!(
            !held.contains(&"Start · #4".to_string()),
            "Autopilot is on it"
        );
        assert!(
            !labels(card_rows(&doing, false, &lanes)).contains(&"Start · #5".to_string()),
            "not in To do"
        );
        // A ticket the board doesn't show has nowhere to go; a link that isn't a web link isn't offered.
        assert!(moves("acme/web#9", &lanes).is_empty());
        assert_eq!(
            moves("acme/web#5", &lanes)[0],
            ("Move to To do · #5".to_string(), "To do".to_string())
        );
        // A column that holds several of the tracker's statuses has no one name to move to.
        let mut several = lanes.clone();
        several[1].status.clear();
        assert!(
            !moves("acme/web#5", &several)
                .iter()
                .any(|(_, column)| *column == several[1].name)
        );
        // A Jira ticket's key is its whole name.
        let jira = BoardTicket {
            key: "BLK-7".into(),
            ..todo.clone()
        };
        assert_eq!(card_rows(&jira, true, &[])[0].0, "Open details · BLK-7");
        let mut odd = todo.clone();
        odd.url = "file:///etc/passwd".into();
        assert_eq!(labels(card_rows(&odd, true, &[])), ["Open details · #4"]);
    }

    #[test]
    fn the_footer_counts_what_waits_on_you() {
        assert_eq!(
            waits_on_you([1, 4, 2]).as_deref(),
            Some("1 question, 4 pull requests to review, 2 stopped")
        );
        assert_eq!(
            waits_on_you([2, 1, 0]).as_deref(),
            Some("2 questions, 1 pull request to review")
        );
        assert_eq!(waits_on_you([0, 0, 1]).as_deref(), Some("1 stopped"));
        assert_eq!(waits_on_you([0, 0, 0]), None);
    }

    #[test]
    fn summary_drops_the_marker_and_links() {
        assert_eq!(
            item("BLK-128").summary().as_deref(),
            Some("cursor pagination on the orders list, tests green")
        );
        assert_eq!(
            Item {
                note: Some("DONE https://x.y/1".into()),
                ..Item::default()
            }
            .summary(),
            None
        );
        assert_eq!(
            Item {
                note: Some("BEHIND https://x.y/1 — main moved 3 commits".into()),
                ..Item::default()
            }
            .summary()
            .as_deref(),
            Some("main moved 3 commits")
        );
        assert_eq!(Item::default().summary(), None);
    }

    #[test]
    fn log_lines_read_like_the_tail_command() {
        let log = [
            r#"{"type":"system","subtype":"init"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Looking at\nthe tests"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"make check\nmore"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"src/a.ts"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Grep","input":{}}]}}"#,
            "not json",
            r#"{"type":"result","result":"AUTOPILOT: DONE"}"#,
        ]
        .join("\n");
        assert_eq!(
            log_lines(&log, 10),
            [
                "› Looking at the tests",
                "$ make check",
                "✎ src/a.ts",
                "· Grep",
                "■ AUTOPILOT: DONE"
            ]
        );
        assert_eq!(log_lines(&log, 2), ["· Grep", "■ AUTOPILOT: DONE"]);
    }

    #[test]
    fn a_pending_action_runs_once_until_a_later_read_lands() {
        let mut p = Pending::default();
        assert!(p.start(Action::Skip, Some("A")));
        assert!(
            !p.start(Action::Skip, Some("A")),
            "a double click runs it once"
        );
        assert!(p.start(Action::Skip, Some("B")));
        assert!(p.start(Action::Pause, None));
        p.landed(1);
        assert!(p.contains(Action::Skip, Some("A")), "still running");
        p.finish(Action::Skip, Some("A"), 3);
        p.landed(2);
        assert!(
            p.contains(Action::Skip, Some("A")),
            "that read started before it finished"
        );
        p.landed(3);
        assert!(!p.contains(Action::Skip, Some("A")));
        assert!(p.contains(Action::Skip, Some("B")));
        assert!(p.start(Action::Skip, Some("A")), "free again");
    }

    #[test]
    fn tail_reads_the_end_of_a_log_or_says_why_not() {
        let log = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/demo/state/logs/BLK-128-20261029-150200.jsonl"
        );
        assert!(tail(log, 256 * 1024).unwrap().contains("AUTOPILOT: DONE"));
        let page = run_page("BLK-128", log, &[], &[]);
        assert!(
            page.lines
                .last()
                .is_some_and(|l| l.contains("AUTOPILOT: DONE"))
        );
        assert!(
            page.story
                .result
                .is_some_and(|r| r.contains("AUTOPILOT: DONE"))
        );
        assert_eq!(tail(log, 16).unwrap().len(), 16, "only the end");
        let err = tail("/nonexistent/run.jsonl", 1024).unwrap_err();
        assert_eq!(
            run_page("x", "/nonexistent/run.jsonl", &[], &[]).lines,
            std::slice::from_ref(&err),
            "said"
        );
        assert!(
            err.starts_with("log unreadable: /nonexistent/run.jsonl: "),
            "{err}"
        );
    }

    #[test]
    fn config_value_reads_like_bash() {
        let text = "HERDR_SESSION=old\n# HERDR_SESSION=commented\nHERDR_SESSION=\"work\" # mine\nTICK_EVERY=300";
        assert_eq!(config_value("HERDR_SESSION", text).as_deref(), Some("work"));
        assert_eq!(config_value("MISSING", text), None);
    }

    #[test]
    fn the_board_waiting_leaves_out_what_autopilot_is_on() {
        let ticket = |key: &str| BoardTicket {
            key: key.into(),
            title: "A ticket".into(),
            url: "https://a.co/1".into(),
            status: "Todo".into(),
            ready: true,
            ..BoardTicket::default()
        };
        let item = |key: &str, status: &str| Item {
            id: key.into(),
            key: Some(key.into()),
            status: status.into(),
            ..Item::default()
        };
        let not_ready = BoardTicket {
            ready: false,
            ..ticket("a#5")
        };
        let tickets = [
            ticket("a#1"),
            ticket("a#2"),
            ticket("a#3"),
            ticket("a#4"),
            not_ready,
        ];
        let items = [
            item("a#1", "queued"),
            item("a#2", "done"),
            item("a#3", "running"),
        ];
        let keys: Vec<&str> = (board_waiting(&tickets, &items).iter())
            .map(|t| t.key.as_str())
            .collect();
        assert_eq!(keys, ["a#4"]);
    }

    fn board_ticket(key: &str, status: &str) -> BoardTicket {
        BoardTicket {
            key: key.into(),
            title: format!("About {key}"),
            url: format!("https://a.co/{key}"),
            status: status.into(),
            ready: status == "Todo" || status == "Open",
            done: status == "Done",
            ..BoardTicket::default()
        }
    }

    fn lane_keys(lanes: &[Lane]) -> Vec<(String, Vec<String>)> {
        (lanes.iter())
            .map(|l| {
                let keys = l.tickets.iter().map(|t| t.key.clone()).collect();
                (l.name.clone(), keys)
            })
            .collect()
    }

    #[test]
    fn the_board_shows_only_the_selected_project() {
        let k = |key: &str| board_ticket(key, "Todo");
        assert!(ticket_in_repo(&k("pitis/web#1"), Some("pitis/web"), ""));
        assert!(
            ticket_in_repo(&k("Pitis/Web#1"), Some("pitis/web"), ""),
            "the case differs"
        );
        assert!(!ticket_in_repo(
            &k("pitis/web#1"),
            Some("pitis/web-admin"),
            ""
        ));
        assert!(
            !ticket_in_repo(&k("pitis/web#1"), None, ""),
            "a folder with no repository"
        );
        assert!(
            ticket_in_repo(&k("ABC-3"), None, ""),
            "the Mac's Jira and Linear belong to none"
        );
        let t = [board_ticket("a/b#1", "Todo"), board_ticket("c/d#2", "Todo")];
        let lanes = board_lanes(&t, &[], Some("c/d"), "", "");
        assert_eq!(lanes[0].tickets.len(), 1);
        assert_eq!(lanes[0].tickets[0].key, "c/d#2");
        assert_eq!(board_open_count(&t, Some("c/d"), ""), 1);
        assert_eq!(ticket_short("c/d#2"), "#2");
        assert_eq!(ticket_short("ABC-3"), "ABC-3");
    }

    #[test]
    fn the_board_has_the_trackers_columns_in_order() {
        let t = [
            board_ticket("r#1", "In Review"),
            board_ticket("r#2", "Needs decision"),
            board_ticket("r#3", "Todo"),
            board_ticket("r#4", "Done"),
            board_ticket("r#5", "in review"),
            board_ticket("r#6", "Blocked"),
        ];
        let lanes = board_lanes(&t, &[], Some("r"), "", "");
        let got: Vec<(&str, usize)> = (lanes.iter())
            .map(|l| (l.name.as_str(), l.tickets.len()))
            .collect();
        assert_eq!(
            got,
            [
                ("Needs decision", 1),
                ("Blocked", 1),
                ("To do", 1),
                ("In Progress", 0),
                ("In Review", 2),
                ("Done", 1),
            ],
            "a column in another case is the same column"
        );
        assert_eq!(board_open_count(&t, Some("r"), ""), 5);
    }

    #[test]
    fn a_dropped_card_gets_the_trackers_own_name_for_the_column() {
        let lanes = |t: &[BoardTicket]| board_lanes(t, &[], None, "", "");
        let by_name = |l: &[Lane], n: &str| l.iter().find(|x| x.name == n).unwrap().status.clone();
        let jira = [board_ticket("A-1", "To Do"), board_ticket("A-2", "Closed")];
        let jira = [
            BoardTicket {
                ready: true,
                ..jira[0].clone()
            },
            BoardTicket {
                done: true,
                ..jira[1].clone()
            },
        ];
        let l = lanes(&jira);
        assert_eq!(by_name(&l, "To do"), "To Do");
        assert_eq!(by_name(&l, "Done"), "Closed");
        assert!(l.iter().find(|x| x.name == "To do").unwrap().ready);
        assert!(l.iter().find(|x| x.name == "Done").unwrap().done);
        assert_eq!(by_name(&lanes(&[]), "To do"), "Todo", "none shown yet");
        let status = |tickets: &[(&str, &str)], ready: bool| {
            let t: Vec<BoardTicket> = (tickets.iter())
                .map(|(k, s)| BoardTicket {
                    key: k.to_string(),
                    status: s.to_string(),
                    ready,
                    done: !ready,
                    ..BoardTicket::default()
                })
                .collect();
            let name = if ready { "To do" } else { "Done" };
            by_name(&lanes(&t), name)
        };
        assert_eq!(
            status(&[("A-1", "Won't Do"), ("A-2", "Done")], false),
            "Done",
            "the column's own name wins, whichever came first"
        );
        assert_eq!(
            status(&[("A-1", "Selected"), ("A-2", "To Do")], true),
            "To Do"
        );
        assert_eq!(
            status(&[("A-1", "Won't Do"), ("A-2", "Duplicate")], false),
            "",
            "several and none its name: a drop can't know which, and is refused"
        );
        assert_eq!(
            status(&[("A-1", "Shipped"), ("A-2", "Shipped")], false),
            "Shipped"
        );
    }

    #[test]
    fn only_a_running_ticket_advances_from_to_do() {
        let held = |status: &str| Item {
            id: "x".into(),
            kind: "ticket".into(),
            key: Some("r#1".into()),
            status: status.into(),
            ..Item::default()
        };
        let t = [board_ticket("r#1", "Todo")];
        let got = lane_keys(&board_lanes(&t, &[held("running")], Some("r"), "", ""));
        assert_eq!(got[1].1, ["r#1"]);
        assert!(got[0].1.is_empty());
        for status in [
            "queued",
            "paused",
            "skipped",
            "failed",
            "blocked",
            "flagged",
            "behind",
            "handoff",
            "cancelled",
            "done",
            "unknown",
        ] {
            let got = lane_keys(&board_lanes(&t, &[held(status)], Some("r"), "", ""));
            assert_eq!(got[0].1, ["r#1"], "{status}");
            assert!(got[1].1.is_empty(), "{status}");
        }
        assert!(run_going(&held("queued")));
    }

    #[test]
    fn mixed_board_tickets_keep_tracker_columns_and_order() {
        let tickets = [
            board_ticket("r#1", "Todo"),
            board_ticket("r#2", "Todo"),
            board_ticket("r#3", "Todo"),
            board_ticket("r#4", "Todo"),
            board_ticket("r#5", "Todo"),
            board_ticket("r#6", "In Review"),
            board_ticket("r#7", "Done"),
            board_ticket("r#8", "QA"),
            board_ticket("r#9", "In Progress"),
        ];
        let items = [
            ("r#1", "queued"),
            ("r#2", "running"),
            ("r#3", "paused"),
            ("r#4", "skipped"),
            ("r#5", "failed"),
            ("r#6", "running"),
            ("r#7", "running"),
            ("r#8", "running"),
            ("r#9", "queued"),
        ]
        .map(|(key, status)| Item {
            kind: "ticket".into(),
            key: Some(key.into()),
            status: status.into(),
            ..Item::default()
        });
        let got = lane_keys(&board_lanes(&tickets, &items, Some("r"), "", ""));
        assert_eq!(
            got,
            [
                ("QA".into(), vec!["r#8".into()]),
                (
                    "To do".into(),
                    vec!["r#1".into(), "r#3".into(), "r#4".into(), "r#5".into()]
                ),
                ("In Progress".into(), vec!["r#2".into(), "r#9".into()]),
                ("In Review".into(), vec!["r#6".into()]),
                ("Done".into(), vec!["r#7".into()]),
            ]
        );
    }

    #[test]
    fn check_says_how_many_can_start_and_how_many_are_yours() {
        assert_eq!(checked("{\"todo\":14,\"mine\":3}\n"), Ok((14, 3)));
        assert!(checked("Usage: autopilot.sh tick").is_err());
        assert!(checked("{}").is_err());
    }

    #[test]
    fn save_and_approve_approves_only_what_it_wrote() {
        let file = "/Users/a/.blockodile/settings.json";
        let entry = format!("{file}#autopilot");
        let g = |changed: &[&str], fresh, dropped| Guards {
            fresh,
            dropped,
            changed: changed.iter().map(|c| c.to_string()).collect(),
            ..Guards::default()
        };
        let wrote = serde_json::json!({"trackerByRepo": "a/b=jira:MAY"});
        let ok = |g: &Guards, now: &serde_json::Value| approvable(g, file, &wrote, now);
        assert!(ok(&g(&[&entry], false, false), &wrote));
        let run = serde_json::json!({"trackerByRepo": "a/b=jira:MAY", "permissionMode": "bypassPermissions"});
        assert!(
            !ok(&g(&[&entry], false, false), &run),
            "a run's key beside it"
        );
        assert!(!ok(&g(&[&entry, "autopilot.sh"], false, false), &wrote));
        assert!(!ok(
            &g(&["hooks/x-settings.json#autopilot"], false, false),
            &wrote
        ));
        assert!(
            !ok(&g(&[&entry], true, false), &wrote),
            "no record: all of it"
        );
        assert!(!ok(&g(&[&entry], false, true), &wrote), "a dropped guard");
        assert!(!ok(&g(&[], false, false), &wrote));
    }

    #[test]
    fn mine_is_what_s_assigned_to_you_and_what_autopilot_has() {
        let mut t = [
            board_ticket("r#1", "Todo"),
            board_ticket("r#2", "Todo"),
            board_ticket("r#3", "Todo"),
            board_ticket("r#4", "Todo"),
        ];
        (t[0].mine, t[1].mine, t[2].mine) = (Some(true), Some(false), Some(false));
        let held = Item {
            id: "x".into(),
            key: Some("r#3".into()),
            status: "done".into(),
            ..Item::default()
        };
        let got: Vec<_> = t
            .iter()
            .filter(|t| yours(t, std::slice::from_ref(&held)))
            .map(|t| &t.key)
            .collect();
        assert_eq!(
            got,
            ["r#1", "r#3", "r#4"],
            "r#4: an engine that doesn't say"
        );
        let json =
            r#"[{"key":"A-1","title":"t","url":"u","status":"To Do","assignee":"","mine":true}]"#;
        assert_eq!(parse_board(json).unwrap()[0].mine, Some(true));
    }

    #[test]
    fn finding_keeps_the_columns_and_the_matches() {
        let mut t = [
            board_ticket("r#1", "Todo"),
            board_ticket("r#2", "In Review"),
        ];
        t[1].labels = "Bug".into();
        let got = lane_keys(&board_lanes(&t, &[], Some("r"), " bug ", ""));
        assert_eq!(got.len(), 4);
        assert_eq!(got[0].1, Vec::<String>::new());
        assert_eq!(got[2].1, ["r#2"], "by label, in any case");
        assert_eq!(
            lane_keys(&board_lanes(&t, &[], Some("r"), "ABOUT R#1", ""))[0].1,
            ["r#1"]
        );
    }

    #[test]
    fn the_arrow_keys_walk_the_columns_with_cards() {
        let t = [
            board_ticket("r#1", "Todo"),
            board_ticket("r#2", "Todo"),
            board_ticket("r#3", "Todo"),
            board_ticket("r#4", "In Review"),
        ];
        let l = board_lanes(&t, &[], Some("r"), "", "");
        let step = |p, dx, dy| board_step(&l, p, dx, dy);
        assert_eq!(
            step(None, 1, 0).as_deref(),
            Some("r#1"),
            "nothing picked: the first"
        );
        assert_eq!(
            step(Some("gone"), 0, 1).as_deref(),
            Some("r#1"),
            "it left: the first"
        );
        assert_eq!(step(Some("r#1"), 0, 1).as_deref(), Some("r#2"));
        assert_eq!(
            step(Some("r#1"), 0, -1).as_deref(),
            Some("r#1"),
            "the top stops"
        );
        assert_eq!(
            step(Some("r#3"), 1, 0).as_deref(),
            Some("r#4"),
            "across, skipping an empty column, to its last"
        );
        assert_eq!(
            step(Some("r#4"), 1, 0).as_deref(),
            Some("r#4"),
            "the right edge stops"
        );
        assert_eq!(board_step(&[], None, 1, 0), None);
    }

    #[test]
    fn a_board_nobody_set_up_is_a_hint_and_a_failed_read_is_not() {
        let hint = |e| board_unset(e);
        assert_eq!(
            hint("no ticket tracker: set TICKETS in config.env"),
            Some("set TICKETS in config.env")
        );
        assert_eq!(
            hint("jira.sh: set JIRA_BOARD (config.env) or jiraBoard (settings.json): the number"),
            Some("set JIRA_BOARD (config.env) or jiraBoard (settings.json): the number")
        );
        assert_eq!(
            hint("github.sh: can't read a/b: set GH_TOKEN to log in"),
            None
        );
        assert_eq!(hint("HTTP 401"), None);
    }

    #[test]
    fn reads_the_board() {
        let json = r#"[{"key":"ABC-3","title":"Rate-limit","url":"https://a.co/browse/ABC-3","type":"Story","status":"To Do","assignee":""}]"#;
        let ticket = BoardTicket {
            key: "ABC-3".into(),
            title: "Rate-limit".into(),
            url: "https://a.co/browse/ABC-3".into(),
            status: "To Do".into(),
            assignee: "".into(),
            labels: "Story".into(),
            ..BoardTicket::default()
        };
        assert_eq!(parse_board(json).unwrap(), [ticket]);
        assert!(parse_board("[]").unwrap().is_empty());
        assert!(
            parse_board("not json")
                .unwrap_err()
                .starts_with("autopilot.sh board: ")
        );
    }

    #[test]
    fn only_one_copied_link_starts_work() {
        let link = "https://linear.app/acme/issue/ENG-3/fix-the-login";
        assert_eq!(copied_link(&format!("  {link}\n")).as_deref(), Some(link));
        assert_eq!(copied_link("see https://linear.app/acme/issue/ENG-3"), None);
        assert_eq!(copied_link("https://a.co/1 https://a.co/2"), None);
        assert_eq!(copied_link("http://a.co/1"), None);
    }

    #[test]
    fn github_issues_need_setting_up_without_a_tracker_or_the_repo() {
        assert!(issues_off("", "", "pitis/hush"), "no tracker");
        assert!(
            issues_off("", "pitis/hush", "pitis/hush"),
            "no tracker, the repo listed for reviews"
        );
        assert!(
            issues_off("github", "pitis/hush-admin", "pitis/hush"),
            "a name that only starts the same isn't it"
        );
        assert!(!issues_off("github", "pitis/web Pitis/Hush", "pitis/hush"));
        assert!(
            !issues_off("jira", "", "pitis/hush"),
            "another tracker's board"
        );
    }

    #[test]
    fn a_project_with_its_own_tracker_shows_only_its_own_tickets() {
        let mut jira = board_ticket("LS-3", "Todo");
        jira.repo = Some("acme/ls".into());
        let (mac, gh) = (
            board_ticket("ABC-1", "Todo"),
            board_ticket("pitis/web#1", "Todo"),
        );
        let own = "Acme/LS=jira:LS pitis/api=off";
        let shown = |t: &BoardTicket, repo| ticket_in_repo(t, repo, own);
        assert!(shown(&jira, Some("acme/ls")), "its own Jira project's");
        assert!(!shown(&jira, Some("pitis/web")), "not in another project");
        assert!(!shown(&jira, None), "nor in a folder with no repository");
        assert!(
            shown(&mac, Some("pitis/web")),
            "the Mac's Jira where a project has none of its own"
        );
        assert!(!shown(&mac, Some("acme/ls")), "never where it has");
        assert!(!shown(&mac, Some("pitis/api")), "nor where it's off");
        assert!(shown(&gh, Some("pitis/web")));
        assert_eq!(
            board_open_count(&[jira.clone(), mac.clone()], Some("acme/ls"), own),
            1
        );
        assert_eq!(own_tracker(own, "acme/ls"), Some("jira:LS"));
        assert_eq!(own_tracker(own, "pitis/web"), None);
        assert_eq!(project_tracker("github", own, "pitis/web"), "github");
        assert_eq!(project_tracker("github", own, "pitis/api"), "off");
        let read = parse_board(
            r#"[{"key":"LS-3","title":"t","url":"u","status":"To Do","assignee":"","repo":"acme/ls"}]"#,
        );
        assert_eq!(read.unwrap()[0].repo.as_deref(), Some("acme/ls"));
        // No Show GitHub issues for a project whose tickets come from elsewhere.
        let unset = Some(Err("github.sh: set REPOS (config.env) or repos".to_string()));
        let tracker = project_tracker("", "pitis/hush=jira:H", "pitis/hush");
        assert!(!issues_offered(
            &unset,
            "pitis/hush",
            true,
            false,
            tracker,
            "",
            "pitis/hush=jira:H"
        ));
    }

    #[test]
    fn the_offer_waits_for_what_the_board_has_to_say_first() {
        let t = |key: &str| BoardTicket {
            key: key.into(),
            ..BoardTicket::default()
        };
        let unset = || Some(Err("github.sh: set REPOS (config.env) or repos".to_string()));
        let offered = |board, github, waiting| {
            issues_offered(&board, "pitis/hush", github, waiting, "github", "", "")
        };
        assert!(offered(unset(), true, false), "a setting missing");
        assert!(offered(
            Some(Err("no ticket tracker: set TICKETS in config.env".into())),
            true,
            false
        ));
        assert!(
            offered(Some(Ok(vec![t("pitis/web#1")])), true, false),
            "only other repos' tickets"
        );
        assert!(
            !offered(Some(Ok(vec![t("Pitis/Hush#3")])), true, false),
            "its tickets show"
        );
        assert!(
            !offered(Some(Err("github.sh: needs the gh CLI".into())), true, false),
            "a failed read says so"
        );
        assert!(!offered(None, true, false), "the first read");
        assert!(!offered(unset(), true, true), "an approval or a read waits");
        assert!(!offered(unset(), false, false), "not on GitHub");
        assert!(
            !issues_offered(
                &unset(),
                "pitis/hush",
                true,
                false,
                "github",
                "pitis/hush",
                ""
            ),
            "set up"
        );
    }

    #[test]
    fn a_projects_tickets_come_from_its_own_tracker_and_the_others_keep_theirs() {
        use serde_json::json;
        let on = |now: Value, trackers: &str, repos: &str, choice: &str| {
            tracker_on(&now, trackers, repos, "pitis/hush", choice).unwrap()
        };
        assert_eq!(
            on(Value::Null, "", "", "github"),
            Some(json!({"trackerByRepo": "pitis/hush=github", "repos": "pitis/hush"})),
            "GitHub's Board reads the repos listed, so none listed lists it (the page says Autopilot \
             then works only there); the Mac's tracker stays as it is"
        );
        assert_eq!(
            on(Value::Null, "", "a/b", "github"),
            Some(json!({"trackerByRepo": "pitis/hush=github", "repos": "a/b pitis/hush"})),
            "listed where a list says where Autopilot works"
        );
        assert!(
            tracker_on(&Value::Null, "a/b=jira:ab", "", "pitis/hush", "off")
                .is_err_and(|e| e.contains("a/b=jira:ab")),
            "another's entry Autopilot can't read isn't written on: it would stop Autopilot"
        );
        assert_eq!(
            on(
                json!({"maxTickets": 2}),
                "a/b=jira:AB",
                "a/b c/d",
                "jira:HU"
            ),
            Some(json!({
                "maxTickets": 2,
                "trackerByRepo": "a/b=jira:AB pitis/hush=jira:HU",
                "repos": "a/b c/d pitis/hush",
            })),
            "listed where a list says where Autopilot works; what Autopilot reads comes along"
        );
        assert_eq!(
            on(Value::Null, "", "", "linear:ENG"),
            Some(json!({"trackerByRepo": "pitis/hush=linear:ENG"})),
            "none listed: still every repository"
        );
        assert_eq!(
            on(
                json!({"repos": ["a/b"]}),
                "Pitis/Hush=github a/b=off pitis/hush=off",
                "a/b",
                "github"
            ),
            Some(
                json!({"trackerByRepo": "pitis/hush=github a/b=off", "repos": ["a/b", "pitis/hush"]})
            ),
            "in its place, once; a list kept a list"
        );
        assert_eq!(
            on(Value::Null, "pitis/hush=github", "a/b", "off"),
            Some(json!({"trackerByRepo": "pitis/hush=off"})),
            "off: its tickets stop, its reviews don't"
        );
        assert_eq!(
            on(Value::Null, "pitis/hush=jira:HU", "", "jira:HU"),
            None,
            "already"
        );
        assert_eq!(
            on(Value::Null, "pitis/hush=github", "Pitis/Hush", "github"),
            None,
            "already, listed in another case"
        );
        assert!(tracker_on(&Value::from("x"), "", "", "pitis/hush", "off").is_err());
    }

    #[test]
    fn a_waiting_card_says_why() {
        let it = |id: &str, kind: &str, status: &str, manual| Item {
            id: id.into(),
            kind: kind.into(),
            status: status.into(),
            manual,
            ..Item::default()
        };
        let mut s = demo();
        s.items = vec![
            it("a", "ticket", "running", false),
            it("b", "ticket", "queued", true),
            it("c", "review", "queued", false),
        ];
        (s.at_once, s.paused) = ([1, 1], true);
        let says =
            |s: &Snapshot, id: &str| held_says(s.items.iter().find(|i| i.id == id).unwrap(), s);
        assert_eq!(says(&s, "b"), "Waiting: 1 of 1 running · tickets at once");
        assert_eq!(
            says(&s, "c"),
            "Waiting: starting by itself is off (the Queue's switch, or Start now)",
            "queued without you while the switch is off"
        );
        s.items[2].manual = true;
        assert_eq!(says(&s, "c"), "Blockodile: queued", "yours: it starts");
        (s.items[2].manual, s.paused) = (false, false);
        assert_eq!(
            says(&s, "c"),
            "Blockodile: queued",
            "the switch on: anyone's"
        );
        s.at_once = [0, 1];
        assert_eq!(says(&s, "b"), "Waiting: tickets at once is Off");
        s.items[0].status = "done".into();
        assert_eq!(says(&s, "a"), "Blockodile: done");
    }

    #[test]
    fn at_once_is_the_menu_bar_s_digit_else_settings_else_config_else_one() {
        let settings = serde_json::json!({"maxTickets": 2});
        let config = "MAX_TICKETS=3 # more\nMAX_REVIEWS=\"2\"\n";
        assert_eq!(
            at_once("MAX_TICKETS", "", &Value::Null, ""),
            1,
            "the default"
        );
        assert_eq!(
            at_once("MAX_REVIEWS", "", &Value::Null, config),
            2,
            "config.env's"
        );
        assert_eq!(
            at_once("MAX_TICKETS", "", &settings, config),
            2,
            "settings' over it"
        );
        let limits = "MAX_TICKETS=0\nMAX_TICKETS_OLD=3\nMAX_TICKETS=12\n";
        assert_eq!(
            at_once("MAX_TICKETS", limits, &settings, config),
            0,
            "limits.env's last single digit over both"
        );
        assert_eq!(
            at_once("MAX_TICKETS", "MAX_TICKETS=7\n", &settings, ""),
            3,
            "at most 3, as autopilot.sh caps it"
        );
    }

    #[test]
    fn a_limit_is_saved_on_its_own_line_and_nothing_else_moves() {
        let text = "# lanes\nMAX_REVIEWS=1\nMAX_TICKETS=2";
        assert_eq!(
            set_limit(text, "MAX_TICKETS", 0),
            "# lanes\nMAX_REVIEWS=1\nMAX_TICKETS=0\n"
        );
        assert_eq!(set_limit("", "MAX_REVIEWS", 3), "MAX_REVIEWS=3\n");
        assert_eq!(
            set_limit("MAX_TICKETS_OLD=1\n", "MAX_TICKETS", 2),
            "MAX_TICKETS_OLD=1\nMAX_TICKETS=2\n"
        );
    }

    #[test]
    fn the_done_tab_says_when_on_this_mac_s_clock_and_what_today_cost() {
        assert_eq!(epoch("2026-11-03T20:15:00Z"), Some(1793736900));
        assert_eq!(epoch("soon"), None);
        let noon = "2026-10-29T12:00:00Z";
        let (day, (h, m)) = local(epoch(noon).unwrap());
        assert_eq!(when(noon, day), Some((format!("{h:02}:{m:02}"), true)));
        let earlier = format!("{} Oct {h:02}:{m:02}", day.2);
        assert_eq!(when(noon, (2000, 1, 1)), Some((earlier, false)));
        let at = |status: &str, finished: &str, cost: f64| Item {
            status: status.into(),
            finished: Some(finished.into()),
            cost: Some(cost),
            ..Item::default()
        };
        let items = [
            at("done", noon, 1.5),
            at("cancelled", "2026-10-29T12:30:00Z", 0.25),
            at("failed", "2026-10-29T12:10:00Z", 2.0),
            at("done", "2026-10-26T12:00:00Z", 9.0),
        ];
        assert_eq!(
            today_done(&items, day),
            (2, 3.75),
            "done or cancelled today; every run that finished today cost"
        );
        assert_eq!(Action::Next.argv(None), ["next"]);
    }

    #[test]
    fn a_saved_limit_reads_back_and_the_other_sources_keep_their_values() {
        for n in 0..=3 {
            for old in [
                "MAX_TICKETS=2\nMAX_TICKETS=1\n",
                "MAX_TICKETS=12\nMAX_REVIEWS=2",
                "",
            ] {
                let saved = set_limit(old, "MAX_TICKETS", n);
                assert_eq!(
                    at_once("MAX_TICKETS", &saved, &Value::Null, ""),
                    n,
                    "{old:?}"
                );
            }
        }
        let settings = serde_json::json!({"maxReviews": 0, "maxTickets": 5});
        assert_eq!(
            at_once("MAX_REVIEWS", "", &settings, "MAX_REVIEWS=2"),
            0,
            "0 is a value"
        );
        assert_eq!(
            at_once("MAX_TICKETS", "", &settings, ""),
            5,
            "only limits.env is capped"
        );
        let whole = serde_json::json!({"maxTickets": 2.0});
        assert_eq!(
            at_once("MAX_TICKETS", "", &whole, ""),
            2,
            "jq's count takes 2.0"
        );
        assert_eq!(
            at_once("MAX_TICKETS", "MAX_TICKETS=2\r\n", &Value::Null, ""),
            1,
            "sed's [0-9]$ doesn't match before a \\r"
        );
    }

    #[test]
    fn run_now_fits_only_while_the_first_queued_item_s_lane_has_room() {
        let it = |id: &str, kind: &str, status: &str, queued: &str| Item {
            id: id.into(),
            kind: kind.into(),
            status: status.into(),
            queued: Some(queued.into()),
            ..Item::default()
        };
        let mut s = Snapshot {
            paused: true,
            mentions: true,
            next_tick: String::new(),
            items: vec![it("t1", "ticket", "running", "1")],
            mine: vec![],
            mine_at: String::new(),
            mine_failed: String::new(),
            at_once: [1, 1],
            tracker: String::new(),
            repos: String::new(),
            run_minutes_by_repo: None,
            review_rules_by_repo: None,
            review_skills_by_repo: None,
            tracker_by_repo: None,
            wiki_dir_by_repo: None,
            guards: Guards::default(),
            warn: None,
        };
        assert!(!next_fits(&s), "nothing queued");
        assert_eq!(next_lane(&s.items), None);
        s.items.push(it("t2", "ticket", "queued", "2"));
        s.items.push(it("r1", "review", "queued", "3"));
        assert!(!next_fits(&s), "t2 is first, and a ticket runs already");
        assert_eq!(next_lane(&s.items), Some(0), "t2, a ticket, is first");
        s.at_once = [2, 1];
        assert!(next_fits(&s), "room for a second ticket");
        s.at_once = [1, 1];
        s.items[2].queued = Some("0".into());
        assert!(next_fits(&s), "r1 is first now, and no review runs");
        assert_eq!(next_lane(&s.items), Some(1), "r1, a review, is first");
    }

    #[test]
    fn an_automation_s_run_is_in_neither_lane_and_its_own_is_of_one() {
        let it = |id: &str, kind: &str, status: &str, queued: &str| Item {
            id: id.into(),
            kind: kind.into(),
            status: status.into(),
            queued: Some(queued.into()),
            manual: true,
            ..Item::default()
        };
        let mut s = demo();
        (s.at_once, s.paused) = ([1, 1], false);
        s.items = vec![
            it("automation-a", "automation", "running", "1"),
            it("t1", "ticket", "queued", "2"),
        ];
        // The tickets' lane doesn't count it: the ticket starts beside it.
        assert!(!in_lane(&s.items[0], 0) && !in_lane(&s.items[0], 1));
        // The menu bar panel lists it on Tickets all the same.
        assert!(on_tab(&s.items[0], 0) && !on_tab(&s.items[0], 1));
        assert!(on_tab(&s.items[1], 0) && !on_tab(&s.items[1], 1));
        assert_eq!(held(&s.items[1], &s), None);
        assert!(next_fits(&s), "no ticket runs");
        // A second automation waits for the first, whatever Tickets at once says, on neither tab.
        s.items[1] = it("automation-b", "automation", "queued", "2");
        s.at_once = [3, 3];
        assert_eq!(
            held(&s.items[1], &s).unwrap(),
            "Waiting: 1 of 1 running · automations at once"
        );
        assert!(!next_fits(&s));
        assert_eq!(next_lane(&s.items), None);
        s.items[0].status = "done".into();
        assert!(next_fits(&s));
        // Its run starting or ending is news for the Automations page, not for the Board.
        let before = s.items.clone();
        s.items[1].status = "running".into();
        assert!(runs_moved("automation", &before, &s.items));
        assert!(!tickets_moved(&before, &s.items));
    }

    #[test]
    fn times_are_utc_and_read_on_this_mac_s_clock() {
        assert_eq!(
            epoch("2026-11-03T21:15:00+01:00"),
            None,
            "autopilot.sh writes UTC only"
        );
        let t = 1793736900;
        let out = std::process::Command::new("/bin/date")
            .args(["-r", &t.to_string(), "+%Y %m %d %H %M"])
            .output()
            .unwrap();
        let date: Vec<i32> = (String::from_utf8_lossy(&out.stdout).split_whitespace())
            .map(|n| n.parse().unwrap())
            .collect();
        let ((y, mo, d), (h, mi)) = local(t);
        assert_eq!(
            vec![y, mo, d, h, mi],
            date,
            "the system clock's own reading"
        );
    }

    #[test]
    fn the_menu_bar_says_the_hook_warning() {
        let mut s = demo();
        s.items.retain(|i| !NEEDS_YOU.contains(&i.status.as_str()));
        s.items
            .retain(|i| i.status != "running" && i.status != "queued");
        assert_eq!(state_text(Some(&s), false), "Idle · next check 09:45");
        let warn = "your own Claude Code sessions run without Blockodile's hook: run blockodile apply (Autopilot's runs carry it)";
        s.warn = Some(warn.into());
        assert_eq!(
            state_text(Some(&s), false),
            format!("Idle · next check 09:45 · {warn}")
        );
        assert_eq!(
            bar_icon(Some(&s), false),
            ("checkmark.circle.fill", Some(Tint::Green)),
            "a warning, not a wait: the icon stays"
        );
        let mut busy = demo();
        busy.warn = Some(warn.into());
        assert_eq!(
            state_text(Some(&busy), false),
            "Working on 1 · 3 need you",
            "what needs you comes first"
        );
        let snap: Snapshot =
            serde_json::from_str(r#"{"paused":false,"nextTick":"09:45","items":[],"warn":null}"#)
                .unwrap();
        assert_eq!(snap.warn, None);
    }

    #[test]
    fn the_menu_bar_icon_and_its_line_say_what_the_menu_bar_app_s_did() {
        let mut s = demo();
        assert_eq!(bar_icon(None, false), ("circle.dotted", None), "loading");
        assert_eq!(state_text(None, false), "Loading…");
        assert_eq!(state_text(None, true), "Status unknown");
        assert_eq!(
            bar_icon(Some(&s), true).0,
            "exclamationmark.triangle",
            "a failed read"
        );
        let needs = ("exclamationmark.circle.fill", Some(Tint::Yellow));
        assert_eq!(bar_icon(Some(&s), false), needs);
        assert_eq!(state_text(Some(&s), false), "Working on 1 · 3 need you");
        s.paused = true;
        assert_eq!(
            bar_icon(Some(&s), false),
            needs,
            "stopped, a failed run still shows"
        );
        assert_eq!(state_text(Some(&s), false), "Stopped · 3 need you");
        s.paused = false;
        s.items
            .retain(|i| !NEEDS_YOU.contains(&i.status.as_str()) || i.id == "BLK-139");
        assert_eq!(state_text(Some(&s), false), "Working on 1 · 1 needs you");
        s.items.retain(|i| i.id != "BLK-139");
        assert_eq!(
            bar_icon(Some(&s), false),
            ("airplane.departure", None),
            "running"
        );
        s.paused = true;
        assert_eq!(bar_icon(Some(&s), false), ("pause.circle", None));
        assert_eq!(state_text(Some(&s), false), "Stopped");
        s.paused = false;
        s.items.retain(|i| i.status != "running");
        assert_eq!(bar_icon(Some(&s), false), ("airplane", None), "queued only");
        assert_eq!(state_text(Some(&s), false), "Idle · next check 09:45");
        s.items.retain(|i| i.status != "queued");
        assert_eq!(
            bar_icon(Some(&s), false),
            ("checkmark.circle.fill", Some(Tint::Green))
        );
    }

    #[test]
    fn a_run_card_has_what_the_menu_bar_app_s_did() {
        let run = item("BLK-142");
        assert_eq!(run.doing.as_deref(), Some("Run the orders tests"));
        assert_eq!(
            (run.steps.as_ref().map(Vec::len), run.step),
            (Some(7), Some(3))
        );
        assert_eq!(
            run.recent
                .as_ref()
                .zip(run.recent_at.as_ref())
                .map(|(r, a)| (r.len(), a.len())),
            Some((5, 5))
        );
        let started = epoch(run.started.as_deref().unwrap()).unwrap();
        assert_eq!(elapsed(started, started + 59), "0m");
        assert_eq!(elapsed(started, started + 12 * 60 + 5), "12m");
        assert_eq!(
            elapsed(started, started + 65 * 60),
            "1h 5m",
            "the menu bar app's own"
        );
        let steps: Vec<String> = ["Code", "Checks", "Push"].map(String::from).into();
        let marks = |at| step_marks(&steps, at);
        let said = |at| {
            marks(at)
                .into_iter()
                .map(|(n, m)| format!("{n}:{m:?}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            said(2),
            ["✓:Done", "Checks:Working", "·:Idle"],
            "done, by name, to come"
        );
        assert_eq!(said(0)[0], "Code:Working", "starting: the first");
        assert!(
            marks(3).iter().all(|(_, m)| *m == Mark::Done),
            "at the last, as the app: all done"
        );
    }
}

//! `blockodile herdr`: the agent's Board, Queue and Reviews from a terminal, one command at a time or as
//! a page (`view`).

use crate::engine::{as_root, engine_name, run_engine};
use crate::js::{self, re};
use crate::json::{array_of, as_text, parse_json, str_of, stringify, text_of};
use crate::places::{agent_config, agent_state, engine, home, set};
use crate::run::{MOST, ask, err, hand_over, out};
use crate::time;
use serde_json::{Value, json};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

const PAGES: [&str; 3] = ["Board", "Queue", "Reviews"];
const HELP: &str = "\
Board    add <link> · ticket-text <key> · move <key> <status> · check <tracker> <repo>
Queue    start <id> · next · pause [id] · resume · unpause <id> · retry <id> · order <id> up|down
Runs     show · focus · tail · reply · approve · skip · cancel · remove · takeover · continue · deliver   <id>
Reviews  findings · report · fix-pr · sync · diff · ready · qa · merge   <owner/repo#number>
Tools    scan · refresh (may start jobs) · doctor · clone · usage · disk · cleanup · wiki · automation
Setup    projects · settings · config · rules · guards · mentions-on · mentions-off
Rows     @1 selects the first visible entry, e.g. start @1 or show @1
View     /search · / clears · [ previous · ] next · Enter reload · q close tab
";
const COMMANDS: [&str; 22] = [
    "add",
    "next",
    "unpause",
    "order",
    "focus",
    "takeover",
    "cleanup",
    "deliver",
    "fix-pr",
    "sync",
    "scan",
    "refresh",
    "reconcile",
    "recover",
    "doctor",
    "clone",
    "board",
    "ticket-text",
    "move",
    "check",
    "mentions-on",
    "mentions-off",
];
const FIELDS: [&str; 14] = [
    "id", "key", "title", "status", "kind", "model", "note", "doing", "wait", "worktree", "url",
    "prs", "started", "finished",
];

/// Text from a tracker or the engine, without the characters a terminal would obey.
fn clean(text: &str) -> String {
    re!(r"[\p{Cc}\p{Cf}]", "u")
        .replace_all(text, |_| " ".into())
        .into_owned()
}

fn cleaned(v: &Value, key: &str) -> String {
    clean(&text_of(v, key))
}

/// What the engine answers, as JSON.
fn read(args: &[&str]) -> Result<Value> {
    let said = ask(
        Command::new(engine()).args(args),
        b"",
        Duration::from_secs(45),
        MOST,
    )
    .map_err(|e| {
        if e.is_missing() {
            "the agent isn't installed: run blockodile apply".into()
        } else {
            e.to_string()
        }
    })?;
    if !said.ok() {
        let why = [said.error(), said.text()]
            .into_iter()
            .find(|s| !s.is_empty());
        return Err(clean(&why.unwrap_or_else(|| "Engine unavailable".into())));
    }
    parse_json(&said.text()).ok_or_else(|| "The engine sent no JSON".into())
}

/// What a page's row stands for: an item's id, a PR, or a ticket.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    Id(String),
    Ticket {
        link: String,
        key: String,
        /// Its item here, when it has one.
        local: Option<String>,
    },
}

/// A page's rows: what each stands for, and its text.
fn rows(page: &str, snapshot: &Value, board: &[Value]) -> Vec<(Target, String)> {
    let row = |target: Target, label: Vec<String>| {
        let label: Vec<String> = label
            .iter()
            .filter(|l| !l.is_empty())
            .map(|l| clean(l))
            .collect();
        (target, label.join("   "))
    };
    let items = array_of(snapshot, "items");
    if page == "Board" {
        return board
            .iter()
            .map(|t| {
                let key = text_of(t, "key");
                let local = items
                    .iter()
                    .find(|i| str_of(i, "kind") == "ticket" && text_of(i, "key") == key);
                let status = Some(text_of(t, "status")).filter(|s| !s.is_empty());
                let ready = t.get("ready") == Some(&Value::Bool(true));
                let status = status.unwrap_or_else(|| if ready { "ready" } else { "open" }.into());
                row(
                    Target::Ticket {
                        link: text_of(t, "url"),
                        key: key.clone(),
                        local: local.map(|i| text_of(i, "id")),
                    },
                    vec![status, key, text_of(t, "title")],
                )
            })
            .collect();
    }
    let rank = |i: &Value| {
        [
            "running", "flagged", "blocked", "failed", "queued", "paused", "handoff",
        ]
        .iter()
        .position(|s| *s == str_of(i, "status"))
        .unwrap_or(10)
    };
    let order = |i: &Value| i.get("rank").and_then(Value::as_f64).unwrap_or(0.0);
    let mut shown: Vec<&Value> = items
        .iter()
        .filter(|i| page == "Queue" || matches!(str_of(i, "kind"), "review" | "fix" | "findings"))
        .collect();
    shown.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then_with(|| {
            if str_of(a, "status") != "queued" || str_of(b, "status") != "queued" {
                return std::cmp::Ordering::Equal;
            }
            text_of(a, "queued")
                .cmp(&text_of(b, "queued"))
                .then_with(|| order(a).total_cmp(&order(b)))
                .then_with(|| text_of(a, "id").cmp(&text_of(b, "id")))
        })
    });
    let items = shown.into_iter().map(|i| {
        let said = ["wait", "doing", "note", "title"].map(|k| text_of(i, k));
        let said = said.into_iter().find(|s| !s.is_empty()).unwrap_or_default();
        let id = text_of(i, "id");
        let label = vec![text_of(i, "status"), id.clone(), text_of(i, "model"), said];
        row(Target::Id(id), label)
    });
    if page == "Queue" {
        return items.collect();
    }
    let mine = array_of(snapshot, "mine").iter().map(|p| {
        let pr = format!("{}#{}", text_of(p, "repo"), text_of(p, "number"));
        let draft = p.get("isDraft") == Some(&Value::Bool(true));
        let label = vec![
            if draft { "draft" } else { "open" }.into(),
            pr.clone(),
            text_of(p, "ci"),
            text_of(p, "decision"),
            text_of(p, "title"),
        ];
        row(Target::Id(pr), label)
    });
    mine.chain(items).collect()
}

/// A typed line as a command, with `@1` as what that row stands for.
fn line_args(line: &str, targets: &[Target]) -> Result<Vec<String>> {
    let mut args: Vec<String> = js::words(line).map(Into::into).collect();
    let command = args.first().cloned().unwrap_or_default();
    if let Some(row) = args.get(1).and_then(|a| re!(r"^@(\d+)$").exec(a)) {
        let at = row
            .text(1)
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1));
        let target = match at.and_then(|n| targets.get(n)) {
            None => None,
            Some(Target::Id(id)) => Some(id.clone()),
            Some(Target::Ticket { link, key, local }) => match command.as_str() {
                "add" if !link.starts_with("https://") => return Err("Missing ticket link".into()),
                "add" => Some(link.clone()),
                "remove" => local.clone(),
                "move" | "ticket-text" => Some(key.clone()),
                _ => return Err("Use add, remove, move or ticket-text on a Board row".into()),
            },
        };
        let valid = target.filter(|t| !t.is_empty() && clean(t) == *t);
        args[1] = valid.ok_or("Select a visible row with a valid target")?;
    }
    if command == "move" && args.len() > 3 {
        let status = args.split_off(2).join(" ");
        args.push(status);
    }
    Ok(args)
}

fn inspect(id: &str) -> Result<()> {
    let snapshot = read(&["json"])?;
    let item = array_of(&snapshot, "items")
        .iter()
        .find(|i| str_of(i, "id") == id)
        .ok_or("Unknown queue item")?;
    for key in FIELDS {
        let text = cleaned(item, key);
        if !text.is_empty() {
            out(&format!("{key:<12} {text}\n"));
        }
    }
    Ok(())
}

fn edit(name: &str) -> Result<i32> {
    if !std::io::stdin().is_terminal() || set("BLOCKODILE_RUN").is_some() {
        return Err("Use an owner terminal".into());
    }
    let or = |name: &str, path: PathBuf| set(name).map_or(path, Into::into);
    let file = match name {
        "projects" => or("AUTOPILOT_STATE", agent_state()).join("projects.json"),
        "rules" => home().join(".blockodile/rules.json"),
        "config" => or("AUTOPILOT_CONFIG", agent_config()),
        _ => or(
            "BLOCKODILE_SETTINGS",
            home().join(".config/blockodile/settings.json"),
        ),
    };
    // A new config can contain provider credentials.
    // SAFETY: it only changes this process's mask, and nothing else runs in it.
    let mask = unsafe { libc::umask(0o077) };
    let made = std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/")));
    let code = made.map_err(|e| e.to_string()).map(|()| {
        out("Review the changes with guards before restarting jobs.\n");
        hand_over(Command::new(set("EDITOR").unwrap_or_else(|| "vi".into())).arg(&file))
    });
    // SAFETY: as above.
    unsafe { libc::umask(mask) };
    code
}

/// Read existing outputs only. A fresh checkout has no measurement, not a zero-cost build.
fn build_space(folder: &str, qa: bool) -> Value {
    let on = if qa {
        std::env::temp_dir()
    } else {
        folder.into()
    };
    // The volume may have been unmounted.
    let available = std::ffi::CString::new(on.to_string_lossy().into_owned())
        .ok()
        .and_then(|path| {
            // SAFETY: a zeroed `statvfs` is a valid one to be written over, and `path` ends with a NUL.
            unsafe {
                let mut stats: libc::statvfs = std::mem::zeroed();
                (libc::statvfs(path.as_ptr(), &raw mut stats) == 0)
                    .then(|| u64::from(stats.f_bavail) * stats.f_frsize as u64)
            }
        });
    let paths: Vec<PathBuf> = [
        "target",
        "apps/terminal-pr/target",
        "apps/cli/rust/target",
        "node_modules",
        "dist",
        "build",
        ".next",
        "apps/web/.next",
    ]
    .iter()
    .filter_map(|p| std::path::absolute(Path::new(folder).join(p)).ok())
    .filter(|p| p.exists())
    .collect();
    let mut estimated = None;
    if !paths.is_empty() {
        let mut du = Command::new("/usr/bin/du");
        let scan = ask(du.arg("-sk").args(paths), b"", Duration::from_secs(3), MOST);
        estimated = scan.ok().filter(|s| s.ok()).and_then(|s| {
            let sizes: Option<Vec<u64>> = s
                .text()
                .trim()
                .lines()
                .map(|row| row.split('\t').next()?.trim().parse().ok())
                .collect();
            Some(sizes?.iter().sum::<u64>() * 1024).filter(|size| *size > 0)
        });
    }
    json!({"available": available, "estimated": estimated})
}

fn action(args: &[String]) -> Result<i32> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some((&command, rest)) = words.split_first() else {
        return Ok(run_engine(&["console"]));
    };
    let first = rest.first().copied().unwrap_or_default();
    match command {
        "help" => out(HELP),
        "build-space" if !first.is_empty() => {
            let space = build_space(first, rest.get(1) == Some(&"qa"));
            out(&(stringify(&space) + "\n"));
        }
        "board" if rest.is_empty() => return Ok(run_engine(&["board", "all"])),
        "queue" => {
            let json = first == "--json";
            return Ok(run_engine(&[if json { "json" } else { "status" }]));
        }
        "reviews" => {
            let snapshot = read(&["json"])?;
            out(&crate::json::pretty(&array_of(&snapshot, "mine").into()));
        }
        "show" => inspect(first)?,
        "settings" | "config" | "rules" | "projects" => return edit(command),
        "guards" => {
            let snapshot = read(&["json"])?;
            if snapshot.pointer("/guards/fresh") == Some(&Value::Bool(true)) {
                return Err(
                    "First install: review your configuration and run blockodile agent install"
                        .into(),
                );
            }
            return Ok(run_engine(&["trust-guards", "--ask"]));
        }
        "report" | "diff" | "ready" | "qa" | "merge" => {
            let pr = re!(r"^([\w.-]+)\/([\w.-]+)#([1-9]\d{0,8})$").exec(first);
            let Some(pr) = pr.filter(|_| rest.len() == 1) else {
                return Err("Use owner/repo#number".into());
            };
            return Ok(match command {
                "diff" => {
                    let repo = format!("{}/{}", pr.text(1), pr.text(2));
                    hand_over(Command::new("gh").args(["pr", "diff", pr.text(3), "-R", &repo]))
                }
                "report" => run_engine(&["report", first]),
                _ => run_engine(&["terminal-pr", command, first]),
            });
        }
        _ => {
            let own = COMMANDS.contains(&command) || command == "json";
            let Some(name) = engine_name(command).or(own.then_some(command)) else {
                return Err("Unknown Herdr command. Type help.".into());
            };
            let mut words = vec![name];
            words.extend(rest);
            return Ok(run_engine(&words));
        }
    }
    Ok(0)
}

// ---- the page ----

/// The terminal with each key read as it is typed, until this is dropped.
struct Keys(libc::termios);

/// The terminal's modes before the first prompt, for a signal that ends the program.
static BEFORE: OnceLock<libc::termios> = OnceLock::new();

extern "C" fn ended(signal: libc::c_int) {
    // SAFETY: all of it may be called in a signal handler. The signal's own action is back by now
    // (`SA_RESETHAND`), so raising it again ends the program as it would have.
    unsafe {
        if let Some(before) = BEFORE.get() {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, before);
        }
        libc::raise(signal);
    }
}

impl Keys {
    fn new() -> Option<Self> {
        // SAFETY: a zeroed `termios` and `sigaction` are valid ones to be written over; the calls only read
        // and set the terminal's modes, and `ended` is safe in a handler.
        unsafe {
            let mut before: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(libc::STDIN_FILENO, &raw mut before) != 0 {
                return None;
            }
            if BEFORE.set(before).is_ok() {
                for signal in [libc::SIGTERM, libc::SIGHUP] {
                    let mut action: libc::sigaction = std::mem::zeroed();
                    action.sa_sigaction = ended as *const () as usize;
                    action.sa_flags = libc::SA_RESETHAND;
                    libc::sigaction(signal, &raw const action, std::ptr::null_mut());
                }
            }
            let mut raw = before;
            raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
            raw.c_cc[libc::VMIN] = 1;
            raw.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const raw);
            Some(Self(before))
        }
    }

    /// The next byte. None: none came in `wait`, or the terminal is gone.
    fn next(wait: Option<Duration>) -> Option<u8> {
        let mut poll = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let wait = wait.map_or(-1, |w| i32::try_from(w.as_millis()).unwrap_or(i32::MAX));
        // SAFETY: `poll` is one valid entry.
        if unsafe { libc::poll(&raw mut poll, 1, wait) } <= 0 {
            return None;
        }
        let mut byte = [0];
        // Not through Rust's stdin: it reads ahead, and the next program would miss what it took.
        // SAFETY: `byte` has room for the one byte asked for.
        let read = unsafe { libc::read(libc::STDIN_FILENO, byte.as_mut_ptr().cast(), 1) };
        Some(if read == 1 { byte[0] } else { 4 })
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        // SAFETY: as `new`.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const self.0) };
    }
}

/// Asks for a line. While nothing is typed, `redraw` runs every so often. Ctrl-C and Ctrl-D quit.
fn ask_line(prompt: &str, mut redraw: Option<(Duration, &mut dyn FnMut())>) -> String {
    let keys = Keys::new();
    let mut line: Vec<u8> = Vec::new();
    out(prompt);
    let answer = loop {
        let since = Instant::now();
        let wait = redraw.as_ref().filter(|_| line.is_empty()).map(|(t, _)| *t);
        let Some(key) = Keys::next(wait) else {
            if let Some((every, draw)) = redraw.as_mut()
                && since.elapsed() + Duration::from_millis(50) >= *every
            {
                draw();
                out(prompt);
            }
            continue;
        };
        match key {
            b'\r' | b'\n' => break String::from_utf8_lossy(&line).into_owned(),
            3 | 4 => break "q".into(),
            // Backspace takes a whole character, Ctrl-U the line.
            8 | 127 => {
                let text = String::from_utf8_lossy(&line).into_owned();
                let mut chars = text.chars();
                if chars.next_back().is_some() {
                    line = chars.as_str().into();
                }
            }
            21 => line.clear(),
            // An arrow or another key that sends more than one byte.
            27 => {
                while let Some(b) = Keys::next(Some(Duration::from_millis(20))) {
                    if b.is_ascii_alphabetic() || b == b'~' {
                        break;
                    }
                }
            }
            key if key >= 32 => line.push(key),
            _ => {}
        }
        out(&format!(
            "\r\x1b[K{prompt}{}",
            String::from_utf8_lossy(&line)
        ));
    };
    drop(keys);
    out("\n");
    answer
}

/// The terminal's width and height.
fn size() -> (usize, usize) {
    // SAFETY: a zeroed `winsize` is a valid one, which the call writes over.
    let size = unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &raw mut size);
        size
    };
    let or = |n: u16, other: usize| if n == 0 { other } else { n.into() };
    (or(size.ws_col, 80), or(size.ws_row, 24))
}

const LIME: &str = "\x1b[38;5;154m";
const DIM: &str = "\x1b[90m";
const RESET: &str = "\x1b[0m";

struct Page<'p> {
    name: &'p str,
    filter: String,
    offset: usize,
    targets: Vec<Target>,
    board: Option<Vec<Value>>,
}

impl Page<'_> {
    fn fits() -> usize {
        size().1.saturating_sub(9).max(1)
    }

    fn draw(&mut self) {
        self.targets.clear();
        let width = size().0.saturating_sub(2).max(24);
        let clip = |s: &str| {
            if s.chars().count() > width {
                s.chars().take(width - 1).chain(['…']).collect()
            } else {
                s.to_string()
            }
        };
        out("\x1b[H\x1b[2J");
        if let Err(why) = self.list(width, &clip) {
            out(&(clip(&format!("Error: {why}")) + "\n"));
        }
        let hint = match self.name {
            "Board" => "start @1   ticket-text @1   move @1 In Review   remove @1",
            "Queue" => "show @1   start @1   focus @1   retry @1   pause @1   remove @1",
            _ => "diff @1   findings @1   report @1   qa @1   merge @1",
        };
        out(&format!("\n{DIM}{}{RESET}\n", clip(&format!(" {hint}"))));
    }

    fn list(&mut self, width: usize, clip: &dyn Fn(&str) -> String) -> Result<()> {
        let snapshot = read(&["json"])?;
        let paused = snapshot.get("paused") == Some(&Value::Bool(true));
        out(&format!(
            "{LIME} BLOCKODILE   {}{RESET}    Autopilot {}    {}\n",
            self.name.to_uppercase(),
            if paused { "off" } else { "on" },
            time::clock(),
        ));
        let guards = snapshot.get("guards").unwrap_or(&Value::Null);
        let waiting = guards.get("fresh") == Some(&Value::Bool(true))
            || !array_of(guards, "changed").is_empty();
        let warning = if waiting {
            "Approval needed · guards".into()
        } else {
            text_of(&snapshot, "warn")
        };
        if !warning.is_empty() {
            out(&(clip(&clean(&warning)) + "\n"));
        } else if self.name == "Reviews" && !text_of(&snapshot, "mineFailed").is_empty() {
            out("Last PR refresh failed\n");
        }
        if self.name == "Queue" {
            let pending: Vec<String> = snapshot
                .get("mergeSync")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(key, state)| (key, text_of(state, "pending")))
                .filter(|(_, pending)| !pending.is_empty())
                .map(|(key, pending)| format!("{key} · {pending}"))
                .collect();
            if !pending.is_empty() {
                out(&(clip(&clean(&pending.join(", "))) + "\n"));
            }
        }
        if self.name == "Board" && self.board.is_none() {
            let board = read(&["board", "all"])?;
            self.board = Some(board.as_array().cloned().unwrap_or_default());
        }
        let all: Vec<(Target, String)> = rows(
            self.name,
            &snapshot,
            self.board.as_deref().unwrap_or_default(),
        )
        .into_iter()
        .filter(|(_, text)| js::lower(text).contains(&self.filter))
        .collect();
        let fits = Self::fits();
        if self.offset >= all.len() {
            self.offset = all.len().saturating_sub(1) / fits * fits;
        }
        let filter = if self.filter.is_empty() {
            String::new()
        } else {
            format!("/{}   ", self.filter)
        };
        let head = format!(
            " {} entries   {filter}[ ] page   / filter   Enter reload   help   q quit",
            all.len()
        );
        out(&format!("{DIM}{}{RESET}\n", clip(&head)));
        for (target, text) in all.iter().skip(self.offset).take(fits) {
            self.targets.push(target.clone());
            let text: String = text.chars().take(width.saturating_sub(6).max(1)).collect();
            out(&format!(
                "{LIME}{:>4}{RESET}  {text}\n",
                format!("@{}", self.targets.len())
            ));
        }
        if all.is_empty() {
            out(" No matching entries\n");
        }
        Ok(())
    }

    /// Runs a typed command, once confirmed. False: it was not.
    fn run(&mut self, line: &str) -> Result<bool> {
        const CONFIRM: [&str; 10] = [
            "cancel",
            "skip",
            "start",
            "retry",
            "takeover",
            "resume",
            "refresh",
            "deliver",
            "mentions-off",
            "move",
        ];
        let mut args = line_args(line, &self.targets)?;
        let command = args[0].clone();
        if command == "remove" {
            let Some(more) = confirm_removal(&args)? else {
                return Ok(false);
            };
            args.extend(more);
        }
        if CONFIRM.contains(&command.as_str())
            && ask_line(&format!("Confirm {} [yes/no] ", args.join(" ")), None) != "yes"
        {
            return Ok(false);
        }
        let done = action(&args);
        if matches!(command.as_str(), "move" | "refresh") {
            self.board = None;
        }
        if done? != 0 {
            out("Command failed\n");
        }
        Ok(true)
    }
}

/// Shows what a removal takes and asks: the engine's token and how to remove, or none.
fn confirm_removal(args: &[String]) -> Result<Option<[String; 2]>> {
    let [_, id] = args else {
        return Err("Use remove @1 or remove <ticket id>".into());
    };
    let plan = read(&["remove", id])?;
    out(&(cleaned(&plan, "warning") + "\n"));
    if plan.get("takeover") == Some(&Value::Bool(true)) {
        out("The takeover tab will close. Save your work first.\n");
    }
    let mut risk = false;
    for tree in array_of(&plan, "trees") {
        let mode = str_of(tree, "mode");
        let why = Some(cleaned(tree, "why")).filter(|w| !w.is_empty());
        let why = why.unwrap_or_else(|| {
            let count = |key: &str| tree.get(key).and_then(as_text).unwrap_or_default();
            format!(
                "{} changes, {} unpushed commits",
                count("changes"),
                count("unpushed")
            )
        });
        let what = if mode == "clean" { "Remove" } else { "Keep" };
        out(&format!("{} {why} {what}\n", cleaned(tree, "path")));
        risk |= mode == "risk";
    }
    let more = if risk { "/delete-anyway" } else { "" };
    let choice = ask_line(
        &format!("Remove run and clean worktrees? [yes/keep{more}/no] "),
        None,
    );
    let how = match choice.as_str() {
        "yes" => "safe",
        "keep" => "keep",
        "delete-anyway" if risk => {
            let sure =
                "Discard the listed local changes and risk losing unpushed commits? Type DELETE ";
            if ask_line(sure, None) != "DELETE" {
                return Ok(None);
            }
            "delete-anyway"
        }
        _ => return Ok(None),
    };
    Ok(Some([text_of(&plan, "token"), how.into()]))
}

fn view(name: &str) -> Result<i32> {
    if !PAGES.contains(&name) || !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal()
    {
        return Err("Expected a Herdr terminal and Board, Queue or Reviews".into());
    }
    let mut page = Page {
        name,
        filter: String::new(),
        offset: 0,
        targets: vec![],
        board: None,
    };
    loop {
        page.draw();
        let line = if name == "Board" {
            ask_line(" › ", None)
        } else {
            ask_line(" › ", Some((Duration::from_secs(6), &mut || page.draw())))
        };
        match js::trim(&line) {
            "q" | "quit" => return Ok(0),
            "" => page.board = None,
            "[" => page.offset = page.offset.saturating_sub(Page::fits()),
            "]" => page.offset += Page::fits(),
            line => {
                if let Some(filter) = line.strip_prefix('/') {
                    page.filter = js::lower(filter);
                    page.offset = 0;
                    continue;
                }
                match page.run(line) {
                    Ok(false) => continue,
                    Ok(true) => {}
                    Err(why) => err(&format!("Error: {}\n", clean(&why))),
                }
                ask_line("Enter to return ", None);
            }
        }
    }
}

pub fn herdr(args: &[String]) -> i32 {
    if as_root() || set("BLOCKODILE_RUN").is_some() {
        return 1;
    }
    let done = if args.first().is_some_and(|a| a == "view") {
        view(args.get(1).map_or("", String::as_str))
    } else {
        action(args)
    };
    done.unwrap_or_else(|why| {
        err(&format!("Error: {}\n", clean(&why)));
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_in_order_and_a_line_names_one() {
        let snapshot = json!({
            "items": [
                {"id": "b", "kind": "ticket", "status": "queued", "queued": "2", "key": "T-2"},
                {"id": "a", "kind": "ticket", "status": "queued", "queued": "2", "rank": -1},
                {"id": "c", "kind": "review", "status": "running", "doing": "x\u{1b}[2J"},
                {"id": "d", "kind": "fix", "status": "done", "title": "t"},
            ],
            "mine": [{"repo": "o/r", "number": 3, "isDraft": true, "title": "PR"}],
        });
        let text = |page| -> Vec<String> {
            rows(page, &snapshot, &[])
                .into_iter()
                .map(|(_, t)| t)
                .collect()
        };
        assert_eq!(
            text("Queue"),
            [
                "running   c   x [2J",
                "queued   a",
                "queued   b",
                "done   d   t"
            ]
        );
        assert_eq!(
            text("Reviews"),
            ["draft   o/r#3   PR", "running   c   x [2J", "done   d   t"]
        );
        let board = [
            json!({"key": "T-1", "url": "https://x/1", "title": "one", "ready": true}),
            json!({"key": "T-2", "url": "ftp://x/2", "status": "Doing"}),
        ];
        let targets: Vec<Target> = rows("Board", &snapshot, &board)
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        let args = |line| line_args(line, &targets).map(|a| a.join("|"));
        assert_eq!(args("add @1"), Ok("add|https://x/1".into()));
        assert_eq!(args("add @2"), Err("Missing ticket link".into()));
        assert_eq!(args("move @1 In Review"), Ok("move|T-1|In Review".into()));
        assert_eq!(args("remove @2"), Ok("remove|b".into()));
        for bad in ["remove @1", "start @1", "add @3", "add @0"] {
            assert!(args(bad).is_err(), "{bad}");
        }
        assert_eq!(args("show  x"), Ok("show|x".into()));
        let odd = [Target::Id("bad\nvalue".into())];
        assert!(line_args("show @1", &odd).is_err());
    }

    #[test]
    fn a_build_is_estimated_from_what_is_there() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("blockodile-space-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let space = || build_space(&dir.to_string_lossy(), false);
        assert!(space()["available"].as_u64() > Some(0));
        assert!(space()["estimated"].is_null());
        std::fs::create_dir(dir.join("target"))?;
        std::fs::write(dir.join("target/a"), [1; 9000])?;
        assert!(space()["estimated"].as_u64() >= Some(9000));
        std::fs::remove_dir_all(&dir)?;
        assert_eq!(space(), json!({"available": null, "estimated": null}));
        Ok(())
    }
}

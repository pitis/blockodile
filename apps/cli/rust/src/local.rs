//! This Mac's side of the hook: its folder, its own rules (`local-rules.ts`) and the decision log
//! (`decision-log.ts`).

use crate::agents::{Agent, parse_json};
use crate::js::{self, Result, Stop, re};
use crate::policy::{Decision, Policy};
use crate::secrets::redact_within;
use serde_json::{Map, Value, json};
use std::ffi::{CStr, OsStr};
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 1000;
const TRIM_AT: usize = 1100;

/// An environment variable, none when it isn't set.
pub fn env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

/// The user's home from the passwd entry: `$HOME` is env an agent can set through project settings.
pub fn passwd_home() -> Result<PathBuf> {
    let mut buffer = vec![0; 16 * 1024];
    // SAFETY: a zeroed `passwd` is a valid one to be written over; `getpwuid_r` writes to it and to
    // `buffer`, whose length it is given, and `found` is null unless both hold an entry.
    let home = unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let mut found = std::ptr::null_mut();
        libc::getpwuid_r(
            libc::getuid(),
            &raw mut entry,
            buffer.as_mut_ptr(),
            buffer.len(),
            &raw mut found,
        );
        (!found.is_null() && !entry.pw_dir.is_null())
            .then(|| PathBuf::from(OsStr::from_bytes(CStr::from_ptr(entry.pw_dir).to_bytes())))
    };
    home.ok_or_else(|| Stop::Error("this user has no home".into()))
}

/// Where the CLI keeps its state. `BLOCKODILE_HOME` exists for tests (the installed wrapper unsets it
/// for the hook).
fn state_dir() -> Result<PathBuf> {
    std::env::var_os("BLOCKODILE_HOME").map_or_else(
        || Ok(passwd_home()?.join(".blockodile")),
        |dir| Ok(dir.into()),
    )
}

/// `~/.blockodile/rules.json`: this Mac's own rules. Only what can add a restriction on top of the
/// default policy.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LocalRules {
    pub commands_block: Vec<String>,
    pub commands_ask: Vec<String>,
    pub mcp_block: Vec<String>,
    pub protected_files: Vec<String>,
}

/// None: no file, or no rules in it. A file that can't be read or parsed is an error: the hook fails
/// closed on it.
pub fn read_local_rules() -> Result<Option<LocalRules>> {
    let file = state_dir()?.join("rules.json");
    let name = file.display();
    let text = match fs::read(&file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Stop::Error(format!("{name}: {e}"))),
    };
    let json = parse_json(&text).ok_or_else(|| Stop::Error(format!("{name} is not valid JSON")))?;
    let rules = local_rules(&json).map_err(|(at, message)| {
        let at = if at.is_empty() { "the file" } else { &at };
        Stop::Error(format!("{name}: {at}: {message}"))
    })?;
    Ok((rules != LocalRules::default()).then_some(rules))
}

/// Where in the file, and what is wrong there.
type Issue = (String, String);

fn expected<T>(at: &str, what: &str, found: &Value) -> std::result::Result<T, Issue> {
    let kind = match found {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    Err((
        at.into(),
        format!("Invalid input: expected {what}, received {kind}"),
    ))
}

fn object<'v>(at: &str, v: &'v Value) -> std::result::Result<&'v Map<String, Value>, Issue> {
    v.as_object().map_or_else(|| expected(at, "object", v), Ok)
}

fn strings(at: &str, v: Option<&Value>) -> std::result::Result<Vec<String>, Issue> {
    let Some(v) = v else { return Ok(vec![]) };
    let Some(all) = v.as_array() else {
        return expected(at, "array", v);
    };
    all.iter()
        .enumerate()
        .map(|(i, s)| {
            s.as_str().map_or_else(
                || expected(&format!("{at}.{i}"), "string", s),
                |s| Ok(s.into()),
            )
        })
        .collect()
}

/// A typo'd key is an error, not a rule dropped.
fn only(at: &str, o: &Map<String, Value>, known: &[&str]) -> std::result::Result<(), Issue> {
    let unknown: Vec<&str> = o
        .keys()
        .map(String::as_str)
        .filter(|k| !known.contains(k))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    let path: Vec<&str> = (!at.is_empty())
        .then_some(at)
        .into_iter()
        .chain(unknown.clone())
        .collect();
    let names: Vec<String> = unknown.iter().map(|k| format!("\"{k}\"")).collect();
    let s = if unknown.len() > 1 { "s" } else { "" };
    Err((
        path.join("."),
        format!("Unrecognized key{s}: {}", names.join(", ")),
    ))
}

pub fn local_rules(json: &Value) -> std::result::Result<LocalRules, Issue> {
    let root = object("", json)?;
    let mut rules = LocalRules::default();
    if let Some(v) = root.get("commands") {
        let commands = object("commands", v)?;
        rules.commands_block = strings("commands.block", commands.get("block"))?;
        rules.commands_ask = strings("commands.ask", commands.get("ask"))?;
        only("commands", commands, &["block", "ask"])?;
    }
    if let Some(v) = root.get("mcp") {
        let mcp = object("mcp", v)?;
        rules.mcp_block = strings("mcp.block", mcp.get("block"))?;
        only("mcp", mcp, &["block"])?;
    }
    rules.protected_files = strings("protectedFiles", root.get("protectedFiles"))?;
    only("", root, &["commands", "mcp", "protectedFiles"])?;
    Ok(rules)
}

/// The policy with this Mac's rules added, each trimmed, without inner runs of white space, once.
pub fn with_local(policy: &Policy, local: &LocalRules) -> Policy {
    let tidy = |list: &[String], more: &[String], clean: fn(&str) -> String| {
        let rules = list
            .iter()
            .chain(more)
            .map(|r| clean(r))
            .filter(|r| !r.is_empty());
        js::unique(rules)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    let rule = |r: &str| js::words(r).collect::<Vec<_>>().join(" ");
    Policy {
        models: tidy(&policy.models, &[], rule),
        mcp_allow: tidy(&policy.mcp_allow, &[], rule),
        mcp_block: tidy(&policy.mcp_block, &local.mcp_block, rule),
        commands_block: tidy(&policy.commands_block, &local.commands_block, rule),
        commands_ask: tidy(&policy.commands_ask, &local.commands_ask, rule),
        protected_files: tidy(&policy.protected_files, &local.protected_files, |p| {
            js::trim(p).into()
        }),
        ..policy.clone()
    }
}

/// A run tag (`BLOCKODILE_RUN`): no control characters, 120 characters, secrets masked; empty is none.
pub fn clean_run_tag(raw: &str) -> Option<String> {
    let text: String = raw.chars().filter(|c| !c.is_ascii_control()).collect();
    let units: Vec<u16> = text.encode_utf16().take(120).collect();
    let tag = redact_within(&String::from_utf16_lossy(&units), 120, 10);
    (!tag.is_empty()).then_some(tag)
}

/// The agent's id for the tool call (`tool_use_id`, which Claude Code and Codex send): an id only, never
/// what ran, so anything that isn't one isn't logged.
pub fn call_id(payload: &Value) -> Option<&str> {
    payload
        .get("tool_use_id")?
        .as_str()
        .filter(|id| re!(r"^[A-Za-z0-9_-]{1,100}$").test(id))
}

/// One line in `decisions.jsonl` per ask, warn or block: when, which agent, what kind of action, the
/// decision and the rule that fired. Never the command, file or prompt. The last 1,000 are kept, trimmed
/// once past 1,100. No error is told: the decision stands whether or not it was logged.
/// shortcut: a line another hook appends while this one trims can be lost; upgrade if the log ever has to
/// be complete.
pub fn log_decision(agent: Agent, kind: &str, decision: Decision, rule: &str, call: Option<&str>) {
    let mut line = json!({
        "at": now(),
        "agent": agent.name(),
        "kind": kind,
        "decision": decision.name(),
        "rule": rule,
    });
    if let Some(call) = call {
        line["call"] = call.into();
    }
    let _ = state_dir().map(|dir| append(&dir, &line.to_string()));
}

fn append(dir: &Path, line: &str) -> std::io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let file = dir.join("decisions.jsonl");
    let mut log = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&file)?;
    log.write_all(format!("{line}\n").as_bytes())?;
    let text = fs::read(&file)?;
    let lines: Vec<&[u8]> = text
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() > TRIM_AT {
        let tmp = dir.join(format!("decisions.jsonl.{}", std::process::id()));
        let mut kept = lines[lines.len() - KEEP..].join(&b'\n');
        kept.push(b'\n');
        fs::write(&tmp, kept)?;
        fs::rename(&tmp, &file)?;
    }
    Ok(())
}

/// This Mac's time, with its offset: the window shows it as written.
fn now() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = libc::time_t::try_from(since.as_secs()).unwrap_or_default();
    // SAFETY: a zeroed `tm` is a valid one, and `localtime_r` only writes to it.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&raw const seconds, &raw mut t);
        t
    };
    let offset = t.tm_gmtoff / 60;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{}{:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec,
        since.subsec_millis(),
        if offset < 0 { '-' } else { '+' },
        offset.abs() / 60,
        offset.abs() % 60,
    )
}

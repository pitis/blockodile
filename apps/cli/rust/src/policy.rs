//! `packages/core/src/policy.ts`: the policy, and its verdict on one command, file, MCP server,
//! model or text. Sites are the browser's to check, so not here.

use crate::files::{BUILT_IN_PROTECTED, file_matches};
use crate::js::{self, Result};
use crate::secrets::find_secrets;
use std::rc::Rc;

/// A word of a command. Shared: a wrapper's tails (`shell::record`) repeat them many times over.
pub type Word = Rc<str>;

/// In order of strictness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Decision {
    Allow,
    Warn,
    Ask,
    Block,
}

impl Decision {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Warn => "warn",
            Self::Ask => "ask",
            Self::Block => "block",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Policy {
    pub models: Vec<String>,
    pub mcp_allow: Vec<String>,
    pub mcp_block: Vec<String>,
    pub commands_block: Vec<String>,
    pub commands_ask: Vec<String>,
    pub protected_files: Vec<String>,
    /// What an ask becomes where nobody can answer it.
    pub unattended_ask: Decision,
    /// None: off.
    pub secrets: Option<Decision>,
}

/// The open policy (core's `DEFAULT_POLICY`).
impl Default for Policy {
    fn default() -> Self {
        Self {
            models: vec![],
            mcp_allow: vec![],
            mcp_block: vec![],
            commands_block: vec![],
            commands_ask: vec![],
            protected_files: vec![],
            unattended_ask: Decision::Block,
            secrets: Some(Decision::Block),
        }
    }
}

/// An allow names no rule; anything else names the rule that decided it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub decision: Decision,
    pub rule: Option<String>,
}

impl Verdict {
    pub const ALLOW: Self = Self {
        decision: Decision::Allow,
        rule: None,
    };

    pub fn new(decision: Decision, rule: impl Into<String>) -> Self {
        Self {
            decision,
            rule: Some(rule.into()),
        }
    }
}

/// Commands that run the rest of their line as another command, zsh's precommand modifiers and
/// `repeat N` included.
pub fn is_wrapper(name: &str) -> bool {
    matches!(
        name,
        "sudo"
            | "doas"
            | "env"
            | "command"
            | "exec"
            | "nohup"
            | "time"
            | "nice"
            | "timeout"
            | "setsid"
            | "stdbuf"
            | "flock"
            | "ionice"
            | "chrt"
            | "chroot"
            | "taskset"
            | "unbuffer"
            | "caffeinate"
            | "nsenter"
            | "noglob"
            | "nocorrect"
            | "-"
            | "coproc"
            | "builtin"
            | "repeat"
    )
}

pub fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "then" | "do" | "else" | "elif" | "if" | "while" | "until" | "!"
    )
}

/// `NAME=…`.
pub fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.starts_with(|c: char| c.is_ascii_digit())
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

/// Options of a wrapper that consume the next token as their argument.
fn takes_value(wrapper: &str, option: &str) -> bool {
    match wrapper {
        "sudo" => {
            matches!(
                option,
                "-u" | "-g" | "-C" | "-h" | "-p" | "-r" | "-t" | "-U" | "-D" | "-R"
            )
        }
        "nice" => option == "-n",
        "env" => matches!(option, "-u" | "-S" | "-C"),
        "exec" => option == "-a",
        "time" => matches!(option, "-f" | "-o"),
        _ => false,
    }
}

/// What is after the last `/`.
pub fn program_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or_default()
}

/// The shell parser writes a word whose value exists only at run time as one of these followed by
/// the word as written. `RUN_TIME_WORD` (`"$X"`, `"$(…)"`) stands for exactly one word;
/// `RUN_TIME_WORDS` (unquoted `$X`, `$(…)`, a backtick, a glob, a brace expansion) for any number. A
/// rule that matches only thanks to one asks: never block, never allow. Written exactly as the rule
/// token, it matches literally.
pub const RUN_TIME_WORD: char = '\0';
pub const RUN_TIME_WORDS: char = '\u{1}';

pub fn is_run_time(word: &str) -> bool {
    word.starts_with([RUN_TIME_WORD, RUN_TIME_WORDS])
}

/// A word as written.
pub fn unmarked(word: &str) -> &str {
    word.strip_prefix([RUN_TIME_WORD, RUN_TIME_WORDS])
        .unwrap_or(word)
}

/// Drops leading assignments, keywords and wrapper commands (with their options), and reduces the
/// program to its name.
fn unwrap(seg: &[Word]) -> Vec<Word> {
    let mut i = 0;
    while let Some(word) = seg.get(i) {
        if is_assignment(word) || is_keyword(word) {
            i += 1;
            continue;
        }
        let wrapper = program_name(word);
        if is_run_time(word) || !is_wrapper(wrapper) {
            break;
        }
        i += 1;
        while let Some(option) = seg.get(i).filter(|w| w.starts_with('-')) {
            i += 1;
            if &**option == "--" {
                break;
            }
            if takes_value(wrapper, option) {
                i += 1;
            }
        }
        if wrapper == "repeat" {
            i += 1; // its count
        }
    }
    let mut rest = seg.get(i..).unwrap_or_default().to_vec();
    if let Some(program) = rest.first_mut()
        && program.contains('/')
        && !is_run_time(program)
    {
        *program = program_name(program).into();
    }
    rest
}

/// `run_time`: also match through run-time words (the ask pass). Linear in the segment.
fn matching_rule<'p>(
    rules: &'p [String],
    segments: &[Vec<Word>],
    run_time: bool,
) -> Option<&'p String> {
    if rules.is_empty() {
        return None;
    }
    let unwrapped: Vec<Vec<Word>> = segments.iter().map(|s| unwrap(s)).collect();
    rules.iter().find(|rule| {
        let want: Vec<&str> = js::words(rule).collect();
        let at = |seg: &[Word]| {
            for (i, want) in want.iter().enumerate() {
                let Some(word) = seg.get(i) else { return false };
                if &**word == *want || (is_run_time(word) && unmarked(word) == *want) {
                    continue;
                }
                if !run_time || !is_run_time(word) {
                    return false;
                }
                if word.starts_with(RUN_TIME_WORDS) {
                    return true; // splits into whatever the rest needs
                }
            }
            true
        };
        segments.iter().chain(&unwrapped).any(|seg| {
            at(seg)
                // A run-time program word may be a wrapper (`$SUDO git push`): try every later word.
                || (run_time
                    && seg.first().is_some_and(|w| is_run_time(w))
                    && (1..seg.len()).any(|j| at(&seg[j..])))
        })
    })
}

pub fn evaluate_command(policy: &Policy, segments: &[Vec<Word>]) -> Verdict {
    if let Some(rule) = matching_rule(&policy.commands_block, segments, false) {
        return Verdict::new(Decision::Block, rule);
    }
    matching_rule(&policy.commands_block, segments, true)
        .or_else(|| matching_rule(&policy.commands_ask, segments, true))
        .map_or(Verdict::ALLOW, |rule| Verdict::new(Decision::Ask, rule))
}

/// Does the ask come from an ask rule matched as written? Not when it rests on a run-time word, or
/// when a block rule may match through one: nobody unattended may let that through.
pub fn is_rule_ask(policy: &Policy, segments: &[Vec<Word>]) -> bool {
    matching_rule(&policy.commands_block, segments, true).is_none()
        && matching_rule(&policy.commands_ask, segments, false).is_some()
}

pub fn evaluate_mcp(policy: &Policy, server: &str) -> Verdict {
    let name = js::lower(server);
    let has = |list: &[String]| list.iter().any(|s| js::lower(s) == name);
    if has(&policy.mcp_block) {
        return Verdict::new(Decision::Block, "mcp.block");
    }
    if !policy.mcp_allow.is_empty() && !has(&policy.mcp_allow) {
        return Verdict::new(Decision::Block, "mcp.allow");
    }
    Verdict::ALLOW
}

pub fn evaluate_model(policy: &Policy, model: &str) -> Verdict {
    let name = js::lower(model);
    if policy.models.is_empty()
        || policy
            .models
            .iter()
            .any(|m| name.starts_with(&js::lower(m)))
    {
        return Verdict::ALLOW;
    }
    Verdict::new(Decision::Block, "agents.models")
}

/// The verdict on a text, and the first secret's type.
pub fn evaluate_secrets(policy: &Policy, text: &str) -> (Verdict, Option<&'static str>) {
    let first = find_secrets(text).first().map(|s| s.kind);
    let verdict = match (first, policy.secrets) {
        (Some(kind), Some(action)) => Verdict::new(action, format!("secrets:{kind}")),
        _ => Verdict::ALLOW,
    };
    (verdict, first)
}

/// `path` is absolute (the caller resolves it and follows symlinks).
pub fn evaluate_file(policy: &Policy, path: &str, home: &str) -> Result<Verdict> {
    for pattern in
        std::iter::once(BUILT_IN_PROTECTED).chain(policy.protected_files.iter().map(String::as_str))
    {
        if file_matches(pattern, path, home)? {
            return Ok(Verdict::new(Decision::Block, format!("files:{pattern}")));
        }
    }
    Ok(Verdict::ALLOW)
}

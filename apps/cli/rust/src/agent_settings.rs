//! Each agent's own settings with the hook in them (`blockodile apply`), and its system-wide settings
//! (the Lock's).
//!
//! shortcut: Codex, Gemini CLI and Cursor are built from their docs (2026-10-30); check again before
//! dogfooding them.

use crate::agents::Agent;
use crate::js::re;
use crate::json::{Object, pretty};
use crate::places::{MAC, under, user_home};
use crate::shell::quote;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const AGENTS: [Agent; 4] = [
    Agent::ClaudeCode,
    Agent::GeminiCli,
    Agent::Codex,
    Agent::Cursor,
];

/// Hooks in a shape Blockodile can't read: the file is left as it is rather than overwritten.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

/// A hook command Blockodile wrote, from any install folder (the path before it may change).
fn is_ours(hook: &Value) -> bool {
    hook.get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| re!(r"blockodile'? hook (claude-code|codex|gemini-cli|cursor) ").test(c))
}

/// `list` without our hooks: Cursor's is a list of hooks, the others' a list of groups of them.
fn strip(list: &[Value]) -> Vec<Value> {
    list.iter()
        .filter_map(|entry| {
            let Some(hooks) = entry.get("hooks").and_then(Value::as_array) else {
                return (!is_ours(entry)).then(|| entry.clone());
            };
            let kept: Vec<Value> = hooks.iter().filter(|h| !is_ours(h)).cloned().collect();
            if kept.len() == hooks.len() {
                return Some(entry.clone());
            }
            let mut entry = entry.clone();
            let some = !kept.is_empty();
            entry["hooks"] = kept.into();
            some.then_some(entry)
        })
        .collect()
}

/// `settings`' hooks, by event, and the same without ours. An event our removal leaves empty goes too;
/// your own empty ones stay.
fn hooks_of(settings: &Object) -> Result<(Object, Object), Unreadable> {
    let before = match settings.get("hooks") {
        None | Some(Value::Null) => Object::new(),
        Some(hooks) => hooks.as_object().ok_or(Unreadable)?.clone(),
    };
    let mut without = Object::new();
    for (event, list) in &before {
        let list = list.as_array().ok_or(Unreadable)?;
        let kept = strip(list);
        if !kept.is_empty() || list.is_empty() {
            without.insert(event.clone(), kept.into());
        }
    }
    Ok((before, without))
}

/// Our own entry for one event. Claude Code's and Codex's timeout is in seconds, Gemini's in
/// milliseconds (docs: default 60000); the hook's own watchdog is 3 s.
fn entry(agent: Agent, bin: &str, event: &str) -> Value {
    let command = command(agent, bin, event);
    match agent {
        Agent::Cursor => {
            let mut hook = json!({"command": command, "timeout": 10, "failClosed": true});
            // preToolUse covers the tools with no hook of their own; Shell and MCP have theirs.
            if event == "preToolUse" {
                hook["matcher"] = "Write|Delete|Grep|Read".into();
            }
            hook
        }
        _ => {
            let timeout = if agent == Agent::GeminiCli {
                10_000
            } else {
                10
            };
            let hooks = json!([{"type": "command", "command": command, "timeout": timeout}]);
            match event {
                "PreToolUse" => json!({"matcher": "*", "hooks": hooks}),
                "BeforeTool" => json!({"matcher": ".*", "hooks": hooks}),
                _ => json!({"hooks": hooks}),
            }
        }
    }
}

fn command(agent: Agent, bin: &str, event: &str) -> String {
    format!("{} hook {} {event}", quote(bin), agent.name())
}

/// `text` as a TOML string: backslash, quote and control characters escaped.
fn toml(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' | '"' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_ascii_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A system-wide settings file: where, and what is in it.
pub struct Managed {
    pub path: PathBuf,
    pub content: String,
}

impl Agent {
    const fn events(self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode | Self::Codex => &["PreToolUse", "UserPromptSubmit"],
            Self::GeminiCli => &["BeforeTool", "BeforeAgent"],
            Self::Cursor => &[
                "beforeShellExecution",
                "beforeMCPExecution",
                "beforeReadFile",
                "beforeSubmitPrompt",
                "preToolUse",
            ],
        }
    }

    /// Is the agent's program on PATH, or does its own folder exist in the home?
    pub fn is_here(self) -> bool {
        let (program, folder) = match self {
            Self::ClaudeCode => ("claude", ".claude"),
            Self::Codex => ("codex", ".codex"),
            Self::GeminiCli => ("gemini", ".gemini"),
            Self::Cursor => ("cursor-agent", ".cursor"),
        };
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).any(|d| !d.as_os_str().is_empty() && d.join(program).exists())
            || user_home().join(folder).exists()
    }

    /// The agent's own settings, in your home.
    pub fn settings(self) -> PathBuf {
        user_home().join(match self {
            Self::ClaudeCode => ".claude/settings.json",
            Self::Codex => ".codex/hooks.json",
            Self::GeminiCli => ".gemini/settings.json",
            Self::Cursor => ".cursor/hooks.json",
        })
    }

    /// `settings` with our hooks, after any of yours, and none of ours from before.
    pub fn with_hooks(self, settings: &Object, bin: &str) -> Result<Object, Unreadable> {
        let (_, mut hooks) = hooks_of(settings)?;
        for event in self.events() {
            let list = hooks.entry(*event).or_insert_with(|| json!([]));
            if let Some(list) = list.as_array_mut() {
                list.push(entry(self, bin, event));
            }
        }
        let mut out = settings.clone();
        if self == Self::Cursor && !out.contains_key("version") {
            out.shift_insert(0, "version".into(), 1.into());
        }
        // A hook in your settings is skipped while this is on (docs: hooks, "Disable or remove hooks").
        if self == Self::ClaudeCode && is_off(&out) {
            out.shift_remove("disableAllHooks");
        }
        out.insert("hooks".into(), hooks.into());
        Ok(out)
    }

    pub fn without_hooks(self, settings: &Object) -> Result<Object, Unreadable> {
        let mut out = settings.clone();
        if settings.contains_key("hooks") {
            let (before, hooks) = hooks_of(settings)?;
            if hooks.is_empty() && !before.is_empty() {
                out.shift_remove("hooks");
            } else {
                out.insert("hooks".into(), hooks.into());
            }
        }
        Ok(out)
    }

    /// What to tell you once our hooks are in `before`.
    pub fn note(self, before: &Object) -> Option<String> {
        match self {
            Self::ClaudeCode if is_off(before) => Some(format!(
                "turned disableAllHooks off in {}",
                self.settings().display()
            )),
            Self::Codex => Some("Codex runs a hook from your settings only once you trust it: open /hooks in Codex and trust Blockodile's.".into()),
            _ => None,
        }
    }

    /// The Lock's files for the default policy (this Mac's rules are the hook's to add), under `root`.
    pub fn managed(self, bin: &str, root: &Path) -> Vec<Managed> {
        let at = |mac: &str, other: &str| under(root, Path::new(if MAC { mac } else { other }));
        let hooks = || {
            self.with_hooks(&Object::new(), bin)
                .map(|mut s| s.shift_remove("hooks").unwrap_or_default())
                .unwrap_or_default()
        };
        match self {
            Self::ClaudeCode => vec![Managed {
                path: claude_managed(root),
                content: pretty(&json!({
                    "hooks": hooks(),
                    "permissions": {
                        "deny": ["Read(~/.blockodile/**)", "Edit(~/.blockodile/**)"],
                    },
                })),
            }],
            // MCP servers are not written: requirements.toml allows a server by its command or url, which
            // a policy of names does not have. The hook checks the server name instead.
            Self::Codex => {
                let hook = |event: &str| {
                    format!(
                        "[[hooks.{event}]]\nmatcher = \"*\"\n[[hooks.{event}.hooks]]\ntype = \"command\"\ncommand = {}\ntimeout = 10\n",
                        toml(&command(self, bin, event))
                    )
                };
                // Codex runs managed hooks from this folder: bin is <install dir>/bin/blockodile.
                let dir = Path::new(bin).parent().and_then(Path::parent);
                let dir = dir.unwrap_or_else(|| Path::new("/")).to_string_lossy();
                let content = [
                    String::new(),
                    // unified_exec = false: `write_stdin` into a running process skips PreToolUse, and
                    // users can't re-enable it.
                    "[features]\nhooks = true\nunified_exec = false\n".into(),
                    format!("[hooks]\nmanaged_dir = {}\n", toml(&dir)),
                    hook("PreToolUse"),
                    hook("UserPromptSubmit"),
                ];
                vec![Managed {
                    path: under(root, Path::new("/etc/codex/requirements.toml")),
                    content: content.join("\n"),
                }]
            }
            Self::GeminiCli => {
                let dir = at("/Library/Application Support/GeminiCli", "/etc/gemini-cli");
                vec![
                    Managed {
                        path: dir.join("settings.json"),
                        // The system file outranks user settings: the hooks switch is pinned so a
                        // user-settings write can't turn them off.
                        // shortcut: GEMINI_CLI_SYSTEM_SETTINGS_PATH can still point Gemini at another
                        // file (best effort); upgrade if Gemini locks it.
                        content: pretty(&json!({
                            "hooksConfig": {"enabled": true},
                            "hooks": hooks(),
                        })),
                    },
                    // Always written, so an older install's deny rules are replaced.
                    Managed {
                        path: dir.join("policies/blockodile.toml"),
                        content: String::new(),
                    },
                ]
            }
            Self::Cursor => vec![Managed {
                path: at("/Library/Application Support/Cursor", "/etc/cursor").join("hooks.json"),
                content: pretty(&json!({"version": 1, "hooks": hooks()})),
            }],
        }
    }
}

fn is_off(settings: &Object) -> bool {
    settings.get("disableAllHooks") == Some(&Value::Bool(true))
}

/// Claude Code's system-wide settings file, under `root`.
pub fn claude_managed(root: &Path) -> PathBuf {
    under(
        root,
        Path::new(if MAC {
            "/Library/Application Support/ClaudeCode/managed-settings.json"
        } else {
            "/etc/claude-code/managed-settings.json"
        }),
    )
}

/// Your own Claude Code settings: `off` when they turn every hook off, `on` when both of `bin`'s hooks
/// are in them.
pub fn claude_state(settings: &Object, bin: &str) -> &'static str {
    if is_off(settings) {
        return "off";
    }
    let has = |event: &str| {
        let want = command(Agent::ClaudeCode, bin, event);
        let groups = settings.get("hooks").and_then(|h| h.get(event));
        groups.and_then(Value::as_array).is_some_and(|groups| {
            groups
                .iter()
                .filter_map(|g| g.get("hooks")?.as_array())
                .flatten()
                .any(|h| h.get("command").and_then(Value::as_str) == Some(&want))
        })
    };
    if has("PreToolUse") && has("UserPromptSubmit") {
        "on"
    } else {
        "missing"
    }
}

//! `apps/cli/src/agents/`: each agent's hook payload in neutral terms, and its answer. Only what the
//! hook needs: writing the agents' settings (`apply`) is not in the Rust version yet.
//!
//! shortcut: Codex, Gemini CLI and Cursor are built from their docs (2026-10-30), not a recorded
//! payload; record one and check again before dogfooding them.

use crate::js::{self, Result, Stop, re};
use crate::policy::Decision;
use crate::shell::{parse_command, quote, runs_program};
use serde_json::{Map, Value, json};

type Object = Map<String, Value>;

/// One thing an agent is about to do, as the policy sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Something an adapter could not read with certainty: blocked outright (an ask could be let
    /// through unattended).
    Unreadable {
        rule: &'static str,
        target: String,
        why: String,
    },
    Command(String),
    Mcp(String),
    File(String),
    /// A content search (Grep) of `path` (default cwd) through `globs`. `dot`: the tool's engine
    /// matches dotfiles and ignores case (Gemini's), so its globs are also expanded on disk. `rooted`:
    /// the agent's own tool, which reads only under `path` (an MCP server has a root of its own).
    /// `deep`: a slash-less glob matches file names at every depth (ripgrep's `--glob`, grep's
    /// `--include`).
    Search {
        path: Option<String>,
        globs: Vec<String>,
        dot: bool,
        rooted: bool,
        deep: bool,
    },
    /// A `file:` URI an input names: judged by each way a server may read it.
    Uri(String),
}

/// An agent's hook event in agent-neutral terms. `input` is the text scanned for secrets (a prompt is
/// only that).
#[derive(Debug, Clone, PartialEq)]
pub struct Normalised {
    pub actions: Vec<Action>,
    pub input: String,
    pub model: Option<String>,
    pub cwd: String,
    pub headless: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub decision: Decision,
    pub rule: Option<String>,
    pub kind: &'static str,
    pub target: String,
    pub snippet: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Codex,
    GeminiCli,
    Cursor,
}

fn error<T>(reason: impl Into<String>) -> Result<T> {
    Err(Stop::Error(reason.into()))
}

impl Agent {
    pub fn named(name: &str) -> Option<Self> {
        [Self::ClaudeCode, Self::Codex, Self::GeminiCli, Self::Cursor]
            .into_iter()
            .find(|a| a.name() == name)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::GeminiCli => "gemini-cli",
            Self::Cursor => "cursor",
        }
    }

    /// Does the agent honour an ask for this event? Where it can't, `decide` blocks the ask.
    pub fn can_ask(self, event: &str) -> bool {
        match self {
            // Prompts have no ask in Claude Code.
            Self::ClaudeCode => event == "PreToolUse",
            // Codex parses "ask" but does not support it: the call goes on. Gemini documents none.
            Self::Codex | Self::GeminiCli => false,
            // preToolUse accepts ask but does not enforce it; reads and prompts have none.
            Self::Cursor => matches!(event, "beforeShellExecution" | "beforeMCPExecution"),
        }
    }

    /// `attended`: `CLAUDE_CODE_SESSION_ATTENDED` in the hook's own env. The payload has no headless
    /// flag: Claude Code marks an unattended session only there, and the others document none.
    pub fn normalise(
        self,
        event: &str,
        payload: &Value,
        attended: Option<&str>,
    ) -> Result<Normalised> {
        let Value::Object(payload) = payload else {
            return error("the payload is not a JSON object");
        };
        match self {
            Self::ClaudeCode => {
                let n = hook_payload(event, payload, claude_actions)?;
                Ok(Normalised {
                    headless: attended == Some("0"),
                    ..n
                })
            }
            Self::Codex => {
                let n = hook_payload(event, payload, codex_actions)?;
                Ok(Normalised {
                    model: optional(payload, "model").map(Into::into),
                    ..n
                })
            }
            Self::GeminiCli => gemini_payload(event, payload),
            Self::Cursor => cursor_payload(event, payload),
        }
    }

    /// What the hook prints. A warn is an allow plus its decision-log line.
    pub fn respond(self, event: &str, o: &Outcome) -> Result<String> {
        let allow = o.decision <= Decision::Warn;
        let ask = o.decision == Decision::Ask;
        let reason = &o.message;
        let answer = match (self, event) {
            // Printing nothing leaves the agent's own permission flow as it is (an explicit "allow"
            // would skip the user's prompts).
            (Self::ClaudeCode | Self::Codex, "PreToolUse" | "UserPromptSubmit")
            | (Self::GeminiCli, "BeforeTool" | "BeforeAgent")
                if allow =>
            {
                return Ok(String::new());
            }
            // Prompts have no ask: an ask on a prompt blocks it.
            (Self::ClaudeCode | Self::Codex, "UserPromptSubmit") => {
                json!({ "decision": "block", "reason": reason })
            }
            (Self::ClaudeCode | Self::Codex, "PreToolUse") => {
                let ask = ask && self == Self::ClaudeCode;
                json!({ "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": if ask { "ask" } else { "deny" },
                    "permissionDecisionReason": reason,
                } })
            }
            // Gemini documents no ask: it denies.
            (Self::GeminiCli, "BeforeTool" | "BeforeAgent") => {
                json!({ "decision": "deny", "reason": reason })
            }
            // With failClosed, "no output" blocks the action (docs): allow is answered explicitly.
            (Self::Cursor, "beforeSubmitPrompt") if allow => json!({ "continue": true }),
            (Self::Cursor, "beforeSubmitPrompt") => {
                json!({ "continue": false, "user_message": reason })
            }
            (
                Self::Cursor,
                "preToolUse" | "beforeReadFile" | "beforeShellExecution" | "beforeMCPExecution",
            ) if allow => json!({ "permission": "allow" }),
            // An ask is accepted but not enforced for a tool, and a read has none: it denies.
            (Self::Cursor, "preToolUse" | "beforeReadFile") => {
                json!({ "permission": "deny", "user_message": reason })
            }
            (Self::Cursor, "beforeShellExecution" | "beforeMCPExecution") => json!({
                "permission": if ask { "ask" } else { "deny" },
                "user_message": reason,
                "agent_message": reason,
            }),
            _ => return unknown_event(event),
        };
        Ok(answer.to_string())
    }
}

fn unknown_event<T>(event: &str) -> Result<T> {
    error(format!("unknown event \"{event}\""))
}

/// `JSON.parse`. JavaScript reads half of a surrogate pair; here it becomes U+FFFD, a character no
/// rule names either.
pub fn parse_json(text: &str) -> Option<Value> {
    let half = re!(
        r"(\\\\)|\\u[dD][89abAB][0-9a-fA-F]{2}\\u[dD][c-fC-F][0-9a-fA-F]{2}|(\\u[dD][89a-fA-F][0-9a-fA-F]{2})"
    );
    let fixed = half.replace_all(text, |m| {
        if m.get(2).is_some() {
            r"\ufffd"
        } else {
            m.text(0)
        }
        .into()
    });
    serde_json::from_str(&fixed).ok()
}

/// `Object.entries`: keys that are whole numbers first, in order.
fn entries(o: &Object) -> Vec<(&String, &Value)> {
    let index = |key: &str| {
        key.parse::<u32>()
            .ok()
            .filter(|n| *n < u32::MAX && n.to_string() == key)
    };
    let mut all: Vec<_> = o.iter().collect();
    all.sort_by_key(|(key, _)| index(key).map_or((1, 0), |n| (0, n)));
    all
}

/// `JSON.stringify`.
fn stringify(v: &Value) -> String {
    match v {
        Value::Number(n) => js::number(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(all) => {
            format!(
                "[{}]",
                all.iter().map(stringify).collect::<Vec<_>>().join(",")
            )
        }
        Value::Object(o) => {
            let member = |(k, v): (&String, &Value)| format!("{}:{}", json!(k), stringify(v));
            format!(
                "{{{}}}",
                entries(o)
                    .into_iter()
                    .map(member)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        _ => v.to_string(),
    }
}

/// `String(v)`.
fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(all) => {
            let item = |v: &Value| {
                if v.is_null() {
                    String::new()
                } else {
                    as_text(v)
                }
            };
            all.iter().map(item).collect::<Vec<_>>().join(",")
        }
        Value::Object(_) => "[object Object]".into(),
        _ => stringify(v),
    }
}

fn optional<'o>(o: &'o Object, key: &str) -> Option<&'o str> {
    o.get(key).and_then(Value::as_str)
}

fn text<'o>(o: &'o Object, key: &str) -> Result<&'o str> {
    optional(o, key).ok_or_else(|| Stop::Error(format!("the payload has no \"{key}\" text")))
}

/// A known file tool that names no path it can check: blocked, never left with no action at all.
fn no_path(tool: &str) -> Action {
    Action::Unreadable {
        rule: "tool:unreadable",
        target: tool.into(),
        why: format!("blockodile: this {tool} call names no path it can check"),
    }
}

/// The file action for `input[key]`, or `no_path` when it is missing, empty or not a string.
fn path_action(tool: &str, input: &Object, key: &str) -> Action {
    optional(input, key)
        .filter(|p| !p.is_empty())
        .map_or_else(|| no_path(tool), |p| Action::File(p.into()))
}

/// Every server an MCP tool name `<server><sep><tool>` may name (either part may hold `sep`): one
/// action per split, and the strictest wins.
fn mcp_servers(rest: &str, sep: &str) -> Vec<Action> {
    let mut servers: Vec<Action> = (1..rest.len())
        .filter(|&i| rest.as_bytes()[i..].starts_with(sep.as_bytes()) && i + sep.len() < rest.len())
        .map(|i| Action::Mcp(rest[..i].into()))
        .collect();
    if servers.is_empty() {
        servers.push(Action::Mcp(rest.into()));
    }
    servers
}

const MAX_NODES: usize = 100_000;

/// A search tool call that switches off ignore files or default excludes. The agents without a native
/// Read() deny (Gemini, Cursor) have no backstop for a folder search except those defaults, so a call
/// that disables them is blocked.
/// shortcut: with them on, a folder search relies on the tool's own ignores; upgrade when a native file
/// rule exists.
fn ignore_disabled(input: &Object) -> Option<Action> {
    let input = Value::Object(input.clone());
    let mut todo = vec![&input];
    for _ in 0..=MAX_NODES {
        match todo.pop()? {
            Value::Array(all) => todo.extend(all),
            Value::Object(o) => {
                for (key, v) in entries(o) {
                    let off = matches!(
                        js::lower(key).as_str(),
                        "usedefaultexcludes"
                            | "respect_git_ignore"
                            | "respect_gemini_ignore"
                            | "respectgitignore"
                            | "respectgeminiignore"
                            | "respect_ignore"
                    );
                    let on = matches!(
                        js::lower(key).as_str(),
                        "no_ignore"
                            | "noignore"
                            | "no_ignore_vcs"
                            | "hidden"
                            | "include_hidden"
                            | "includehidden"
                            | "include_ignored"
                    );
                    if (off && *v == Value::Bool(false)) || (on && *v == Value::Bool(true)) {
                        return Some(Action::Unreadable {
                            rule: "search:ignore-disabled",
                            target: key.clone(),
                            why: format!(
                                "blockodile: this search turns off ignore files or default excludes ({key})"
                            ),
                        });
                    }
                    todo.push(v);
                }
            }
            _ => {}
        }
    }
    None
}

fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "file_path"
            | "filepath"
            | "path"
            | "dir_path"
            | "notebook_path"
            | "source"
            | "destination"
            | "target"
            | "from"
            | "to"
            | "src"
            | "dest"
    )
}

/// A tool nobody mapped (`Monitor` runs shell commands), or an MCP tool: every command- or path-named
/// field in its input (a string, or an argv array for a command; a `file:` `uri`), at any depth and in
/// any case (`Command`), so a new tool fails toward a check, not past it.
fn any_tool(input: &Object) -> Result<Vec<Action>> {
    let mut actions = Vec::new();
    let input = Value::Object(input.clone());
    let mut todo = vec![&input];
    let mut seen = 0;
    while let Some(v) = todo.pop() {
        if seen > MAX_NODES {
            return error("the tool input is too large to check");
        }
        seen += 1;
        let o = match v {
            Value::Array(all) => {
                todo.extend(all);
                continue;
            }
            Value::Object(o) => o,
            _ => continue,
        };
        let root = || {
            optional(o, "path")
                .or_else(|| optional(o, "dir_path"))
                .map(Into::into)
        };
        // A glob selecting files (Gemini's read_many_files): its engine matches dotfiles, so `dot`. It
        // searches under the input's own `path` when it has one.
        let search = |glob: &str| Action::Search {
            path: root(),
            globs: vec![glob.into()],
            dot: true,
            rooted: false,
            deep: false,
        };
        for (key, x) in entries(o) {
            match (js::lower(key).as_str(), x) {
                ("command" | "cmd" | "script", Value::String(s)) => {
                    actions.push(Action::Command(s.clone()));
                }
                // An argv array as one shell command, each word quoted, so `['sh', '-c', script]` keeps
                // its script whole.
                ("command" | "cmd" | "script", Value::Array(argv)) => {
                    let words: Vec<String> = argv.iter().map(|w| quote(&as_text(w))).collect();
                    actions.push(Action::Command(words.join(" ")));
                }
                (key, Value::String(s)) if is_path_key(key) => {
                    actions.push(Action::File(s.clone()))
                }
                ("uri", Value::String(s)) if re!("^file:", "i").test(s) => {
                    actions.push(Action::Uri(s.clone()));
                }
                ("include", Value::String(s)) => actions.push(search(s)),
                ("include", Value::Array(all)) => {
                    actions.extend(all.iter().filter_map(Value::as_str).map(search));
                }
                ("paths", Value::Array(all)) => {
                    // A glob character, an escape or an extglob group (`@(…)`): a glob to that engine.
                    actions.extend(all.iter().filter_map(Value::as_str).map(|p| {
                        if re!(r"[*?[{\\]|[@!+]\(").test(p) {
                            search(p)
                        } else {
                            Action::File(p.into())
                        }
                    }));
                }
                _ => {}
            }
            todo.push(x);
        }
    }
    Ok(actions)
}

fn current_dir() -> Result<String> {
    std::env::current_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .map_err(|e| Stop::Error(format!("no current folder: {e}")))
}

/// A hook payload in Claude Code's protocol (Codex sends the same): its actions, the text scanned for
/// secrets, its cwd.
fn hook_payload(
    event: &str,
    payload: &Object,
    actions: fn(&str, &Object) -> Result<Vec<Action>>,
) -> Result<Normalised> {
    let cwd = optional(payload, "cwd").map_or_else(current_dir, |c| Ok(c.into()))?;
    let n = Normalised {
        actions: vec![],
        input: String::new(),
        model: None,
        cwd,
        headless: false,
    };
    if event == "UserPromptSubmit" {
        return Ok(Normalised {
            input: text(payload, "prompt")?.into(),
            ..n
        });
    }
    if event != "PreToolUse" {
        return unknown_event(event);
    }
    let tool = text(payload, "tool_name")?;
    let input = tool_input(payload.get("tool_input"))?;
    // Every tool's input is scanned for secrets; a command reads better as itself.
    let scanned = if tool == "Bash" {
        text(input, "command")?.into()
    } else {
        stringify_object(input)
    };
    Ok(Normalised {
        actions: actions(tool, input)?,
        input: scanned,
        ..n
    })
}

fn tool_input(input: Option<&Value>) -> Result<&Object> {
    input
        .and_then(Value::as_object)
        .ok_or_else(|| Stop::Error("the payload has no tool_input object".into()))
}

fn stringify_object(o: &Object) -> String {
    stringify(&Value::Object(o.clone()))
}

fn mcp_tool(rest: &str, sep: &str, input: &Object) -> Result<Vec<Action>> {
    let mut actions = mcp_servers(rest, sep);
    actions.extend(any_tool(input)?);
    Ok(actions)
}

/// What a tool call does, by tool name (recorded from Claude Code 2.1.314, see the fixtures).
fn claude_actions(tool: &str, input: &Object) -> Result<Vec<Action>> {
    Ok(match tool {
        "Bash" => vec![Action::Command(text(input, "command")?.into())],
        "Read" | "Edit" | "Write" | "MultiEdit" => vec![path_action(tool, input, "file_path")],
        "NotebookEdit" => vec![path_action(tool, input, "notebook_path")],
        "Grep" => vec![Action::Search {
            path: optional(input, "path").map(Into::into),
            globs: optional(input, "glob").map(split_globs).unwrap_or_default(),
            dot: false,
            rooted: false,
            deep: false,
        }],
        "Glob" => vec![match optional(input, "pattern").filter(|p| !p.is_empty()) {
            Some(p) => Action::File(js::join([optional(input, "path").unwrap_or_default(), p])),
            None => no_path(tool),
        }],
        // What every JavaScript object has: the TypeScript version blocks a tool of that name.
        "constructor"
        | "toString"
        | "toLocaleString"
        | "valueOf"
        | "hasOwnProperty"
        | "isPrototypeOf"
        | "propertyIsEnumerable"
        | "__proto__"
        | "__defineGetter__"
        | "__defineSetter__"
        | "__lookupGetter__"
        | "__lookupSetter__" => vec![no_path(tool)],
        "ReadMcpResourceTool" | "ListMcpResourcesTool" => {
            let server = optional(input, "server").map(|s| Action::Mcp(s.into()));
            server.into_iter().chain(any_tool(input)?).collect()
        }
        _ => match tool.strip_prefix("mcp__") {
            // A filesystem or shell server reads paths and runs commands: its input is read like any
            // tool's.
            Some(rest) => mcp_tool(rest, "__", input)?,
            None => any_tool(input)?,
        },
    })
}

/// Are `{` and `}` paired, in order?
fn balanced(piece: &str) -> bool {
    let mut depth = 0;
    for c in piece.bytes() {
        match c {
            b'{' => depth += 1,
            b'}' if depth == 0 => return false,
            b'}' => depth -= 1,
            _ => {}
        }
    }
    depth == 0
}

/// Grep's `glob` as Claude Code hands it to ripgrep: split on whitespace, then each piece on commas
/// unless it holds a `{…}` pair. With an unbalanced brace there is no telling how it groups: every comma
/// piece (braces dropped) is judged as a name, and a `*` stands for "selects everything".
fn split_globs(glob: &str) -> Vec<String> {
    let commas = |p: &str| -> Vec<String> {
        p.split(',')
            .filter(|s| !s.is_empty())
            .map(Into::into)
            .collect()
    };
    if !js::words(glob).all(balanced) {
        let names = js::words(glob).flat_map(|p| commas(&p.replace(['{', '}'], "")));
        return names.chain(["*".into()]).collect();
    }
    js::words(glob)
        .flat_map(|p| {
            if p.contains('{') {
                vec![p.into()]
            } else {
                commas(p)
            }
        })
        .collect()
}

/// What an `apply_patch` touches, read like Codex does: per line, trimmed, any case and spacing. A `***`
/// line that is not a known marker, or a patch with no path at all, cannot be judged: it is blocked
/// (`patch:unreadable`), never let through.
fn patch_actions(patch: &str) -> Vec<Action> {
    let mut paths = Vec::new();
    let mut readable = true;
    for line in patch
        .split('\n')
        .map(js::trim)
        .filter(|l| l.starts_with("***"))
    {
        let file = re!(
            r"^\*\*\*\s*(?:update file|add file|delete file|move to)\s*:\s*(.+)$",
            "i"
        );
        if let Some(m) = file.exec(line) {
            paths.push(Action::File(js::trim(m.text(1)).into()));
        } else if !re!(r"^\*\*\*\s*(?:begin patch|end patch|end of file)$", "i").test(line) {
            readable = false;
        }
    }
    if readable && !paths.is_empty() {
        return paths;
    }
    vec![Action::Unreadable {
        rule: "patch:unreadable",
        target: "apply_patch".into(),
        why: "blockodile: this patch can't be read with certainty (patch:unreadable)".into(),
    }]
}

fn codex_actions(tool: &str, input: &Object) -> Result<Vec<Action>> {
    Ok(match tool {
        "Bash" => {
            let command = text(input, "command")?;
            let mut actions = vec![Action::Command(command.into())];
            // `apply_patch` run as a program (any segment whose argv[0] is it): its heredoc or argument
            // is a patch.
            let is_patch = |name: &str| matches!(name, "apply_patch" | "applypatch");
            match parse_command(command) {
                Ok(parsed)
                    if parsed
                        .segments
                        .iter()
                        .any(|seg| runs_program(seg, is_patch)) =>
                {
                    actions.extend(patch_actions(command));
                }
                Ok(_) | Err(Stop::Unparsable(_)) => {}
                Err(stop) => return Err(stop),
            }
            actions
        }
        // Input to a process that already passed the hook (unified exec); `unified_exec = false` is the
        // real lock.
        "write_stdin" => {
            let mut actions = vec![Action::Command(
                optional(input, "chars").unwrap_or_default().into(),
            )];
            actions.extend(any_tool(input)?);
            actions
        }
        "apply_patch" => patch_actions(optional(input, "command").unwrap_or_default()),
        _ => match tool.strip_prefix("mcp__") {
            Some(rest) => mcp_tool(rest, "__", input)?,
            None => any_tool(input)?,
        },
    })
}

/// Every folder the tool may start from (which key it reads is not recorded): cwd, `path`, `dir_path`.
fn gemini_roots(input: &Object, own: Option<&str>) -> Vec<Option<String>> {
    let mut roots = vec![None];
    for root in [own, optional(input, "path"), optional(input, "dir_path")]
        .into_iter()
        .flatten()
    {
        let root = Some(root.to_string());
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

fn gemini_actions(tool: &str, input: &Object, server: Option<&str>) -> Result<Vec<Action>> {
    // First: an MCP tool may share a built-in's name, and its server has a root of its own.
    if let Some(server) = server.filter(|s| !s.is_empty()) {
        let server = Action::Mcp(server.into());
        return Ok([server].into_iter().chain(any_tool(input)?).collect());
    }
    if let Some(rest) = tool.strip_prefix("mcp_") {
        // `mcp_<server>_<tool>`: both names may hold "_", so every split is a candidate.
        return mcp_tool(rest, "_", input);
    }
    let roots = |own: Option<&str>| gemini_roots(input, own).into_iter();
    Ok(match tool {
        "run_shell_command" => vec![Action::Command(text(input, "command")?.into())],
        "read_file" | "write_file" | "replace" => vec![path_action(tool, input, "file_path")],
        "glob" => match optional(input, "pattern").filter(|p| !p.is_empty()) {
            Some(p) => roots(None)
                .map(|root| Action::File(js::join([root.as_deref().unwrap_or_default(), p])))
                .collect(),
            None => vec![no_path(tool)],
        },
        "grep_search" => {
            let include = optional(input, "include").or_else(|| optional(input, "include_pattern"));
            let globs: Vec<String> = include
                .filter(|g| !g.is_empty())
                .map(Into::into)
                .into_iter()
                .collect();
            roots(None)
                .map(|path| Action::Search {
                    path,
                    globs: globs.clone(),
                    dot: true,
                    rooted: true,
                    deep: true,
                })
                .collect()
        }
        "read_many_files" | "list_directory" => {
            let mut found = any_tool(input)?;
            // A file tool with no path or glob it can check is blocked.
            if !found
                .iter()
                .any(|a| matches!(a, Action::File(_) | Action::Search { .. }))
            {
                found.push(no_path(tool));
                return Ok(found);
            }
            if tool == "list_directory" {
                return Ok(found);
            }
            // `include` globs and `paths`: `any_tool` reads both, and Gemini searches its own root.
            found
                .into_iter()
                .flat_map(|a| match a {
                    Action::Search {
                        path,
                        globs,
                        dot,
                        deep,
                        ..
                    } => roots(path.as_deref())
                        .map(|path| Action::Search {
                            path,
                            globs: globs.clone(),
                            dot,
                            rooted: true,
                            deep,
                        })
                        .collect(),
                    other => vec![other],
                })
                .collect()
        }
        _ => any_tool(input)?,
    })
}

fn gemini_payload(event: &str, payload: &Object) -> Result<Normalised> {
    let cwd = optional(payload, "cwd").map_or_else(current_dir, |c| Ok(c.into()))?;
    let n = Normalised {
        actions: vec![],
        input: String::new(),
        model: None,
        cwd,
        headless: false,
    };
    if event == "BeforeAgent" {
        return Ok(Normalised {
            input: text(payload, "prompt")?.into(),
            ..n
        });
    }
    if event != "BeforeTool" {
        return unknown_event(event);
    }
    let tool = text(payload, "tool_name")?;
    let input = tool_input(payload.get("tool_input"))?;
    let server = payload
        .get("mcp_context")
        .and_then(Value::as_object)
        .and_then(|c| optional(c, "server_name"));
    let mut actions = gemini_actions(tool, input, server)?;
    if matches!(
        tool,
        "read_many_files" | "grep_search" | "glob" | "list_directory"
    ) {
        actions.extend(ignore_disabled(input));
    }
    let shell = tool == "run_shell_command";
    // The shell tool runs in `dir_path` (relative to the workspace root): paths are judged from there.
    let dir = optional(input, "dir_path").filter(|_| shell);
    Ok(Normalised {
        actions,
        input: if shell {
            text(input, "command")?.into()
        } else {
            stringify_object(input)
        },
        cwd: dir.map_or_else(|| n.cwd.clone(), |dir| js::resolve(&[&n.cwd, dir])),
        ..n
    })
}

/// `preToolUse`: the docs give only Shell's `tool_input`, so a file tool whose paths can't be found is
/// blocked.
fn cursor_actions(tool: &str, input: &Object) -> Result<Vec<Action>> {
    let mut found = any_tool(input)?;
    if tool == "Grep" {
        let globs = [input.get("glob"), input.get("include")]
            .into_iter()
            .flatten();
        let search = Action::Search {
            path: optional(input, "path").map(Into::into),
            globs: globs
                .flat_map(|g| {
                    g.as_array()
                        .map_or_else(|| std::slice::from_ref(g), Vec::as_slice)
                })
                .filter_map(|g| g.as_str().map(Into::into))
                .collect(),
            dot: false,
            rooted: false,
            deep: false,
        };
        found.insert(0, search);
        found.extend(ignore_disabled(input));
    } else if matches!(tool, "Write" | "Delete" | "Read")
        && !found
            .iter()
            .any(|a| matches!(a, Action::File(_) | Action::Uri(_)))
    {
        // The shape is unknown, so the call is blocked next to whatever else was found.
        found.push(no_path(tool));
    }
    Ok(found)
}

fn cursor_payload(event: &str, payload: &Object) -> Result<Normalised> {
    let workspace = || {
        payload
            .get("workspace_roots")
            .and_then(|r| r.get(0))
            .and_then(Value::as_str)
    };
    let cwd = optional(payload, "cwd")
        .or_else(workspace)
        .map_or_else(current_dir, |c| Ok(c.into()))?;
    let model = optional(payload, "model").map(Into::into);
    let n = Normalised {
        actions: vec![],
        input: String::new(),
        model,
        cwd,
        headless: false,
    };
    // Cursor's `tool_input` is a JSON string per the docs; an object is accepted too.
    let input = || {
        let input = payload.get("tool_input");
        match input.and_then(Value::as_str) {
            Some(raw) => match parse_json(raw) {
                Some(Value::Object(o)) => Ok(o),
                _ => error("the payload has no tool_input object"),
            },
            None => tool_input(input).cloned(),
        }
    };
    let (actions, scanned) = match event {
        "beforeShellExecution" => {
            let command = text(payload, "command")?;
            (vec![Action::Command(command.into())], command.into())
        }
        // The file's content is not scanned: the read is judged by its path.
        "beforeReadFile" => (
            vec![path_action("Read", payload, "file_path")],
            String::new(),
        ),
        "beforeSubmitPrompt" => {
            // Attached files are read too.
            let attached = payload.get("attachments").and_then(Value::as_array);
            let path = |a: &Value| {
                Some(Action::File(
                    a.as_object()?.get("file_path")?.as_str()?.into(),
                ))
            };
            let prompt = text(payload, "prompt")?;
            (
                attached.into_iter().flatten().filter_map(path).collect(),
                prompt.into(),
            )
        }
        "preToolUse" => {
            let input = input()?;
            (
                cursor_actions(text(payload, "tool_name")?, &input)?,
                stringify_object(&input),
            )
        }
        "beforeMCPExecution" => {
            let input = input()?;
            let server = Action::Mcp(text(payload, "mcp_server_name")?.into());
            let actions = [server].into_iter().chain(any_tool(&input)?).collect();
            (actions, stringify_object(&input))
        }
        _ => return unknown_event(event),
    };
    Ok(Normalised {
        actions,
        input: scanned,
        ..n
    })
}

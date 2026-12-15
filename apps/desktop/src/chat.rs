//! The chat block (#74; ThinkRail-inspired, the owner's "one agent, two views", 2026-11-02): the
//! selected session's Claude Code conversation, read from Claude Code's own transcript, and a line
//! that types into that same agent (herdr's `agent.prompt`). Herdr's Claude integration tells which
//! session a pane runs (`agent_session`, kind `id`); the transcript is
//! `<config>/projects/<folder>/<id>.jsonl`, written from the first message on.

use std::io::{self, BufRead, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use gpui::SharedString;
use serde_json::Value;

/// Where a transcript is first read from: its last 16 MiB. One here is 160 MB, and its own request
/// records filled 1.7 of its last 2 MiB, leaving one message (measured 2026-11-02).
const TAIL: u64 = 16 << 20;
/// Claude Code's own markup in a user line: shown in the terminal, not said by you.
const MARKUP: [&str; 11] = [
    "<command-name>",
    "<command-message>",
    "<command-args>",
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<local-command-caveat>",
    "<bash-input>",
    "<bash-stdout>",
    "<bash-stderr>",
    "<task-notification>",
    "<system-reminder>",
];
/// The lines kept: a long session's start isn't the chat's.
const KEEP: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    You,
    Agent,
    Tool,
    Thinking,
    /// What Blockodile's rules said of the tool call above it (#157).
    Rule,
    /// Where a run of the conversation starts (a ticket's, a review's, a fix round's) and how it
    /// went: the window's, between the runs' own transcripts (#68).
    Step,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub who: Who,
    /// Cheap to clone: every frame draws them.
    pub text: SharedString,
    /// A tool call's: its id, and its answer once its result came (`Some(true)`: you said no at
    /// its prompt).
    pub id: Option<SharedString>,
    pub refused: Option<bool>,
}

/// How a rule's line starts: what the counts in This run go by.
pub const STOPPED: &str = "Blockodile stopped this";
pub const ASKED: &str = "Blockodile asked first";
pub const WARNED: &str = "Blockodile warned";

/// Claude Code's config folder: `CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub fn config_dir() -> PathBuf {
    match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".claude"),
    }
}

/// Session `id`'s transcript, in whichever project folder Claude Code put it; none before its first
/// message, or for an id that isn't a UUID (it becomes part of a path).
pub fn transcript(config: &Path, id: &str) -> Option<PathBuf> {
    let uuid = id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let projects = std::fs::read_dir(config.join("projects"))
        .ok()
        .filter(|_| uuid)?;
    (projects.flatten())
        .map(|e| e.path().join(format!("{id}.jsonl")))
        .find(|p| p.is_file())
}

/// Where pasted images are saved, for the agent to open by their path.
// shortcut: macOS's $TMPDIR is the user's own (0700); on a shared /tmp (Linux) another user could
// make this folder first, so use a private one there if the window ever runs off macOS.
pub fn paste_dir() -> PathBuf {
    std::env::temp_dir().join("blockodile-pastes")
}

/// What a paste after `before` puts in the message: its text where it's pasted, and each image saved
/// in `dir` and named by its path, a word of its own, which Claude opens like any image path in a
/// message. The same image is the same file.
// shortcut: a TIFF, BMP or SVG is saved as it is, and Claude reads PNG, JPEG, GIF and WebP; convert
// with `sips` if a pasted one ever arrives in another format (gpui prefers PNG when there is one).
pub fn pasted(entries: &[gpui::ClipboardEntry], before: &str, dir: &Path) -> io::Result<String> {
    use gpui::{ClipboardEntry, ImageFormat};
    let mut out = String::new();
    for e in entries {
        let (part, image) = match e {
            ClipboardEntry::String(s) => (s.text().clone(), false),
            ClipboardEntry::Image(img) => {
                let ext = match img.format {
                    ImageFormat::Png => "png",
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    ImageFormat::Gif => "gif",
                    ImageFormat::Svg => "svg",
                    ImageFormat::Bmp => "bmp",
                    ImageFormat::Tiff => "tiff",
                };
                std::fs::create_dir_all(dir)?;
                let path = dir.join(format!("{:016x}.{ext}", img.id()));
                std::fs::write(&path, img.bytes())?;
                (format!("{} ", path.display()), true)
            }
        };
        let last = out.chars().last().or_else(|| before.chars().last());
        if image && last.is_some_and(|c| !c.is_whitespace()) {
            out.push(' ');
        }
        out.push_str(&part);
    }
    Ok(out)
}

/// The chat lines of transcript lines: what you typed (also while the agent worked: a queued
/// message), the agent's thinking and text, and each tool call as one line (its name and what it ran
/// on). Thinking kept only as a signature, tool results, side chains, compaction summaries,
/// interruption notes, Claude Code's own records and markup, and a line that isn't JSON are left out.
#[cfg(test)]
pub fn lines(jsonl: &str) -> Vec<Line> {
    let mut out = Vec::new();
    extend(&mut out, jsonl);
    out
}

/// `lines`, onto the lines read before: a call's result often comes in a later read than the call
/// (an ask waits for you), so it is matched against all of them. True when anything changed.
pub fn extend(out: &mut Vec<Line>, jsonl: &str) -> bool {
    let before = out.len();
    let mut answered = false;
    // Claude Code writes compact JSON: a chat line has one of these, and the big request records
    // (most of a long transcript's bytes) are never parsed.
    let candidate = |l: &&str| {
        [
            "\"type\":\"user\"",
            "\"type\":\"assistant\"",
            "queued_command",
        ]
        .iter()
        .any(|k| l.contains(k))
    };
    for v in (jsonl.lines().filter(candidate)).filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let hidden = [
            "isSidechain",
            "isMeta",
            "isCompactSummary",
            "isVisibleInTranscriptOnly",
        ];
        if hidden.iter().any(|k| v[k] == true) {
            continue;
        }
        let content = &v["message"]["content"];
        let blocks = content.as_array().map_or(&[][..], Vec::as_slice);
        match v["type"].as_str() {
            Some("user") => {
                for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
                    let said = result_text(&b["content"]);
                    let id = b["tool_use_id"].as_str();
                    let call = out.iter().rposition(|l| {
                        l.who == Who::Tool && l.id.as_ref().map(|i| i.as_ref()) == id
                    });
                    let error = b["is_error"] == true;
                    let refused = error
                        && (said.starts_with("The user doesn't want to proceed")
                            || said.starts_with("[Request interrupted by user for tool use]"));
                    if let Some(i) = call {
                        answered |= out[i].refused != Some(refused);
                        out[i].refused = Some(refused);
                    }
                    let Some(why) = hook_said(&said).filter(|_| error) else {
                        continue;
                    };
                    let at = match call {
                        Some(i) => {
                            secret_cut(&mut out[i], why);
                            i + 1
                        }
                        None => out.len(),
                    };
                    out.insert(at, line(Who::Rule, &format!("{STOPPED}: {why}")));
                    answered = true;
                }
                let text = blocks
                    .iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str());
                out.extend(
                    content
                        .as_str()
                        .into_iter()
                        .chain(text)
                        .filter_map(said)
                        .map(|t| line(Who::You, t)),
                );
            }
            // A message sent while the agent worked; Claude Code queues others' too (a background
            // task's notice, another agent's message): only yours.
            Some("attachment") => {
                let a = &v["attachment"];
                let yours = a["type"] == "queued_command"
                    && a["commandMode"] == "prompt"
                    && a["origin"]["kind"] == "human"
                    && a["isMeta"] != true;
                let prompt = a["prompt"].as_str().filter(|_| yours);
                out.extend(prompt.and_then(said).map(|t| line(Who::You, t)));
            }
            Some("assistant") => {
                for b in blocks {
                    match b["type"].as_str() {
                        Some(kind @ ("text" | "thinking")) => {
                            let t = b[kind].as_str().unwrap_or_default().trim();
                            let who = if kind == "text" {
                                Who::Agent
                            } else {
                                Who::Thinking
                            };
                            if !t.is_empty() {
                                out.push(line(who, t));
                            }
                        }
                        Some("tool_use") => {
                            let mut l = line(Who::Tool, &tool(b));
                            l.id = b["id"].as_str().map(|i| i.to_string().into());
                            out.push(l);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out.len() != before || answered
}

/// What you said in a user line's text, unless it's Claude Code's own: its markup, or an
/// interruption note.
fn said(t: &str) -> Option<&str> {
    let t = t.trim();
    let own = MARKUP.iter().any(|m| t.starts_with(m)) || t.starts_with("[Request interrupted");
    (!t.is_empty() && !own).then_some(t)
}

pub fn line(who: Who, text: &str) -> Line {
    Line {
        who,
        text: text.to_string().into(),
        id: None,
        refused: None,
    }
}

/// A tool result's text: a string, or its text blocks.
fn result_text(content: &Value) -> String {
    match content.as_str() {
        Some(t) => t.to_string(),
        None => (content.as_array().into_iter().flatten())
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// The hook's message in a denied call's result, as Claude Code records it (probed 2026-11-12):
/// `PreToolUse:<Tool> hook error: blockodile: <message>` for its deny, and
/// `PreToolUse:<Tool> hook error: [<command>]: blockodile: <message>` when it failed closed (exit
/// 2). Its first line, and only at the start: a failed command's output that quotes it isn't it.
fn hook_said(said: &str) -> Option<&str> {
    let rest = said
        .strip_prefix("PreToolUse:")?
        .split_once(" hook error: ")?
        .1;
    let why = match rest.strip_prefix("blockodile: ") {
        Some(w) => w,
        None => rest.strip_prefix('[')?.split_once("]: blockodile: ")?.1,
    };
    why.lines().next().map(str::trim).filter(|w| !w.is_empty())
}

/// A call the rules found a secret in shows its tool's name only: its command could hold it.
fn secret_cut(call: &mut Line, why: &str) {
    if why.contains("rule \"secrets:") {
        let name = call.text.split(' ').next().unwrap_or_default().to_string();
        call.text = name.into();
    }
}

/// The chat's lines with what the rules said of a call that its transcript doesn't: a warn, and an
/// ask answered at its prompt. From the hook's log (`decisions.jsonl`), matched by the call's id
/// (`tool_use_id`, which the hook logs beside its time, agent and rule, never what ran): another
/// session's never lands here. A block is in the transcript already, and so is an ask that a run
/// with no prompt turned into one.
pub fn with_rules(lines: &[Line], log: &[crate::rules::Logged]) -> Vec<Line> {
    let mut out = lines.to_vec();
    let said = |d: &&crate::rules::Logged| {
        !d.call.is_empty() && matches!(d.decision.as_str(), "ask" | "warn")
    };
    for d in log.iter().filter(said) {
        let mine = |l: &Line| {
            l.who == Who::Tool && l.id.as_ref().map(|i| i.as_ref()) == Some(d.call.as_str())
        };
        let Some(i) = out.iter().position(mine) else {
            continue;
        };
        let after = out[i + 1..]
            .iter()
            .take_while(|l| l.who == Who::Rule)
            .count();
        if out[i + 1..i + 1 + after]
            .iter()
            .any(|l| l.text.starts_with(STOPPED))
        {
            continue;
        }
        let rule = match d.rule.as_str() {
            "" => String::new(),
            r => format!(": rule \"{r}\""),
        };
        let text = match (d.decision.as_str(), out[i].refused) {
            ("ask", Some(true)) => format!("{ASKED}{rule}. You said no"),
            ("ask", Some(false)) => format!("{ASKED}{rule}. You allowed it"),
            ("ask", None) => format!("{ASKED}{rule}"),
            _ => format!("{WARNED}{rule}"),
        };
        secret_cut(&mut out[i], &text);
        out.insert(i + 1 + after, line(Who::Rule, &text));
    }
    out
}

/// What the rules did in a chat: (stopped, asked).
pub fn rules_count(lines: &[Line]) -> (usize, usize) {
    let n = |p: &str| {
        (lines.iter())
            .filter(|l| l.who == Who::Rule && l.text.starts_with(p))
            .count()
    };
    (n(STOPPED), n(ASKED))
}

/// A tool call in one line: its name, then the first of its usual inputs, cut at 100 characters.
fn tool(b: &Value) -> String {
    let name = b["name"].as_str().unwrap_or("tool");
    let keys = [
        "command",
        "file_path",
        "path",
        "pattern",
        "url",
        "description",
        "prompt",
    ];
    let what = keys
        .iter()
        .find_map(|k| b["input"][k].as_str())
        .unwrap_or_default();
    let first = what.lines().next().unwrap_or_default();
    let cut: String = first.chars().take(100).collect();
    let more = if cut.len() < what.trim_end().len() {
        "…"
    } else {
        ""
    };
    format!("{name} {cut}{more}").trim_end().to_string()
}

/// Claude Code's effort levels (`claude --help`: `--effort`, and its `/effort` command).
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// What the chat's agent runs on (ThinkRail's model chip and context meter): its last reply's
/// model, effort and context, a `/model` or `/effort` answered since showing at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Its model's name ("Opus 5.5")…
    pub model: Option<String>,
    /// …and id, for its window: none after a `/model`, until the next reply says it.
    pub model_id: Option<String>,
    pub effort: Option<String>,
    /// The tokens its last reply was sent with: its input, cached and not.
    pub context: Option<u64>,
}

impl Status {
    /// Its model's context window: 1M from the 4.6 models on (Anthropic's model table), 200K
    /// before, or 1M when more than 200K is in it (an older model's 1M beta).
    pub fn window(&self) -> Option<u64> {
        let id = self.model_id.as_deref()?.strip_prefix("claude-")?;
        let mut parts = id.split('-');
        parts
            .next()
            .filter(|f| f.chars().all(|c| c.is_ascii_alphabetic()))?;
        let mut version = parts.map_while(|p| p.parse::<u32>().ok().filter(|n| *n < 100));
        let (major, minor) = (version.next()?, version.next().unwrap_or(0));
        let big = major >= 5 || (major == 4 && minor >= 6);
        let past = self.context.is_some_and(|c| c > 200_000);
        Some(if big || past { 1_000_000 } else { 200_000 })
    }
}

/// `s` with transcript lines `jsonl` read (oldest first). Claude Code's own reply to an API error
/// (model `<synthetic>`) and a subagent's (a side chain) aren't the session's.
pub fn status(mut s: Status, jsonl: &str) -> Status {
    for l in jsonl.lines() {
        if l.contains("\"type\":\"assistant\"") && l.contains("\"usage\"") {
            let Ok(v) = serde_json::from_str::<Value>(l) else {
                continue;
            };
            let id = v["message"]["model"]
                .as_str()
                .filter(|m| m.starts_with("claude-"));
            let Some(id) = id.filter(|_| v["isSidechain"] != true) else {
                continue;
            };
            let u = &v["message"]["usage"];
            let kinds = [
                "input_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ];
            s.context = Some(kinds.iter().filter_map(|k| u[k].as_u64()).sum());
            (s.model, s.model_id) = (Some(model_name(id)), Some(id.to_string()));
            s.effort = v["effort"].as_str().map(String::from).or(s.effort);
        } else if l.contains("<local-command-stdout>") {
            answered(&mut s, l);
        }
    }
    s
}

/// `/model`'s or `/effort`'s answer (Claude Code 2.1), when line `l` is one: a user line whose
/// whole content is Claude Code's output, not a tool's output quoting it. "Set model to `Fable 5
/// (default)` and saved as your default…", "Set effort level to xhigh (saved as your default…)",
/// or a capped level: "Effort 'max' exceeds the cap…; set to 'high' instead".
fn answered(s: &mut Status, l: &str) {
    let Ok(v) = serde_json::from_str::<Value>(l) else {
        return;
    };
    let said = (v["message"]["content"].as_str())
        .filter(|_| v["type"] == "user")
        .and_then(|c| c.strip_prefix("<local-command-stdout>"));
    let Some(said) = said else {
        return;
    };
    if let Some(name) = said.strip_prefix("Set model to `") {
        let name = name.split('`').next().unwrap_or_default();
        let name = name.split(" (").next().unwrap_or_default().trim();
        (s.model, s.model_id) = (Some(name.to_string()).filter(|n| !n.is_empty()), None);
        return;
    }
    let level = match said.strip_prefix("Set effort level to ") {
        Some(rest) => rest.split([' ', '(', ':', '<']).next(),
        None => (said.starts_with("Effort '"))
            .then(|| said.split("; set to '").nth(1))
            .flatten()
            .and_then(|rest| rest.split('\'').next()),
    };
    if let Some(level) = level.filter(|l| EFFORTS.contains(l)) {
        s.effort = Some(level.to_string());
    }
}

/// Claude Code's aliases for each family's latest model (`claude --help`).
pub(crate) const MODELS: [(&str, &str); 4] = [
    ("fable", "Fable"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

/// The model chip's rows (ThinkRail's model and effort picker): a model or effort to switch to, as
/// its label and what is typed into the agent (`/model <alias>`, `/effort <level>`), the one `s`
/// runs on marked.
pub fn agent_rows(s: Option<&Status>) -> Vec<(String, String)> {
    let model = (s.and_then(|s| s.model.as_deref()))
        .unwrap_or_default()
        .to_lowercase();
    let effort = s.and_then(|s| s.effort.as_deref());
    let now = |on: bool| if on { " (current)" } else { "" };
    let models = MODELS.map(|(alias, name)| {
        let on = model.starts_with(alias);
        (
            format!("Model: {name}{}", now(on)),
            format!("/model {alias}"),
        )
    });
    let efforts = EFFORTS.map(|e| {
        let label = format!("Effort: {e}{}", now(effort == Some(e)));
        (label, format!("/effort {e}"))
    });
    models.into_iter().chain(efforts).collect()
}

/// The model chip's rows in a plain shell: a model or effort for the `claude` ↵ starts there, as
/// its label and flag (`--model <alias>`, `--effort <level>`: Claude Code's `/model` and `/effort`
/// at start, for that session only), the one `s` shows marked.
pub fn start_rows(s: Option<&Status>) -> Vec<(String, String)> {
    let rows = agent_rows(s).into_iter();
    rows.map(|(label, typed)| (label, typed.replacen('/', "--", 1)))
        .collect()
}

/// `flags` with `flag` (`--effort high`) in place of any other value of its own.
pub fn set_flag(flags: &mut Vec<String>, flag: String) {
    let name = flag.split(' ').next().unwrap_or_default();
    flags.retain(|f| f.split(' ').next() != Some(name));
    flags.push(flag);
}

/// A model id as people say it: `claude-opus-5-5` is Opus 5.5 (a date at its end dropped); an id
/// in another shape stays as it is.
pub fn model_name(id: &str) -> String {
    let Some(rest) = id.strip_prefix("claude-") else {
        return id.to_string();
    };
    let mut parts = rest.split('-');
    let family = parts.next().unwrap_or_default();
    if family.is_empty() || !family.chars().all(|c| c.is_ascii_alphabetic()) {
        return id.to_string();
    }
    let version: Vec<&str> = parts.take_while(|p| p.len() < 8).collect();
    let mut name = family[..1].to_uppercase() + &family[1..];
    if !version.is_empty() {
        name = format!("{name} {}", version.join("."));
    }
    name
}

/// What a plain `claude` starts on in `folder` (the agent chip of a session with none): the model
/// its settings set (the folder's `.claude/settings.local.json`, then its `.claude/settings.json`,
/// then the user's; an alias is the newest session's model of its family), else the one the
/// newest interactive session started on (the account's default, which no file says); and the effort the same settings give it: the model's own
/// (`modelSettings`), else the folder's `effortLevel`. A `model` picked for it (`--model`) comes
/// first.
pub fn start_status(config: &Path, folder: Option<&Path>, model: Option<&str>) -> Status {
    let read = |p: PathBuf| {
        let text = std::fs::read_to_string(p).ok()?;
        serde_json::from_str::<Value>(&text).ok()
    };
    let mut files = Vec::new();
    if let Some(f) = folder {
        files.extend(read(f.join(".claude/settings.local.json")));
        files.extend(read(f.join(".claude/settings.json")));
    }
    let folder_files = files.len();
    files.extend(read(config.join("settings.json")));
    // `[1m]` asks for the 1M window; the id is what's before it.
    let bare = |m: &str| m.split('[').next().unwrap_or(m).to_string();
    let set = model
        .or_else(|| (files.iter()).find_map(|f| f["model"].as_str().filter(|m| !m.is_empty())));
    let set = set.map(bare);
    let last = || last_start(config).map(|m| bare(&m));
    let model = match set {
        // An alias (`opus`) starts its family's newest: the one the last session started on, if
        // it's that family (its `modelSettings` effort is under the id).
        Some(a) if MODELS.iter().any(|(m, _)| *m == a) => {
            let last = last().filter(|id| id.starts_with(&format!("claude-{a}-")));
            Some(last.unwrap_or(a))
        }
        set => set.or_else(last),
    };
    let model = model.as_deref();
    let id = model.filter(|m| m.starts_with("claude-"));
    let name = model.map(|m| match MODELS.iter().find(|(alias, _)| *alias == m) {
        Some((_, family)) => family.to_string(),
        None => model_name(m),
    });
    // As Claude Code 2.1.317's code reads (review of #106): the model's own `modelSettings` effort
    // from any of them, else the folder's `effortLevel`; `max` is never kept in settings.
    // shortcut: it still applies the user's own `effortLevel` to its older models (Opus 4.x and 5,
    // Sonnet 4.x and 5, Fable 5 and 5.1), none shown for those here; add it if one is the default.
    let kept = |e: &&str| EFFORTS[..4].contains(e);
    let own = files.iter().find_map(|f| {
        let e = id.and_then(|id| f["modelSettings"][id]["effortLevel"].as_str());
        e.filter(kept)
    });
    let effort = own.or_else(|| {
        files[..folder_files]
            .iter()
            .find_map(|f| f["effortLevel"].as_str().filter(kept))
    });
    Status {
        model: name,
        model_id: id.map(String::from),
        effort: effort.map(String::from),
        context: None,
    }
}

/// How a session this window started on a picked model (`--model`) begins its id: that model isn't
/// the default, so `last_start` leaves its transcript out (a random id begins so once in 2³²).
pub const PICKED: &str = "b10cd11e";

/// A session id for `claude --session-id` that begins with `PICKED`: a random v4 UUID otherwise.
pub fn picked_session_id() -> Option<String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .ok()?;
    (b[6], b[8]) = ((b[6] & 0x0f) | 0x40, (b[8] & 0x3f) | 0x80);
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let (a, rest) = (PICKED, &h[8..]);
    Some(format!(
        "{a}-{}-{}-{}-{}",
        &rest[..4],
        &rest[4..8],
        &rest[8..12],
        &rest[12..]
    ))
}

/// The model the newest interactive session (`claude` typed, not a `claude -p` run) started on,
/// of the 20 newest transcripts: its first reply's, unless a `/model` came before it.
fn last_start(config: &Path) -> Option<String> {
    let folders = std::fs::read_dir(config.join("projects")).ok()?.flatten();
    let files = folders.filter_map(|d| std::fs::read_dir(d.path()).ok());
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = (files.flatten().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter(|e| !e.file_name().to_string_lossy().starts_with(PICKED))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    all.sort_by_key(|f| std::cmp::Reverse(f.0));
    all.into_iter().take(20).find_map(|(_, p)| {
        // Its first reply comes after the session's opening records (half a MiB here): read line
        // by line up to it, 8 MiB at most.
        let f = std::fs::File::open(p).ok()?;
        let lines = io::BufReader::new(f.take(8 << 20)).split(b'\n');
        first_model(
            lines
                .map_while(Result::ok)
                .map(|l| String::from_utf8_lossy(&l).into_owned()),
        )
    })
}

/// The model of the first reply in transcript lines `lines`, for an interactive session's
/// (`entrypoint` `cli`) with no `/model` before it; a subagent's and an error's replies left out.
fn first_model(lines: impl Iterator<Item = String>) -> Option<String> {
    for l in lines {
        let Ok(v) = serde_json::from_str::<Value>(&l) else {
            continue;
        };
        if v["entrypoint"].as_str().is_some_and(|e| e != "cli")
            || (v["type"] == "user" && l.contains("<command-name>/model"))
        {
            return None;
        }
        let id = v["message"]["model"].as_str();
        let reply = v["type"] == "assistant" && v["isSidechain"] != true;
        if let Some(id) = id.filter(|m| m.starts_with("claude-") && reply) {
            return Some(id.to_string());
        }
    }
    None
}

/// The context meter's words: how full the window is ("35% of 1M"), one decimal under 10%.
pub fn context_label(tokens: u64, window: u64) -> String {
    let pct = tokens as f64 * 100. / window as f64;
    let pct = if pct < 10. {
        format!("{pct:.1}")
    } else {
        format!("{pct:.0}")
    };
    let size = match window {
        w if w % 1_000_000 == 0 => format!("{}M", w / 1_000_000),
        w => format!("{}K", w / 1000),
    };
    format!("{pct}% of {size}")
}

/// A transcript read as it grows: its tail first, then whatever was appended since, whole lines only.
pub struct Reader {
    pub path: PathBuf,
    offset: Option<u64>,
    pub lines: Vec<Line>,
    /// Its agent's model, effort and context (`status`).
    pub status: Status,
    /// The first read began past the start: earlier messages aren't shown.
    pub cut: bool,
}

impl Reader {
    pub fn new(path: PathBuf) -> Self {
        Reader {
            path,
            offset: None,
            lines: Vec::new(),
            status: Status::default(),
            cut: false,
        }
    }

    /// Reads what was added since the last read, its status too; true when there are new lines.
    pub fn read(&mut self) -> io::Result<bool> {
        let mut f = std::fs::File::open(&self.path)?;
        let len = f.metadata()?.len();
        let from = match self.offset {
            Some(at) if at <= len => at,
            // First read, or the file was replaced by a shorter one: its tail.
            _ => {
                self.lines.clear();
                self.status = Status::default();
                len.saturating_sub(TAIL)
            }
        };
        let start = self.offset.is_none_or(|at| at > len);
        f.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes)?;
        // Whole lines only: a line being written is read next time.
        let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else {
            self.offset = Some(from);
            // A tail begun mid-line: its first, partial line won't parse when it ends.
            self.cut |= start && from > 0;
            return Ok(false);
        };
        let mut text = String::from_utf8_lossy(&bytes[..=end]).into_owned();
        if start && from > 0 {
            // The tail began mid-line.
            text = text
                .split_once('\n')
                .map_or(String::new(), |(_, rest)| rest.to_string());
            self.cut = true;
        }
        self.offset = Some(from + end as u64 + 1);
        let changed = extend(&mut self.lines, &text);
        self.status = status(std::mem::take(&mut self.status), &text);
        let over = self.lines.len().saturating_sub(KEEP);
        if over > 0 {
            self.lines.drain(..over);
            self.cut = true;
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_claude_starts_on_its_settings_model_else_the_last_session_s() {
        let dir = std::env::temp_dir().join(format!("bk-start-{}", std::process::id()));
        let (folder, projects) = (dir.join("repo"), dir.join("config/projects"));
        for d in [
            folder.join(".claude"),
            projects.join("-a"),
            projects.join("-b"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        let config = dir.join("config");
        let line = |v: serde_json::Value| v.to_string() + "\n";
        let reply = |model: &str, side: bool| {
            let msg = serde_json::json!({"model": model, "content": []});
            line(serde_json::json!({"type": "assistant", "isSidechain": side, "message": msg}))
        };
        // Its opening records are long (half a MiB in a real one): the reply comes after.
        let pad = "x".repeat(600_000);
        let start = |entry: &str| {
            line(serde_json::json!({"type": "user", "entrypoint": entry, "pad": pad}))
        };
        let at = |p: &Path, text: String, age: u64| {
            std::fs::write(p, text).unwrap();
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(when)
                .unwrap();
        };
        // The newest is a `claude -p` run's and the next picked its model first: the default is
        // the one before, past a subagent's and an error's replies.
        at(
            &projects.join("-a/run.jsonl"),
            start("sdk-cli") + &reply("claude-haiku-5-5", false),
            1,
        );
        let picked =
            r#"{"type":"user","message":{"content":"<command-name>/model</command-name>"}}"#;
        at(
            &projects.join("-b/pick.jsonl"),
            format!("{picked}\n") + &reply("claude-sonnet-5-5", false),
            2,
        );
        let plain = start("cli")
            + &reply("claude-haiku-5-5", true)
            + &reply("<synthetic>", false)
            + &reply("claude-opus-5-5", false);
        at(&projects.join("-b/plain.jsonl"), plain, 3);
        // Newest of all: one this window started on a picked model, which isn't the default.
        let picked = format!("-a/{PICKED}-0000-4000-8000-000000000000.jsonl");
        at(
            &projects.join(picked),
            start("cli") + &reply("claude-haiku-5-5", false),
            0,
        );
        let user = r#"{"effortLevel": "high", "modelSettings": {"claude-opus-5-5": {"effortLevel": "xhigh"}}}"#;
        std::fs::write(config.join("settings.json"), user).unwrap();
        let s = start_status(&config, Some(&folder), None);
        assert_eq!(
            (
                s.model.as_deref(),
                s.model_id.as_deref(),
                s.effort.as_deref()
            ),
            (Some("Opus 5.5"), Some("claude-opus-5-5"), Some("xhigh")),
            "no model set: the last plain session's, at its own effort"
        );
        let project = r#"{"model": "claude-sonnet-5-5[1m]"}"#;
        std::fs::write(folder.join(".claude/settings.json"), project).unwrap();
        let s = start_status(&config, Some(&folder), None);
        assert_eq!(
            (
                s.model.as_deref(),
                s.model_id.as_deref(),
                s.effort.as_deref()
            ),
            (Some("Sonnet 5.5"), Some("claude-sonnet-5-5"), None),
            "the folder's model: the user's own effortLevel isn't its"
        );
        let project = r#"{"model": "claude-sonnet-5-5[1m]", "effortLevel": "low"}"#;
        std::fs::write(folder.join(".claude/settings.json"), project).unwrap();
        let local = r#"{"model": "sonnet", "effortLevel": "max"}"#;
        std::fs::write(folder.join(".claude/settings.local.json"), local).unwrap();
        let s = start_status(&config, Some(&folder), None);
        assert_eq!(
            (
                s.model.as_deref(),
                s.model_id.as_deref(),
                s.effort.as_deref()
            ),
            (Some("Sonnet"), None, Some("low")),
            "the folder's local settings first; an alias no session started on names its family; \
             max isn't kept"
        );
        let user = r#"{"model": "opus[1m]", "modelSettings": {"claude-opus-5-5": {"effortLevel": "xhigh"}}}"#;
        std::fs::write(config.join("settings.json"), user).unwrap();
        let s = start_status(&config, None, None);
        assert_eq!(
            (
                s.model.as_deref(),
                s.model_id.as_deref(),
                s.effort.as_deref()
            ),
            (Some("Opus 5.5"), Some("claude-opus-5-5"), Some("xhigh")),
            "an alias is the model of its family the last session started on, at that one's effort"
        );
        let s = start_status(&config, Some(&folder), Some("haiku"));
        assert_eq!(
            (s.model.as_deref(), s.effort.as_deref()),
            (Some("Haiku"), Some("low")),
            "a picked --model comes before every setting"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_plain_shell_s_picks_are_claude_s_start_flags_one_value_each() {
        let rows = start_rows(None);
        assert_eq!(rows[1], ("Model: Opus".into(), "--model opus".into()));
        assert_eq!(rows.last().unwrap().1, "--effort max");
        let mut flags = Vec::new();
        for f in ["--model opus", "--effort high", "--model sonnet"] {
            set_flag(&mut flags, f.into());
        }
        assert_eq!(
            flags,
            ["--effort high", "--model sonnet"],
            "a new pick replaces its own"
        );
        let id = picked_session_id().unwrap();
        assert!(id.starts_with(PICKED) && id.len() == 36, "{id}");
        assert_eq!(
            (&id[14..15], id.matches('-').count()),
            ("4", 4),
            "a v4 UUID: {id}"
        );
        assert_ne!(id, picked_session_id().unwrap());
    }

    fn use_(id: &str, cmd: &str) -> String {
        serde_json::json!({"type": "assistant", "message": {"role": "assistant",
            "content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": cmd}}]}})
        .to_string()
            + "\n"
    }

    fn result(id: &str, said: &str, error: bool) -> String {
        serde_json::json!({"type": "user", "message": {"role": "user",
            "content": [{"type": "tool_result", "tool_use_id": id, "content": said, "is_error": error}]}})
        .to_string()
            + "\n"
    }

    fn logged(call: &str, decision: &str, rule: &str) -> crate::rules::Logged {
        crate::rules::Logged {
            at: "2026-11-12T04:20:02.120+01:00".into(),
            agent: "claude-code".into(),
            kind: "command".into(),
            decision: decision.into(),
            rule: rule.into(),
            call: call.into(),
        }
    }

    fn shown(l: &[Line]) -> Vec<(Who, String)> {
        l.iter().map(|l| (l.who, l.text.to_string())).collect()
    }

    const DENY: &str = "PreToolUse:Bash hook error: blockodile: blocked by rule \"files:.env\"";

    #[test]
    fn what_the_rules_stopped_shows_under_the_call_it_stopped() {
        // As Claude Code records the hook's deny (probed 2026-11-12), and its exit 2 (failed closed).
        let t = use_("t1", "cat .env")
            + &result("t1", DENY, true)
            + &use_("t2", "ls")
            + &result("t2", "ls: x: No such file", true)
            + &use_("t3", "git status")
            + &result("t3", "PreToolUse:Bash hook error: [git status]: blockodile: this Mac's rules can't be read (bad). Run \"blockodile status\".", true)
            // A failed command whose output quotes the marker isn't a stop.
            + &use_("t4", "cargo test")
            + &result("t4", &format!("Exit code 1\nleft: \"{DENY}\""), true);
        assert_eq!(
            shown(&lines(&t)),
            [
                (Who::Tool, "Bash cat .env".into()),
                (
                    Who::Rule,
                    "Blockodile stopped this: blocked by rule \"files:.env\"".into()
                ),
                (Who::Tool, "Bash ls".into()),
                (Who::Tool, "Bash git status".into()),
                (
                    Who::Rule,
                    "Blockodile stopped this: this Mac's rules can't be read (bad). Run \"blockodile status\".".into()
                ),
                (Who::Tool, "Bash cargo test".into()),
            ]
        );
        assert_eq!(rules_count(&lines(&t)), (2, 0));
        // Two calls in one message, the first one stopped: its line goes under it.
        let both = use_("a", "cat .env")
            + &use_("b", "ls")
            + &result("b", "x", false)
            + &result("a", DENY, true);
        assert_eq!(
            shown(&lines(&both))[1].1,
            "Blockodile stopped this: blocked by rule \"files:.env\""
        );
        // A secret's call shows its tool's name only: its command could hold the secret.
        let secret = use_("s", "curl -H 'Authorization: Bearer ghp_x'")
            + &result(
                "s",
                "PreToolUse:Bash hook error: blockodile: blocked by rule \"secrets:github-token\"",
                true,
            );
        assert_eq!(shown(&lines(&secret))[0], (Who::Tool, "Bash".into()));
        let none = use_("n", "ls") + &result("n", "a b", false);
        assert!(
            lines(&none).iter().all(|l| l.who != Who::Rule),
            "nothing stopped: no line"
        );
    }

    #[test]
    fn an_ask_answered_at_its_prompt_and_a_warn_come_from_the_hooks_log_by_their_call() {
        let t = use_("t1", "npm publish")
            + &result("t1", "done", false)
            + &use_("t2", "git push")
            + &result(
                "t2",
                "The user doesn't want to proceed with this tool use.",
                true,
            )
            + &use_("t3", "curl x")
            + &result("t3", "ok", false)
            + &use_("t4", "npm publish --tag next");
        let log = [
            logged("t1", "ask", "npm publish"),
            logged("t2", "ask", "git push"),
            logged("t3", "warn", "curl"),
            // Still at its prompt: no answer yet.
            logged("t4", "ask", "npm publish"),
            // Another session's call, a line from before calls were logged, and a block (the
            // transcript has blocks).
            logged("other", "warn", "theirs"),
            logged("", "warn", "old"),
            logged("t3", "block", "said already"),
        ];
        assert_eq!(
            shown(&with_rules(&lines(&t), &log)),
            [
                (Who::Tool, "Bash npm publish".into()),
                (
                    Who::Rule,
                    "Blockodile asked first: rule \"npm publish\". You allowed it".into()
                ),
                (Who::Tool, "Bash git push".into()),
                (
                    Who::Rule,
                    "Blockodile asked first: rule \"git push\". You said no".into()
                ),
                (Who::Tool, "Bash curl x".into()),
                (Who::Rule, "Blockodile warned: rule \"curl\"".into()),
                (Who::Tool, "Bash npm publish --tag next".into()),
                (
                    Who::Rule,
                    "Blockodile asked first: rule \"npm publish\"".into()
                ),
            ]
        );
        assert_eq!(rules_count(&with_rules(&lines(&t), &log)), (0, 3));
        // A call the transcript says was stopped gets nothing more from the log.
        let stopped = use_("s", "git push") + &result("s", DENY, true);
        assert_eq!(
            with_rules(&lines(&stopped), &[logged("s", "ask", "git push")]).len(),
            2
        );
    }

    #[test]
    fn a_calls_result_in_a_later_read_still_answers_it() {
        let path = std::env::temp_dir().join(format!("chat-split-{}.jsonl", std::process::id()));
        std::fs::write(&path, use_("t1", "git push")).unwrap();
        let mut r = Reader::new(path.clone());
        assert!(r.read().unwrap());
        assert_eq!(r.lines[0].refused, None, "at its prompt");
        // You answer it some seconds later: the next read.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(
            &mut f,
            result(
                "t1",
                "The user doesn't want to proceed with this tool use.",
                true,
            )
            .as_bytes(),
        )
        .unwrap();
        assert!(r.read().unwrap(), "an answer alone is a change");
        assert_eq!(
            shown(&with_rules(&r.lines, &[logged("t1", "ask", "git push")]))[1].1,
            "Blockodile asked first: rule \"git push\". You said no"
        );
        // A deny that comes in a later read goes under its call too.
        std::fs::write(&path, use_("a", "cat .env") + &use_("b", "ls")).unwrap();
        let mut r = Reader::new(path.clone());
        r.read().unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, result("a", DENY, true).as_bytes()).unwrap();
        r.read().unwrap();
        assert_eq!(
            shown(&r.lines)[1].0,
            Who::Rule,
            "under cat .env, not under ls"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn the_demos_transcript_reads_as_a_chat() {
        let l = lines(include_str!("../demo/claude-transcript.jsonl"));
        let count = |w| l.iter().filter(|l| l.who == w).count();
        assert_eq!(
            (count(Who::You), count(Who::Agent), count(Who::Tool)),
            (2, 4, 7)
        );
    }

    const SAMPLE: &str = r#"{"type":"user","message":{"role":"user","content":"fix the login bug"}}
{"type":"user","message":{"role":"user","content":"<command-name>/model</command-name>"}}
{"type":"api-request-blob","message":{"role":"user","content":[{"type":"text","text":"<system-reminder>"}]}}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"Looking at it."}]}}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"","signature":"s"},{"type":"tool_use","name":"Bash","input":{"command":"git status\ngit diff"}}]}}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"clean"}]}}
{"type":"assistant","isSidechain":true,"message":{"role":"assistant","content":[{"type":"text","text":"a subagent"}]}}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","name":"Read","input":{"file_path":"/r/src/login.ts"}},{"type":"text","text":"Fixed."}]}}
{"type":"user","isCompactSummary":true,"message":{"role":"user","content":"This session is being continued from a previous conversation"}}
{"type":"attachment","attachment":{"type":"queued_command","commandMode":"prompt","origin":{"kind":"human"},"prompt":"also update the tests"}}
{"type":"attachment","attachment":{"type":"queued_command","commandMode":"task-notification","origin":{"kind":"task-notification"},"prompt":"<task-notification>done</task-notification>"}}
{"type":"attachment","attachment":{"type":"queued_command","commandMode":"prompt","origin":{"kind":"peer","from":"a1"},"prompt":"from another agent"}}
{"type":"user","message":{"role":"user","content":"<Button> doesn't render on Safari"}}
{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}
{"type":"api-request","request":{"messages":[{"role":"user","content":"never parsed"}]}}
not json
{"type":"system","content":"compacted"}
"#;

    #[test]
    fn a_pasted_image_goes_in_the_message_as_the_path_it_is_saved_at() {
        use gpui::{ClipboardEntry, ClipboardString, Image, ImageFormat};
        let dir =
            std::env::temp_dir().join(format!("blockodile-paste-test-{}", std::process::id()));
        let png = Image::from_bytes(ImageFormat::Png, vec![137, 80, 78, 71, 1]);
        let said = |t: &str| ClipboardEntry::String(ClipboardString::new(t.into()));
        let entries = [
            said("look at"),
            ClipboardEntry::Image(png.clone()),
            said("please"),
        ];
        let text = pasted(&entries, "", &dir).unwrap();
        let path = dir.join(format!("{:016x}.png", png.id()));
        assert_eq!(text, format!("look at {} please", path.display()));
        assert_eq!(std::fs::read(&path).unwrap(), png.bytes);
        let image = [ClipboardEntry::Image(png)];
        assert_eq!(
            pasted(&image, "", &dir).unwrap(),
            format!("{} ", path.display()),
            "the same image is the same file, and what's typed next stays apart"
        );
        assert_eq!(
            pasted(&image, "what is this", &dir).unwrap(),
            format!(" {} ", path.display()),
            "nor is it glued to the word typed before it"
        );
        assert_eq!(
            pasted(&image, "what is this ", &dir).unwrap(),
            format!("{} ", path.display())
        );
        assert_eq!(
            pasted(&[said("x")], "a", &dir).unwrap(),
            "x",
            "pasted text goes where it's pasted, as it did"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_transcript_reads_as_a_chat() {
        let l = lines(SAMPLE);
        let shown: Vec<(Who, String)> =
            l.into_iter().map(|l| (l.who, l.text.to_string())).collect();
        assert_eq!(
            shown,
            [
                (Who::You, "fix the login bug".to_string()),
                (Who::Thinking, "hmm".into()),
                (Who::Agent, "Looking at it.".into()),
                (Who::Tool, "Bash git status…".into()),
                (Who::Tool, "Read /r/src/login.ts".into()),
                (Who::Agent, "Fixed.".into()),
                (Who::You, "also update the tests".into()),
                (Who::You, "<Button> doesn't render on Safari".into()),
            ]
        );
    }

    #[test]
    fn the_status_is_the_last_replys_model_effort_and_context_until_a_command_changes_it() {
        let reply = |model: &str, effort: &str, side: bool| {
            format!(
                r#"{{"type":"assistant","isSidechain":{side},"effort":"{effort}","message":{{"model":"{model}","role":"assistant","content":[],"usage":{{"input_tokens":2,"cache_creation_input_tokens":3380,"cache_read_input_tokens":345446,"output_tokens":1284}}}}}}"#
            )
        };
        let jsonl = [
            reply("claude-sonnet-5-5", "high", false),
            reply("claude-opus-5-5", "xhigh", false),
            // A subagent's reply, and Claude Code's own for an API error, aren't the session's.
            reply("claude-haiku-5-5", "low", true),
            reply("<synthetic>", "low", false),
        ]
        .join("\n");
        let s = status(Status::default(), &jsonl);
        assert_eq!(s.model.as_deref(), Some("Opus 5.5"));
        assert_eq!(s.effort.as_deref(), Some("xhigh"));
        assert_eq!(s.context, Some(348_828), "its input, cached and not");
        assert_eq!(s.window(), Some(1_000_000));
        // `/model` and `/effort` show before the next reply: Claude Code's answers say what was set.
        let answer = |t: &str| {
            format!(
                r#"{{"type":"user","message":{{"role":"user","content":"<local-command-stdout>{t}</local-command-stdout>"}}}}"#
            )
        };
        let quoted = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"<local-command-stdout>Set model to `X`</local-command-stdout><local-command-stdout>Set effort level to low</local-command-stdout>"}]}}"#;
        let set = [
            answer("Set model to `Fable 5 (default)` and saved as your default for new sessions"),
            answer("Set effort level to max (this session only): Maximum reasoning"),
            // A tool's output quoting them (this file, read by an agent) isn't an answer.
            quoted.to_string(),
        ]
        .join("\n");
        let s = status(s, &set);
        assert_eq!(
            s.model.as_deref(),
            Some("Fable 5"),
            "its (default) mark left off"
        );
        assert_eq!(s.effort.as_deref(), Some("max"));
        assert_eq!(s.context, Some(348_828), "unchanged until the next reply");
        // A capped level is what it was set to, not what was asked.
        let capped = answer(
            "Effort 'max' exceeds the cap for Opus 5.5 set by your settings or organization; set to 'high' instead: Deep reasoning",
        );
        assert_eq!(status(s, &capped).effort.as_deref(), Some("high"));
    }

    #[test]
    fn the_chips_menu_marks_what_it_runs_on() {
        let s = Status {
            model: Some("Opus 5.5".into()),
            effort: Some("xhigh".into()),
            ..Default::default()
        };
        let rows = agent_rows(Some(&s));
        let marked: Vec<&str> = (rows.iter())
            .filter(|(label, _)| label.ends_with(" (current)"))
            .map(|(_, typed)| typed.as_str())
            .collect();
        assert_eq!(marked, ["/model opus", "/effort xhigh"]);
        assert_eq!(rows.len(), 4 + 5);
        assert!(agent_rows(None).iter().all(|(l, _)| !l.contains("current")));
    }

    #[test]
    fn models_read_by_name_and_window() {
        assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_name("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(model_name("claude-sonnet-4"), "Sonnet 4");
        assert_eq!(
            model_name("claude-3-5-sonnet-20241022"),
            "claude-3-5-sonnet-20241022"
        );
        let window = |id: &str, context| {
            Status {
                model_id: Some(id.into()),
                context: Some(context),
                ..Default::default()
            }
            .window()
        };
        assert_eq!(window("claude-fable-5-1", 10), Some(1_000_000));
        assert_eq!(window("claude-opus-4-6", 10), Some(1_000_000));
        assert_eq!(window("claude-haiku-4-5-20251001", 10), Some(200_000));
        assert_eq!(
            window("claude-sonnet-4-5", 300_000),
            Some(1_000_000),
            "past 200K: its 1M beta"
        );
        assert_eq!(window("claude-3-5-sonnet-20241022", 10), None);
        assert_eq!(context_label(348_828, 1_000_000), "35% of 1M");
        assert_eq!(context_label(91_000, 1_000_000), "9.1% of 1M");
        assert_eq!(context_label(150_000, 200_000), "75% of 200K");
    }

    #[test]
    fn a_long_tool_input_is_cut() {
        let b = serde_json::json!({"name": "Bash", "input": {"command": "x".repeat(150)}});
        assert_eq!(tool(&b), format!("Bash {}…", "x".repeat(100)));
        assert_eq!(
            tool(&serde_json::json!({"name": "TodoWrite", "input": {}})),
            "TodoWrite"
        );
    }

    #[test]
    fn the_transcript_is_found_by_its_session_id() {
        let dir = std::env::temp_dir().join(format!("chat-find-{}", std::process::id()));
        let id = "1d2b8edc-76b7-443d-a585-1c2874d44ee3";
        std::fs::create_dir_all(dir.join("projects/-r-other")).unwrap();
        std::fs::create_dir_all(dir.join("projects/-r-app")).unwrap();
        assert_eq!(
            transcript(&dir, id),
            None,
            "not written before the first message"
        );
        std::fs::write(dir.join(format!("projects/-r-app/{id}.jsonl")), "").unwrap();
        assert_eq!(
            transcript(&dir, id),
            Some(dir.join(format!("projects/-r-app/{id}.jsonl")))
        );
        assert_eq!(transcript(&dir, "../../etc/passwd"), None, "not a UUID");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_reader_follows_the_file_whole_lines_only() {
        let dir = std::env::temp_dir().join(format!("chat-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.jsonl");
        let you = |t: &str| format!(r#"{{"type":"user","message":{{"content":"{t}"}}}}"#);
        std::fs::write(&p, format!("{}\n{}", you("one"), you("half"))).unwrap();
        let mut r = Reader::new(p.clone());
        assert!(r.read().unwrap());
        assert_eq!(r.lines.len(), 1, "the half-written line waits");
        std::fs::write(
            &p,
            format!("{}\n{}\n{}\n", you("one"), you("half"), you("three")),
        )
        .unwrap();
        assert!(r.read().unwrap());
        let texts: Vec<&str> = r.lines.iter().map(|l| l.text.as_ref()).collect();
        assert_eq!(texts, ["one", "half", "three"]);
        assert!(!r.read().unwrap(), "nothing new");
        assert!(!r.cut);
        // `/effort`'s answer adds no chat line (nothing to scroll to), but the chip changes.
        let effort = r#"{"type":"user","message":{"content":"<local-command-stdout>Set effort level to max</local-command-stdout>"}}"#;
        let grown = std::fs::read_to_string(&p).unwrap() + effort + "\n";
        std::fs::write(&p, grown).unwrap();
        assert!(!r.read().unwrap());
        assert_eq!(
            (r.lines.len(), r.status.effort.as_deref()),
            (3, Some("max"))
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_big_transcript_is_read_from_its_tail() {
        let dir = std::env::temp_dir().join(format!("chat-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.jsonl");
        let you = |n: usize| {
            format!(
                "{{\"type\":\"user\",\"message\":{{\"content\":\"m{n} {}\"}}}}\n",
                "x".repeat(1000)
            )
        };
        // Past the 16 MiB tail: the read starts mid-file.
        let all: String = (0..17_000).map(you).collect();
        std::fs::write(&p, &all).unwrap();
        let mut r = Reader::new(p);
        r.read().unwrap();
        assert!(r.cut, "earlier messages aren't shown");
        assert_eq!(r.lines.len(), KEEP);
        assert!(r.lines.last().unwrap().text.starts_with("m16999 "));
        r.status.effort = Some("max".into());
        std::fs::write(dir.join("t.jsonl"), you(1)).unwrap();
        r.read().unwrap();
        assert_eq!(
            r.status,
            Status::default(),
            "a new file: what the old one said goes"
        );
        assert_eq!(
            r.lines.len(),
            1,
            "a shorter file: read again from its start"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

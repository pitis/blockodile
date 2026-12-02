//! The rules feed (#59): what the `blockodile` hook enforces on this Mac and what it decided: the
//! default policy (core's `DEFAULT_POLICY`), this Mac's rules from the CLI's folder (`rules.json`,
//! stricter only) and the hook's log of asks, warns and blocks (`decisions.jsonl`, never what was
//! run; the owner, 2026-11-02). Each file is read as the hook reads it, so the panel says the hook
//! blocks every agent action when, and only when, it does.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};

/// How many of the latest decisions the panel lists.
const SHOWN: usize = 100;
/// Protected whatever the policy says (core's `BUILT_IN_PROTECTED`).
const BUILT_IN_PROTECTED: &str = "~/.blockodile/**";

/// A titled list of rules.
pub type Section = (&'static str, Vec<String>);

/// The CLI's folder: `BLOCKODILE_HOME`, else `~/.blockodile`.
pub fn dir() -> PathBuf {
    std::env::var_os("BLOCKODILE_HOME").map_or_else(
        || Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(".blockodile"),
        PathBuf::from,
    )
}

pub struct Feed {
    /// This Mac's rules (none: no file, or nothing in it); an error makes the hook block every
    /// agent action.
    pub local: Result<Vec<Section>, String>,
    /// The latest first.
    pub decisions: Result<Vec<Logged>, String>,
}

/// A line of `decisions.jsonl`.
#[derive(Deserialize, Debug, PartialEq)]
pub struct Logged {
    pub at: String,
    pub agent: String,
    pub kind: String,
    pub decision: String,
    pub rule: String,
    /// The agent's id for the tool call (Claude Code's `tool_use_id`): which call of a conversation
    /// it was about (#157). Empty in lines logged before it was.
    #[serde(default)]
    pub call: String,
}

/// `dir`: the CLI's folder.
pub fn read(dir: &Path) -> Feed {
    Feed {
        local: text(&dir.join("rules.json")).and_then(|t| t.map_or(Ok(Vec::new()), |t| local(&t))),
        decisions: text(&dir.join("decisions.jsonl")).map(|t| decisions(&t.unwrap_or_default())),
    }
}

/// What the hook enforces with no rules of yours: core's `DEFAULT_POLICY`, its rules by kind.
pub fn default_rules() -> Vec<Section> {
    vec![
        (
            "Protected files",
            vec![format!("{BUILT_IN_PROTECTED} (always)")],
        ),
        (
            "Settings",
            vec![
                "a secret: block".into(),
                "an ask nobody can answer: block".into(),
            ],
        ),
    ]
}

/// A file's text, bad bytes as U+FFFD as Node's `readFileSync(file, 'utf8')` reads them; none when
/// it isn't there.
fn text(file: &Path) -> Result<Option<String>, String> {
    match std::fs::read(file) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// As the hook adds them (core's normalising): trimmed, inner spaces collapsed (not in a file
/// pattern), empty ones dropped, each once.
fn normal(list: Vec<String>, collapse: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in list {
        let r = match collapse {
            true => r.split_whitespace().collect::<Vec<_>>().join(" "),
            false => r.trim().to_string(),
        };
        if !r.is_empty() && !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// `rules.json`, refused where the CLI's `localRulesSchema` refuses it: only these keys, each a
/// list of strings (not `null`, which serde's `Option` would take). The cases both read are in
/// `apps/cli/test/fixtures/local-rules-cases.json`.
/// shortcut: a lone UTF-16 surrogate escape (`"\ud800"`) is refused here and taken by the CLI; upgrade if one ever turns up.
fn local(text: &str) -> Result<Vec<Section>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("rules.json isn't JSON: {e}"))?;
    let object = |v: &Value, at: &str, keys: &[&str]| -> Result<Map<String, Value>, String> {
        let o = v.as_object().ok_or(format!("{at}: not an object"))?;
        match o.keys().find(|k| !keys.contains(&k.as_str())) {
            Some(k) => Err(format!("{at}.{k}: not a key it has")),
            None => Ok(o.clone()),
        }
    };
    let list = |o: &Map<String, Value>, key: &str, at: &str| -> Result<Vec<String>, String> {
        let Some(v) = o.get(key) else {
            return Ok(Vec::new());
        };
        let all: Option<Vec<String>> =
            (v.as_array()).and_then(|a| a.iter().map(|s| s.as_str().map(String::from)).collect());
        all.ok_or(format!("{at}.{key}: not a list of strings"))
    };
    let top = object(&v, "rules.json", &["commands", "mcp", "protectedFiles"])?;
    let part = |key: &str, keys: &[&str]| match top.get(key) {
        Some(v) => object(v, key, keys),
        None => Ok(Map::new()),
    };
    let (commands, mcp) = (
        part("commands", &["block", "ask"])?,
        part("mcp", &["block"])?,
    );
    let rules: Vec<Section> = [
        (
            "Commands blocked",
            normal(list(&commands, "block", "commands")?, true),
        ),
        (
            "Commands asked about",
            normal(list(&commands, "ask", "commands")?, true),
        ),
        (
            "MCP servers blocked",
            normal(list(&mcp, "block", "mcp")?, true),
        ),
        (
            "Protected files",
            normal(list(&top, "protectedFiles", "rules.json")?, false),
        ),
    ]
    .into_iter()
    .filter(|(_, l)| !l.is_empty())
    .collect();
    Ok(rules)
}

/// The whole log (at most the hook's 1,100 lines), for a chat's lines (`chat::with_rules`); none
/// when there is no log or it can't be read: the chat then shows only what its transcript says.
pub fn log(dir: &Path) -> Vec<Logged> {
    let t = (text(&dir.join("decisions.jsonl")).ok().flatten()).unwrap_or_default();
    t.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// The log's latest lines first, at most `SHOWN`; a line it can't read (one cut by a trim) is
/// skipped.
fn decisions(text: &str) -> Vec<Logged> {
    let lines = text.lines().rev();
    let read = lines.filter_map(|l| serde_json::from_str(l).ok());
    read.take(SHOWN).collect()
}

/// An ISO time as `11-02 15:51`: the hook writes this Mac's local time; a UTC one says so.
pub fn when(iso: &str) -> String {
    match (iso.get(5..10), iso.get(11..16)) {
        (Some(d), Some(t)) if iso.ends_with('Z') => format!("{d} {t} UTC"),
        (Some(d), Some(t)) => format!("{d} {t}"),
        _ => iso.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demos_rules_and_decisions_read_as_the_hook_reads_them() {
        let f = read(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/demo/blockodile-home"
        )));
        let local = f.local.unwrap();
        assert!(local.iter().any(|(kind, _)| *kind == "Commands blocked"));
        assert_eq!(f.decisions.unwrap().len(), 3);
    }

    #[test]
    fn the_default_is_cores() {
        assert_eq!(
            default_rules(),
            [
                (
                    "Protected files",
                    vec!["~/.blockodile/** (always)".to_string()]
                ),
                (
                    "Settings",
                    vec![
                        "a secret: block".into(),
                        "an ask nobody can answer: block".into()
                    ]
                ),
            ]
        );
        // Held to core's DEFAULT_POLICY: the hook decides with it, and the panel says what it is.
        let core = include_str!("../../../packages/core/src/policy.ts");
        let default = core.split("export const DEFAULT_POLICY").nth(1).unwrap();
        let default = default.split("});").next().unwrap();
        let empty = [
            "approved: []",
            "models: []",
            "allow: [], block: []",
            "block: [], ask: []",
        ];
        for kept in empty.into_iter().chain([
            "blockOtherAi: false",
            "noBypass: false",
            "lockHooks: false",
            "protectedFiles: []",
            "unattended: { ask: 'block' }",
            "secrets: { action: 'block' }",
        ]) {
            assert!(default.contains(kept), "{kept}");
        }
        let files = include_str!("../../../packages/core/src/files.ts");
        assert!(files.contains(&format!("BUILT_IN_PROTECTED = '{BUILT_IN_PROTECTED}';")));
    }

    #[derive(Deserialize)]
    struct Cases {
        accept: Vec<String>,
        refuse: Vec<String>,
    }

    #[test]
    fn local_rules_are_refused_where_the_cli_refuses_them() {
        // The same file the CLI's local-rules.test.ts reads: the two can't drift apart unseen.
        let cases: Cases = serde_json::from_str(include_str!(
            "../../cli/test/fixtures/local-rules-cases.json"
        ))
        .unwrap();
        for ok in &cases.accept {
            assert!(local(ok).is_ok(), "{ok}");
        }
        for bad in &cases.refuse {
            assert!(local(bad).is_err(), "{bad}");
        }
        let shown = local(r#"{"commands": {"block": ["  rm   -rf ", "rm -rf", ""]}}"#).unwrap();
        assert_eq!(
            shown,
            [("Commands blocked", vec!["rm -rf".to_string()])],
            "as the hook adds them"
        );
    }

    #[test]
    fn a_bad_byte_reads_as_node_reads_it() {
        let dir = std::env::temp_dir().join(format!("rules-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("rules.json"),
            b"{\"protectedFiles\": [\"Caf\xe9/**\"]}",
        )
        .unwrap();
        let f = read(&dir);
        assert!(
            matches!(f.local, Ok(ref l) if l.len() == 1),
            "the hook takes it"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn decisions_read_latest_first_and_skip_a_cut_line() {
        let line = |r: &str| {
            format!(
                r#"{{"at":"2026-11-02T15:51:00.000+01:00","agent":"claude-code","kind":"command","decision":"block","rule":"{r}"}}"#
            )
        };
        let text = format!("{}\n{{\"at\":\"2026-1\n{}\n", line("a"), line("b"));
        let read = decisions(&text);
        assert_eq!(
            read.iter().map(|d| d.rule.as_str()).collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert_eq!(when(&read[0].at), "11-02 15:51");
    }

    #[test]
    fn a_missing_folder_is_no_rules_and_nothing_logged() {
        let f = read(Path::new("/nonexistent/blockodile"));
        assert!(matches!(f.local, Ok(ref l) if l.is_empty()));
        assert!(matches!(f.decisions, Ok(ref d) if d.is_empty()));
    }
}

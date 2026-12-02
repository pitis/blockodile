//! What a pull request's AI usage costs at API prices (#174): every message Claude Code's
//! transcripts (`~/.claude/projects/<folder>/<session>.jsonl`, and `<session>/subagents/*.jsonl`)
//! wrote on its branch, chat, review agents and Autopilot's runs alike, priced per token. "At API
//! prices": on a subscription nothing is billed per token.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Anthropic's first-party API prices, US$ per million tokens: input, output, cache read. A cache
/// write is 1.25× input for 5 minutes and 2× for an hour; fast mode is 2× all of it.
/// Read 2026-11-11 from the claude-api skill's model table (cached 2026-11-03; live:
/// https://platform.claude.com/docs/en/about-claude/pricing); cache reads checked against it
/// 2026-11-12: the Fable and Mythos 5.1/5.2 ones are 0.025× input, not the older 0.1×. Haiku 5.5's
/// cache read isn't in that table: 0.1× input, **unverified**.
const PRICES: &[(&str, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.0, 40.0, 0.20),
    ("claude-mythos-5-2", 8.0, 40.0, 0.20),
    ("claude-fable-5-1", 10.0, 50.0, 0.25),
    ("claude-mythos-5-1", 10.0, 50.0, 0.25),
    ("claude-fable-5", 10.0, 50.0, 1.00),
    ("claude-mythos-5", 10.0, 50.0, 1.00),
    ("claude-opus-5-5", 4.0, 20.0, 0.20),
    ("claude-opus-5", 5.0, 25.0, 0.50),
    ("claude-opus-4-8", 5.0, 25.0, 0.50),
    ("claude-opus-4-7", 5.0, 25.0, 0.50),
    ("claude-opus-4-6", 5.0, 25.0, 0.50),
    ("claude-sonnet-5-5", 2.0, 10.0, 0.10),
    ("claude-sonnet-5", 2.0, 10.0, 0.20),
    ("claude-sonnet-4-6", 3.0, 15.0, 0.30),
    // Up to 100K prompt tokens; a longer prompt is 5× (`message_cost`).
    ("claude-haiku-5-5", 0.10, 0.50, 0.01),
    ("claude-haiku-4-5", 1.0, 5.0, 0.10),
];

/// A pull request's usage at API prices.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Cost {
    pub usd: f64,
    /// Claude Code sessions with a message counted (a review agent counts with its session).
    pub sessions: usize,
    /// Messages on a model with no price above, by model: left out of `usd`, and named.
    pub unpriced: BTreeMap<String, usize>,
}

/// The line under This run: "$12.40 at API prices, 3 sessions", "so far" while a run goes. A
/// model with no price is named, and with nothing priced no dollar figure leads.
pub fn label(cost: &Cost, running: bool) -> String {
    let n = |k: usize, what: &str| format!("{k} {what}{}", if k == 1 { "" } else { "s" });
    let mut parts = Vec::new();
    if cost.usd > 0. || cost.unpriced.is_empty() {
        let so_far = if running { " so far" } else { "" };
        parts.push(format!("${:.2} at API prices{so_far}", cost.usd));
    }
    parts.push(n(cost.sessions, "session"));
    for (model, k) in &cost.unpriced {
        parts.push(format!("{model} not priced ({})", n(*k, "message")));
    }
    parts.join(", ")
}

/// What the messages Claude Code wrote on `branches` (chat and worktree sessions) or in
/// `sessions` (Autopilot's runs, which record `gitBranch` "HEAD" even in their worktree) cost,
/// from the transcripts under `projects` (`~/.claude/projects`); None when there is none: nothing,
/// not $0. Slow (4 GB here, one transcript is 34 MB): run it off the UI thread.
pub fn cost(projects: &Path, branches: &[String], sessions: &[String]) -> Option<Cost> {
    let quoted = |key: &str, v: &str| format!("\"{key}\":{}", serde_json::Value::from(v));
    let needles: Vec<String> = (branches.iter().map(|b| quoted("gitBranch", b)))
        .chain(sessions.iter().map(|s| quoted("sessionId", s)))
        .collect();
    // By message id: its cost, the most any of its lines gives (a message is written once per
    // content block, an early line with part of its output), or the model it has no price for.
    let mut priced: HashMap<String, f64> = HashMap::new();
    let mut unpriced: HashMap<String, String> = HashMap::new();
    let mut seen_in = HashSet::new();
    for file in transcripts(projects) {
        let Ok(f) = std::fs::File::open(&file) else {
            continue;
        };
        let (mut r, mut buf) = (BufReader::new(f), Vec::new());
        // Bytes, then lossy text: a line that isn't UTF-8 doesn't end the file's read.
        while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            let line = String::from_utf8_lossy(&buf);
            let counted = counts(&line, &needles, branches, sessions);
            buf.clear();
            let Some((id, session, msg_cost)) = counted else {
                continue;
            };
            seen_in.insert(session);
            match msg_cost {
                Ok(usd) => {
                    let best = priced.entry(id).or_insert(usd);
                    *best = best.max(usd);
                }
                Err(model) => {
                    unpriced.insert(id, model);
                }
            }
        }
    }
    if priced.is_empty() && unpriced.is_empty() {
        return None;
    }
    let mut cost = Cost {
        usd: priced.values().sum(),
        sessions: seen_in.len(),
        ..Cost::default()
    };
    for model in unpriced.into_values() {
        *cost.unpriced.entry(model).or_default() += 1;
    }
    Some(cost)
}

/// A transcript line's message when it counts: its id, its session, and its cost or the model
/// with no price. Not a line without usage, nor one off the branches and sessions, nor Claude
/// Code's own `<synthetic>` ones (an API error), which nothing billed.
fn counts(
    line: &str,
    needles: &[String],
    branches: &[String],
    sessions: &[String],
) -> Option<(String, String, Result<f64, String>)> {
    // Most lines aren't counted: skip them before parsing.
    if !line.contains("\"usage\"") || !needles.iter().any(|n| line.contains(n.as_str())) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let is = |key: &str, of: &[String]| v[key].as_str().is_some_and(|x| of.iter().any(|o| o == x));
    let msg = &v["message"];
    if !(is("gitBranch", branches) || is("sessionId", sessions))
        || !msg["usage"].is_object()
        || msg["model"] == "<synthetic>"
    {
        return None;
    }
    let id = msg["id"].as_str()?.to_string();
    let session = v["sessionId"].as_str().unwrap_or_default().to_string();
    let model = msg["model"].as_str().unwrap_or("no model").to_string();
    Some((id, session, message_cost(msg).ok_or(model)))
}

/// One message's cost from its `model` and `usage`, None for a model with no price.
fn message_cost(msg: &serde_json::Value) -> Option<f64> {
    let model = msg["model"].as_str()?;
    let model = model.split('[').next().unwrap_or(model);
    // A dated id is its model's: claude-haiku-4-5-20251001.
    let model = match model.rsplit_once('-') {
        Some((m, d)) if d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()) => m,
        _ => model,
    };
    let &(_, input, output, read) = PRICES.iter().find(|p| p.0 == model)?;
    let u = &msg["usage"];
    let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.);
    let (fresh, out, reads) = (
        n(&u["input_tokens"]),
        n(&u["output_tokens"]),
        n(&u["cache_read_input_tokens"]),
    );
    let all_writes = n(&u["cache_creation_input_tokens"]);
    // The rest of the writes are 5-minute ones (all of them without the split).
    let hour = n(&u["cache_creation"]["ephemeral_1h_input_tokens"]);
    let five = (all_writes - hour).max(0.);
    let long = model == "claude-haiku-5-5" && fresh + reads + all_writes > 100_000.;
    let tier = if long { 5. } else { 1. };
    let speed = if u["speed"] == "fast" { 2. } else { 1. };
    let usd = fresh * input + out * output + five * input * 1.25 + hour * input * 2. + reads * read;
    Some(usd * tier * speed / 1e6)
}

/// The Claude Code sessions of Autopilot's runs of `ids`: each run's log (`<logs>/<id>-<time>.jsonl`)
/// names its session on its first line. A retry starts a new session; a resume keeps its own.
pub fn run_sessions(logs: &Path, ids: &[String]) -> Vec<String> {
    let mut all = Vec::new();
    for e in std::fs::read_dir(logs).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // `<id>-20261111-160219.jsonl`: another id that starts with this one isn't it.
        let of = |id: &String| {
            (name.strip_prefix(id.as_str()))
                .and_then(|r| r.strip_prefix('-')?.strip_suffix(".jsonl"))
                .is_some_and(|t| {
                    t.len() == 15 && t.bytes().all(|b| b.is_ascii_digit() || b == b'-')
                })
        };
        if !ids.iter().any(of) {
            continue;
        }
        let mut first = String::new();
        let read = std::fs::File::open(e.path()).map(|f| BufReader::new(f).read_line(&mut first));
        let session = (read.is_ok())
            .then(|| serde_json::from_str::<serde_json::Value>(&first).ok())
            .flatten()
            .and_then(|v| v["session_id"].as_str().map(str::to_string));
        all.extend(session);
    }
    all.sort();
    all.dedup();
    all
}

/// Every session's transcript and its subagents' under `projects`.
fn transcripts(projects: &Path) -> Vec<PathBuf> {
    let jsonl = |dir: &Path| -> Vec<PathBuf> {
        (std::fs::read_dir(dir).into_iter().flatten().flatten())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
            .collect()
    };
    let mut all = Vec::new();
    for folder in std::fs::read_dir(projects).into_iter().flatten().flatten() {
        let folder = folder.path();
        all.extend(jsonl(&folder));
        for session in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            all.extend(jsonl(&session.path().join("subagents")));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(session: &str, branch: &str, id: &str, model: &str, usage: &str) -> String {
        format!(
            r#"{{"type":"assistant","sessionId":"{session}","gitBranch":"{branch}","message":{{"id":"{id}","model":"{model}","usage":{usage}}}}}"#
        )
    }

    fn tree(files: &[(&str, Vec<String>)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("cost-{}", rand_suffix()));
        for (path, lines) in files {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, lines.join("\n")).unwrap();
        }
        root
    }

    fn rand_suffix() -> String {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        format!(
            "{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        )
    }

    // A real run's message (claude-opus-5-5, an hour's cache write).
    const USAGE: &str = r#"{"input_tokens":2,"cache_creation_input_tokens":32673,"cache_read_input_tokens":9571,"output_tokens":207,"cache_creation":{"ephemeral_1h_input_tokens":32673,"ephemeral_5m_input_tokens":0}}"#;

    /// `cost` on `files`, the folder removed after.
    fn cost_of(
        files: &[(&str, Vec<String>)],
        branches: &[&str],
        sessions: &[&str],
    ) -> Option<Cost> {
        let root = tree(files);
        let own = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let c = cost(&root, &own(branches), &own(sessions));
        std::fs::remove_dir_all(&root).ok();
        c
    }

    #[test]
    fn a_message_written_as_several_lines_counts_once_across_files() {
        let msg = line("s1", "feat/x", "msg_1", "claude-opus-5-5", USAGE);
        let files = [
            ("p/s1.jsonl", vec![msg.clone(), msg.clone()]),
            // The same message again in a resumed session's file and in a subagent's.
            ("p/s9.jsonl", vec![msg.clone()]),
            (
                "p/s1/subagents/a.jsonl",
                vec![
                    msg.clone(),
                    line("s1", "feat/x", "msg_2", "claude-opus-5-5", USAGE),
                ],
            ),
            (
                "q/s2.jsonl",
                vec![line("s2", "main", "msg_3", "claude-opus-5-5", USAGE)],
            ),
        ];
        let cost = cost_of(&files, &["feat/x"], &[]).unwrap();
        // 2×4 + 207×20 + 32673×8 + 9571×0.2, per million tokens, twice.
        let one = (2. * 4. + 207. * 20. + 32673. * 8. + 9571. * 0.2) / 1e6;
        assert!((cost.usd - 2. * one).abs() < 1e-9, "{cost:?}");
        assert_eq!((cost.sessions, cost.unpriced.len()), (1, 0));
        assert_eq!(label(&cost, false), "$0.53 at API prices, 1 session");
        assert_eq!(label(&cost, true), "$0.53 at API prices so far, 1 session");
    }

    #[test]
    fn a_message_costs_its_fullest_line() {
        let part = r#"{"input_tokens":0,"output_tokens":10}"#;
        let all = r#"{"input_tokens":0,"output_tokens":50000}"#;
        let files = [(
            "p/s.jsonl",
            vec![
                line("s", "b", "m", "claude-opus-5-5", part),
                line("s", "b", "m", "claude-opus-5-5", all),
            ],
        )];
        let cost = cost_of(&files, &["b"], &[]).unwrap();
        assert!(
            (cost.usd - 1.0).abs() < 1e-9,
            "50,000 output at $20: {cost:?}"
        );
    }

    #[test]
    fn an_autopilot_run_counts_by_its_session() {
        // Every line of a run says HEAD, even in its worktree.
        let run = line(
            "run-1",
            "HEAD",
            "m1",
            "claude-opus-5-5",
            r#"{"output_tokens":50000}"#,
        );
        let other = line(
            "run-2",
            "HEAD",
            "m2",
            "claude-opus-5-5",
            r#"{"output_tokens":50000}"#,
        );
        let files = [("w/run-1.jsonl", vec![run]), ("w/run-2.jsonl", vec![other])];
        assert_eq!(
            cost_of(&files, &["autopilot/x"], &[]),
            None,
            "not by its branch"
        );
        let cost = cost_of(&files, &["autopilot/x"], &["run-1"]).unwrap();
        assert!(
            (cost.usd - 1.0).abs() < 1e-9 && cost.sessions == 1,
            "{cost:?}"
        );
    }

    #[test]
    fn a_runs_sessions_are_its_logs_first_lines() {
        let first = |s: &str| {
            vec![
                format!(r#"{{"type":"system","session_id":"{s}"}}"#),
                "{}".into(),
            ]
        };
        let root = tree(&[
            ("a-1-20261111-160219.jsonl", first("try-1")),
            ("a-1-20261111-170000.jsonl", first("try-2")),
            ("a-1-20261111-180000.jsonl", first("try-2")),
            // Another item whose id starts with this one's.
            ("a-17-20261111-160219.jsonl", first("not-it")),
            ("a-1-2-20261111-160219.jsonl", first("not-it-either")),
            ("a-1-notes.txt", first("not-a-log")),
        ]);
        assert_eq!(run_sessions(&root, &["a-1".into()]), ["try-1", "try-2"]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_branch_with_no_transcripts_has_no_cost_not_zero() {
        let files = [(
            "p/s1.jsonl",
            vec![line("s1", "main", "m", "claude-opus-5-5", USAGE)],
        )];
        assert_eq!(cost_of(&files, &["feat/none"], &[]), None);
        assert_eq!(
            cost(Path::new("/nonexistent/projects"), &["main".into()], &[]),
            None
        );
        // Only Claude Code's own API-error messages: nothing was billed.
        let synthetic = [(
            "p/s.jsonl",
            vec![line("s", "b", "1", "<synthetic>", r#"{"input_tokens":0}"#)],
        )];
        assert_eq!(cost_of(&synthetic, &["b"], &[]), None);
    }

    #[test]
    fn each_kind_of_token_at_its_price() {
        // Both cache writes at once: 1M of them, 400K for an hour (2×), the rest for 5 minutes (1.25×).
        let writes = r#"{"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":1000000,
            "cache_creation":{"ephemeral_1h_input_tokens":400000,"ephemeral_5m_input_tokens":600000}}"#.replace('\n', "");
        let old = r#"{"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":1000000}"#;
        let fast = r#"{"input_tokens":1000000,"output_tokens":0,"speed":"fast"}"#;
        let reads = r#"{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":1000000}"#;
        // Haiku 5.5 over 100K prompt tokens is 5×.
        let long = r#"{"input_tokens":100001,"output_tokens":0}"#;
        let files = [(
            "p/s.jsonl",
            vec![
                line("s", "b", "1", "claude-sonnet-5-5", &writes),
                line("s", "b", "2", "claude-sonnet-5-5", old),
                line("s", "b", "3", "claude-opus-5-5", fast),
                line("s", "b", "4", "claude-fable-5-1", reads),
                line("s", "b", "5", "claude-haiku-5-5", long),
                line("s", "b", "6", "claude-haiku-4-5-20251001", fast),
            ],
        )];
        let cost = cost_of(&files, &["b"], &[]).unwrap();
        let want = (0.4 * 4. + 0.6 * 2.5) + 2.5 + 8. + 0.25 + 100001. * 0.10 * 5. / 1e6 + 2.;
        assert!((cost.usd - want).abs() < 1e-9, "{} vs {want}", cost.usd);
        assert!(cost.unpriced.is_empty(), "a dated id is its model's");
    }

    #[test]
    fn a_model_with_no_price_is_named_and_never_shown_as_free() {
        let files = [(
            "p/s.jsonl",
            vec![
                line("s", "b", "1", "claude-opus-6", r#"{"output_tokens":5}"#),
                line("s", "b", "2", "claude-opus-6", r#"{"output_tokens":5}"#),
            ],
        )];
        let cost = cost_of(&files, &["b"], &[]).unwrap();
        assert_eq!(
            label(&cost, false),
            "1 session, claude-opus-6 not priced (2 messages)"
        );
        let mixed = [(
            "p/s.jsonl",
            vec![
                line("s", "b", "1", "claude-opus-6", r#"{"output_tokens":5}"#),
                line(
                    "s",
                    "b",
                    "2",
                    "claude-opus-5-5",
                    r#"{"output_tokens":50000}"#,
                ),
            ],
        )];
        let cost = cost_of(&mixed, &["b"], &[]).unwrap();
        assert_eq!(
            label(&cost, false),
            "$1.00 at API prices, 1 session, claude-opus-6 not priced (1 message)"
        );
    }
}

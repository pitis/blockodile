//! One function at a time for the tests in `apps/cli/test/` (`rust.ts`): one JSON call `[name, ...args]`
//! per line in, `{"ok": …}` or `{"error": …}` per line out. Not part of the shipped program.

use blockodile::agent_settings::claude_state;
use blockodile::agents::{Action, Agent, Normalised, Outcome};
use blockodile::evaluate::{Context, decide};
use blockodile::files::file_matches;
use blockodile::glob::{expand_braces, expand_curl_glob};
use blockodile::hook::decide_both;
use blockodile::host::{Engine, handle};
use blockodile::js::{Result, Stop};
use blockodile::json::{Object, parse_json};
use blockodile::local::{clean_run_tag, local_rules, read_local_rules, with_local};
use blockodile::minimatch::matches_glob;
use blockodile::policy::{
    Decision, Policy, Verdict, Word, evaluate_command, evaluate_file, evaluate_mcp, evaluate_model,
    evaluate_secrets, is_rule_ask,
};
use blockodile::readiness::{repository_top, score_repository};
use blockodile::run::{Broken, Said};
use blockodile::secrets::{find_secrets, redact_within};
use blockodile::shell::parse_command;
use serde_json::{Map, Value, json};
use std::cell::Cell;
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

fn string(v: &Value) -> Option<String> {
    v.as_str().map(Into::into)
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(string)
        .collect()
}

fn decision(v: &Value) -> Option<Decision> {
    [
        Decision::Allow,
        Decision::Warn,
        Decision::Ask,
        Decision::Block,
    ]
    .into_iter()
    .find(|d| v.as_str() == Some(d.name()))
}

fn policy(v: &Value) -> Policy {
    let agents = &v["agents"];
    Policy {
        models: strings(&agents["models"]),
        mcp_allow: strings(&agents["mcp"]["allow"]),
        mcp_block: strings(&agents["mcp"]["block"]),
        commands_block: strings(&agents["commands"]["block"]),
        commands_ask: strings(&agents["commands"]["ask"]),
        protected_files: strings(&agents["protectedFiles"]),
        unattended_ask: decision(&agents["unattended"]["ask"]).unwrap_or(Decision::Block),
        secrets: decision(&v["secrets"]["action"]),
    }
}

fn policy_json(p: &Policy) -> Value {
    json!({
        "models": p.models,
        "mcpAllow": p.mcp_allow,
        "mcpBlock": p.mcp_block,
        "block": p.commands_block,
        "ask": p.commands_ask,
        "protectedFiles": p.protected_files,
    })
}

/// Without the keys that hold null, as JavaScript leaves out what is undefined.
fn object(v: Value) -> Value {
    match v {
        Value::Object(o) => o
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .collect::<Map<_, _>>()
            .into(),
        v => v,
    }
}

fn action_json(a: &Action) -> Value {
    let set = |on: &bool| on.then_some(true);
    object(match a {
        Action::Unreadable { rule, target, why } => {
            json!({ "kind": "unreadable", "rule": rule, "target": target, "why": why })
        }
        Action::Command(command) => json!({ "kind": "command", "command": command }),
        Action::Mcp(server) => json!({ "kind": "mcp", "server": server }),
        Action::File(path) => json!({ "kind": "file", "path": path }),
        Action::Search {
            path,
            globs,
            dot,
            rooted,
            deep,
        } => json!({
            "kind": "search",
            "path": path,
            "globs": globs,
            "dot": set(dot),
            "rooted": set(rooted),
            "deep": set(deep),
        }),
        Action::Uri(uri) => json!({ "kind": "uri", "uri": uri }),
    })
}

fn action(v: &Value) -> Result<Action> {
    let text = |key: &str| string(&v[key]).unwrap_or_default();
    Ok(match v["kind"].as_str().unwrap_or_default() {
        "unreadable" => Action::Unreadable {
            rule: text("rule").leak(),
            target: text("target"),
            why: text("why"),
        },
        "command" => Action::Command(text("command")),
        "mcp" => Action::Mcp(text("server")),
        "file" => Action::File(text("path")),
        "search" => Action::Search {
            path: string(&v["path"]),
            globs: strings(&v["globs"]),
            dot: v["dot"] == true,
            rooted: v["rooted"] == true,
            deep: v["deep"] == true,
        },
        "uri" => Action::Uri(text("uri")),
        kind => return Err(Stop::Error(format!("no such action: {kind}"))),
    })
}

fn normalised(v: &Value) -> Result<Normalised> {
    Ok(Normalised {
        actions: v["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(action)
            .collect::<Result<_>>()?,
        input: string(&v["input"]).unwrap_or_default(),
        model: string(&v["model"]),
        cwd: string(&v["cwd"]).unwrap_or_default(),
        headless: v["headless"] == true,
    })
}

fn context(v: &Value) -> Context {
    Context {
        home: string(&v["home"]).unwrap_or_default(),
        shell_home: string(&v["shellHome"]),
        run: string(&v["run"]).filter(|r| !r.is_empty()),
        can_ask: v["canAsk"] != false,
        local: v["whose"] == "local",
    }
}

fn outcome_json(o: &Outcome) -> Value {
    json!({
        "decision": o.decision.name(),
        "rule": o.rule,
        "kind": o.kind,
        "target": o.target,
        "snippet": o.snippet,
        "message": o.message,
    })
}

fn verdict_json(v: &Verdict) -> Value {
    json!({ "decision": v.decision.name(), "rule": v.rule })
}

fn agent(v: &Value) -> Result<Agent> {
    v.as_str()
        .and_then(Agent::named)
        .ok_or_else(|| Stop::Error(format!("no such agent: {v}")))
}

fn segments(v: &Value) -> Vec<Vec<Word>> {
    let words = |seg: &Value| strings(seg).into_iter().map(Word::from).collect();
    v.as_array().into_iter().flatten().map(words).collect()
}

fn settings(v: &Value) -> Object {
    v.as_object().cloned().unwrap_or_default()
}

/// What the host answers `request`, and what it asked of the engine: `answers`, by the engine's command
/// (`*`: any other; none: it hangs), or null when no engine is installed.
fn host(request: &Value, answers: &Value) -> Value {
    let calls = Mutex::new(Vec::new());
    let opened = Cell::new(false);
    let engine = |argv: &[&str], time: u64| {
        let mut calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.push(json!([argv, time]));
        let command = argv.first().copied().unwrap_or_default();
        let said = answers.get(command).unwrap_or(&answers["*"]);
        let text = |key: &str| string(&said[key]).unwrap_or_default().into_bytes();
        let code = said["code"].as_i64().ok_or(Broken::TimedOut)?;
        Ok(Said {
            code: i32::try_from(code).ok(),
            stdout: text("stdout"),
            stderr: text("stderr"),
        })
    };
    let installed = answers.is_object().then_some(&engine as Engine);
    let reply = handle(request, installed, || {
        opened.set(true);
        true
    });
    let reply = match reply {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(error) => json!({ "ok": false, "error": error }),
    };
    let calls = calls.into_inner().unwrap_or_else(PoisonError::into_inner);
    json!({ "reply": reply, "calls": calls, "opened": opened.get() })
}

fn call(name: &str, args: &[Value]) -> Result<Value> {
    let arg = |i: usize| args.get(i).unwrap_or(&Value::Null);
    let text = |i: usize| arg(i).as_str().unwrap_or_default();
    let size = |i: usize| {
        arg(i)
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or_default()
    };
    Ok(match name {
        "glob" => matches_glob(text(0), text(1))?.into(),
        "decide" => outcome_json(&decide(
            &policy(arg(0)),
            &normalised(arg(1))?,
            &context(arg(2)),
        )?),
        "decideJob" => {
            let job = arg(0);
            let agent = agent(&job["agent"])?;
            let event = job["event"].as_str().unwrap_or_default();
            let attended = job["env"]["CLAUDE_CODE_SESSION_ATTENDED"].as_str();
            let n = agent.normalise(event, &job["payload"], attended)?;
            let local = local_rules(&job["local"]).ok();
            let ctx = Context {
                can_ask: agent.can_ask(event),
                ..context(job)
            };
            outcome_json(&decide_both(
                &policy(&job["policy"]),
                local.as_ref(),
                &n,
                ctx,
            )?)
        }
        "parseCommand" => match parse_command(text(0)) {
            Ok(p) => json!({
                "segments": p.segments.iter()
                    .map(|s| s.iter().map(|w| &**w).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
                "words": p.words.iter().map(|w| &**w).collect::<Vec<_>>(),
            }),
            Err(Stop::Unparsable(reason)) => json!({ "unparsable": reason }),
            Err(stop) => return Err(stop),
        },
        "expandBraces" => expand_braces(text(0))?.into(),
        "expandCurlGlob" => expand_curl_glob(text(0))?.into(),
        "normalise" => {
            let n = agent(arg(0))?.normalise(text(1), arg(2), arg(3).as_str())?;
            object(json!({
                "actions": n.actions.iter().map(action_json).collect::<Vec<_>>(),
                "input": n.input,
                "model": n.model,
                "cwd": n.cwd,
                "headless": n.headless,
            }))
        }
        "canAsk" => agent(arg(0))?.can_ask(text(1)).into(),
        "respond" => {
            let o = arg(2);
            let o = Outcome {
                decision: decision(&o["decision"]).unwrap_or(Decision::Block),
                rule: string(&o["rule"]),
                kind: "command",
                target: String::new(),
                snippet: String::new(),
                message: string(&o["message"]).unwrap_or_default(),
            };
            json!({ "stdout": agent(arg(0))?.respond(text(1), &o)?, "exitCode": 0 })
        }
        "readLocalRules" => read_local_rules()?.is_some().into(),
        "withLocal" => {
            let local =
                local_rules(arg(1)).map_err(|(at, why)| Stop::Error(format!("{at}: {why}")))?;
            policy_json(&with_local(&policy(arg(0)), &local))
        }
        "cleanRunTag" => clean_run_tag(text(0)).into(),
        "findSecrets" => {
            // JavaScript counts UTF-16 units. In order, from the last place on: there may be thousands.
            let (mut at, mut count) = (0, 0);
            let mut units = |to: usize| {
                count += text(0)[at..to].encode_utf16().count();
                at = to;
                count
            };
            find_secrets(text(0))
                .iter()
                .map(|s| json!({ "type": s.kind, "start": units(s.start), "end": units(s.end) }))
                .collect::<Vec<_>>()
                .into()
        }
        "redactWithin" => redact_within(text(0), size(1), size(2)).into(),
        "evaluateCommandSegments" => {
            verdict_json(&evaluate_command(&policy(arg(0)), &segments(arg(1))))
        }
        "isRuleAsk" => is_rule_ask(&policy(arg(0)), &segments(arg(1))).into(),
        "evaluateMcp" => verdict_json(&evaluate_mcp(&policy(arg(0)), text(1))),
        "evaluateModel" => verdict_json(&evaluate_model(&policy(arg(0)), text(1))),
        "evaluateSecrets" => verdict_json(&evaluate_secrets(&policy(arg(0)), text(1)).0),
        "evaluateFile" => verdict_json(&evaluate_file(&policy(arg(0)), text(1), text(2))?),
        "managed" => agent(arg(0))?
            .managed(text(1), Path::new(text(2)))
            .iter()
            .map(|f| json!({ "path": f.path, "content": f.content }))
            .collect::<Vec<_>>()
            .into(),
        "withHooks" | "withoutHooks" => {
            let (agent, before) = (agent(arg(0))?, settings(arg(1)));
            let after = if name == "withHooks" {
                agent.with_hooks(&before, text(2))
            } else {
                agent.without_hooks(&before)
            };
            after
                .map_err(|_| Stop::Error("unreadable hooks".into()))?
                .into()
        }
        "ownSettings" => {
            let agent = agent(arg(0))?;
            json!({ "path": agent.settings(), "note": agent.note(&settings(arg(1))) })
        }
        "claudeState" => claude_state(&settings(arg(0)), text(1)).into(),
        "host" => host(arg(0), arg(1)),
        "repositoryTop" => repository_top(text(0)).map_err(Stop::Error)?.into(),
        "scoreRepository" => score_repository(text(0), Path::new(text(1))).map_err(Stop::Error)?,
        "fileMatches" => file_matches(text(0), text(1), text(2))?.into(),
        _ => return Err(Stop::Error(format!("no such call: {name}"))),
    })
}

fn answer() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let request = parse_json(&line?).unwrap_or_default();
        let request = request.as_array().map(Vec::as_slice).unwrap_or_default();
        let name = request.first().and_then(Value::as_str).unwrap_or_default();
        let reply = match call(name, request.get(1..).unwrap_or_default()) {
            Ok(value) => json!({ "ok": value }),
            Err(Stop::Limit) => json!({ "error": "limit" }),
            Err(Stop::Unparsable(reason) | Stop::Error(reason)) => json!({ "error": reason }),
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    // The hook's own stack size.
    let thread = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(answer)?;
    thread
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("a call panicked")))
}

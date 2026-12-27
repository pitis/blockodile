//! `blockodile hook <agent> <event>`: the agent's pre-action hook. It
//! decides with the default policy and this Mac's rules, and fails closed: anything unexpected exits 2
//! (exit 1, a crash and a timeout are all an allow to every agent), and a slow run is cut off.

use crate::agents::{Agent, Normalised, Outcome};
use crate::evaluate::{Context, decide};
use crate::js::{self, Result, Stop};
use crate::json::parse_json;
use crate::local::{
    LocalRules, call_id, clean_run_tag, env, log_decision, passwd_home, read_local_rules,
    with_local,
};
use crate::policy::{Decision, Policy};
use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

const MAX_INPUT: usize = 1024 * 1024;
// Agents treat a hook that times out as an allow: a slow hook blocks instead.
const TIMEOUT: Duration = Duration::from_secs(3);
// Several checks recurse with the length of a word. Only what is used is ever taken.
const STACK: usize = 256 * 1024 * 1024;

/// What the hook prints and exits with.
pub fn hook(agent: Option<&str>, event: Option<&str>) -> i32 {
    let known = agent.and_then(Agent::named);
    let (Some(known), Some(event)) = (known, event.filter(|e| !e.is_empty())) else {
        return fail(
            known,
            &match agent.filter(|a| !a.is_empty()) {
                None => "no agent given".into(),
                Some(name) if known.is_none() => format!("unknown agent \"{name}\""),
                Some(_) => "no event given".into(),
            },
        );
    };
    let event = event.to_string();
    guarded(known, move || answer_for(known, &event))
}

/// Prints what `work` answers. It runs on a thread of its own, and this one keeps the time whatever it
/// does: read, decide, log or write to a reader that takes nothing. Without an answer: exit 2.
pub fn guarded(
    known: Agent,
    work: impl FnOnce() -> std::result::Result<String, String> + Send + 'static,
) -> i32 {
    let (done, answer) = channel();
    let work = move || {
        let result = catch_unwind(AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("internal error: the decision failed".into()));
        let _ = done.send(result.and_then(|text| {
            let mut out = std::io::stdout().lock();
            out.write_all(text.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|e| format!("internal error: {e}"))
        }));
    };
    std::panic::set_hook(Box::new(|_| {})); // `fail` says it
    if let Err(e) = thread::Builder::new().stack_size(STACK).spawn(work) {
        return fail(Some(known), &format!("internal error: {e}"));
    }
    let answer = match answer.recv_timeout(TIMEOUT) {
        Ok(answer) => answer,
        Err(RecvTimeoutError::Timeout) => Err("timed out".into()),
        Err(RecvTimeoutError::Disconnected) => Err("internal error: the decision ended".into()),
    };
    match answer {
        Ok(()) => 0,
        Err(reason) => fail(Some(known), &reason),
    }
}

/// Says why on stderr, and in the log. An unknown agent has no source to log under.
fn fail(agent: Option<Agent>, reason: &str) -> i32 {
    let _ = writeln!(
        std::io::stderr(),
        "blockodile: {reason}. Run \"blockodile status\"."
    );
    if let Some(agent) = agent {
        // A disk that hangs is no reason to outlast the agent's own patience.
        let (done, logged) = channel();
        let log = move || {
            log_decision(agent, "error", Decision::Block, "hook:error", None);
            let _ = done.send(());
        };
        if thread::Builder::new().spawn(log).is_ok() {
            let _ = logged.recv_timeout(Duration::from_secs(1));
        }
    }
    2
}

fn internal(stop: Stop) -> String {
    match stop {
        Stop::Unparsable(reason) | Stop::Error(reason) => format!("internal error: {reason}"),
        Stop::Limit => "internal error: too many words".into(),
    }
}

/// Reads the payload, decides and logs. The answer to print, or why there is none.
fn answer_for(agent: Agent, event: &str) -> std::result::Result<String, String> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("internal error: {e}"))?;
    if bytes.len() > MAX_INPUT {
        return Err("internal error: the agent sent more than 1 MB".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    if js::trim(&text).is_empty() {
        return Err("the agent sent no input".into());
    }
    let payload = parse_json(&text).ok_or("the agent sent invalid JSON")?;
    let local = read_local_rules().map_err(|stop| match stop {
        Stop::Error(reason) => format!("this Mac's rules can't be read ({reason})"),
        other => internal(other),
    })?;
    let ctx = Context {
        home: passwd_home()
            .map_err(internal)?
            .to_string_lossy()
            .into_owned(),
        // The installed wrapper runs the hook without HOME and passes the shell's as this.
        shell_home: env("BLOCKODILE_SHELL_HOME")
            .filter(|h| !h.is_empty())
            .or_else(|| env("HOME")),
        run: clean_run_tag(&env("BLOCKODILE_RUN").unwrap_or_default()),
        can_ask: agent.can_ask(event),
        local: false,
    };
    let attended = env("CLAUDE_CODE_SESSION_ATTENDED");
    let o = agent
        .normalise(event, &payload, attended.as_deref())
        .and_then(|n| decide_both(&Policy::default(), local.as_ref(), &n, ctx))
        .map_err(internal)?;
    let answer = agent.respond(event, &o).map_err(internal)?;
    if o.decision != Decision::Allow {
        let rule = o.rule.as_deref().unwrap_or_default();
        log_decision(agent, o.kind, o.decision, rule, call_id(&payload));
    }
    Ok(answer)
}

/// Decides with the policy, then again with this Mac's rules added, and keeps the stricter: they can only
/// add to the default's, and a second pass names the rule that decided (`local:`, "local rule").
pub fn decide_both(
    policy: &Policy,
    local: Option<&LocalRules>,
    n: &Normalised,
    ctx: Context,
) -> Result<Outcome> {
    let base = decide(policy, n, &ctx)?;
    // Nothing is stricter than a block: no second pass (it would redo the disk work in the same 3 s).
    let Some(local) = local.filter(|_| base.decision != Decision::Block) else {
        return Ok(base);
    };
    let mine = decide(
        &with_local(policy, local),
        n,
        &Context { local: true, ..ctx },
    )?;
    if mine.decision <= base.decision {
        return Ok(base);
    }
    let rule = mine.rule.as_deref().unwrap_or("null");
    Ok(Outcome {
        rule: Some(format!("local:{rule}")),
        ..mine
    })
}

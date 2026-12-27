//! `blockodile status [--json]`.

use crate::agent_settings::AGENTS;
use crate::apply::{lock_state, user_hook_state};
use crate::engine::agent_status;
use crate::js::Stop;
use crate::json::stringify;
use crate::local::{read_local_rules, state_dir};
use crate::places::engine;
use crate::run::{Args, err, out};
use serde_json::json;

pub fn status(argv: &[String]) -> i32 {
    let args = match Args::read(argv, &["--json"], None) {
        Ok(args) if args.rest.is_empty() => args,
        Ok(_) => return usage("it takes no names"),
        Err(why) => return usage(&why),
    };
    // A rules.json that can't be read blocks every agent action: said here, where the hook sends you.
    let rules = match read_local_rules() {
        Ok(rules) => Ok(rules.map_or(0, |r| {
            r.commands_block.len()
                + r.commands_ask.len()
                + r.mcp_block.len()
                + r.protected_files.len()
        })),
        Err(Stop::Error(why) | Stop::Unparsable(why)) => Err(why),
        Err(Stop::Limit) => Err("too many rules".into()),
    };
    let lock = lock_state();
    let hook = user_hook_state();
    // The hook blocks every action with a rules.json it can't read: then nothing is applied that a run
    // could work under. Yours or the Lock's hook will do.
    let applied = rules.is_ok() && (hook == "on" || lock.locked);
    let agents: Vec<&str> = AGENTS
        .into_iter()
        .filter(|a| a.is_here())
        .map(|a| a.name())
        .collect();
    if args.has("--json") {
        let info = json!({
            "agents": agents,
            "localRules": rules.as_ref().ok(),
            "localRulesError": rules.as_ref().err(),
            "applied": applied,
            "userHook": hook,
            "locked": lock.locked,
            "lockCurrent": lock.current,
            "hooksLocked": lock.hooks_locked,
            // Only whether it's there: the engine asks for this before every run, so listing its queue
            // here would run the engine inside each of those checks. The text output lists it.
            "agent": {"installed": engine().exists()},
        });
        out(&(stringify(&info) + "\n"));
        return 0;
    }
    let mut lines = vec![
        "Policy: the default, plus this Mac's rules".to_string(),
        format!(
            "Claude Code hook: {}",
            if applied {
                "applied"
            } else if hook == "off" {
                "off, disableAllHooks is on in your settings: run \"blockodile apply\""
            } else {
                "not applied on this machine: run \"blockodile apply\""
            }
        ),
    ];
    if lock.locked {
        lines.push(
            if lock.current {
                "Lock: on"
            } else {
                "Lock: on, from an older build: run \"sudo blockodile apply --lock\""
            }
            .into(),
        );
    }
    if lock.hooks_locked {
        lines.push("Hooks: locked (Claude Code's managed settings switch them off)".into());
    }
    lines.push(match rules {
        Err(why) => {
            format!("Local rules: unreadable, every agent action is blocked until fixed: {why}")
        }
        Ok(count) => {
            let file = state_dir().map(|d| d.join("rules.json").display().to_string());
            format!("Local rules: {count} ({})", file.unwrap_or_default())
        }
    });
    let found = if agents.is_empty() {
        "none".into()
    } else {
        agents.join(", ")
    };
    lines.push(format!("Agents found: {found}"));
    lines.push(agent_status());
    out(&(lines.join("\n") + "\n"));
    0
}

fn usage(why: &str) -> i32 {
    err(&format!(
        "blockodile status: {why}\nusage: blockodile status [--json]\n"
    ));
    1
}

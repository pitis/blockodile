//! `blockodile <command>`: which command runs.

use crate::engine::{agent_command, agent_setup, engine_name};
use crate::run::{err, out};
use crate::{apply, console, host, processes, report, settings, status};

const COMMANDS: [(&str, &str); 29] = [
    (
        "herdr",
        "Open Board, Queue and Reviews in Herdr (herdr help for commands)",
    ),
    (
        "apply",
        "Install the policy hook for your coding agents (no sudo; sudo blockodile apply --lock locks it)",
    ),
    ("hook", "Run as a coding agent's pre-action hook"),
    ("status", "Show the policy, this Mac's rules and the agent"),
    (
        "start",
        "Start a ticket now (its link) or a queued item (its id)",
    ),
    ("approve", "Approve an item held for you (asks in a dialog)"),
    ("reply", "Answer what an item asked (your words on stdin)"),
    ("continue", "Let an item go on where it stopped"),
    ("retry", "Run an item again from the start"),
    ("skip", "Leave an item out"),
    ("cancel", "Stop an item"),
    (
        "remove",
        "Preview local ticket removal: <id>. Confirm with <id> <token> [keep|delete-anyway]",
    ),
    ("pause", "Pause an item, or the agent with no id"),
    ("resume", "Turn the agent back on"),
    ("tail", "Follow an item's run"),
    (
        "usage",
        "Runs, PRs and cost per project: [week|month|all] [--json|--csv]",
    ),
    (
        "disk",
        "Disk use by project and ticket, and what may go: [--json] | clean <path>…",
    ),
    (
        "providers",
        "Effective providers, models and availability: owner/repo",
    ),
    ("plan", "Plan a task for owner/repo (request on stdin)"),
    ("chat", "Ask about owner/repo (question on stdin)"),
    (
        "process-edit",
        "Draft a process change for owner/repo (instructions on stdin)",
    ),
    (
        "findings",
        "Review a GitHub PR with the project's reviewers (owner/repo#number)",
    ),
    (
        "wiki",
        "Write a project's wiki into its repository (owner/repo)",
    ),
    (
        "automation",
        "A prompt of yours on a schedule: list, add, edit, run, pause, resume, remove, log (starters, check)",
    ),
    (
        "processes",
        "Project rules: [show|init|import|propose|preview|setup] [folder] [request JSON]",
    ),
    (
        "readiness",
        "How ready a repository is for an agent: [<folder>] [--json] [--last]",
    ),
    (
        "settings",
        "Read or change the settings Herdr shows: <request JSON>",
    ),
    (
        "update",
        "Install what is merged on main, with nothing to approve",
    ),
    (
        "agent",
        "Set the agent up: install [--from <folder>], uninstall, doctor, trust",
    ),
];

fn help() -> String {
    let commands: String = COMMANDS
        .iter()
        .map(|(name, about)| format!("  {name:<12}{about}\n"))
        .collect();
    format!("Usage: blockodile <command> [options]\n\nCommands:\n{commands}")
}

/// Every command but the hook, which `main` starts itself.
pub fn main(argv: &[String]) -> i32 {
    let name = argv.first().map_or("", String::as_str);
    // Chrome starts the native host with the caller's origin as its first argument.
    if name.starts_with("chrome-extension://") {
        return host::native_host(name);
    }
    if argv.iter().any(|a| a == "--help" || a == "-h") {
        out(&help());
        return 0;
    }
    let rest = argv.get(1..).unwrap_or_default();
    match name {
        "herdr" => console::herdr(rest),
        "apply" => apply::apply(rest),
        "status" => status::status(rest),
        "agent" => agent_setup(rest),
        "processes" => processes::processes(rest),
        "readiness" => report::readiness(rest),
        "settings" => settings::command(rest),
        name if engine_name(name).is_some() => agent_command(name, rest),
        "" => {
            err(&help());
            1
        }
        unknown => {
            err(&format!(
                "blockodile: unknown command \"{unknown}\"\n\n{}",
                help()
            ));
            1
        }
    }
}

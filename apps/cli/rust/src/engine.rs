//! The agent's commands: each runs the installed engine's own.

use crate::places::{agent_config, agent_state, engine};
use crate::run::{Args, MOST, ask, err, hand_over, out};
use crate::settings::set_provider;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// A command that is the engine's own under the same name. `start` is its `run`.
pub fn engine_name(command: &str) -> Option<&str> {
    const SAME: [&str; 20] = [
        "approve",
        "reply",
        "continue",
        "retry",
        "skip",
        "cancel",
        "remove",
        "pause",
        "resume",
        "tail",
        "usage",
        "disk",
        "providers",
        "plan",
        "chat",
        "process-edit",
        "findings",
        "wiki",
        "automation",
        "update",
    ];
    if command == "start" {
        return Some("run");
    }
    SAME.contains(&command).then_some(command)
}

/// The installed engine with `args` as its argv, never a shell string; its exit code.
pub fn run_engine<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> i32 {
    if !engine().exists() {
        err("blockodile: the agent isn't installed: run blockodile apply\n");
        return 1;
    }
    hand_over(Command::new(engine()).args(args))
}

pub fn is_root() -> bool {
    // SAFETY: it only answers.
    unsafe { libc::getuid() == 0 }
}

/// Under sudo your config, state and tick would end up root's: the agent is yours.
pub fn as_root() -> bool {
    if is_root() {
        err("blockodile: run it as yourself, without sudo: the agent and its files are yours\n");
    }
    is_root()
}

/// `name` is one of `engine_name`'s.
pub fn agent_command(name: &str, argv: &[String]) -> i32 {
    if as_root() {
        return 1;
    }
    if name == "providers" && argv.len() > 1 {
        let done = match argv {
            [repo, target, operation, choice]
                if argv.iter().all(|a| !a.is_empty()) =>
            {
                set_provider(repo, target, operation, choice).map(|()| target == "--machine")
            }
            _ => Err("Usage: blockodile providers owner/repo --machine|/checkout operation claude|codex|both|inherit".into()),
        };
        return match done {
            Ok(machine) => {
                out(if machine {
                    "Saved. Review the settings before starting new runs.\n"
                } else {
                    "Saved. Commit and merge the project configuration.\n"
                });
                0
            }
            Err(why) => {
                err(&format!("Error: {why}\n"));
                1
            }
        };
    }
    let mut args = vec![engine_name(name).unwrap_or(name).to_string()];
    args.extend_from_slice(argv);
    run_engine(&args)
}

/// `agent install [--from <folder>]`: an Autopilot run from its repo moves in (its config, state and
/// automations copied, never over yours), the guards are trusted as they now are, and the tick is
/// installed (it replaces the old one: same launchd label). Then `uninstall`, `doctor` and `trust`.
pub fn agent_setup(argv: &[String]) -> i32 {
    let args = match Args::read(argv, &[], Some("--from")) {
        Ok(args) => args,
        Err(why) => {
            err(&format!("blockodile agent: {why}\n"));
            return 1;
        }
    };
    if as_root() {
        return 1;
    }
    match args.rest.first().map(String::as_str) {
        Some("uninstall") => return run_engine(&["uninstall"]),
        Some("doctor") => return run_engine(&["doctor"]),
        Some("trust") => return run_engine(&["trust-guards"]),
        Some("install") => {}
        _ => {
            err("usage: blockodile agent install [--from <folder>] | uninstall | doctor | trust\n");
            return 1;
        }
    }
    if engine().exists()
        && let Some(from) = &args.value
        && let Err(why) = move_in(from)
    {
        err(&format!("blockodile: {why}\n"));
        return 1;
    }
    match run_engine(&["trust-guards"]) {
        0 => run_engine(&["install"]),
        code => code,
    }
}

fn move_in(from: &str) -> Result<(), String> {
    let from = std::path::absolute(from).map_err(|e| e.to_string())?;
    let (config, state) = (from.join("config.env"), from.join(".state"));
    if !config.exists() && !state.exists() {
        return Err(format!(
            "nothing to move in from {}: no config.env or .state there",
            from.display()
        ));
    }
    let to = agent_config();
    let failed = |path: &Path| {
        let path = path.display().to_string();
        move |e: std::io::Error| format!("{path}: {e}")
    };
    let folder = to.parent().unwrap_or(Path::new("/"));
    if config.exists() {
        if to.exists() {
            out(&format!("kept your config at {}\n", to.display()));
        } else {
            fs::create_dir_all(folder).map_err(failed(folder))?;
            fs::copy(&config, &to).map_err(failed(&to))?;
            // It holds the trackers' tokens.
            fs::set_permissions(&to, std::os::unix::fs::PermissionsExt::from_mode(0o600))
                .map_err(failed(&to))?;
            out(&format!(
                "copied {} to {}\n",
                config.display(),
                to.display()
            ));
        }
    }
    // Merged, never over a file that's there: any engine run makes the folder (and its empty items/). Its
    // automations live beside its config, and so beside yours here: the same merge.
    for (theirs, yours) in [
        (state, agent_state()),
        (from.join("automations"), folder.join("automations")),
    ] {
        if theirs.exists() {
            // The folder itself may be a link: what it leads to is copied.
            let real = fs::canonicalize(&theirs).map_err(failed(&theirs))?;
            merge(&real, &yours)?;
            out(&format!(
                "copied {} into {} (what was there is kept)\n",
                theirs.display(),
                yours.display()
            ));
        }
    }
    Ok(())
}

/// Copies what `to` doesn't have. A link is copied as one.
fn merge(from: &Path, to: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", from.display());
    let kind = fs::symlink_metadata(from).map_err(failed)?.file_type();
    if kind.is_dir() {
        fs::create_dir_all(to).map_err(failed)?;
        for entry in fs::read_dir(from).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            merge(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if fs::symlink_metadata(to).is_err() {
        if kind.is_symlink() {
            let target = fs::read_link(from).map_err(failed)?;
            let target = from
                .parent()
                .map_or_else(|| target.clone(), |d| d.join(&target));
            std::os::unix::fs::symlink(target, to).map_err(failed)?;
        } else if kind.is_file() {
            fs::copy(from, to).map_err(failed)?;
        }
    }
    Ok(())
}

/// For `status`: the agent's queue as the engine lists it, or why it can't.
pub fn agent_status() -> String {
    if !engine().exists() {
        return "Agent: not installed (blockodile apply, then blockodile agent install)".into();
    }
    let said = ask(
        Command::new(engine()).arg("status"),
        b"",
        Duration::from_secs(10),
        MOST,
    );
    let why = match said {
        Ok(said) if said.ok() => return format!("Agent:\n{}", said.text().trim_end()),
        Ok(said) => [said.error(), said.text()]
            .iter()
            .find_map(|s| s.trim().lines().last().map(Into::into))
            .unwrap_or_else(|| "no answer".into()),
        Err(e) => e.to_string(),
    };
    format!("Agent: couldn't be read: {why}")
}

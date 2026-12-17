//! Same QA records and merge preflight as the window, without starting GPUI.
use crate::{board, branch, pr, qa};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(serde::Deserialize, PartialEq)]
struct Context {
    dir: PathBuf,
    state: PathBuf,
}

// The helper can also be started directly. Resolve the real user's installation,
// never a caller-selected engine, manifest, checkout or QA result directory.
fn context(action: &str, name: &str, head: Option<&str>) -> Result<Context, String> {
    if std::env::var_os("BLOCKODILE_RUN").is_some()
        || !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
    {
        return Err("PR actions require an owner terminal".into());
    }
    // SAFETY: this command runs on the main thread before any other threads start.
    // Copy the passwd entry's directory before another lookup can replace it.
    let home = unsafe {
        let user = libc::getpwuid(libc::getuid());
        if user.is_null() || (*user).pw_dir.is_null() {
            return Err("Cannot identify owner".into());
        }
        PathBuf::from(
            std::ffi::CStr::from_ptr((*user).pw_dir)
                .to_str()
                .map_err(|e| e.to_string())?,
        )
    };
    let lib = home.join("Library/Application Support/Blockodile/lib");
    let engine = lib.join("agent/autopilot.sh");
    if std::env::current_exe().map_err(|e| e.to_string())? != lib.join("terminal-pr") {
        return Err("Use the installed Blockodile PR helper".into());
    }
    for (key, expected) in [
        ("HOME", home.clone()),
        ("AUTOPILOT_STATE", home.join(".local/state/blockodile")),
        (
            "AUTOPILOT_CONFIG",
            home.join(".config/blockodile/config.env"),
        ),
        (
            "BLOCKODILE_SETTINGS",
            home.join(".config/blockodile/settings.json"),
        ),
    ] {
        if std::env::var_os(key).is_some_and(|v| Path::new(&v) != expected) {
            return Err(format!("PR actions require the owner's standard {key}"));
        }
    }
    let output = Command::new(engine)
        .current_dir(&home)
        .env_clear()
        .env("HOME", &home)
        .env(
            "PATH",
            "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin",
        )
        .args(["terminal-context", action, name])
        .args(head)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "PR authorization failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
}

fn url(name: &str, folder: &Path) -> Result<String, String> {
    let (repo, n) = name.split_once('#').ok_or("Expected owner/repo#number")?;
    let number = n.parse::<u64>().map_err(|_| "Invalid PR number")?;
    if number == 0 || !branch::origin_gh_repo(folder)?.eq_ignore_ascii_case(repo) {
        return Err("The configured clone does not match the PR".into());
    }
    Ok(format!("https://github.com/{repo}/pull/{number}"))
}

fn confirm(action: &str, name: &str, head: &str, initial: &Context) -> Result<(), String> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Run this interactively in Herdr".into());
    }
    let phrase = format!("{action} {name} {head}");
    println!("Confirm by typing {phrase}");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if line.trim() != phrase {
        return Err("Cancelled".into());
    }
    if context(action, name, Some(head))? != *initial {
        return Err("Project changed during confirmation".into());
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [action, name] = args else {
        return Err("Expected only action and PR".into());
    };
    let initial = context(action, name, None)?;
    let (dir, state) = (initial.dir.as_path(), initial.state.as_path());
    let url = url(name, dir)?;
    let json = board::run_first("gh", &["pr", "view", &url, "--json", pr::FIELDS], dir)?;
    let value: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if value["isCrossRepository"] != false || value["state"] != "OPEN" || value["url"] != url {
        return Err("Select an open PR from this repository, not a fork".into());
    }
    let current: pr::Pr = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let head = &current.head_ref_oid;
    if head.len() != 40 || !head.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Missing head commit".into());
    }
    println!("{name}  {head}\n{}", pr::says(&current));
    match action.as_str() {
        "ready" if current.is_draft => {
            confirm(action, name, head, &initial)?;
            let latest = board::run_first(
                "gh",
                &[
                    "pr",
                    "view",
                    &url,
                    "--json",
                    "headRefOid",
                    "-q",
                    ".headRefOid",
                ],
                dir,
            )?;
            if latest.trim() != head {
                return Err("PR changed. Review the new head before marking it ready".into());
            }
            board::run_first("gh", &["pr", "ready", &url], dir)?;
            let after = board::run_first(
                "gh",
                &["pr", "view", &url, "--json", "headRefOid,isDraft"],
                dir,
            )
            .map_err(|why| format!("Ready request sent but its result is unverified: {why}"))?;
            verify_ready(&after, head)?;
            println!("Marked {name} ready for review");
            Ok(())
        }
        "ready" => Err("Already ready for review".into()),
        "qa" => {
            println!("QA runs this commit's code locally.");
            confirm(action, name, head, &initial)?;
            let path = std::env::var("PATH").map_err(|e| e.to_string())?;
            let result = qa::run(dir, &url, head, state, &path)?;
            for check in &result.checks {
                println!("{}  {:?}  {}", check.name, check.state, check.log);
            }
            qa::merge_check(Some(dir), &url, state, head)
        }
        "merge" => {
            confirm(action, name, head, &initial)?;
            let (merged, message) = pr::merge_fresh(
                &url,
                Some(head),
                dir,
                |oid| qa::merge_check(Some(dir), &url, state, oid),
                |_| Err(format!("run sync {name} first")),
            )?;
            if !merged {
                return Err(message);
            }
            println!("{message}");
            Ok(())
        }
        _ => Err("Expected ready, qa or merge".into()),
    }
}

fn verify_ready(json: &str, head: &str) -> Result<(), String> {
    let pr: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "Ready request sent, response unreadable")?;
    if pr["headRefOid"] != head || pr["isDraft"] != false {
        return Err("Ready request sent, but the head changed or the PR is still a draft. Inspect its current revision on GitHub.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_caller_supplied_paths_and_unconfirmed_ready_results() {
        assert!(
            run(&[
                "qa".into(),
                "acme/web#7".into(),
                "/tmp".into(),
                "/tmp".into()
            ])
            .is_err()
        );
        let reply = r#"{"headRefOid":"a","isDraft":false}"#;
        assert!(verify_ready(reply, "a").is_ok());
        assert!(verify_ready(reply, "b").is_err());
        assert!(verify_ready(r#"{"headRefOid":"a","isDraft":true}"#, "a").is_err());
        assert!(verify_ready("{}", "a").is_err());
    }

    #[test]
    fn refuses_invalid_pr_and_unknown_project_before_network() {
        let d = tempfile::tempdir().unwrap();
        for name in [
            "owner/repo",
            "owner/repo#oops",
            "owner/repo#0",
            "owner/repo#4",
        ] {
            assert!(url(name, d.path()).is_err());
        }
    }
}

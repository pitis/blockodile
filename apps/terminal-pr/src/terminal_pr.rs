//! QA and merge preflight for Herdr.
use crate::{git, pr, qa, requirements};
use std::io::{self, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(serde::Deserialize)]
struct Context {
    dir: PathBuf,
    state: PathBuf,
    qa: Option<serde_json::Value>,
    review: requirements::Review,
    wiki: String,
}

// The helper can also be started directly. Resolve the real user's installation,
// never a caller-selected engine, manifest, checkout or QA result directory.
fn context(action: &str, name: &str, head: Option<&str>) -> Result<Context, String> {
    if std::env::var_os("BLOCKODILE_RUN").is_some() || unsafe { libc::getuid() } == 0 {
        return Err("Only the owner can run PR actions".into());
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
    if number == 0 || !git::origin_gh_repo(folder)?.eq_ignore_ascii_case(repo) {
        return Err("The configured clone does not match the PR".into());
    }
    Ok(format!("https://github.com/{repo}/pull/{number}"))
}

#[derive(Clone, Copy)]
struct Revision<'a> {
    head: &'a str,
    base: &'a str,
}
impl<'a> Revision<'a> {
    fn new(head: &'a str, base: &'a str) -> Result<Self, String> {
        if ![head, base].iter().all(|sha| {
            sha.len() == 40
                && sha
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        }) {
            return Err("Missing reviewed commit".into());
        }
        Ok(Self { head, base })
    }

    fn verify(&self, value: &serde_json::Value) -> Result<(), String> {
        if value["headRefOid"] != self.head
            || value["baseRefOid"] != self.base
            || value["isCrossRepository"] != false
            || value["state"] != "OPEN"
        {
            return Err("Pull request changed. Refresh and review it again.".into());
        }
        Ok(())
    }
}

fn typed_confirmation(action: &str, name: &str, head: &str) -> Result<(), String> {
    require_terminal()?;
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
    Ok(())
}

fn require_terminal() -> Result<(), String> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Run this interactively in Herdr".into());
    }
    Ok(())
}

fn confirm(
    action: &str,
    name: &str,
    head: &str,
    initial: &Context,
    native: Option<Revision>,
    url: &str,
) -> Result<Context, String> {
    if native.is_none() {
        typed_confirmation(action, name, head)?;
    }
    // Both interfaces require the engine's independent macOS approval for this exact head.
    let now = context(action, name, Some(head))?;
    if (&now.dir, &now.state, &now.qa) != (&initial.dir, &initial.state, &initial.qa) {
        return Err("Project changed during confirmation".into());
    }
    if let Some(rev) = native {
        let json = git::run_first(
            "gh",
            &[
                "pr",
                "view",
                url,
                "--json",
                "headRefOid,baseRefOid,state,isCrossRepository",
            ],
            &initial.dir,
        )?;
        rev.verify(&serde_json::from_str(&json).map_err(|e| e.to_string())?)?;
    }
    Ok(now)
}

// Herdr caps exec at ten minutes. Keep QA in a separate process with its own
// authorization, and return a private result file that the native panel can read.
fn start_qa(name: &str, rev: Revision, initial: &Context) -> Result<(), String> {
    let out = initial.state.join("herdr-qa");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let temp = tempfile::Builder::new()
        .prefix("result-")
        .tempfile_in(out)
        .map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    child
        .args([
            "--terminal-pr",
            "--herdr-worker",
            "qa",
            name,
            rev.head,
            rev.base,
        ])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::from(temp.reopen().map_err(|e| e.to_string())?))
        .stderr(Stdio::null());
    let worker = child.spawn().map_err(|e| e.to_string())?;
    let (_, file) = temp.keep().map_err(|e| e.to_string())?;
    println!("{}", serde_json::json!({"path":file,"pid":worker.id()}));
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [action, name] => {
            require_terminal()?;
            execute(action, name, None)
        }
        [mode, action, name, head, base]
            if mode == "--herdr-app"
                && matches!(action.as_str(), "qa" | "ready" | "merge" | "checks") =>
        {
            let rev = Revision::new(head, base)?;
            if action == "qa" {
                let initial = context(action, name, None)?;
                return start_qa(name, rev, &initial);
            }
            execute(action, name, Some(rev))
        }
        [mode, action, name, head, base] if mode == "--herdr-worker" && action == "qa" => {
            let result = execute(action, name, Some(Revision::new(head, base)?));
            println!(
                "{}",
                serde_json::json!({"complete":true,"error":result.err()})
            );
            Ok(())
        }
        _ => Err("Invalid PR action or revision".into()),
    }
}

fn execute(action: &str, name: &str, native: Option<Revision>) -> Result<(), String> {
    let initial = context(action, name, None)?;
    let (dir, state) = (initial.dir.as_path(), initial.state.as_path());
    let url = url(name, dir)?;
    let fields = format!("{},baseRefOid,baseRefName", pr::FIELDS);
    let json = git::run_first("gh", &["pr", "view", &url, "--json", &fields], dir)?;
    let value: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if value["isCrossRepository"] != false || value["state"] != "OPEN" || value["url"] != url {
        return Err("Select an open PR from this repository, not a fork".into());
    }
    if let Some(revision) = native {
        revision.verify(&value)?;
    }
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
    let (base, base_name) = (text("baseRefOid"), text("baseRefName"));
    let current: pr::Pr = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let head = &current.head_ref_oid;
    if head.len() != 40 || !head.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Missing head commit".into());
    }
    if native.is_none() {
        println!("{name}  {head}\n{}", pr::says(&current));
    }
    let required = |now: &Context| {
        let pull = requirements::Pull {
            url: &url,
            head,
            base: &base,
            base_name: &base_name,
        };
        requirements::check(dir, &pull, state, now.qa.as_ref(), &now.review, &now.wiki)
    };
    match action {
        // Read only: nothing here runs the pull request's code or asks for approval.
        "checks" => {
            let all = serde_json::to_string(&required(&initial)?).map_err(|e| e.to_string())?;
            println!("{all}");
            Ok(())
        }
        "ready" if current.is_draft => {
            confirm(action, name, head, &initial, native, &url)?;
            let latest = git::run_first(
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
            git::run_first("gh", &["pr", "ready", &url], dir)?;
            let after = git::run_first(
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
            if native.is_none() {
                println!("QA runs this commit's code locally.");
            }
            confirm(action, name, head, &initial, native, &url)?;
            let path = std::env::var("PATH").map_err(|e| e.to_string())?;
            let result = qa::run_local(dir, &url, head, state, &path, initial.qa.as_ref())?;
            if native.is_some() {
                println!(
                    "{}",
                    serde_json::to_string(&result).map_err(|e| e.to_string())?
                );
            } else {
                for check in &result.checks {
                    println!("{}  {:?}  {}", check.name, check.state, check.log);
                }
            }
            qa::merge_local(Some(dir), &url, state, head, initial.qa.as_ref())
        }
        "merge" => {
            let now = confirm(action, name, head, &initial, native, &url)?;
            let (merged, message) = pr::merge_fresh(
                &url,
                Some(head),
                dir,
                |oid| {
                    qa::merge_local(Some(dir), &url, state, oid, initial.qa.as_ref())?;
                    requirements::gate(&required(&now)?)
                },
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
    fn native_requires_both_revisions_and_an_open_non_fork() {
        let head = "a".repeat(40);
        let base = "b".repeat(40);
        let rev = Revision::new(&head, &base).unwrap();
        let pr = serde_json::json!({"headRefOid":head,"baseRefOid":base,"isCrossRepository":false,"state":"OPEN"});
        assert!(rev.verify(&pr).is_ok());
        for (field, val) in [
            ("headRefOid", serde_json::json!(base)),
            ("baseRefOid", serde_json::json!(head)),
            ("state", serde_json::json!("MERGED")),
            ("isCrossRepository", serde_json::json!(true)),
        ] {
            let mut changed = pr.clone();
            changed[field] = val;
            assert!(rev.verify(&changed).is_err());
        }
        assert!(Revision::new("bad", &base).is_err());
        assert!(Revision::new(&head, &"g".repeat(40)).is_err());
        for (mode, action) in [("--herdr-worker", "merge"), ("--herdr-app", "sync")] {
            assert!(
                run(&[
                    mode.into(),
                    action.into(),
                    "org/repo#1".into(),
                    head.clone(),
                    base.clone()
                ])
                .is_err()
            );
        }
    }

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

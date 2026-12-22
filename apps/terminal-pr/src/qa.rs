//! QA of a pull request (#73): the checks its project lists in `.blockodile/qa.json` on its default
//! branch, run on the PR's head in a disposable checkout of the project's own clone, with scratch
//! state, logs and evidence kept on this Mac. A result is of the head it ran on: a push, a base sync
//! included, makes it stale. Merge waits for the required ones (`gate`); nothing here merges.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use sha2::{Digest, Sha256};

/// Where a project lists its checks: read from its default branch, never from the pull request's
/// head, so a pull request can't change what it is checked by.
pub const CONFIG: &str = ".blockodile/qa.json";

/// What a check's exit says: 0 passed; 77 ("can't run here", as automake's skip) and 127 (a
/// command not found) unavailable, never passed; anything else failed.
const UNAVAILABLE: [i32; 2] = [77, 127];

/// A project's config as read from its default branch: Ok(None) when it has none.
pub type ConfigRead = Result<Option<Config>, String>;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub checks: Vec<Spec>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Spec {
    pub name: String,
    /// A `sh -c` line, run at the checkout's root.
    pub run: String,
    /// Tools it can't run without: one missing from PATH makes it unavailable, never passed.
    #[serde(default)]
    pub needs: Vec<String>,
    /// Merge waits until it passed on the head shown.
    #[serde(default)]
    pub required: bool,
    #[serde(default = "minutes")]
    pub timeout_minutes: u64,
}

impl Spec {
    fn fingerprint(&self) -> String {
        let bytes = serde_json::to_vec(self).expect("a check has only JSON fields");
        use std::fmt::Write;
        let mut hex = String::with_capacity(64);
        for byte in Sha256::digest(bytes) {
            write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
        }
        hex
    }
}

fn minutes() -> u64 {
    20
}

/// The config, checked: at most 20 checks, each named once in `[A-Za-z0-9._-]`, a command, and a
/// time limit of 1 to 120 minutes.
pub fn parse(text: &str) -> Result<Config, String> {
    let cfg: Config = serde_json::from_str(text).map_err(|e| format!("{CONFIG}: {e}"))?;
    if cfg.checks.is_empty() || cfg.checks.len() > 20 {
        return Err(format!("{CONFIG}: list 1 to 20 checks"));
    }
    for (i, s) in cfg.checks.iter().enumerate() {
        let named = !matches!(s.name.as_str(), "" | "." | "..")
            && s.name.len() <= 40
            && (s.name.chars()).all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        if !named
            || cfg.checks[..i]
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(&s.name))
        {
            return Err(format!(
                "{CONFIG}: check {} needs a unique plain name",
                i + 1
            ));
        }
        if s.run.trim().is_empty() || !(1..=120).contains(&s.timeout_minutes) {
            return Err(format!(
                "{CONFIG}: {} needs a command and 1 to 120 minutes",
                s.name
            ));
        }
    }
    Ok(cfg)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Passed,
    Failed,
    Unavailable,
    /// Shown only: the head or check definition changed.
    Stale,
    /// Shown only: no run of it is kept.
    NotRun,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Passed => "passed",
            State::Failed => "failed",
            State::Unavailable => "unavailable",
            State::Stale => "stale",
            State::NotRun => "not run",
        }
    }
}

/// A run of every check, on one head.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Results {
    pub url: String,
    pub head: String,
    /// The default branch's tip when it ran, for the record: a base sync is a new head anyway.
    pub base: String,
    /// Unix seconds.
    pub at: i64,
    #[serde(default)]
    pub in_progress: bool,
    pub checks: Vec<Outcome>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    #[serde(default)]
    pub fingerprint: String,
    pub name: String,
    pub required: bool,
    pub state: State,
    /// Why, in a line: its exit, its time limit, the tool it lacks.
    pub why: String,
    /// Its output, and the folder its screenshots and other evidence go to.
    pub log: String,
    pub evidence: String,
    pub seconds: u64,
}

/// Each configured check as shown for `head`: its kept outcome, stale on a head or definition change.
pub fn shown<'a>(
    cfg: &'a Config,
    results: Option<&'a Results>,
    head: &str,
) -> Vec<(&'a Spec, State, Option<&'a Outcome>)> {
    (cfg.checks.iter())
        .map(|s| {
            let o = results.and_then(|r| r.checks.iter().find(|o| o.name == s.name));
            let state = match (o, results) {
                (Some(o), Some(r)) if r.head != head || o.fingerprint != s.fingerprint() => {
                    State::Stale
                }
                (Some(o), _) => o.state,
                _ => State::NotRun,
            };
            (s, state, o)
        })
        .collect()
}

const QA_PENDING: &str = "QA in progress or interrupted: wait for results or run QA again";

/// Why Merge must wait, if it must: a required check that hasn't passed on `head`. `cfg` is the
/// default branch's: Ok(None) is a project with no QA, which nothing waits for.
pub fn gate(
    cfg: Option<&Result<Option<Config>, String>>,
    results: Option<&Results>,
    head: &str,
) -> Option<String> {
    if results.is_some_and(|r| r.in_progress) {
        return Some(QA_PENDING.into());
    }
    let cfg = match cfg {
        None => return Some("QA: its checks aren't read yet".into()),
        Some(Err(why)) => return Some(format!("QA can't be checked: {why}")),
        Some(Ok(None)) => return None,
        Some(Ok(Some(cfg))) => cfg,
    };
    let missing: Vec<String> = (shown(cfg, results, head).into_iter())
        .filter(|(s, state, _)| s.required && *state != State::Passed)
        .map(|(s, state, _)| format!("{} {}", s.name, state.word()))
        .collect();
    (!missing.is_empty()).then(|| format!("QA required on this head: {}", missing.join(", ")))
}

/// Removing a project from configuration must not clear known required failures or stale results.
fn without_project(results: Option<&Results>, head: &str) -> Option<String> {
    let r = results?;
    if r.in_progress {
        return Some(QA_PENDING.into());
    }
    r.checks
        .iter()
        .any(|o| o.required && (r.head != head || o.state != State::Passed))
        .then(|| "QA required on this head: configure the project to run it".into())
}

/// Recheck saved results for the exact head preflight will pass to --match-head-commit.
#[cfg(test)]
pub fn merge_check(
    folder: Option<&Path>,
    url: &str,
    state: &Path,
    head: &str,
) -> Result<(), String> {
    merge_local(folder, url, state, head, None)
}

pub fn merge_local(
    folder: Option<&Path>,
    url: &str,
    state: &Path,
    head: &str,
    local: Option<&serde_json::Value>,
) -> Result<(), String> {
    let cfg = folder.map(|dir| with_local(config(dir), local));
    let kept = path(state, url).and_then(|p| read(&p));
    let wait = match cfg.as_ref() {
        Some(cfg) => gate(Some(cfg), kept.as_ref(), head),
        None => without_project(kept.as_ref(), head),
    };
    match wait {
        Some(why) => Err(format!("Not merged: {why}")),
        None => Ok(()),
    }
}

/// Where `url`'s results are kept, beside its findings: `<state>/qa/<repo>-<n>.json`.
pub fn path(state: &Path, url: &str) -> Option<PathBuf> {
    let p = legacy_path(state, url)?;
    Some(state.join("qa").join(p.file_name()?))
}

pub fn read(p: &Path) -> Option<Results> {
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}

fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    crate::git::run_first("git", args, folder)
}

/// Ask origin directly. A clone's origin/HEAD can outlive a change of default branch.
fn advertised_branch(refs: &str) -> Result<&str, String> {
    refs.lines()
        .find_map(|line| {
            line.strip_prefix("ref: refs/heads/")?
                .strip_suffix("\tHEAD")
        })
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "Cannot determine origin's default branch from its advertised HEAD".into())
}

/// Pin the freshly fetched default tip. Background strip reads must leave the PR's FETCH_HEAD alone.
pub fn fetch_base(folder: &Path) -> Result<String, String> {
    let refs = git(folder, &["ls-remote", "--symref", "origin", "HEAD"])?;
    let short = advertised_branch(&refs)?;
    let base = format!("refs/remotes/origin/{short}");
    let refspec = format!("+refs/heads/{short}:refs/remotes/origin/{short}");
    git(
        folder,
        &[
            "fetch",
            "--quiet",
            "--no-write-fetch-head",
            "origin",
            &refspec,
        ],
    )?;
    git(folder, &["rev-parse", &base])
}

// A local check can take the place of an optional check. A required project
// check is always run unchanged and verified by its original fingerprint.
pub fn with_local(project: ConfigRead, local: Option<&serde_json::Value>) -> ConfigRead {
    let Some(local) = local else { return project };
    let mut cfg = project?.unwrap_or_default();
    for check in parse(&local.to_string())?.checks {
        if let Some(slot) = cfg
            .checks
            .iter_mut()
            .find(|c| c.name.eq_ignore_ascii_case(&check.name))
        {
            if slot.required {
                return Err(format!(
                    "{} is required by the repository. Rename the local check.",
                    slot.name
                ));
            }
            *slot = check;
        } else {
            cfg.checks.push(check);
        }
    }
    Ok(Some(cfg))
}

#[test]
fn local_checks_apply_to_runs_and_gates_without_overwriting_required_checks() {
    let local = serde_json::json!({"checks":[{"name":"lint","run":"true","required":true}]});
    let cfg = with_local(Ok(None), Some(&local));
    assert!(gate(Some(&cfg), None, "head").unwrap().contains("lint"));
    assert!(with_local(cfg, Some(&local)).is_err());
    assert!(with_local(Err("unreadable".into()), Some(&local)).is_err());
    assert!(with_local(Ok(None), Some(&serde_json::json!({"checks":[]}))).is_err());
}

pub fn config(folder: &Path) -> ConfigRead {
    config_at(folder, &fetch_base(folder)?)
}

pub fn config_at(folder: &Path, base: &str) -> ConfigRead {
    // Only a successful, empty listing means no QA. A missing ref or clone is an error.
    if git(folder, &["ls-tree", "--full-tree", base, "--", CONFIG])?.is_empty() {
        return Ok(None);
    }
    parse(&git(folder, &["show", &format!("{base}:{CONFIG}")])?).map(Some)
}

/// Runs `url`'s QA on `head` in a disposable checkout of the project's clone at `folder`: its
/// default branch and the pull request's head fetched, the config read from that branch, each
/// check run with `path` as its PATH and its own scratch home; its logs and evidence go under
/// `state/qa/`. Refused when the head moved since it was shown. The results are written and
/// returned.
#[cfg(test)]
pub fn run(
    folder: &Path,
    url: &str,
    head: &str,
    state: &Path,
    path: &str,
) -> Result<Results, String> {
    run_local(folder, url, head, state, path, None)
}

pub fn run_local(
    folder: &Path,
    url: &str,
    head: &str,
    state: &Path,
    path: &str,
    local: Option<&serde_json::Value>,
) -> Result<Results, String> {
    let (_, n) = crate::pr::github(url).ok_or("QA runs on GitHub pull requests only")?;
    let kept = self::path(state, url).ok_or("QA runs on GitHub pull requests only")?;
    let base_sha = fetch_base(folder)?;
    git(
        folder,
        &["fetch", "--quiet", "origin", &format!("refs/pull/{n}/head")],
    )?;
    if git(folder, &["rev-parse", "FETCH_HEAD"])? != head {
        return Err("Commits were pushed since: Refresh, then run QA again".into());
    }
    let cfg = with_local(config_at(folder, &base_sha), local)?.ok_or_else(|| {
        format!(
            "No QA configured: add {CONFIG} on its default branch (.blockodile/processes/qa.md)"
        )
    })?;
    let runs = kept.with_extension("").join(head);
    fs::create_dir_all(&runs).map_err(|e| e.to_string())?;
    let out = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(runs)
        .map_err(|e| e.to_string())?
        .keep();
    let mut r = Results {
        url: url.into(),
        head: head.into(),
        base: base_sha,
        at: now(),
        in_progress: true,
        checks: Vec::new(),
    };
    save(&kept, &r)?;

    for spec in &cfg.checks {
        let scratch = tempfile::Builder::new()
            .prefix("blockodile-qa-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let src = scratch.path().join("src");
        let src_s = src.to_string_lossy();
        git(
            folder,
            &["worktree", "add", "--quiet", "--detach", &src_s, head],
        )?;
        r.checks.push(check(spec, &src, scratch.path(), &out, path));
        git(folder, &["worktree", "remove", "--force", &src_s])?;
    }
    r.in_progress = false;
    r.at = now();
    save(&kept, &r)?;
    Ok(r)
}

// Merge may read concurrently. Never expose a truncated file as absent QA.
fn save(kept: &Path, results: &Results) -> Result<(), String> {
    let file =
        tempfile::NamedTempFile::new_in(kept.parent().unwrap()).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(file.as_file(), results).map_err(|e| e.to_string())?;
    file.persist(kept)
        .map_err(|e| format!("{}: {e}", kept.display()))?;
    Ok(())
}

/// One check, in `src`, its output in `out/logs/<name>.log`.
fn check(s: &Spec, src: &Path, scratch: &Path, out: &Path, path: &str) -> Outcome {
    let logs = out.join("logs");
    let log = logs.join(format!("{}.log", s.name));
    let evidence = out.join("evidence").join(&s.name);
    let mut o = Outcome {
        fingerprint: s.fingerprint(),
        name: s.name.clone(),
        required: s.required,
        state: State::Unavailable,
        why: String::new(),
        log: log.to_string_lossy().into(),
        evidence: evidence.to_string_lossy().into(),
        seconds: 0,
    };
    let (home, tmp) = (scratch.join("home"), scratch.join("tmp"));
    let files = ([&logs, &evidence, &home, &tmp]
        .iter()
        .try_for_each(fs::create_dir_all))
    .and_then(|_| fs::File::create(&log))
    .and_then(|f| f.try_clone().map(|e| (f, e)));
    let Ok((stdout, stderr)) = files else {
        o.why = format!("Its log couldn't be written in {}", out.display());
        return o;
    };
    let lacks: Vec<&str> = (s.needs.iter())
        .filter(|t| on_path(t, path).is_none())
        .map(String::as_str)
        .collect();
    if !lacks.is_empty() {
        o.why = format!("Needs {}, not on PATH", lacks.join(", "));
        return o;
    }
    let started = Instant::now();
    // A check runs the head's own code: only these environment variables reach it.
    let kept = ["HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TERM"]
        .into_iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (k, v)));
    let child = Command::new("sh")
        .args(["-c", &s.run])
        .process_group(0)
        .current_dir(src)
        .env_clear()
        .envs(kept)
        .env("PATH", path)
        // Isolated: Blockodile's state and system paths, and temp files, in the scratch folder.
        .env("BLOCKODILE_HOME", &home)
        .env("BLOCKODILE_ROOT", scratch.join("root"))
        .env("TMPDIR", &tmp)
        .env("BLOCKODILE_QA", "1")
        .env("BLOCKODILE_QA_EVIDENCE", &evidence)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            o.why = format!("sh: {e}");
            return o;
        }
    };
    let limit = Duration::from_secs(s.timeout_minutes * 60);
    let status = wait_for_check(&mut child, started, limit);
    o.seconds = started.elapsed().as_secs();
    (o.state, o.why) = match status {
        Err(why) => (State::Failed, why),
        Ok(Some(0)) => (State::Passed, "Exit 0".into()),
        Ok(Some(c)) if UNAVAILABLE.contains(&c) => {
            (State::Unavailable, format!("Exit {c}: can't run here"))
        }
        Ok(Some(c)) => (State::Failed, format!("Exit {c}")),
        Ok(None) => (State::Failed, "Killed by a signal".into()),
    };
    o
}

fn wait_for_check(
    child: &mut std::process::Child,
    started: Instant,
    limit: Duration,
) -> Result<Option<i32>, String> {
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.code()),
            Ok(None) if started.elapsed() >= limit => {
                break Err(format!("Stopped at its {}-second limit", limit.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => break Err(format!("Could not wait for check: {e}")),
        }
    };
    // SAFETY: process_group(0) made this child the leader of its own group.
    if unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) } != 0 {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
pub fn now() -> i64 {
    // SAFETY: time(NULL) only returns the time.
    unsafe { libc::time(std::ptr::null_mut()) }
}
pub fn on_path(name: &str, path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path).map(|d| d.join(name)).find(|p| {
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}
pub fn legacy_path(state: &Path, url: &str) -> Option<PathBuf> {
    let (repo, n) = crate::pr::github(url)?;
    let id: String = (repo.chars())
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    Some(state.join("findings").join(format!("{id}-{n}.json")))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, run: &str, required: bool) -> Spec {
        Spec {
            name: name.into(),
            run: run.into(),
            required,
            timeout_minutes: 1,
            ..Default::default()
        }
    }

    #[test]
    fn removing_the_project_cannot_bypass_known_required_qa() {
        let mut r = Results {
            head: "old".into(),
            checks: vec![outcome(&spec("unit", "z", true), State::Passed)],
            ..Default::default()
        };
        assert_eq!(without_project(Some(&r), "old"), None);
        assert!(without_project(Some(&r), "synced").is_some());
        r.checks[0].state = State::Failed;
        assert!(without_project(Some(&r), "old").is_some());
        r.checks[0].required = false;
        assert_eq!(without_project(Some(&r), "synced"), None);
    }

    #[test]
    fn unreadable_default_branch_does_not_disable_required_qa() {
        let missing = Path::new("missing-project-for-qa-test");
        let url = "https://github.com/acme/app/pull/7";
        assert!(merge_check(Some(missing), url, missing, "head").is_err());
    }

    #[test]
    fn config_is_checked() {
        let ok = parse(
            r#"{"checks":[{"name":"e2e","run":"pnpm e2e","required":true,"needs":["pnpm"]}]}"#,
        )
        .unwrap();
        assert_eq!(ok.checks[0].timeout_minutes, 20);
        assert!(ok.checks[0].required);
        // Existing saved QA results must still match after a digest library update.
        assert_eq!(
            ok.checks[0].fingerprint(),
            "46bca4c49d2ca65081c5ab9b6b09f4c8de3276028b31197485b74253df62eed7"
        );
        for bad in [
            r#"{"checks":[]}"#,
            r#"{"checks":[{"name":".","run":"x"}]}"#,
            r#"{"checks":[{"name":"..","run":"x"}]}"#,
            r#"{"checks":[{"name":"A","run":"x"},{"name":"a","run":"y"}]}"#,
            r#"{"checks":[{"name":"a b","run":"x"}]}"#,
            r#"{"checks":[{"name":"a","run":"x"},{"name":"a","run":"y"}]}"#,
            r#"{"checks":[{"name":"a","run":" "}]}"#,
            r#"{"checks":[{"name":"a","run":"x","timeoutMinutes":0}]}"#,
            r#"{"checks":[{"name":"a","run":"x","auto":true}]}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    fn outcome(spec: &Spec, state: State) -> Outcome {
        Outcome {
            fingerprint: spec.fingerprint(),
            name: spec.name.clone(),
            required: true,
            state,
            why: String::new(),
            log: String::new(),
            evidence: String::new(),
            seconds: 0,
        }
    }

    #[test]
    fn results_are_of_their_head_and_merge_waits_for_required_ones() {
        let cfg = Config {
            checks: vec![
                spec("e2e", "x", true),
                spec("screens", "y", false),
                spec("unit", "z", true),
            ],
        };
        let r = Results {
            head: "h1".into(),
            checks: vec![
                outcome(&cfg.checks[0], State::Passed),
                outcome(&cfg.checks[1], State::Unavailable),
                outcome(&cfg.checks[2], State::Failed),
            ],
            ..Default::default()
        };
        let states = |head| {
            shown(&cfg, Some(&r), head)
                .iter()
                .map(|(_, s, _)| *s)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            states("h1"),
            [State::Passed, State::Unavailable, State::Failed]
        );
        // A push, a base sync too, is another head: every result is stale.
        assert_eq!(states("h2"), [State::Stale; 3]);
        let some = Some(Ok(Some(cfg.clone())));
        // Failing: merge waits for unit; the optional unavailable check doesn't hold it.
        assert_eq!(
            gate(some.as_ref(), Some(&r), "h1").unwrap(),
            "QA required on this head: unit failed"
        );
        assert_eq!(
            gate(some.as_ref(), Some(&r), "h2").unwrap(),
            "QA required on this head: e2e stale, unit stale"
        );
        assert_eq!(
            gate(some.as_ref(), None, "h1").unwrap(),
            "QA required on this head: e2e not run, unit not run"
        );
        // Successful.
        let mut ok = r.clone();
        ok.checks[2].state = State::Passed;
        assert_eq!(gate(some.as_ref(), Some(&ok), "h1"), None);
        // An unavailable required check is never a pass.
        ok.checks[0].state = State::Unavailable;
        assert!(
            gate(some.as_ref(), Some(&ok), "h1")
                .unwrap()
                .contains("e2e unavailable")
        );
        // No QA configured: nothing to wait for; not read or invalid: wait, and say why.
        assert_eq!(gate(Some(&Ok(None)), None, "h1"), None);
        assert!(gate(None, None, "h1").is_some());
        assert!(
            gate(Some(&Err("bad".into())), None, "h1")
                .unwrap()
                .contains("bad")
        );
    }

    #[test]
    fn timeout_stops_the_shell_and_its_child() {
        assert!(
            check_background_cleanup("sleep 30 & echo $! > pid; wait", Duration::ZERO).is_err()
        );
    }

    #[test]
    fn normal_exit_stops_background_processes_and_preserves_status() {
        assert_eq!(
            check_background_cleanup("sleep 30 & echo $! > pid; exit 0", Duration::from_secs(5)),
            Ok(Some(0))
        );
    }

    fn check_background_cleanup(command: &str, limit: Duration) -> Result<Option<i32>, String> {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new("sh")
            .current_dir(dir.path())
            .args(["-c", command])
            .process_group(0)
            .spawn()
            .unwrap();
        let start = Instant::now();
        let pid = loop {
            if let Some(pid) = fs::read_to_string(dir.path().join("pid"))
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
            {
                break pid;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        };
        let result = wait_for_check(&mut child, start, limit);
        let stopped = Instant::now();
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(stopped.elapsed() < Duration::from_secs(3), "child survived");
            std::thread::sleep(Duration::from_millis(10));
        }
        result
    }

    fn sh(dir: &Path, cmd: &str) {
        let ok = Command::new("sh")
            .args(["-c", cmd])
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{cmd}: {}",
            String::from_utf8_lossy(&ok.stderr)
        );
    }

    #[test]
    fn strip_and_merge_follow_the_changed_remote_default_even_when_main_still_exists() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        sh(
            root,
            "git init -q -b main && git -c user.name=t -c user.email=t@t commit -qm initial --allow-empty && git clone -q . strip && git clone -q . merge",
        );
        // Both clones still point origin/HEAD at main, which remains fetchable.
        sh(root, "git checkout -qb develop");
        let text = r#"{"checks":[{"name":"new","run":"true","required":true}]}"#;
        fs::create_dir(root.join(".blockodile")).unwrap();
        fs::write(root.join(CONFIG), text).unwrap();
        sh(
            root,
            "git add .blockodile/qa.json && git -c user.name=t -c user.email=t@t commit -qm config",
        );
        assert_eq!(
            config(&root.join("strip")).unwrap(),
            Some(parse(text).unwrap())
        );
        let url = "https://github.com/acme/app/pull/7";
        let err = merge_check(Some(&root.join("merge")), url, root, "unchanged").unwrap_err();
        assert!(err.contains("new not run"), "{err}");
        sh(root, "git checkout -q --detach");
        assert!(
            config(&root.join("strip"))
                .unwrap_err()
                .contains("advertised HEAD")
        );
    }

    #[test]
    fn rerun_blocks_changes_and_board_until_results_are_replaced() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let clone = root.join("clone");
        let url = "https://github.com/acme/app/pull/7";
        let path = std::env::var("PATH").unwrap();
        // Keep the second check open while preflight reads the rerun after the first failed.
        fs::create_dir(root.join(".blockodile")).unwrap();
        let checks = serde_json::json!({"checks":[
            {"name":"required","required":true,"run":format!("test ! -f '{}/hold'",root.display())},
            {"name":"later","run":format!("cd '{}' && if test -f hold; then touch waiting; i=0; while test -f hold && test $i -lt 100; do sleep 0.1; i=$((i+1)); done; fi",root.display())}
        ]});
        fs::write(root.join(CONFIG), checks.to_string()).unwrap();
        sh(
            root,
            "git init -q -b main && git add .blockodile/qa.json && git -c user.name=t -c user.email=t@t commit -qm config && git update-ref refs/pull/7/head HEAD && git clone -q . clone",
        );
        let head = git(&clone, &["rev-parse", "HEAD"]).unwrap();
        let execute = || run(&clone, url, &head, root, &path).unwrap();
        execute();
        merge_check(Some(&clone), url, root, &head).unwrap();
        let hold = root.join("hold");
        fs::write(&hold, "").unwrap();
        std::thread::scope(|scope| {
            let rerun = scope.spawn(execute);
            let start = Instant::now();
            while !root.join("waiting").exists() {
                assert!(!rerun.is_finished() && start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(20));
            }
            let pending = read(&self::path(root, url).unwrap()).unwrap();
            assert!(pending.in_progress);
            assert_eq!(
                gate(Some(&config(&clone)), Some(&pending), &head).as_deref(),
                Some(QA_PENDING)
            );
            for folder in [Some(clone.as_path()), None] {
                assert!(
                    merge_check(folder, url, root, &head)
                        .unwrap_err()
                        .contains(QA_PENDING)
                );
            }
            fs::remove_file(hold).unwrap();
            assert!(!rerun.join().unwrap().in_progress);
        });
        assert!(
            merge_check(Some(&clone), url, root, &head)
                .unwrap_err()
                .contains("required failed")
        );
    }

    /// A disposable project with a fake GitHub (a bare remote with a pull request's ref): QA runs
    /// the default branch's checks on the PR's head, isolated, and keeps each check's log.
    #[test]
    fn a_run_checks_the_heads_code_with_the_default_branchs_config() {
        let fixture = tempfile::Builder::new()
            .prefix("blockodile-qa-test-")
            .tempdir()
            .unwrap();
        let root = fixture.path();
        let (clone, state) = (root.join("clone"), root.join("state"));
        fs::create_dir_all(&clone).unwrap();
        sh(root, "git init -q --bare -b main remote.git");
        let config = r#"{"checks":[
            {"name":"pass","run":"test -f feature && echo $BLOCKODILE_HOME > \"$BLOCKODILE_QA_EVIDENCE/home\"","required":true},
            {"name":"unit","run":"touch dirty \"$TMPDIR/dirty\" \"$BLOCKODILE_HOME/dirty\" && rm feature"},
            {"name":"unit.log","run":"test -f feature && test ! -e dirty && test ! -e \"$TMPDIR/dirty\" && test ! -e \"$BLOCKODILE_HOME/dirty\""},
            {"name":"fail","run":"exit 3"},
            {"name":"skip","run":"exit 77"},
            {"name":"tool","run":"true","needs":["no-such-tool-qa"]}]}"#;
        fs::create_dir_all(clone.join(".blockodile")).unwrap();
        fs::write(clone.join(".blockodile/qa.json"), config).unwrap();
        sh(
            &clone,
            "git init -q -b main && git -c user.name=t -c user.email=t@t commit -qam x --allow-empty && git add -A && git -c user.name=t -c user.email=t@t commit -qm config",
        );
        sh(
            &clone,
            "git remote add origin ../remote.git && git push -q origin main && git fetch -q origin && git remote set-head origin main",
        );
        // The PR's head: adds `feature` and tries to turn every check off; its own qa.json is ignored.
        sh(
            &clone,
            "git checkout -qb pr && touch feature && echo '{\"checks\":[{\"name\":\"pass\",\"run\":\"true\"}]}' > .blockodile/qa.json && git add -A && git -c user.name=t -c user.email=t@t commit -qm pr && git push -q origin HEAD:refs/pull/7/head && git checkout -q main",
        );
        let head = git(&clone, &["rev-parse", "pr"]).unwrap();
        let url = "https://github.com/acme/app/pull/7";
        let path = std::env::var("PATH").unwrap();

        let listing = || git(&clone, &["worktree", "list", "--porcelain"]).unwrap();
        let before = listing();
        let r = run(&clone, url, &head, &state, &path).unwrap();
        let by = |n: &str| r.checks.iter().find(|o| o.name == n).unwrap().clone();
        assert_eq!(r.checks.len(), 6);
        assert_eq!(by("unit").state, State::Passed);
        assert_eq!(by("unit.log").state, State::Passed);
        assert!(Path::new(&by("unit").log).is_file());
        assert!(Path::new(&by("unit.log").evidence).is_dir());
        assert_eq!(by("pass").state, State::Passed);
        assert_eq!(by("fail").state, State::Failed);
        assert_eq!(by("skip").state, State::Unavailable);
        assert_eq!(by("tool").state, State::Unavailable);
        assert!(by("tool").why.contains("no-such-tool-qa"));
        // Its home was the scratch one, not yours, and the evidence stays after the checkout went.
        let home = fs::read_to_string(Path::new(&by("pass").evidence).join("home")).unwrap();
        let scratch = Path::new(home.trim()).parent().unwrap();
        assert!(
            scratch
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("blockodile-qa-")
        );
        assert!(Path::new(&by("fail").log).is_file());
        assert_eq!(read(&self::path(&state, url).unwrap()), Some(r.clone()));
        assert!(!scratch.join("src").exists());
        assert!(!scratch.exists());
        assert_eq!(listing(), before);

        let rerun = run(&clone, url, &head, &state, &path).unwrap();
        for (old, new) in r.checks.iter().zip(&rerun.checks) {
            assert!(Path::new(&new.log).is_file());
            assert!(Path::new(&new.evidence).is_dir());
            assert_ne!(old.log, new.log);
            assert_ne!(old.evidence, new.evidence);
        }
        assert_eq!(listing(), before);
        merge_check(Some(&clone), url, &state, &head).unwrap();

        // A local required check must pass on this head alongside the project checks.
        let mut local = serde_json::json!({"checks":[
            {"name":"personal","run":"test -f feature","required":true}
        ]});
        let local_gate =
            |cfg: &serde_json::Value| merge_local(Some(&clone), url, &state, &head, Some(cfg));
        assert!(local_gate(&local).unwrap_err().contains("personal"));
        let combined = run_local(&clone, url, &head, &state, &path, Some(&local)).unwrap();
        assert_eq!(combined.checks.len(), 7);
        local_gate(&local).unwrap();
        local["checks"][0]["run"] = "exit 1".into();
        assert!(local_gate(&local).unwrap_err().contains("stale"));
        run_local(&clone, url, &head, &state, &path, Some(&local)).unwrap();
        assert!(local_gate(&local).unwrap_err().contains("failed"));
        merge_check(Some(&clone), url, &state, &head).unwrap();

        // Publish via the remote path so the clone's origin/main stays behind.
        fs::write(
            clone.join(CONFIG),
            config.replace("test -f feature", "false"),
        )
        .unwrap();
        sh(
            &clone,
            "git -c user.name=t -c user.email=t@t commit -qam change && git push -q ../remote.git main",
        );
        let err = merge_check(Some(&clone), url, &state, &head).unwrap_err();
        assert!(err.contains("pass stale"), "{err}");
        let updated = self::config(&clone).unwrap().unwrap();
        assert_eq!(shown(&updated, Some(&rerun), &head)[0].1, State::Stale);
        // A head pushed since the one shown: refused, nothing run.
        let err = run(&clone, url, "0000000", &state, &path).unwrap_err();
        assert!(err.contains("pushed since"), "{err}");
    }
}

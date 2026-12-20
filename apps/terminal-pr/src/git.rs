use std::{path::Path, process::Command};
pub fn merge_flag(repo: &serde_json::Value) -> Option<&'static str> {
    [
        ("mergeCommitAllowed", "--merge"),
        ("squashMergeAllowed", "--squash"),
        ("rebaseMergeAllowed", "--rebase"),
    ]
    .into_iter()
    .find(|(k, _)| repo[k] == true)
    .map(|(_, f)| f)
}

/// Runs `program` (argv, never a shell string) in `dir`: its output, else its last error line.
pub fn run(program: &str, args: &[&str], dir: &Path) -> Result<String, String> {
    run_by(program, args, dir, last_line)
}

/// As `run`, with its first error line: what `gh pr diff` says first is why (a diff GitHub
/// refuses), the rest how to fetch it some other way.
pub fn run_first(program: &str, args: &[&str], dir: &Path) -> Result<String, String> {
    run_by(program, args, dir, first_line)
}

fn run_by(
    program: &str,
    args: &[&str],
    dir: &Path,
    line: fn(&str) -> Option<String>,
) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    // The end only: `git status --porcelain` starts with a meaningful space.
    let stdout = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
    if out.status.success() {
        return Ok(stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let why =
        (line(&err).or_else(|| line(&stdout))).unwrap_or_else(|| format!("exit {}", out.status));
    Err(format!("{program} {}: {why}", args.first().unwrap_or(&"")))
}
pub fn last_line(s: &str) -> Option<String> {
    s.lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(String::from)
}

pub fn first_line(s: &str) -> Option<String> {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(String::from)
}
/// The owner/repo of a remote's URL: git@host:owner/repo.git, ssh://git@host/owner/repo.git or
/// https://host/owner/repo.
pub fn repo_of_remote(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?.1,
        None => url.split_once(':')?.1,
    };
    let mut parts = path.rsplit('/');
    let (repo, owner) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !repo.is_empty()).then(|| format!("{owner}/{repo}"))
}

/// A remote's host, in lower case.
fn host_of(url: &str) -> String {
    let url = url.trim();
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    // user:token@host:port, or scp's git@host:owner: the host is after the last @ before the path.
    let at = rest.split('/').next().unwrap_or_default();
    let host = at.rsplit('@').next().unwrap_or_default();
    host.split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// What gh is pinned to for a remote (`GH_REPO`, a project page's box): owner/repo on github.com, an
/// ssh alias of it (github.com-work) too, else host/owner/repo, so an Enterprise project never reaches
/// github.com's repository of the same name.
pub fn gh_repo(url: &str) -> Option<String> {
    let repo = repo_of_remote(url)?;
    Some(match host_of(url) {
        h if h == "github.com" || h.starts_with("github.com-") => repo,
        h => format!("{h}/{repo}"),
    })
}

/// `gh_repo` of the folder's origin, read now: the board's read keeps no host.
pub fn origin_gh_repo(dir: &Path) -> Result<String, String> {
    let url = run("git", &["remote", "get-url", "origin"], dir)?;
    gh_repo(&url).ok_or_else(|| format!("origin ({}) names no repository", url.trim()))
}

//! The title bar's session status (#77; ThinkRail's, the owner's 2026-11-02): the selected
//! session's branch, how it stands against its upstream, and its pull request, each one click
//! from its next step (push, pull, publish, fetch, open or create the PR). git and gh run off the
//! UI thread (`branch_view.rs`).

use std::path::Path;
use std::time::Instant;

use crate::board::{self, run};

/// What the title bar shows of the session's folder `dir`: git as last read, and its PR as gh
/// last told for its branch (none until asked; never for a default or detached branch).
pub struct Shown {
    pub dir: String,
    pub git: Result<Git, String>,
    pub pr: Option<(String, Pr)>,
    pub git_at: Instant,
    pub pr_at: Option<Instant>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Git {
    /// None: detached.
    pub branch: Option<String>,
    pub remote: Remote,
    /// The repository's default branch: no PR from it.
    pub default: bool,
}

#[derive(Debug, Default, PartialEq)]
pub enum Remote {
    /// No upstream: never pushed.
    #[default]
    None,
    /// Its upstream is set but gone (a merged PR's branch, deleted).
    Gone,
    /// Commits ahead of and behind its upstream, as last fetched.
    Ab(u32, u32),
}

#[derive(Debug, PartialEq)]
pub enum Pr {
    /// The branch has none.
    None,
    /// gh couldn't tell (not installed, signed out, not a GitHub repository): why.
    Unknown(String),
    Found(Found),
}

#[derive(Debug, PartialEq)]
pub struct Found {
    pub number: u64,
    pub url: String,
    /// open, draft, merged or closed.
    pub state: String,
    pub checks: Checks,
}

impl Found {
    /// Open or draft: its checks still matter.
    pub fn open(&self) -> bool {
        self.state == "open" || self.state == "draft"
    }
}

#[derive(Debug, PartialEq)]
pub enum Checks {
    None,
    Pending,
    Passed,
    Failed(usize),
}

/// A click's next step.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// `git push -u origin HEAD`.
    Publish,
    Push,
    /// `git pull --ff-only`.
    Pull,
    Fetch,
    /// The board's Open PR: its branch pushed and `gh pr create --fill`.
    CreatePr,
    /// An https link (`board::pr_url`).
    OpenPr(String),
}

impl Step {
    /// Changes the branch, its files or GitHub: ⌘K asks ↵ twice.
    pub fn risky(&self) -> bool {
        !matches!(self, Step::Fetch | Step::OpenPr(_))
    }

    /// Its ⌘K row's name.
    pub fn name(&self) -> &'static str {
        match self {
            Step::Publish => "Publish branch",
            Step::Push => "Push branch",
            Step::Pull => "Pull branch",
            Step::Fetch => "Fetch branch",
            Step::CreatePr => "Create PR",
            Step::OpenPr(_) => "Open PR",
        }
    }

    /// While it runs, in place of its chip.
    pub fn doing(&self) -> &'static str {
        match self {
            Step::Publish => "Publishing…",
            Step::Push => "Pushing…",
            Step::Pull => "Pulling…",
            Step::Fetch => "Fetching…",
            Step::CreatePr | Step::OpenPr(_) => "Opening the PR…",
        }
    }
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

/// Whether a remote is on GitHub: its host says github, so an ssh alias (github.com-work) counts.
// shortcut: any host with github in its name counts, an Enterprise one too; the button's `gh repo view`
// then fails on github.com and writes nothing. Compare with gh's hosts once someone has such a remote.
pub fn on_github(url: &str) -> bool {
    host_of(url).contains("github")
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

/// GitHub's own spelling of `repo` (`gh repo view`): letter case and a rename, which a clone's
/// remote needn't have and the provider's `key` compares exactly.
pub fn github_name(repo: &str, dir: &Path) -> Result<String, String> {
    let args = [
        "repo",
        "view",
        repo,
        "--json",
        "nameWithOwner",
        "-q",
        ".nameWithOwner",
    ];
    match run("gh", &args, dir) {
        Ok(name) if name.trim().contains('/') => Ok(name.trim().to_string()),
        Ok(_) => Err(format!("gh gave no name for {repo}")),
        Err(e) => Err(format!("Couldn't read {repo} on GitHub: {e}")),
    }
}

/// The repository a folder's origin remote names, and whether that remote is on GitHub; or why it
/// couldn't be told, in git's own words (not a repository, no origin, a folder that can't be read).
pub fn read_repo(dir: &Path) -> Result<(String, bool), String> {
    let url = run("git", &["remote", "get-url", "origin"], dir)?;
    let repo = repo_of_remote(&url).ok_or_else(|| format!("origin ({url}) names no repository"))?;
    Ok((repo, on_github(&url)))
}

/// The branch `dir` has checked out and how it stands against its upstream, without taking git's
/// index lock (an agent may be committing there).
pub fn read_git(dir: &Path) -> Result<Git, String> {
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain=v2",
        "--branch",
        "--untracked-files=no",
    ];
    let mut git = parse_status(&run("git", &args, dir)?);
    if let Some(b) = &git.branch {
        // origin/HEAD is set by a clone; a repository without it counts main and master.
        let head = run(
            "git",
            &[
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD",
            ],
            dir,
        );
        git.default = match head.ok().as_deref().and_then(|h| h.strip_prefix("origin/")) {
            Some(d) => b == d,
            None => b == "main" || b == "master",
        };
    }
    Ok(git)
}

/// `git status --porcelain=v2 --branch`'s header lines.
pub fn parse_status(out: &str) -> Git {
    let mut git = Git::default();
    let mut own = false;
    for line in out.lines() {
        if let Some(head) = line.strip_prefix("# branch.head ") {
            git.branch = (head != "(detached)").then(|| head.to_string());
        } else if let Some(up) = line.strip_prefix("# branch.upstream ") {
            // Only its own name on a remote counts: a branch made from origin/main (`make
            // worktree`) tracks main until its first `push -u`, and a bare `git push` would aim there.
            let name = up.split_once('/').map(|(_, b)| b);
            own = name.is_some() && name == git.branch.as_deref();
            if own {
                git.remote = Remote::Gone;
            }
        } else if let Some(ab) = line.strip_prefix("# branch.ab ")
            && own
        {
            let n = |s: Option<&str>, sign| s.and_then(|s| s.strip_prefix(sign)?.parse().ok());
            let mut it = ab.split(' ');
            if let (Some(a), Some(b)) = (n(it.next(), '+'), n(it.next(), '-')) {
                git.remote = Remote::Ab(a, b);
            }
        }
    }
    git
}

/// The PR gh finds for the branch `dir` has checked out (merged and closed ones too).
pub fn read_pr(dir: &Path) -> Pr {
    let fields = "number,url,state,isDraft,statusCheckRollup";
    match run("gh", &["pr", "view", "--json", fields], dir) {
        Ok(out) => parse_pr(&out),
        Err(e) if e.contains("no pull requests found") => Pr::None,
        Err(e) => Pr::Unknown(e),
    }
}

pub fn parse_pr(json: &str) -> Pr {
    let v: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => return Pr::Unknown(format!("gh pr view: {e}")),
    };
    let url = v["url"].as_str().and_then(board::pr_url);
    let (Some(number), Some(url)) = (v["number"].as_u64(), url) else {
        return Pr::Unknown("gh pr view gave no number or https link".into());
    };
    let state = match v["state"].as_str().unwrap_or_default() {
        "OPEN" if v["isDraft"] == true => "draft".to_string(),
        s => s.to_lowercase(),
    };
    let checks = checks(
        v["statusCheckRollup"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default(),
    );
    Pr::Found(Found {
        number,
        url: url.into(),
        state,
        checks,
    })
}

/// gh's `statusCheckRollup`: check runs (`status`, `conclusion`) and commit statuses (`state`).
fn checks(all: &[serde_json::Value]) -> Checks {
    let failed = |c: &serde_json::Value| {
        let bad = [
            "FAILURE",
            "TIMED_OUT",
            "CANCELLED",
            "ACTION_REQUIRED",
            "STARTUP_FAILURE",
            "ERROR",
        ];
        [&c["conclusion"], &c["state"]]
            .iter()
            .any(|v| v.as_str().is_some_and(|s| bad.contains(&s)))
    };
    let pending = |c: &serde_json::Value| {
        c["status"].as_str().is_some_and(|s| s != "COMPLETED")
            || c["state"]
                .as_str()
                .is_some_and(|s| s == "PENDING" || s == "EXPECTED")
    };
    match all.iter().filter(|c| failed(c)).count() {
        0 if all.is_empty() => Checks::None,
        0 if all.iter().any(pending) => Checks::Pending,
        0 => Checks::Passed,
        n => Checks::Failed(n),
    }
}

/// The Remote chip's step, or why a click has none.
pub fn remote_step(git: &Git) -> Result<Step, &'static str> {
    if git.branch.is_none() {
        return Err("Detached: no branch to push or pull");
    }
    let step = match git.remote {
        Remote::None => Ok(Step::Publish),
        Remote::Gone => {
            Err("Its upstream branch is gone (merged?): push it from its terminal to make it again")
        }
        Remote::Ab(0, 0) => Ok(Step::Fetch),
        Remote::Ab(_, 0) => Ok(Step::Push),
        Remote::Ab(0, _) => Ok(Step::Pull),
        Remote::Ab(..) => Err("It has diverged from its upstream: merge or rebase in its terminal"),
    };
    match step {
        // Commits reach the default branch through a PR, not one click.
        Ok(Step::Push | Step::Publish) if git.default => {
            Err("It's the default branch: push it from its terminal if you mean to")
        }
        s => s,
    }
}

/// How the branch stands, and the click's step when it has one.
pub fn remote_label(git: &Git) -> String {
    let state = match git.remote {
        Remote::None => "Not pushed".into(),
        Remote::Gone => "Upstream gone".into(),
        Remote::Ab(0, 0) => "In sync".into(),
        Remote::Ab(a, 0) => format!("↑{a}"),
        Remote::Ab(0, b) => format!("↓{b}"),
        Remote::Ab(a, b) => format!("↑{a} ↓{b} diverged"),
    };
    match remote_step(git) {
        Ok(s @ (Step::Publish | Step::Push | Step::Pull)) => {
            format!("{state} · {}", s.name().trim_end_matches(" branch"))
        }
        _ => state,
    }
}

/// The PR chip's step: its PR (its checks when one failed while it's open), or a new one.
pub fn pr_step(pr: &Pr) -> Option<Step> {
    match pr {
        Pr::Found(f) if f.open() && matches!(f.checks, Checks::Failed(_)) => {
            Some(Step::OpenPr(format!("{}/checks", f.url)))
        }
        Pr::Found(f) => Some(Step::OpenPr(f.url.clone())),
        Pr::None => Some(Step::CreatePr),
        Pr::Unknown(_) => None,
    }
}

pub fn pr_label(pr: &Pr) -> String {
    match pr {
        Pr::None => "Create PR".into(),
        Pr::Unknown(_) => "PR ?".into(),
        Pr::Found(f) => {
            let checks = match f.checks {
                Checks::None => String::new(),
                Checks::Pending => " …".into(),
                Checks::Passed => " ✓".into(),
                Checks::Failed(n) => format!(" ✗ {n}"),
            };
            match f.state.as_str() {
                "open" => format!("#{}{checks}", f.number),
                "draft" => format!("#{} draft{checks}", f.number),
                s => format!("#{} {s}", f.number),
            }
        }
    }
}

/// Runs `step` in `dir` (its branch `branch`; a new PR goes onto `base`, none: the repository's
/// default): what to say when it's done; Create PR's is its link.
pub fn run_step(
    dir: &Path,
    step: &Step,
    branch: &str,
    base: Option<&str>,
) -> Result<String, String> {
    match step {
        Step::Publish => run("git", &["push", "-u", "origin", "HEAD"], dir)
            .map(|_| format!("Published {branch} to origin")),
        Step::Push => run("git", &["push"], dir).map(|_| format!("Pushed {branch}")),
        Step::Pull => run("git", &["pull", "--ff-only"], dir).map(|_| format!("Pulled {branch}")),
        Step::Fetch => run("git", &["fetch"], dir).map(|_| format!("Fetched {branch}'s remote")),
        Step::CreatePr => board::open_pr(dir, base),
        Step::OpenPr(url) => Ok(url.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_says_its_repository() {
        for url in [
            "git@github.com:pitis/web.git",
            "git@github.com:pitis/web",
            "ssh://git@github.com/pitis/web.git",
            "https://github.com/pitis/web.git\n",
            "https://github.com/pitis/web/",
        ] {
            assert_eq!(repo_of_remote(url).as_deref(), Some("pitis/web"), "{url}");
        }
        assert_eq!(repo_of_remote("https://github.com/web"), None);
        assert_eq!(repo_of_remote("/srv/git/web.git"), None);
    }

    #[test]
    fn a_remote_says_whether_it_is_on_github() {
        for url in [
            "git@github.com:pitis/web.git",
            "ssh://git@github.com:22/pitis/web.git",
            "https://GitHub.com/pitis/web",
            "git@github.com-work:pitis/web.git",
            "https://x-access-token:abc@github.com/pitis/web",
        ] {
            assert!(on_github(url), "{url}");
        }
        for url in [
            "https://github-ci:tok@gitlab.com/pitis/web",
            "git@gitlab.com:pitis/web.git",
            "https://gitlab.com/github/web",
            "/srv/git/web.git",
        ] {
            assert!(!on_github(url), "{url}");
        }
    }

    #[test]
    fn gh_is_pinned_to_the_remote_s_own_host() {
        for url in [
            "git@github.com:pitis/web.git",
            "ssh://git@github.com:22/pitis/web.git",
            "https://GitHub.com/pitis/web",
            "git@github.com-work:pitis/web.git",
            "https://x-access-token:abc@github.com/pitis/web",
        ] {
            assert_eq!(gh_repo(url).as_deref(), Some("pitis/web"), "{url}");
        }
        assert_eq!(
            gh_repo("git@github.corp.com:pitis/web.git").as_deref(),
            Some("github.corp.com/pitis/web"),
            "an Enterprise project never reaches github.com's pitis/web"
        );
        assert_eq!(
            gh_repo("https://github.corp.com:8443/pitis/web").as_deref(),
            Some("github.corp.com/pitis/web")
        );
        assert_eq!(gh_repo("/srv/git/web.git"), None);
    }

    #[test]
    fn status_headers_read_as_branch_and_remote() {
        let at = |s: &str| parse_status(&format!("# branch.oid abc\n{s}\n1 .M N... a b"));
        let g = at("# branch.head feat/x\n# branch.upstream origin/feat/x\n# branch.ab +2 -0");
        assert_eq!(
            (g.branch.as_deref(), g.remote),
            (Some("feat/x"), Remote::Ab(2, 0))
        );
        assert_eq!(at("# branch.head x").remote, Remote::None, "never pushed");
        assert_eq!(
            at("# branch.head x\n# branch.upstream origin/x").remote,
            Remote::Gone
        );
        assert_eq!(at("# branch.head (detached)").branch, None);
        let made_from_main =
            at("# branch.head feat/x\n# branch.upstream origin/main\n# branch.ab +1 -0");
        assert_eq!(
            made_from_main.remote,
            Remote::None,
            "main's numbers aren't its own"
        );
    }

    #[test]
    fn each_remote_state_has_its_step() {
        let git = |remote| Git {
            branch: Some("x".into()),
            remote,
            default: false,
        };
        assert_eq!(remote_step(&git(Remote::None)), Ok(Step::Publish));
        assert_eq!(remote_step(&git(Remote::Ab(0, 0))), Ok(Step::Fetch));
        assert_eq!(remote_step(&git(Remote::Ab(3, 0))), Ok(Step::Push));
        assert_eq!(remote_step(&git(Remote::Ab(0, 1))), Ok(Step::Pull));
        assert!(
            remote_step(&git(Remote::Ab(1, 1))).is_err(),
            "diverged: no one-click step"
        );
        assert!(
            remote_step(&git(Remote::Gone)).is_err(),
            "pushing would make a merged branch again"
        );
        assert!(remote_step(&Git::default()).is_err(), "detached");
        let main = |remote| Git {
            branch: Some("main".into()),
            remote,
            default: true,
        };
        assert!(
            remote_step(&main(Remote::Ab(1, 0))).is_err(),
            "no one-click push to main"
        );
        assert!(remote_step(&main(Remote::None)).is_err());
        assert_eq!(remote_step(&main(Remote::Ab(0, 2))), Ok(Step::Pull));
        assert_eq!(remote_label(&main(Remote::Ab(1, 0))), "↑1");
        assert_eq!(remote_label(&git(Remote::Ab(1, 0))), "↑1 · Push");
    }

    #[test]
    fn a_pr_reads_with_its_checks() {
        let pr = |state: &str, draft: bool, checks: &str| {
            parse_pr(&format!(
                r#"{{"number":7,"url":"https://github.com/o/r/pull/7","state":"{state}","isDraft":{draft},"statusCheckRollup":[{checks}]}}"#
            ))
        };
        let run = |status: &str, conclusion: &str| {
            format!(
                r#"{{"__typename":"CheckRun","status":"{status}","conclusion":"{conclusion}"}}"#
            )
        };
        let label = |p: &Pr| pr_label(p);
        assert_eq!(label(&pr("OPEN", false, "")), "#7");
        assert_eq!(label(&pr("OPEN", true, "")), "#7 draft");
        let failing = run("COMPLETED", "FAILURE");
        assert_eq!(label(&pr("OPEN", true, &failing)), "#7 draft ✗ 1");
        let merged = pr("MERGED", false, &failing);
        assert_eq!(
            pr_step(&merged),
            Some(Step::OpenPr("https://github.com/o/r/pull/7".into()))
        );
        assert_eq!(label(&pr("MERGED", false, "")), "#7 merged");
        let ok = run("COMPLETED", "SUCCESS");
        assert_eq!(label(&pr("OPEN", false, &ok)), "#7 ✓");
        let waiting = format!("{ok},{}", run("IN_PROGRESS", ""));
        assert_eq!(label(&pr("OPEN", false, &waiting)), "#7 …");
        let red = format!(
            r#"{waiting},{},{{"state":"ERROR"}}"#,
            run("COMPLETED", "FAILURE")
        );
        let failed = pr("OPEN", false, &red);
        assert_eq!(
            label(&failed),
            "#7 ✗ 2",
            "a failure outranks one still running"
        );
        assert_eq!(
            pr_step(&failed),
            Some(Step::OpenPr("https://github.com/o/r/pull/7/checks".into()))
        );
        let file = r#"{"number":7,"url":"file:///Applications/Calculator.app","state":"OPEN"}"#;
        assert!(
            matches!(parse_pr(file), Pr::Unknown(_)),
            "only an https link is opened"
        );
    }

    #[test]
    fn publish_then_push_against_a_real_remote() {
        let tmp = std::env::temp_dir().join(format!("branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (origin, work) = (tmp.join("origin.git"), tmp.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        let git = |dir: &Path, args: &[&str]| run("git", args, dir).unwrap();
        git(
            &tmp,
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                origin.to_str().unwrap(),
            ],
        );
        git(&work, &["init", "-q", "-b", "feat/x"]);
        git(
            &work,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        let commit = |m: &str| {
            let id = [
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t.co",
                "-c",
                "commit.gpgsign=false",
            ];
            git(
                &work,
                &[&id[..], &["commit", "-q", "--allow-empty", "-m", m]].concat(),
            );
        };
        commit("one");
        let read = || read_git(&work).unwrap();
        assert_eq!(read().remote, Remote::None);
        assert!(!read().default, "feat/x isn't main");
        run_step(&work, &remote_step(&read()).unwrap(), "feat/x", None).unwrap();
        assert_eq!(read().remote, Remote::Ab(0, 0), "published");
        commit("two");
        assert_eq!(remote_step(&read()), Ok(Step::Push));
        run_step(&work, &Step::Push, "feat/x", None).unwrap();
        assert_eq!(read().remote, Remote::Ab(0, 0), "pushed");
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}

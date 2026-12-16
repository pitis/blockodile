//! The two programs the window drives, always with argv, never through a shell string: `autopilot.sh` and `herdr`.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::herdr;
use crate::model::{self, Snapshot};

pub struct Cli {
    pub autopilot: PathBuf,
    /// Autopilot's config.env, as autopilot.sh finds it.
    pub config: PathBuf,
    /// Autopilot's state dir, as autopilot.sh finds it.
    pub state: PathBuf,
    /// Autopilot's Herdr session, which the window shows: its runs are tabs named after the item ids in
    /// its Autopilot workspace. Never the owner's own Herdr.
    pub herdr_session: String,
}

/// Which autopilot.sh the window drives, and its config.env and state: the installed engine's keep
/// yours in your home (as autopilot.sh's own defaults do), a repo copy's sit beside it.
/// `AUTOPILOT_HOME`, `AUTOPILOT_CONFIG` and `AUTOPILOT_STATE` still win.
fn paths(
    env: &dyn Fn(&str) -> Option<String>,
    installed: Option<PathBuf>,
    home: PathBuf,
) -> (PathBuf, PathBuf, PathBuf) {
    let pinned = env("AUTOPILOT_HOME").map(PathBuf::from);
    // An installed engine knows itself by the CLI's bundle beside its folder, as autopilot.sh does.
    let installed = match pinned {
        Some(ref d) if d.join("../blockodile.mjs").exists() => Some(d.clone()),
        Some(_) => None,
        None => installed,
    };
    let (dir, config, state) = match (pinned.filter(|_| installed.is_none()), installed) {
        (None, Some(dir)) => (
            dir,
            home.join(".config/blockodile/config.env"),
            home.join(".local/state/blockodile"),
        ),
        (repo, _) => {
            let dir = repo
                .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")));
            (dir.clone(), dir.join("config.env"), dir.join(".state"))
        }
    };
    (
        dir.join("autopilot.sh"),
        env("AUTOPILOT_CONFIG").map(PathBuf::from).unwrap_or(config),
        env("AUTOPILOT_STATE").map(PathBuf::from).unwrap_or(state),
    )
}

/// The engine in the installed layout this window drives: the one `blockodile apply` put in
/// `install`, beside the CLI, else the one the app bundle at `exe` carries. None: a checkout's.
fn engine(install: &Path, exe: Option<&Path>) -> Option<PathBuf> {
    let installed = install.join("lib/agent");
    (installed.join("autopilot.sh").exists().then_some(installed))
        .or_else(|| crate::install::bundled_engine(exe))
}

impl Cli {
    pub fn from_env() -> Self {
        Self::with(&|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
    }

    /// The installed engine, right after the window installed it: a repo copy this window was
    /// pinned to (`AUTOPILOT_HOME`, from Open at login) is the one it moved in from.
    pub fn after_install() -> Self {
        Self::with(&|k| {
            (k != "AUTOPILOT_HOME")
                .then(|| std::env::var(k).ok().filter(|v| !v.is_empty()))
                .flatten()
        })
    }

    fn with(env: &dyn Fn(&str) -> Option<String>) -> Self {
        let installed = engine(
            &crate::install::dir(),
            std::env::current_exe().ok().as_deref(),
        );
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let (autopilot, config_path, state) = paths(env, installed, home);
        let config = std::fs::read_to_string(&config_path).unwrap_or_default();
        Cli {
            autopilot,
            config: config_path,
            state,
            herdr_session: model::config_value("HERDR_SESSION", &config)
                .unwrap_or_else(|| "autopilot".into()),
        }
    }

    /// The repo copy this window drives, whose config.env and .state Install moves in. None for an
    /// engine in the installed layout (yours, or this app's own): its files are in your home.
    pub fn repo_copy(&self) -> Option<PathBuf> {
        let dir = self.autopilot.parent()?;
        (!dir.join("../blockodile.mjs").exists()).then(|| dir.to_path_buf())
    }

    /// Where the window keeps its grids (`layouts.rs`), beside Autopilot's state of the same session.
    pub fn layouts(&self) -> PathBuf {
        self.state.join("layouts.json")
    }

    /// Where it keeps its projects' folders and the ones herdr dropped (`projects.rs`).
    pub fn projects(&self) -> PathBuf {
        self.state.join("projects.json")
    }

    /// autopilot.sh sends a command that may start runs to its Herdr session, as from launchd.
    pub fn autopilot_command(&self) -> Command {
        self.autopilot_command_from(inherited())
    }

    fn autopilot_command_from(&self, inherited: impl Iterator<Item = OsString>) -> Command {
        outside_herdr(Command::new(&self.autopilot), inherited)
    }

    /// Runs `autopilot.sh <args>`: its output on success, its last error line otherwise.
    pub fn autopilot(&self, args: &[String]) -> Result<String, String> {
        let out = self
            .autopilot_command()
            .args(args)
            .output()
            .map_err(|e| format!("{}: {e}", self.autopilot.display()))?;
        said(out)
    }

    /// `autopilot` stopped past `limit`, saying so and what it last said (#19: the Board's read had no
    /// limit). In a session of its own, so what it started (a provider, its `gh`) goes with it.
    pub fn autopilot_within(&self, args: &[String], limit: Duration) -> Result<String, String> {
        let wrong = |e: io::Error| match (e.kind(), e.to_string()) {
            (io::ErrorKind::TimedOut, said) => format!(
                "autopilot.sh {} didn't answer in {}, so it was stopped{}",
                args.join(" "),
                model::in_words(limit),
                match said.is_empty() {
                    true => String::new(),
                    false => format!(". It last said: {said}"),
                }
            ),
            _ => format!("{}: {e}", self.autopilot.display()),
        };
        let mut c = self.autopilot_command();
        let (out, _) = with_input(own_session(c.args(args)), "", Some(limit), wrong)?;
        said(out)
    }

    /// `autopilot.sh <args>` with `input` on its stdin (`reply`: your words are never part of a command
    /// line), answered as `autopilot` does. A command that ends without reading it (refused before it
    /// gets there) still says why: the broken pipe isn't the error.
    pub fn autopilot_with(&self, args: &[String], input: &str) -> Result<String, String> {
        let wrong = |e: io::Error| format!("{}: {e}", self.autopilot.display());
        let (out, wrote) = with_input(self.autopilot_command().args(args), input, None, wrong)?;
        // A command that took only part of the words mustn't pass for one that took them all.
        let out = said(out)?;
        wrote
            .map(|()| out)
            .map_err(|e| format!("it didn't take all of what was written ({e})"))
    }

    /// `autopilot.sh json`, with the at-once limits it runs by read from their files.
    pub fn autopilot_snapshot(&self) -> Result<Snapshot, String> {
        let mut s: Snapshot = serde_json::from_str(&self.autopilot(&["json".into()])?)
            .map_err(|e| format!("autopilot.sh json: {e}"))?;
        // As sed and bash read them: bytes, not refused for one that isn't UTF-8.
        let read = |p: PathBuf| {
            String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned()
        };
        let (limits, config) = (read(self.limits()), read(self.config.clone()));
        let settings = serde_json::from_str::<Value>(&read(crate::settings::path()));
        let settings = settings.map_or(Value::Null, |v| v["autopilot"].clone());
        model::mark_rounds(&mut s.items);
        s.at_once = model::LIMITS.map(|(key, _)| model::at_once(key, &limits, &settings, &config));
        Ok(s)
    }

    /// The at-once limits the Queue's chips set (the file the menu bar app wrote), which every
    /// autopilot.sh run reads: not config.env, a guard file whose change pauses Autopilot until
    /// trust-guards.
    pub fn limits(&self) -> PathBuf {
        self.state.join("limits.env")
    }

    /// limits.env's text to rewrite (empty with none yet), from a plain file only: a run can reach
    /// `.state`, and a link's target would be written back whole.
    pub fn limits_text(&self) -> io::Result<String> {
        let path = self.limits();
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Ok(m) if !m.is_file() => Err(io::Error::other("isn't a plain file (a link, say)")),
            _ => Ok(String::from_utf8_lossy(&std::fs::read(&path)?).into_owned()),
        }
    }

    /// Autopilot's own log.
    pub fn log(&self) -> PathBuf {
        self.state.join("autopilot.log")
    }

    /// herdr in Autopilot's session only.
    pub fn herdr_command(&self) -> Command {
        self.herdr_command_from(inherited())
    }

    fn herdr_command_from(&self, inherited: impl Iterator<Item = OsString>) -> Command {
        let mut c = outside_herdr(Command::new("herdr"), inherited);
        c.env("HERDR_SESSION", &self.herdr_session);
        c
    }

    /// Runs `herdr <args>` and returns the response's `result`, or its error.
    pub fn herdr(&self, args: &[&str]) -> Result<Value, herdr::Error> {
        let out = self
            .herdr_command()
            .args(args)
            .output()
            .map_err(|e| herdr::Error::new(format!("herdr: {e}")))?;
        herdr::response(out.status.success(), &out.stdout, &out.stderr)
    }

    /// A request over Autopilot's Herdr socket: for the methods the herdr CLI has no command for
    /// (`tab.move`, `workspace.move`), and for renames, whose label the CLI can't take as is (it keeps
    /// a `--` in it). One JSON line out, one back (tried on a scratch session). The socket is where
    /// `herdr status server` says, for Autopilot's session.
    pub fn herdr_request(&self, method: &str, params: Value) -> Result<Value, herdr::Error> {
        Self::herdr_request_at(&self.herdr_socket()?, method, params)
    }

    /// Where Autopilot's Herdr socket is, as `herdr status server` says.
    pub fn herdr_socket(&self) -> Result<String, herdr::Error> {
        let fail = |e: io::Error| herdr::Error::new(format!("herdr socket: {e}"));
        let out = (self.herdr_command().args(["status", "server"]).output()).map_err(fail)?;
        let status = String::from_utf8_lossy(&out.stdout);
        (status.lines())
            .find_map(|l| l.strip_prefix("socket: "))
            .map(|p| p.trim().to_string())
            .ok_or_else(|| herdr::Error::new("herdr status server named no socket"))
    }

    /// `herdr_request` on a socket already found (several requests in one read).
    pub fn herdr_request_at(
        path: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, herdr::Error> {
        let fail = |e: io::Error| herdr::Error::new(format!("herdr socket: {e}"));
        let mut sock = UnixStream::connect(path).map_err(fail)?;
        sock.set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(fail)?;
        let id = format!("blockodile:{method}");
        let line = serde_json::json!({"id": id, "method": method, "params": params}).to_string();
        sock.write_all(format!("{line}\n").as_bytes())
            .map_err(fail)?;
        let mut answer = String::new();
        BufReader::new(sock).read_line(&mut answer).map_err(fail)?;
        // An empty answer (herdr closed the socket first) is no answer, not a success.
        herdr::response(!answer.trim().is_empty(), answer.as_bytes(), b"")
    }

    /// Starts Autopilot's Herdr server, its stderr in a log file. It outlives the window, like any
    /// Herdr session; the caller keeps the child to reap it and read why it exited.
    pub fn start_herdr_server(&self) -> Result<(Child, PathBuf), String> {
        let log = std::env::temp_dir().join(format!("blockodile-herdr-{}.log", self.herdr_session));
        let file = fresh_log(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let child = own_session(
            self.herdr_command()
                .arg("server")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(file),
        )
        .spawn()
        .map_err(|e| format!("herdr server: {e}"))?;
        Ok((child, log))
    }
}

fn inherited() -> impl Iterator<Item = OsString> {
    std::env::vars_os().map(|(k, _)| k)
}

/// A command without the HERDR_* the window inherited (set inside the owner's Herdr panes):
/// HERDR_SOCKET_PATH and HERDR_CLIENT_SOCKET_PATH outrank HERDR_SESSION, and with HERDR_ENV
/// autopilot.sh would run a command in the window's process instead of sending it to Herdr.
fn outside_herdr(mut c: Command, inherited: impl Iterator<Item = OsString>) -> Command {
    for k in inherited.filter(|k| k.to_string_lossy().starts_with("HERDR_")) {
        c.env_remove(k);
    }
    c
}

/// In a session of its own: in the session of the Herdr pane the window was started from, the server
/// would die with that pane, and every run with it.
pub(crate) fn own_session(c: &mut Command) -> &mut Command {
    // SAFETY: setsid is async-signal-safe, the only kind of call allowed between fork and exec.
    unsafe {
        c.pre_exec(|| match libc::setsid() {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        })
    }
}

/// A new, empty log file; never one a planted symlink points at (without TMPDIR it is in /tmp).
fn fresh_log(path: &std::path::Path) -> io::Result<std::fs::File> {
    // remove_file drops a symlink itself, and create_new (O_EXCL) refuses one planted meanwhile.
    let _ = std::fs::remove_file(path);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

/// How long to wait before starting the Herdr server again after `attempts` tries.
pub fn server_backoff(attempts: u32) -> Duration {
    Duration::from_secs(match attempts {
        0 | 1 => 10,
        2 => 30,
        _ => 60,
    })
}

/// Why the Herdr server stopped, when it failed: the last line it wrote to its log.
pub fn server_exited(status: ExitStatus, log: &str) -> Option<String> {
    (!status.success()).then(|| {
        format!(
            "herdr server exited: {}",
            last_line(log).unwrap_or_else(|| status.to_string())
        )
    })
}

/// Runs `c` with `input` on its stdin: its output, and whether it took all of `input` (one that ends
/// without reading it, refused before it gets there, still says why: the broken pipe isn't the error).
/// Past `limit`, if given, it's stopped (`wait_within`). `wrong` says why it couldn't run.
pub(crate) fn with_input(
    c: &mut Command,
    input: &str,
    limit: Option<Duration>,
    wrong: impl Fn(io::Error) -> String,
) -> Result<(Output, io::Result<()>), String> {
    let mut child = (c.stdin(Stdio::piped()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(&wrong)?;
    let wrote = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(input.as_bytes()),
        None => Ok(()),
    };
    let out = match limit {
        None => child.wait_with_output(),
        Some(limit) => wait_within(child, limit),
    };
    Ok((out.map_err(&wrong)?, wrote))
}

/// `child`'s output once it ends, its pipes read meanwhile so a full one can't stall it. Then the
/// group it leads, run in a session of its own (`own_session`), is killed: what it left running would
/// hold its pipes open. Past `limit` it's killed too, and that's a `TimedOut` error whose text is its
/// last stderr line, if any. Its output is waited for only until `limit` too: something that left its
/// group and still holds a pipe makes that an error, not a call that never returns.
pub(crate) fn wait_within(mut child: Child, limit: Duration) -> io::Result<Output> {
    fn drain(r: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut read = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut read);
            }
            let _ = tx.send(read);
        });
        rx
    }
    let (stdout, stderr) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + limit;
    let pid = child.id() as libc::pid_t;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    // SAFETY: a signal to the group a child in its own session leads (`own_session`): what it left
    // running, which would hold its pipes open. A child without one leads no group: nothing happens.
    unsafe { libc::kill(-pid, libc::SIGKILL) };
    let Some(status) = status else {
        let _ = child.kill();
        let _ = child.wait();
        // Its pipes close with its group: its last words, if they come at once.
        let said = stderr.recv_timeout(Duration::from_secs(1)).ok();
        let said = said.and_then(|e| last_line(&String::from_utf8_lossy(&e)));
        let said: String = said.unwrap_or_default().chars().take(200).collect();
        return Err(io::Error::new(io::ErrorKind::TimedOut, said));
    };
    // A second's grace past the limit: an answer at its edge isn't lost to the reading threads.
    let left = deadline.saturating_duration_since(Instant::now());
    let stdout = stdout.recv_timeout(left.max(Duration::from_secs(1)));
    let stdout = stdout
        .map_err(|_| io::Error::other("it ended, but what it started still holds its output"))?;
    // The answer is whole: a stderr something it started still holds (a daemon, say) isn't waited for.
    let stderr = stderr
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// How long the box's Claude may take before it's stopped: changing tickets takes a minute or two.
const CLAUDE_LIMIT: Duration = Duration::from_secs(10 * 60);

/// An empty folder of the window's own, where a project page's box runs Claude: Claude Code runs
/// read-only commands (cat, ls) unasked inside its folder, even under `dontAsk`, so in the project's it
/// could read `.env` and post it in an issue. Outside its folder they're refused. Its tools can't write,
/// so it stays empty; one that isn't is refused.
pub fn empty_dir() -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("blockodile-talk-{}", std::process::id()));
    let made = std::fs::create_dir_all(&dir).and_then(|()| std::fs::read_dir(&dir));
    match made.map(|mut d| d.next().is_none()) {
        Ok(true) => Ok(dir.to_string_lossy().into_owned()),
        Ok(false) => Err(format!(
            "{} isn't empty: remove what's in it",
            dir.display()
        )),
        Err(e) => Err(format!("Couldn't make {}: {e}", dir.display())),
    }
}

/// `claude <args>` in `dir`, found on `path` (the login shell's), with `input` on its stdin: its JSON
/// answer, a failed run's included (`project_page::parse_talk` reads it), or why it couldn't run.
pub fn claude(
    dir: &str,
    path: &str,
    repo: &str,
    args: &[String],
    input: &str,
) -> Result<String, String> {
    let mut c = claude_command(dir, path, repo, inherited());
    let (out, _) = with_input(c.args(args), input, Some(CLAUDE_LIMIT), |e| {
        match e.kind() {
        io::ErrorKind::NotFound if !Path::new(dir).is_dir() => format!("{dir} is gone"),
        io::ErrorKind::NotFound => {
            "Claude Code isn't installed: there's no claude on your login shell's PATH".into()
        }
        io::ErrorKind::TimedOut => {
            "Claude didn't answer in 10 minutes, so it was stopped: check the board for what it changed"
                .into()
        }
        _ => format!("claude: {e}"),
    }
    })?;
    match String::from_utf8_lossy(&out.stdout) {
        json if json.trim_start().starts_with('{') => Ok(json.into_owned()),
        _ => said(out),
    }
}

/// gh pinned to `repo` (`GH_REPO`, `branch::gh_repo`: `--repo` and an issue's link are refused the box's
/// Claude, so it can't override it), and a folder with two remotes needs no default picked.
fn claude_command(
    dir: &str,
    path: &str,
    repo: &str,
    inherited: impl Iterator<Item = OsString>,
) -> Command {
    let mut c = outside_herdr(Command::new("claude"), inherited);
    c.current_dir(dir).env("PATH", path).env("GH_REPO", repo);
    c
}

/// A finished command's output on success, its last error line otherwise.
fn said(out: Output) -> Result<String, String> {
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(last_line(&err)
        .or_else(|| last_line(&stdout))
        .unwrap_or_else(|| out.status.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    fn envs(c: &Command) -> Vec<(String, Option<String>)> {
        let s = |v: &OsStr| v.to_string_lossy().into_owned();
        let mut e: Vec<_> = c.get_envs().map(|(k, v)| (s(k), v.map(s))).collect();
        e.sort();
        e
    }

    fn cli() -> Cli {
        Cli {
            autopilot: "/x/autopilot.sh".into(),
            config: "/x/config.env".into(),
            state: "/x/.state".into(),
            herdr_session: "autopilot".into(),
        }
    }

    #[test]
    fn the_installed_engine_keeps_your_files_in_your_home() {
        let none = |_: &str| None;
        let (a, c, s) = paths(&none, Some("/inst/lib/agent".into()), "/home/me".into());
        assert_eq!(a, PathBuf::from("/inst/lib/agent/autopilot.sh"));
        assert_eq!(c, PathBuf::from("/home/me/.config/blockodile/config.env"));
        assert_eq!(s, PathBuf::from("/home/me/.local/state/blockodile"));
        // No installed engine: the repo's, beside its config and state, as before.
        let (a, c, s) = paths(&none, None, "/home/me".into());
        assert!(a.ends_with("autopilot.sh") && !a.starts_with("/inst"));
        assert_eq!(c, a.with_file_name("config.env"));
        assert_eq!(s, a.with_file_name(".state"));
        // AUTOPILOT_HOME still picks a copy of your own over the installed one.
        let home = |k: &str| (k == "AUTOPILOT_HOME").then(|| "/repo".to_string());
        let (a, c, s) = paths(&home, Some("/inst/lib/agent".into()), "/home/me".into());
        assert_eq!(a, PathBuf::from("/repo/autopilot.sh"));
        assert_eq!(c, PathBuf::from("/repo/config.env"));
        assert_eq!(s, PathBuf::from("/repo/.state"));
        // Pinned to the installed engine itself (Open at login pins its folder): still your home's files.
        let inst =
            std::env::temp_dir().join(format!("blockodile-cli-paths-{}", std::process::id()));
        std::fs::create_dir_all(inst.join("lib/agent")).unwrap();
        std::fs::write(inst.join("lib/blockodile.mjs"), "").unwrap();
        let pinned = inst.join("lib/agent").to_string_lossy().into_owned();
        let at = |k: &str| (k == "AUTOPILOT_HOME").then(|| pinned.clone());
        let (a, c, s) = paths(&at, None, "/home/me".into());
        assert_eq!(a, inst.join("lib/agent/autopilot.sh"));
        assert_eq!(c, PathBuf::from("/home/me/.config/blockodile/config.env"));
        assert_eq!(s, PathBuf::from("/home/me/.local/state/blockodile"));
        std::fs::remove_dir_all(&inst).unwrap();
    }

    #[test]
    fn the_window_drives_your_install_else_the_engine_its_app_carries() {
        let root = std::env::temp_dir().join(format!("blockodile-engine-{}", std::process::id()));
        let exe = root.join("Blockodile.app/Contents/MacOS/blockodile");
        let install = root.join("mine");
        let engine_at = |lib: PathBuf| {
            std::fs::create_dir_all(lib.join("agent")).unwrap();
            std::fs::write(lib.join("agent/autopilot.sh"), "").unwrap();
            lib.join("agent")
        };
        // Neither: a checkout's (`paths`).
        assert_eq!(engine(&install, Some(&exe)), None);
        // A Mac that never installed (brew, before Welcome's Install): the app's own.
        let carried = engine_at(root.join("Blockodile.app/Contents/Resources/lib"));
        assert_eq!(engine(&install, Some(&exe)), Some(carried));
        let mine = engine_at(install.join("lib"));
        assert_eq!(engine(&install, Some(&exe)), Some(mine));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_a_repo_copy_has_files_to_move_in() {
        let root = std::env::temp_dir().join(format!("blockodile-cli-copy-{}", std::process::id()));
        // The installed layout (your install, or the app bundle's engine): the CLI beside its folder.
        std::fs::create_dir_all(root.join("lib/agent")).unwrap();
        std::fs::write(root.join("lib/blockodile.mjs"), "").unwrap();
        let at = |dir: PathBuf| Cli {
            autopilot: dir.join("autopilot.sh"),
            ..cli()
        };
        assert_eq!(at(root.join("lib/agent")).repo_copy(), None);
        assert_eq!(at(root.join("lib")).repo_copy(), Some(root.join("lib")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn herdr_runs_in_autopilots_session_only() {
        let inherited = [
            "HERDR_SOCKET_PATH",
            "HERDR_CLIENT_SOCKET_PATH",
            "HERDR_SESSION",
            "PATH",
            "HOME",
        ];
        let c = cli().herdr_command_from(inherited.iter().map(Into::into));
        let none = |k: &str| (k.to_string(), None);
        assert_eq!(
            envs(&c),
            [
                none("HERDR_CLIENT_SOCKET_PATH"),
                ("HERDR_SESSION".to_string(), Some("autopilot".to_string())),
                none("HERDR_SOCKET_PATH"),
            ]
        );
    }

    #[test]
    fn the_box_s_claude_runs_in_the_project_pinned_to_its_repository() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bk-claude-{}", std::process::id()));
        let (bin, project) = (dir.join("bin"), dir.join("project"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        // Found only on the PATH it's given, which holds nothing else (so `read`, not cat): never the real
        // claude. --version would keep even that one offline.
        let script = bin.join("claude");
        let body = "#!/bin/sh\nIFS= read -r in\nprintf '{\"pwd\":\"%s\",\"repo\":\"%s\",\"args\":\"%s\",\"in\":\"%s\",\"herdr\":\"%s\"}' \"$PWD\" \"$GH_REPO\" \"$*\" \"$in\" \"$HERDR_ENV\"\n";
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (p, b) = (project.to_str().unwrap(), bin.to_str().unwrap());
        let out = claude(p, b, "o/r", &["--version".into()], "add a ticket").unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert!(
            v["pwd"].as_str().unwrap().ends_with("/project"),
            "in the project's folder"
        );
        assert_eq!(v["repo"], "o/r", "gh pinned to the project's repository");
        assert_eq!(v["args"], "--version");
        assert_eq!(v["in"], "add a ticket", "what's typed comes on its stdin");
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let none = claude(p, empty.to_str().unwrap(), "o/r", &[], "").unwrap_err();
        assert!(none.contains("isn't installed"), "{none}");
        let gone = claude(dir.join("gone").to_str().unwrap(), b, "o/r", &[], "").unwrap_err();
        assert!(gone.ends_with("/gone is gone"), "{gone}");
        let _ = std::fs::remove_dir_all(&dir);

        let c = claude_command(
            "/p",
            "/bin",
            "o/r",
            ["HERDR_ENV"].map(OsString::from).into_iter(),
        );
        let env = envs(&c);
        assert!(
            env.contains(&("HERDR_ENV".into(), None)),
            "never inside Herdr's"
        );
        assert!(env.contains(&("PATH".into(), Some("/bin".into()))));
    }

    #[test]
    fn the_box_s_claude_has_an_empty_folder_to_itself() {
        let dir = empty_dir().unwrap();
        assert!(dir.contains(&format!("blockodile-talk-{}", std::process::id())));
        assert_eq!(
            empty_dir().unwrap(),
            dir,
            "the same one each time: --resume finds its conversation"
        );
        std::fs::write(Path::new(&dir).join("planted"), "x").unwrap();
        assert!(empty_dir().unwrap_err().contains("isn't empty"));
        std::fs::remove_file(Path::new(&dir).join("planted")).unwrap();
    }

    #[test]
    fn a_command_past_its_time_is_stopped() {
        let started = Instant::now();
        let child = Command::new("sleep")
            .arg("5")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let e = wait_within(child, Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "killed, not waited for"
        );
        let child = (Command::new("sh").args(["-c", "echo out; echo err >&2"]))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = wait_within(child, Duration::from_secs(5)).unwrap();
        assert_eq!(
            (&out.stdout[..], &out.stderr[..]),
            (&b"out\n"[..], &b"err\n"[..])
        );
    }

    #[test]
    fn autopilot_never_runs_as_if_inside_the_launching_terminals_herdr() {
        let inherited = ["HERDR_ENV", "HERDR_PANE_ID", "PATH"]
            .iter()
            .map(Into::into);
        let c = cli().autopilot_command_from(inherited);
        let none = |k: &str| (k.to_string(), None);
        assert_eq!(c.get_program(), "/x/autopilot.sh");
        assert_eq!(envs(&c), [none("HERDR_ENV"), none("HERDR_PANE_ID")]);
    }

    /// A scratch folder, removed when the test ends, passed or failed.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A Cli whose autopilot.sh runs `body`, in a scratch folder named after `name`.
    fn fake_engine(name: &str, body: &str) -> (Cli, Scratch) {
        let dir = std::env::temp_dir().join(format!("bk-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("autopilot.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\nhere=\"$(dirname \"$0\")\"\n{body}"),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let c = Cli {
            autopilot: script,
            ..cli()
        };
        (c, Scratch(dir))
    }

    /// The pid a script wrote to `file` in its folder.
    fn pid_in(dir: &Scratch, file: &str) -> libc::pid_t {
        let pid = std::fs::read_to_string(dir.0.join(file)).unwrap();
        pid.trim().parse().unwrap()
    }

    /// Whether process `pid` is gone within 3 s: a killed one is reaped by launchd once its shell is.
    fn gone(pid: libc::pid_t) -> bool {
        (0..75).any(|_| {
            std::thread::sleep(Duration::from_millis(40));
            // SAFETY: signal 0 only asks whether the process exists.
            (unsafe { libc::kill(pid, 0) }) == -1
        })
    }

    #[test]
    fn an_engine_call_past_its_limit_is_stopped_with_what_it_started() {
        let body = "echo 'gh: still waiting on GitHub' >&2\nsleep 30 &\necho $! > \"$here/sleep.pid\"\nwait\n";
        let (c, dir) = fake_engine("within", body);
        let started = Instant::now();
        let e = c
            .autopilot_within(&["board".into(), "all".into()], Duration::from_secs(1))
            .unwrap_err();
        assert_eq!(
            e,
            "autopilot.sh board all didn't answer in 1 second, so it was stopped. \
             It last said: gh: still waiting on GitHub"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "well before the sleep ends"
        );
        assert!(
            gone(pid_in(&dir, "sleep.pid")),
            "the sleep it started is gone too"
        );
    }

    #[test]
    fn what_an_engine_call_leaves_running_is_stopped_when_it_ends() {
        let (c, _dir) = fake_engine("ended", "sleep 6 &\necho done\n");
        let started = Instant::now();
        let out = c.autopilot_within(&["board".into()], Duration::from_secs(20));
        assert_eq!(out, Ok("done\n".to_string()));
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "not when the sleep ends: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn an_engine_call_returns_by_its_limit_whatever_holds_its_output() {
        // A holder in a session of its own, out of reach of the group kill.
        let body = "perl -MPOSIX -e 'setsid; exec \"sleep\", \"8\"' &\n\
                    echo $! > \"$here/held.pid\"\nsleep 1\necho done\n";
        let (c, dir) = fake_engine("held", body);
        let started = Instant::now();
        let out = c.autopilot_within(&["board".into()], Duration::from_secs(2));
        let took = started.elapsed();
        // SAFETY: a signal to the holder this test started, by the pid it wrote.
        unsafe { libc::kill(pid_in(&dir, "held.pid"), libc::SIGKILL) };
        assert!(
            took < Duration::from_secs(4),
            "well before the holder ends: {took:?}"
        );
        let e = out.unwrap_err();
        assert!(
            e.ends_with("it ended, but what it started still holds its output"),
            "{e}"
        );
    }

    #[test]
    fn an_answer_comes_at_once_though_its_stderr_is_still_held() {
        // A holder of stderr only, in a session of its own: a daemon its engine left behind.
        let body = "perl -MPOSIX -e 'setsid; exec \"sleep\", \"20\"' >/dev/null &\n\
                    echo $! > \"$here/held.pid\"\nsleep 1\necho answer\n";
        let (c, dir) = fake_engine("stderr", body);
        let started = Instant::now();
        let out = c.autopilot_within(&["board".into()], Duration::from_secs(10));
        let took = started.elapsed();
        // SAFETY: a signal to the holder this test started, by the pid it wrote.
        unsafe { libc::kill(pid_in(&dir, "held.pid"), libc::SIGKILL) };
        assert_eq!(out, Ok("answer\n".to_string()));
        assert!(took < Duration::from_secs(4), "not at the limit: {took:?}");
    }

    #[test]
    fn the_herdr_server_leads_a_session_of_its_own() {
        let mut child = own_session(Command::new("sleep").arg("5")).spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        // SAFETY: getsid only reads the kernel's process table.
        let sid = unsafe { libc::getsid(pid) };
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(sid, pid);
    }

    #[test]
    fn the_server_log_never_writes_through_a_planted_symlink() {
        let dir = std::env::temp_dir().join(format!("bk-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (victim, log) = (dir.join("victim"), dir.join("server.log"));
        std::fs::write(&victim, "keep me").unwrap();
        std::os::unix::fs::symlink(&victim, &log).unwrap();
        fresh_log(&log).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me");
        assert!(!std::fs::symlink_metadata(&log).unwrap().is_symlink());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failure_shows_its_last_line() {
        assert_eq!(
            last_line("warning: x\nerror: the real one\n\n").as_deref(),
            Some("error: the real one")
        );
        assert_eq!(last_line(" \n"), None);
    }

    #[test]
    fn a_command_given_words_reads_them_or_says_why_it_didnt() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bk-words-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("autopilot.sh");
        let body = "#!/bin/sh\ncase \"$1\" in\n  read) cat ;;\n  refuse) echo 'no session to reply to'; exit 1 ;;\n  skip) exit 0 ;;\n  mute) exit 1 ;;\nesac\n";
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cli = Cli {
            autopilot: script,
            config: dir.join("config.env"),
            state: dir.clone(),
            herdr_session: "t".into(),
        };
        let with = |command: &str, words: &str| cli.autopilot_with(&[command.into()], words);
        let words = "Keep one.\n\"quotes\" $(touch x) `y` ; rm -rf z";
        assert_eq!(with("read", words).as_deref(), Ok(words), "as written");
        // Refused before it reads: a megabyte doesn't hang the write, and its reason is what's said.
        let big = "a".repeat(1 << 20);
        assert_eq!(
            with("refuse", &big),
            Err("no session to reply to".to_string())
        );
        assert!(
            with("skip", &big).unwrap_err().contains("didn't take all"),
            "one that took only part of the words isn't taken for sent"
        );
        assert!(with("mute", "x").unwrap_err().contains("exit status: 1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_herdr_server_is_retried_with_backoff() {
        let secs = |n| server_backoff(n).as_secs();
        assert_eq!([secs(1), secs(2), secs(3), secs(9)], [10, 30, 60, 60]);
        assert_eq!(server_exited(ExitStatus::from_raw(0), "x"), None);
        assert_eq!(
            server_exited(
                ExitStatus::from_raw(1 << 8),
                "starting\nerror: address in use\n"
            )
            .as_deref(),
            Some("herdr server exited: error: address in use")
        );
        assert_eq!(
            server_exited(ExitStatus::from_raw(1 << 8), "").as_deref(),
            Some("herdr server exited: exit status: 1")
        );
    }

    #[test]
    fn limits_env_is_rewritten_only_from_a_plain_file() {
        let state = std::env::temp_dir().join(format!("bk-limits-{}", std::process::id()));
        std::fs::create_dir_all(&state).unwrap();
        let c = Cli {
            state: state.clone(),
            ..cli()
        };
        assert_eq!(c.limits_text().unwrap(), "", "none yet");
        std::fs::write(c.limits(), b"MAX_TICKETS=2\n\xff").unwrap();
        assert_eq!(c.limits_text().unwrap(), "MAX_TICKETS=2\n\u{fffd}");
        std::fs::remove_file(c.limits()).unwrap();
        let secret = state.join("credentials");
        std::fs::write(&secret, "key\n").unwrap();
        std::os::unix::fs::symlink(&secret, c.limits()).unwrap();
        assert!(
            c.limits_text().is_err(),
            "a run's link: its target would be written back whole"
        );
        std::fs::remove_dir_all(&state).unwrap();
    }
}

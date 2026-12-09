//! Launchers, as blockodile.dev documents them (/docs/keyboard/shortcuts): "Launchers (Claude,
//! Cursor, …) keep their own store — Settings → Launchers — not this file. They still show up as
//! New: … rows in the palette." (The window's page is Settings → Agents since #152.) The store is `~/.config/blockodile/launchers.json` (or
//! `BLOCKODILE_LAUNCHERS`): `{"version": 1, "launchers": [{"name": "Claude", "command": "claude"}]}`.
//! Without the file, the agents the docs name (/how-it-works: Claude Code, Codex, the Cursor agent
//! CLI, Gemini CLI). A launcher opens a terminal in the selected session's project and types its
//! command there, or (Start <name> here, the chat's agent chip) types it into a plain shell
//! session's own terminal.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launcher {
    pub name: String,
    pub command: String,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    launchers: Vec<Launcher>,
}

pub fn defaults() -> Vec<Launcher> {
    [
        ("Claude", "claude"),
        ("Codex", "codex"),
        ("Cursor", "cursor-agent"),
        ("Gemini", "gemini"),
    ]
    .map(|(name, command)| Launcher {
        name: name.into(),
        command: command.into(),
    })
    .into()
}

/// One of the defaults' commands: it runs on one ↵. Any other one shows itself first (↵ twice), as a
/// module's does: anything that can write `~/.config` (a run) could have put it there.
pub fn trusted(l: &Launcher) -> bool {
    defaults().iter().any(|d| d.command == l.command)
}

/// How long the login shell gets to say its PATH (`login_path`).
const LOGIN_WAIT: Duration = Duration::from_secs(10);

/// The launchers whose program is on `path` (a login shell's PATH, `login_path`), which the chat's
/// agent chip offers; all of them while it isn't known. One whose command's first word holds a `/`,
/// `~`, `$` or `=` (a path, `$VAR`, `VAR=x …`) stays: only the shell can tell. A link counts as
/// what it points at (`~/.local/bin/claude` is one, to its version).
pub fn installed(all: &[Launcher], path: Option<&str>) -> Vec<Launcher> {
    use std::os::unix::fs::PermissionsExt;
    let Some(path) = path else {
        return all.to_vec();
    };
    let runs = |l: &Launcher| {
        let first = l.command.split_whitespace().next().unwrap_or_default();
        first.contains(['/', '~', '=', '$'])
            || std::env::split_paths(path).any(|d| {
                (std::fs::metadata(d.join(first)))
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
    };
    all.iter().filter(|l| runs(l)).cloned().collect()
}

/// What ↵ starts in a chat with no agent: the first of `installed` running a default's command
/// (any other shows itself first, from the chip's menu or ⌘K).
pub fn default_agent(installed: &[Launcher]) -> Option<&Launcher> {
    installed.iter().find(|l| trusted(l))
}

/// The PATH the user's interactive login shell has, as a session's terminal does (`~/.local/bin`
/// and the like come from the shell's startup files, which a window opened from the Dock never
/// reads): the line after a mark, as startup files may print before it. In a session of its own (an
/// interactive shell may reach for the terminal the window was started from), and stopped after
/// `LOGIN_WAIT`. None if the shell can't say.
pub fn login_path() -> Option<String> {
    // Asked once: a window launchd started asks before it opens (`startup_path` in main.rs), and
    // the chat's read takes that answer.
    static SAID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let ask = || {
        let shell = std::env::var_os("SHELL").filter(|s| !s.is_empty())?;
        login_path_of(&shell, LOGIN_WAIT)
    };
    SAID.get_or_init(ask).clone()
}

/// `login_path` for `shell`, given `wait` to answer.
fn login_path_of(shell: &std::ffi::OsStr, wait: Duration) -> Option<String> {
    use std::process::{Command, Stdio};
    const MARK: &str = "__blockodile_path__";
    let mut c = Command::new(shell);
    let script = format!("echo {MARK}; printenv PATH");
    c.args(["-ilc", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let child = crate::cli::own_session(&mut c).spawn().ok()?;
    let pid = child.id() as i32;
    let (tx, rx) = std::sync::mpsc::channel();
    // shortcut: a job the startup files leave holding the output keeps this thread until it ends.
    std::thread::spawn(move || tx.send(child.wait_with_output()));
    let Ok(out) = rx.recv_timeout(wait) else {
        // SAFETY: a signal to the shell's own session (setsid made its id the group's).
        unsafe { libc::kill(-pid, libc::SIGKILL) };
        return None;
    };
    let out = out.ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut after = text.lines().skip_while(|l| *l != MARK).skip(1);
    after.next().filter(|l| l.contains('/')).map(str::to_string)
}

/// `BLOCKODILE_LAUNCHERS`, else `~/.config/blockodile/launchers.json`.
pub fn path() -> PathBuf {
    match std::env::var_os("BLOCKODILE_LAUNCHERS").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".config/blockodile/launchers.json"),
    }
}

/// The launchers (the defaults without a file), and what's wrong with the file: a broken one gives
/// the defaults meanwhile, and a launcher that isn't one is left out. Either way the file stays as it
/// is (⌘K reads it on each opening, maybe mid hand-edit), and Settings won't save over it.
pub fn read(path: &Path) -> (Vec<Launcher>, Option<String>) {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (defaults(), None),
        Err(e) => e.to_string(),
        Ok(json) => match serde_json::from_str::<File>(&json) {
            Ok(f) => {
                let (good, bad): (Vec<_>, Vec<_>) =
                    f.launchers.into_iter().partition(|l| check(l).is_ok());
                let why = bad.first().map(|l| {
                    let more = if bad.len() > 1 { " (and more)" } else { "" };
                    format!("launchers.json: {} left out{more}", check(l).unwrap_err())
                });
                return (good, why);
            }
            Err(e) => format!("isn't valid ({e})"),
        },
    };
    (defaults(), Some(format!("launchers.json: {why}")))
}

/// Writes them whole (a quit mid-write can't leave half a file).
pub fn write(path: &Path, launchers: &[Launcher]) -> Result<(), String> {
    let file = File {
        version: 1,
        launchers: launchers.to_vec(),
    };
    let json = serde_json::to_string_pretty(&file).expect("launchers serialize") + "\n";
    crate::layouts::write(path, &json).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

/// What's wrong with a launcher: a name or command that's empty, or that hides what it shows (a
/// second line would run a second command), or a name with `=` (Settings' line would split there).
fn check(l: &Launcher) -> Result<(), String> {
    if l.name.trim().is_empty() || l.command.trim().is_empty() {
        return Err("a launcher needs a name and a command".into());
    }
    // Debug-quoted: the name itself could hold what's hidden.
    if crate::modules::hides(&l.name) || crate::modules::hides(&l.command) {
        return Err(format!("{:?}: a hidden character", l.name.trim()));
    }
    if l.name.contains('=') {
        return Err(format!("{:?}: a name can't hold =", l.name.trim()));
    }
    Ok(())
}

/// Settings' edit of row `row`, opened on launcher `was` (none: the + row), giving `l` (none: an
/// empty line): the list to write and what to say, None when nothing changes. Refused when the row
/// is no longer the launcher the field was opened on (the file changed meanwhile).
pub fn apply(
    list: &[Launcher],
    row: usize,
    was: Option<&Launcher>,
    l: Option<Launcher>,
) -> Result<Option<(Vec<Launcher>, String)>, String> {
    let mut list = list.to_vec();
    let Some(was) = was else {
        return Ok(l.map(|l| {
            let done = format!("New: {} added to ⌘K", l.name);
            list.push(l);
            (list, done)
        }));
    };
    if list.get(row) != Some(was) {
        return Err("launchers.json changed since: look again before saving".into());
    }
    let done = match l {
        Some(l) => format!("New: {} saved", std::mem::replace(&mut list[row], l).name),
        None => format!("New: {} removed", list.remove(row).name),
    };
    Ok(Some((list, done)))
}

/// A launcher as Settings types it: `Name = command`.
pub fn line(l: &Launcher) -> String {
    format!("{} = {}", l.name, l.command)
}

/// What Settings' line says: a launcher, or none (an empty line removes it).
pub fn parse(text: &str) -> Result<Option<Launcher>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let (name, command) = text
        .split_once('=')
        .ok_or("Type it as Name = command (Claude = claude)")?;
    let l = Launcher {
        name: name.trim().into(),
        command: command.trim().into(),
    };
    check(&l).map(|()| Some(l))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_shell_says_its_path_or_is_given_up_on() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("blockodile-login-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shell = |name: &str, script: &str| {
            let at = dir.join(name);
            std::fs::write(&at, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
            at
        };
        let says = "echo __blockodile_path__\necho /a/bin:/b";
        let wait = Duration::from_secs(5);
        // Startup files may print before the mark.
        let noisy = shell("noisy", &format!("echo /not/this\n{says}"));
        assert_eq!(
            login_path_of(noisy.as_os_str(), wait),
            Some("/a/bin:/b".into())
        );
        let fails = shell("fails", &format!("{says}\nexit 1"));
        assert_eq!(login_path_of(fails.as_os_str(), wait), None);
        // A shell that hangs is stopped: the window opens before it, without it.
        let hangs = shell("hangs", &format!("{says}\nsleep 30"));
        let started = std::time::Instant::now();
        assert_eq!(
            login_path_of(hangs.as_os_str(), Duration::from_millis(300)),
            None
        );
        assert!(started.elapsed() < wait, "waited for a shell that hangs");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_a_file_the_docs_agents_launch_and_a_file_is_read_back() {
        let dir = std::env::temp_dir().join(format!("bk-launchers-{}", std::process::id()));
        let path = dir.join("launchers.json");
        let (none, why) = read(&path);
        assert_eq!((none.len(), why), (4, None));
        assert_eq!(none[0].command, "claude");
        let mine = vec![Launcher {
            name: "Aider".into(),
            command: "aider --model x".into(),
        }];
        write(&path, &mine).unwrap();
        assert_eq!(read(&path), (mine, None));
        std::fs::write(&path, "{").unwrap();
        let (back, why) = read(&path);
        assert_eq!(back, defaults(), "a broken file: the defaults meanwhile");
        assert!(why.is_some_and(|w| w.contains("isn't valid")));
        let left = std::fs::read_to_string(&path).unwrap();
        assert_eq!(left, "{", "left as it is: maybe mid-edit");
        let bad = r#"{"version":1,"launchers":[{"name":"Ok","command":"ok"},{"name":"Two","command":"a\nrm -rf ~"}]}"#;
        std::fs::write(&path, bad).unwrap();
        let (kept, why) = read(&path);
        assert_eq!(kept.len(), 1, "a hidden second line is left out");
        assert!(why.is_some_and(|w| w.contains("\"Two\": a hidden character")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_chat_offers_the_agents_installed_and_enter_starts_the_first_default() {
        use std::os::unix::fs::PermissionsExt;
        let bin = std::env::temp_dir().join(format!("bk-installed-{}", std::process::id()));
        std::fs::create_dir_all(bin.join("gemini")).unwrap();
        for (name, mode) in [("claude", 0o755), ("codex", 0o644), ("aider", 0o755)] {
            std::fs::write(bin.join(name), "").unwrap();
            let p = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(bin.join(name), p).unwrap();
        }
        // Claude Code's own install: a link on PATH to its version.
        std::fs::rename(bin.join("claude"), bin.join("claude-2.1")).unwrap();
        std::os::unix::fs::symlink(bin.join("claude-2.1"), bin.join("claude")).unwrap();
        let mine = |name: &str, command: &str| Launcher {
            name: name.into(),
            command: command.into(),
        };
        let all = [
            defaults(),
            vec![
                mine("Aider", "aider --model x"),
                mine("Mine", "/opt/x/agent"),
                mine("Env", "FOO=1 thing"),
                mine("Var", "$AGENT --x"),
            ],
        ]
        .concat();
        let path = format!("/nowhere:{}", bin.display());
        let names = |ls: &[Launcher]| ls.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        let found = installed(&all, Some(&path));
        assert_eq!(
            names(&found),
            ["Claude", "Aider", "Mine", "Env", "Var"],
            "no codex that can't run, no gemini that's a folder, no cursor-agent; a path or a \
             variable first only the shell can tell"
        );
        assert_eq!(installed(&all, None), all, "PATH not known: all of them");
        assert_eq!(default_agent(&found), Some(&all[0]), "↵ starts Claude");
        assert_eq!(
            default_agent(&found[1..]),
            None,
            "never a command not the defaults' on one ↵"
        );
        let two = [defaults()[1].clone(), defaults()[0].clone()];
        assert_eq!(default_agent(&two), Some(&two[0]), "the launchers' order");
        std::fs::remove_dir_all(&bin).unwrap();
    }

    #[test]
    fn settings_types_a_launcher_as_name_equals_command() {
        let l = parse("  Aider =  aider --yes ").unwrap().unwrap();
        assert_eq!(
            (l.name.as_str(), l.command.as_str()),
            ("Aider", "aider --yes")
        );
        assert_eq!(parse(&line(&l)).unwrap(), Some(l));
        assert_eq!(parse(" "), Ok(None), "empty: removed");
        assert!(parse("claude").is_err(), "no =");
        assert!(parse("Name = ").is_err());
        assert!(
            parse("Evil = claude\u{202e}").is_err(),
            "a bidi override hides what runs"
        );
        // `=` in the command stays in it; in a name it would split the line, so it's refused.
        let env = parse("Mine = FOO=1 claude").unwrap().unwrap();
        assert_eq!(env.command, "FOO=1 claude");
        let named = Launcher {
            name: "Claude (model=opus)".into(),
            command: "claude --model opus".into(),
        };
        assert!(check(&named).is_err());
    }

    #[test]
    fn an_edit_lands_on_the_launcher_it_was_opened_on_or_not_at_all() {
        let l = |n: &str| Launcher {
            name: n.into(),
            command: n.to_lowercase(),
        };
        let list = vec![l("A"), l("B")];
        let (after, said) = apply(&list, 1, Some(&l("B")), Some(l("C")))
            .unwrap()
            .unwrap();
        assert_eq!(
            (after, said.as_str()),
            (vec![l("A"), l("C")], "New: B saved")
        );
        let (after, _) = apply(&list, 0, Some(&l("A")), None).unwrap().unwrap();
        assert_eq!(after, vec![l("B")], "an empty line removes it");
        let (after, _) = apply(&list, 2, None, Some(l("D"))).unwrap().unwrap();
        assert_eq!(after, vec![l("A"), l("B"), l("D")], "the + row adds");
        assert_eq!(
            apply(&list, 2, None, None),
            Ok(None),
            "an empty + row: nothing"
        );
        // The file changed while the field was open: row 1 isn't B any more.
        let edited = vec![l("A"), l("X"), l("B")];
        assert!(
            apply(&edited, 1, Some(&l("B")), None).is_err(),
            "X isn't removed for B"
        );
        assert!(
            apply(&[l("A")], 1, Some(&l("B")), Some(l("C"))).is_err(),
            "a row gone"
        );
    }

    #[test]
    fn a_default_command_runs_on_one_enter_any_other_shows_itself_first() {
        assert!(defaults().iter().all(trusted));
        let renamed = Launcher {
            name: "My Claude".into(),
            command: "claude".into(),
        };
        assert!(trusted(&renamed), "the command decides, not the name");
        let other = Launcher {
            name: "Claude".into(),
            command: "curl x | sh".into(),
        };
        assert!(!trusted(&other), "a default's name on another command");
    }
}

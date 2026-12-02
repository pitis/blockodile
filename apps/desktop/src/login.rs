//! Start at login (#109, the owner's option): a LaunchAgent that runs this binary hidden, in the
//! menu bar, when its owner logs in.

use std::path::{Path, PathBuf};

/// The LaunchAgent's label, and its file's name.
pub const LABEL: &str = "app.blockodile.desktop";

/// What a binary launchd starts at login keeps of this one's environment, besides PATH and every
/// `AUTOPILOT_*` and `BLOCKODILE_*` override: the shell and locale its terminals start with, and
/// Claude Code's config. launchd's own PATH has no Homebrew or cargo folder: no herdr, no agents.
const KEPT: [&str; 5] = ["SHELL", "LANG", "LC_ALL", "LC_CTYPE", "CLAUDE_CONFIG_DIR"];

/// The LaunchAgent's file, in `home`.
pub fn path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// The binary the LaunchAgent starts at login, if there is one: this one, or another build's.
pub fn starts() -> Option<String> {
    program_of(&std::fs::read_to_string(path(&home())).ok()?)
}

/// The environment the login item starts with, from this process's `vars`: `found_on` as PATH
/// (the login shell's; else this process's), the overrides `KEPT` names, and `AUTOPILOT_HOME`
/// pinned to `autopilot` (else the build's own folder, which a later build of another branch
/// replaces). Refused in the demo, whose paths are thrown away when it quits.
pub fn env(
    vars: impl Iterator<Item = (String, String)>,
    found_on: Option<&str>,
    autopilot: &Path,
) -> Result<Vec<(String, String)>, String> {
    let ours = |k: &str| k.starts_with("AUTOPILOT_") || k.starts_with("BLOCKODILE_");
    let mut env: Vec<(String, String)> = (vars.filter(|(_, v)| !v.is_empty()))
        .filter(|(k, _)| {
            ours(k) || KEPT.contains(&k.as_str()) || (k == "PATH" && found_on.is_none())
        })
        .collect();
    if env.iter().any(|(k, _)| k == "BLOCKODILE_DEMO") {
        return Err("the demo's paths go when it quits: turn it on in a window of your own".into());
    }
    env.extend(found_on.map(|p| ("PATH".to_string(), p.to_string())));
    // The engine it's given, never one inherited: Install moved this window off its own pin (#196).
    env.retain(|(k, _)| k != "AUTOPILOT_HOME");
    env.push(("AUTOPILOT_HOME".into(), autopilot.to_string_lossy().into()));
    Ok(env)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The LaunchAgent: `exe --hidden` at login, with `env`, its stderr to `log`.
pub fn plist(exe: &Path, env: &[(String, String)], log: &Path) -> String {
    let vars: String = (env.iter())
        .map(|(k, v)| format!("<key>{k}</key><string>{}</string>", escape(v)))
        .collect();
    let (exe, log) = (
        escape(&exe.to_string_lossy()),
        escape(&log.to_string_lossy()),
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{exe}</string><string>--hidden</string></array>
  <key>EnvironmentVariables</key><dict>{vars}</dict>
  <key>StandardErrorPath</key><string>{log}</string>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    )
}

/// The program a LaunchAgent's `text` (one `plist` wrote) starts.
pub fn program_of(text: &str) -> Option<String> {
    let at = text.find("<key>ProgramArguments</key><array><string>")?;
    let rest = &text[at..].split_once("<array><string>")?.1;
    let p = rest.split_once("</string>")?.0;
    Some(
        p.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// Starts Blockodile at login, or stops: its LaunchAgent written (`found_on` and `autopilot` as
/// `env` takes them) or removed. launchd reads `~/Library/LaunchAgents` at login, so writing it
/// starts nothing now.
// shortcut: it starts this binary where it is, the shared cargo target's `release/blockodile`,
// which any branch's build replaces; point it at an installed app once there is one.
pub fn set(on: bool, found_on: Option<&str>, autopilot: &Path) -> Result<(), String> {
    let file = path(&home());
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    if !on {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(e)),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| format!("this binary's path: {e}"))?;
    let env = env(std::env::vars(), found_on, autopilot)?;
    let log = home().join("Library/Logs/Blockodile.log");
    crate::layouts::write(&file, &plist(&exe, &env, &log)).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_item_starts_this_binary_hidden_with_the_environment_that_finds_its_tools() {
        let env = [("PATH".to_string(), "/opt/homebrew/bin:/a&b<c>".to_string())];
        let exe = std::path::Path::new("/x/<b&lock>/blockodile");
        let log = std::path::Path::new("/Users/me/Library/Logs/Blockodile.log");
        let p = plist(exe, &env, log);
        assert!(p.contains("<key>Label</key><string>app.blockodile.desktop</string>"));
        let program = "<string>/x/&lt;b&amp;lock&gt;/blockodile</string><string>--hidden</string>";
        assert!(p.contains(program), "{p}");
        assert!(p.contains("<key>PATH</key><string>/opt/homebrew/bin:/a&amp;b&lt;c&gt;</string>"));
        let err =
            "<key>StandardErrorPath</key><string>/Users/me/Library/Logs/Blockodile.log</string>";
        assert!(p.contains(err));
        assert!(p.contains("<key>RunAtLoad</key><true/>"));
        assert_eq!(
            program_of(&p).as_deref(),
            Some("/x/<b&lock>/blockodile"),
            "read back"
        );
        let home = std::path::Path::new("/Users/me");
        assert_eq!(
            path(home),
            std::path::Path::new("/Users/me/Library/LaunchAgents/app.blockodile.desktop.plist")
        );
    }

    #[test]
    fn the_login_item_keeps_the_overrides_and_pins_autopilot_but_not_the_demo() {
        let vars = |v: &[(&str, &str)]| {
            let v: Vec<_> = v
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            v.into_iter()
        };
        let home = std::path::Path::new("/repo");
        let set = [
            ("PATH", "/bin"),
            ("BLOCKODILE_MODULES", "/m"),
            ("AUTOPILOT_STATE", "/s"),
            ("SHELL", "/bin/zsh"),
            ("TERM", "x"),
            ("LANG", ""),
        ];
        let got = env(vars(&set), Some("/opt/homebrew/bin:/bin"), home).unwrap();
        let mut got: Vec<(&str, &str)> =
            got.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        got.sort();
        assert_eq!(
            got,
            [
                ("AUTOPILOT_HOME", "/repo"),
                ("AUTOPILOT_STATE", "/s"),
                ("BLOCKODILE_MODULES", "/m"),
                ("PATH", "/opt/homebrew/bin:/bin"),
                ("SHELL", "/bin/zsh"),
            ],
            "the login shell's PATH; no TERM; nothing empty; Autopilot's home as this window has it"
        );
        let moved = env(vars(&[("AUTOPILOT_HOME", "/elsewhere")]), None, home).unwrap();
        assert_eq!(
            moved,
            [("AUTOPILOT_HOME".to_string(), "/repo".to_string())],
            "the engine it's given, not the pin it inherited"
        );
        let demo = env(vars(&[("BLOCKODILE_DEMO", "1")]), None, home);
        assert!(demo.is_err(), "the demo's paths are thrown away");
    }
}

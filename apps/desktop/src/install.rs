//! Installing Blockodile from the window (#196): `blockodile apply` as root behind macOS's own
//! password dialog, with the CLI this checkout built and the Node on the user's PATH (the owner,
//! 2026-11-15: the Mac's own Node, not one shipped in the app). What runs and what it said, here;
//! running it, in `settings_view.rs`.

use std::path::{Path, PathBuf};

/// Where `sudo blockodile apply` installs, root-owned.
pub fn dir() -> PathBuf {
    PathBuf::from(match cfg!(target_os = "macos") {
        true => "/Library/Application Support/Blockodile",
        false => "/opt/blockodile",
    })
}

/// The CLI this checkout built (`make app` builds it), which `apply` installs with the engine beside
/// it, as the window already runs this checkout's engine.
pub fn bundle() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cli/dist/blockodile.mjs"
    ))
}

/// Where `apply` registers the browser extension's native-messaging host with Chrome.
pub const CHROME_HOST: &str =
    "/Library/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json";

/// The built browser extension, for Chrome's Load unpacked: the app bundle's copy (`make-app.sh`),
/// else this checkout's build.
pub fn extension_dir() -> PathBuf {
    extension_dir_of(std::env::current_exe().ok().as_deref())
}

/// `extension_dir` for the binary at `exe`: `<exe>/../../Resources/extension` when it's there.
fn extension_dir_of(exe: Option<&Path>) -> PathBuf {
    (exe.and_then(|e| e.parent()?.parent()))
        .map(|contents| contents.join("Resources/extension"))
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .with_file_name("extension")
                .join(".output/chrome-mv3")
        })
}

/// The waits Install ends (autopilot.sh's `policy_why`): not installed, an older install, one
/// whose policy isn't applied, or a lock left behind. Not a broken rules.json.
pub fn fixes(why: &str) -> bool {
    [
        "Blockodile isn't installed",
        "the installed Blockodile is older",
        "Blockodile's policy isn't applied",
        "the policy locks hooks",
    ]
    .iter()
    .any(|w| why.starts_with(w))
}

/// Health's words for the states Install ends (`offers`).
pub const NOT_INSTALLED: &str = "Not installed";
pub const NOT_APPLIED: &str = "Not applied";
pub const OLDER: &str = "Installed from an older build: Install updates it";
/// A status that failed or can't be read: a broken install, which `apply` rewrites.
const FAILED: &str = "blockodile status failed: ";
const UNREADABLE: &str = "blockodile status can't be read: Install again, or run it in a terminal";
/// `applied` reads Claude Code's managed hook only: without Claude Code, Install can't set it.
pub const NO_CLAUDE: &str = "Claude Code isn't on this Mac: the hook is read from its settings";

/// Health's Policy hook row from the installed CLI's `status --json`: Ok(None) when there is no
/// CLI, Err when it's there but its status failed (a broken install).
pub fn health(status: &Result<Option<String>, String>) -> Result<String, String> {
    let status = match status {
        Err(why) => return Err(format!("{FAILED}{why}")),
        Ok(None) => return Err(NOT_INSTALLED.into()),
        Ok(Some(s)) => s,
    };
    let s: serde_json::Value = serde_json::from_str(status).map_err(|_| UNREADABLE.to_string())?;
    if let Some(e) = s["localRulesError"].as_str() {
        return Err(format!("This Mac's rules.json can't be read: {e}"));
    }
    match s["applied"].as_bool() {
        None => Err(OLDER.into()),
        Some(true) => Ok("Applied".into()),
        Some(false)
            if !(s["agents"].as_array()).is_some_and(|a| a.contains(&"claude-code".into())) =>
        {
            Err(NO_CLAUDE.into())
        }
        Some(false) => Err(NOT_APPLIED.into()),
    }
}

/// Whether Install ends what Health found: not for a broken rules.json or no Claude Code, where it
/// would ask for the password and change nothing.
pub fn offers(health: &Result<String, String>) -> bool {
    matches!(health, Err(e) if [NOT_INSTALLED, NOT_APPLIED, OLDER, UNREADABLE].contains(&e.as_str())
        || e.starts_with(FAILED))
}

/// What `apply` and `agent install` said that the footer should carry: what they left alone or
/// didn't find. Their other lines (each file written) are routine.
pub fn notes(out: &str) -> Vec<String> {
    let said = [
        "no agents found",
        "no Autopilot engine",
        "not linked ",
        "kept ",
    ];
    (out.split(['\n', '\r']).map(str::trim))
        .filter(|l| said.iter().any(|w| l.starts_with(w)))
        .map(String::from)
        .collect()
}

/// The Node binary itself, from what it says of itself (`process.version`, then `process.execPath`):
/// a shim (Volta, asdf, mise) finds its Node through HOME, which root runs without.
pub fn node_from(said: &str) -> Result<PathBuf, String> {
    let mut lines = said.lines();
    node_ok(lines.next().unwrap_or_default())?;
    (lines.next().map(str::trim).filter(|p| p.starts_with('/')))
        .map(PathBuf::from)
        .ok_or_else(|| "node didn't say where it is".to_string())
}

/// `node --version` as Install needs it: 24 or newer (the CLI's `engines`).
pub fn node_ok(version: &str) -> Result<(), String> {
    let v = version.trim();
    let major = v.trim_start_matches('v').split('.').next();
    match major.and_then(|m| m.parse::<u32>().ok()) {
        Some(m) if m >= 24 => Ok(()),
        _ => Err(format!(
            "Installing needs Node 24 or newer; the node on your PATH is {v:?}"
        )),
    }
}

/// The account's own name, from its record, never `$USER` (env anyone may set).
pub fn user_name() -> Option<String> {
    // SAFETY: getpwuid's record is read before any other call could reuse it.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        (!pw.is_null())
            .then(|| (std::ffi::CStr::from_ptr((*pw).pw_name).to_string_lossy()).into_owned())
    }
}

/// The footer once it ran: installed, what the hook now runs under (`health`), and `notes`.
pub fn done(health: &Result<String, String>, notes: &[String]) -> String {
    let said = match health {
        Ok(h) => format!(
            "Blockodile installed{}",
            h.strip_prefix("Applied").unwrap_or_default()
        ),
        Err(e) => format!("Blockodile installed, but its policy hook: {e}"),
    };
    (std::iter::once(said).chain(notes.iter().cloned()))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The first executable `name` on `path` (the login shell's PATH).
pub fn on_path(name: &str, path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path).map(|d| d.join(name)).find(|p| {
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

/// One word for `sh`, whatever it holds.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The AppleScript that runs `apply` as root after macOS's own password dialog, in an emptied
/// environment (the window's own could carry NODE_OPTIONS or BLOCKODILE_ROOT to a root node): the
/// login shell's PATH, which `apply` finds the agents on as under `sudo`, and SUDO_USER (with
/// SUDO_UID, as `sudo` sets both), which `do shell script` doesn't set: `apply` finds the user's
/// agents in that home.
pub fn script(node: &Path, bundle: &Path, user: &str, uid: u32, path: &str) -> String {
    let cmd = format!(
        "/usr/bin/env -i PATH={} SUDO_USER={} SUDO_UID={uid} {} {} apply",
        quoted(path),
        quoted(user),
        quoted(&node.to_string_lossy()),
        quoted(&bundle.to_string_lossy()),
    );
    let literal = cmd.replace('\\', r"\\").replace('"', "\\\"");
    format!(
        "do shell script \"{literal}\" with administrator privileges with prompt \
         \"Blockodile installs its policy hook for your coding agents.\""
    )
}

/// What a failed `osascript` run says, for the footer; None when the dialog was cancelled, which
/// changes nothing and needs no word.
pub fn failed(stderr: &str) -> Option<String> {
    // osascript wraps the shell's last words: `0:42: execution error: <words> (1)`, its lines maybe
    // split by `\r`. A cancel is its own last line, never the shell's words.
    let line = (stderr.split(['\n', '\r']).map(str::trim))
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    if line.ends_with("(-128)") {
        return None;
    }
    let line = line
        .split_once("execution error: ")
        .map_or(line, |(_, w)| w);
    let line = line.rsplit_once(" (").map_or(line, |(w, _)| w).trim();
    Some(match line {
        "" => "Installing Blockodile failed".into(),
        w => w.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(json: &str) -> Result<String, String> {
        health(&Ok(Some(json.into())))
    }

    #[test]
    fn install_ends_only_the_waits_an_apply_ends() {
        assert!(fixes(
            "Blockodile isn't installed on this machine (/x): run sudo blockodile apply"
        ));
        assert!(fixes(
            "the installed Blockodile is older than this check: run sudo blockodile apply from a newer build"
        ));
        assert!(fixes(
            "Blockodile's policy isn't applied on this machine: run sudo blockodile apply"
        ));
        assert!(
            fixes("the policy locks hooks (lockHooks), which may switch off Autopilot's own guard"),
            "the default never locks them: apply writes it over a lock left behind"
        );
        assert!(!fixes(
            "this machine's rules.json can't be read, so every agent action would be blocked"
        ));
    }

    #[test]
    fn health_says_what_the_installed_cli_says() {
        assert_eq!(health(&Ok(None)), Err(NOT_INSTALLED.into()));
        assert_eq!(
            health(&Err("runtime missing".into())),
            Err("blockodile status failed: runtime missing".into()),
            "a broken install isn't one that isn't there"
        );
        assert_eq!(said(r#"{"applied":true}"#), Ok("Applied".into()));
        assert_eq!(
            said(r#"{"applied":false,"agents":["claude-code"]}"#),
            Err(NOT_APPLIED.into())
        );
        assert!(said("runtime missing").is_err_and(|e| e.contains("can't be read")));
    }

    #[test]
    fn install_is_offered_only_where_it_ends_the_problem() {
        let offered = |json: &str| offers(&said(json));
        assert!(offers(&health(&Ok(None))));
        assert!(offered(r#"{"applied":false,"agents":["claude-code"]}"#));
        assert_eq!(said(r#"{"agents":[]}"#), Err(OLDER.into()));
        assert!(offered(r#"{"agents":[]}"#), "an older CLI has no applied");
        let rules = r#"{"applied":false,"localRulesError":"bad","agents":["claude-code"]}"#;
        assert_eq!(
            said(rules),
            Err("This Mac's rules.json can't be read: bad".into())
        );
        assert!(!offered(rules));
        let none = r#"{"applied":false,"agents":[]}"#;
        assert_eq!(said(none), Err(NO_CLAUDE.into()));
        assert!(!offered(none));
        assert!(
            offers(&health(&Err("runtime missing".into()))),
            "a broken install: apply rewrites node, bundle and wrapper"
        );
        assert!(offers(&said("not json")), "an old CLI's status");
        assert!(!offered(r#"{"applied":true}"#));
        let codex = r#"{"applied":false,"agents":["codex"]}"#;
        assert_eq!(said(codex), Err(NO_CLAUDE.into()));
        assert!(
            !offered(codex),
            "applied reads Claude Code's hook: Install would loop"
        );
    }

    #[test]
    fn the_footer_carries_what_was_left_alone_or_not_found() {
        let out = "wrote /x\nno agents found\nkept /usr/local/bin/blockodile: it is another install\r\nunchanged /y\n";
        assert_eq!(
            notes(out),
            [
                "no agents found",
                "kept /usr/local/bin/blockodile: it is another install"
            ]
        );
        let moved = "kept your config at /h/config.env\ncopied /r/.state into /s (what was there is kept)\n";
        assert_eq!(notes(moved), ["kept your config at /h/config.env"]);
    }

    #[test]
    fn node_is_the_binary_it_runs_never_a_shim() {
        assert_eq!(
            node_from("v24.13.0\n/Users/p/.volta/tools/image/node/24.13.0/bin/node\n"),
            Ok(PathBuf::from(
                "/Users/p/.volta/tools/image/node/24.13.0/bin/node"
            ))
        );
        assert!(node_from("v22.1.0\n/n\n").is_err_and(|e| e.contains("Node 24 or newer")));
        assert!(node_from("v24.0.0\n").is_err(), "no path said");
    }

    #[test]
    fn node_24_or_newer() {
        assert_eq!(node_ok("v24.13.0\n"), Ok(()));
        assert_eq!(node_ok("v25.1.0"), Ok(()));
        assert!(node_ok("v22.11.0").is_err_and(|e| e.contains("Node 24 or newer")));
        assert!(node_ok("").is_err());
    }

    #[test]
    fn the_name_is_the_accounts_own() {
        assert!(user_name().is_some_and(|n| !n.is_empty()));
    }

    #[test]
    fn once_installed_the_footer_says_what_it_runs_under() {
        let says = |status: &str| done(&said(status), &[]);
        assert_eq!(says(r#"{"applied":true}"#), "Blockodile installed");
        assert_eq!(
            says(r#"{"applied":false,"agents":["claude-code"]}"#),
            "Blockodile installed, but its policy hook: Not applied"
        );
        assert_eq!(
            done(&said(r#"{"applied":true}"#), &["no agents found".into()]),
            "Blockodile installed · no agents found"
        );
    }

    #[test]
    fn the_script_empties_the_environment_and_quotes_every_word() {
        let s = script(
            Path::new("/Users/a b/.nvm/node"),
            Path::new("/r/it's/blockodile.mjs"),
            "pitis",
            501,
            "/opt/homebrew/bin:/bin",
        );
        assert_eq!(
            s,
            "do shell script \"/usr/bin/env -i PATH='/opt/homebrew/bin:/bin' SUDO_USER='pitis' \
             SUDO_UID=501 '/Users/a b/.nvm/node' '/r/it'\\\\''s/blockodile.mjs' apply\" with \
             administrator privileges with prompt \
             \"Blockodile installs its policy hook for your coding agents.\""
        );
        // A quote can't end the AppleScript string: it reaches sh as a character.
        assert!(script(Path::new("/n\"x"), Path::new("/b"), "u", 1, "/bin").contains(r#"'/n\"x'"#));
    }

    #[test]
    fn a_failure_says_applys_own_words_and_a_cancel_says_nothing() {
        assert_eq!(
            failed("0:120: execution error: User canceled. (-128)\n"),
            None
        );
        assert_eq!(
            failed(
                "0:88: execution error: blockodile apply: this node can't run from /p (\"x\") (1)\n"
            ),
            Some("blockodile apply: this node can't run from /p (\"x\")".into())
        );
        assert_eq!(failed(""), Some("Installing Blockodile failed".into()));
        assert_eq!(
            failed("0:9: execution error: a line\rapply said (-128) here (1)"),
            Some("apply said (-128) here".into()),
            "the shell's own words are never a cancel; \\r splits lines"
        );
    }

    #[test]
    fn the_extensions_folder_is_the_bundles_else_the_builds() {
        let root =
            std::env::temp_dir().join(format!("blockodile-extension-{}", std::process::id()));
        let contents = root.join("Blockodile.app/Contents");
        let exe = contents.join("MacOS/blockodile");
        let build = "apps/extension/.output/chrome-mv3";
        assert!(
            extension_dir_of(Some(&exe)).ends_with(build),
            "no bundle: the build"
        );
        assert!(extension_dir_of(None).ends_with(build));
        std::fs::create_dir_all(contents.join("Resources/extension")).unwrap();
        assert_eq!(
            extension_dir_of(Some(&exe)),
            contents.join("Resources/extension")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn node_is_found_on_the_login_shells_path() {
        let dir = std::env::temp_dir().join(format!("blockodile-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let node = dir.join("node");
        std::fs::write(&node, "").unwrap();
        let path = format!("/nonexistent:{}", dir.display());
        assert_eq!(on_path("node", &path), None, "not executable");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(on_path("node", &path), Some(node));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

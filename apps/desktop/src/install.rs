//! Installing Blockodile from the window (#196): `blockodile apply` as you, no password, with the
//! CLI this app carries (run from a checkout: the one it built) and the Node on the user's PATH (the owner, 2026-11-15: the Mac's own
//! Node, not one shipped in the app); the opt-in Lock (`apply --lock`) as root behind macOS's own
//! password dialog. What runs and what it said, here; running it, in `settings_view.rs`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Where `blockodile apply` installs, in your own folder (the CLI's `userDir`).
pub fn dir() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    match cfg!(target_os = "macos") {
        true => home.join("Library/Application Support/Blockodile"),
        false => home.join(".local/share/blockodile"),
    }
}

/// The CLI `apply` installs, with the engine beside it: this app bundle's own (`bundle-app.sh`),
/// else the one this checkout built.
pub fn bundle() -> PathBuf {
    bundle_of(std::env::current_exe().ok().as_deref())
}

/// `<exe>/../../Resources/lib`: where an app bundle carries the CLI and the engine, laid out as
/// `apply` installs them.
fn carried(exe: Option<&Path>) -> Option<PathBuf> {
    Some(exe?.parent()?.parent()?.join("Resources/lib"))
}

/// `bundle` for the binary at `exe`.
fn bundle_of(exe: Option<&Path>) -> PathBuf {
    (carried(exe).map(|lib| lib.join("blockodile.mjs")))
        .filter(|f| f.is_file())
        .unwrap_or_else(|| {
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../cli/dist/blockodile.mjs"
            ))
        })
}

/// The engine the app bundle at `exe` carries: the window drives it until you install your own.
pub fn bundled_engine(exe: Option<&Path>) -> Option<PathBuf> {
    (carried(exe).map(|lib| lib.join("agent"))).filter(|d| d.join("autopilot.sh").is_file())
}

/// Whether your install isn't what this app carries, the CLI and the engine file for file: a
/// `brew upgrade` replaces the app, never your install, and a release may change the engine
/// alone. A window run from a checkout carries nothing and says nothing.
pub fn outdated() -> bool {
    outdated_of(std::env::current_exe().ok().as_deref(), &dir())
}

/// `outdated` for the binary at `exe` and the install in `install`.
fn outdated_of(exe: Option<&Path>, install: &Path) -> bool {
    let installed = install.join("lib");
    // No install to compare: its status says so (`health`).
    installed.join("blockodile.mjs").is_file()
        && carried(exe).is_some_and(|app| differs(&app, &installed))
}

/// Whether a file under `app` is missing from `installed`, or isn't the same bytes there.
fn differs(app: &Path, installed: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(app) else {
        return false;
    };
    entries.flatten().any(|e| {
        let (app, installed) = (e.path(), installed.join(e.file_name()));
        match app.is_dir() {
            true => differs(&app, &installed),
            false => std::fs::read(&app).ok() != std::fs::read(&installed).ok(),
        }
    })
}

/// When this window's binary on disk was written: an install over the app writes a new one.
pub fn written() -> Option<SystemTime> {
    written_of(&std::env::current_exe().ok()?)
}

/// `written` for the binary at `exe`, in an app bundle only: a window run from a checkout runs the
/// build folder every worktree shares, which another's `make desktop` rewrites.
fn written_of(exe: &Path) -> Option<SystemTime> {
    exe.to_string_lossy()
        .contains(".app/Contents/MacOS/")
        .then_some(())?;
    std::fs::metadata(exe).and_then(|m| m.modified()).ok()
}

/// What a window says when the binary on disk isn't the one it started from (#19: after an install,
/// yesterday's window ran a day unnoticed): changed, or gone (moved, deleted, mid-install). Nothing
/// without a time at start: there's nothing to compare.
pub fn newer_app(started: Option<SystemTime>, now: Option<SystemTime>) -> Option<&'static str> {
    (started.is_some() && started != now).then_some(
        "This window's app changed on disk since it started: quit it (⌘Q) and open it again",
    )
}

/// Where `apply` registers the browser extension's native-messaging host with your Chrome.
pub fn chrome_host() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    home.join(
        "Library/Application Support/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json",
    )
}

/// The built browser extension, for Chrome's Load unpacked: the app bundle's copy (`bundle-app.sh`),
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

/// The waits Install ends (autopilot.sh's `policy_why`): not installed, or an older install. Not a
/// broken rules.json, nor a Lock's settings, which only the Lock (root) writes.
pub fn fixes(why: &str) -> bool {
    [
        "Blockodile isn't installed",
        "the installed Blockodile is older",
    ]
    .iter()
    .any(|w| why.starts_with(w))
}

/// Health's words for the states Install ends (`offers`).
pub const NOT_INSTALLED: &str = "Not installed";
pub const NOT_APPLIED: &str = "Not applied";
pub const OLDER: &str = "Installed from an older build: Install updates it";
/// Your settings turn every hook off: Install merges the hook in and that key out.
pub const HOOK_OFF: &str = "disableAllHooks is on in ~/.claude/settings.json: Install turns it off";
/// A status that failed or can't be read: a broken install, which `apply` rewrites.
const FAILED: &str = "blockodile status failed: ";
const UNREADABLE: &str = "blockodile status can't be read: Install again, or run it in a terminal";
/// `userHook` reads Claude Code's own settings: without Claude Code, Install doesn't write them.
pub const NO_CLAUDE: &str = "Claude Code isn't on this Mac: the hook is read from its settings";

/// Health's Policy hook row from the installed CLI's `status --json`: Ok(None) when there is no
/// CLI, Err when it's there but its status failed (a broken install). `older` (`outdated`): an
/// install that answers is still an older build.
pub fn health(status: &Result<Option<String>, String>, older: bool) -> Result<String, String> {
    let status = match status {
        Err(why) => return Err(format!("{FAILED}{why}")),
        Ok(None) => return Err(NOT_INSTALLED.into()),
        Ok(Some(_)) if older => return Err(OLDER.into()),
        Ok(Some(s)) => s,
    };
    let s: serde_json::Value = serde_json::from_str(status).map_err(|_| UNREADABLE.to_string())?;
    if let Some(e) = s["localRulesError"].as_str() {
        return Err(format!("This Mac's rules.json can't be read: {e}"));
    }
    match s["userHook"].as_str() {
        None => Err(OLDER.into()),
        Some("off") => Err(HOOK_OFF.into()),
        Some("on") => Ok(match (s["locked"] == true, s["lockCurrent"] == true) {
            (false, _) => "Applied",
            (true, true) => "Applied and locked",
            (true, false) => {
                "Applied; the Lock is from an older build: Lock again in Settings → Safety"
            }
        }
        .into()),
        _ if !(s["agents"].as_array()).is_some_and(|a| a.contains(&"claude-code".into())) => {
            Err(NO_CLAUDE.into())
        }
        _ => Err(NOT_APPLIED.into()),
    }
}

/// The Lock as the installed CLI says it is: Safety's button locks, unlocks, or locks again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lock {
    #[default]
    Off,
    On,
    /// Locked by an older build: its root-owned CLI isn't yours (`lockCurrent`).
    Stale,
}

pub fn lock(status: &Result<Option<String>, String>) -> Lock {
    let s = (status.as_ref().ok().and_then(Option::as_deref))
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
    match s.map(|s| (s["locked"] == true, s["lockCurrent"] == true)) {
        Some((true, true)) => Lock::On,
        Some((true, false)) => Lock::Stale,
        _ => Lock::Off,
    }
}

/// Whether Install ends what Health found: not for a broken rules.json or no Claude Code, where it
/// would change nothing.
pub fn offers(health: &Result<String, String>) -> bool {
    matches!(health, Err(e) if [NOT_INSTALLED, NOT_APPLIED, OLDER, HOOK_OFF, UNREADABLE].contains(&e.as_str())
        || e.starts_with(FAILED))
}

/// What `apply` and `agent install` said that the footer should carry: what they left alone,
/// changed in your settings or didn't find, and what an agent needs from you. Their other lines
/// (each file written) are routine.
pub fn notes(out: &str) -> Vec<String> {
    let said = [
        "no agents found",
        "no Autopilot engine",
        "not linked ",
        "kept ",
        "not changed ",
        "not registered ",
        "turned disableAllHooks off",
        "Codex runs a hook",
        "not on your PATH",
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

/// The AppleScript that runs the CLI with `args` (`apply --lock`, `apply --unlock`) as root after
/// macOS's own password dialog saying `prompt`, in an emptied environment (the window's own could
/// carry NODE_OPTIONS or BLOCKODILE_ROOT to a root node): the login shell's PATH, which `apply`
/// finds the agents on as under `sudo`, and SUDO_USER (with SUDO_UID, as `sudo` sets both), which
/// `do shell script` doesn't set: `apply` finds the user's agents in that home.
pub fn script(
    node: &Path,
    bundle: &Path,
    user: &str,
    uid: u32,
    path: &str,
    args: &str,
    prompt: &str,
) -> String {
    let cmd = format!(
        "/usr/bin/env -i PATH={} SUDO_USER={} SUDO_UID={uid} {} {} {args}",
        quoted(path),
        quoted(user),
        quoted(&node.to_string_lossy()),
        quoted(&bundle.to_string_lossy()),
    );
    let literal = cmd.replace('\\', r"\\").replace('"', "\\\"");
    format!("do shell script \"{literal}\" with administrator privileges with prompt \"{prompt}\"")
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
        "" => "Blockodile's apply failed".into(),
        w => w.to_string(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_window_older_than_the_app_on_disk_says_so() {
        let then = std::time::UNIX_EPOCH;
        let later = then + std::time::Duration::from_secs(1);
        assert_eq!(newer_app(Some(then), Some(then)), None, "the same binary");
        let says = newer_app(Some(then), Some(later)).unwrap();
        assert!(
            says.contains("quit it") && says.contains("open it again"),
            "{says}"
        );
        assert_eq!(
            newer_app(Some(then), None),
            Some(says),
            "moved, deleted or mid-install"
        );
        assert_eq!(newer_app(None, Some(later)), None, "not known at start");

        let dir = std::env::temp_dir().join(format!("bk-written-{}", std::process::id()));
        let app = dir.join("Blockodile.app/Contents/MacOS/blockodile");
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(&app, "").unwrap();
        std::fs::write(dir.join("blockodile"), "").unwrap();
        assert!(written_of(&app).is_some(), "an app's binary");
        assert_eq!(
            written_of(&dir.join("blockodile")),
            None,
            "a build folder's: never told"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    use super::*;

    fn said(json: &str) -> Result<String, String> {
        health(&Ok(Some(json.into())), false)
    }

    #[test]
    fn install_ends_only_the_waits_an_apply_ends() {
        assert!(fixes(
            "Blockodile isn't installed on this machine (/x): run blockodile apply"
        ));
        assert!(fixes(
            "the installed Blockodile is older than this check: run blockodile apply from a newer build"
        ));
        for not in [
            "Claude Code's managed settings switch off the hooks a run carries (allowManagedHooksOnly or disableAllHooks): change them, or run sudo blockodile apply --lock to put the default's in their place",
            "this machine's rules.json can't be read, so every agent action would be blocked: see blockodile status",
            "Blockodile's status can't be read (autopilot.log has its error)",
        ] {
            assert!(!fixes(not), "{not}");
        }
    }

    #[test]
    fn health_says_what_the_installed_cli_says() {
        assert_eq!(health(&Ok(None), false), Err(NOT_INSTALLED.into()));
        assert_eq!(
            health(&Err("runtime missing".into()), false),
            Err("blockodile status failed: runtime missing".into()),
            "a broken install isn't one that isn't there"
        );
        let on = r#"{"userHook":"on","locked":false,"agents":["claude-code"]}"#;
        assert_eq!(said(on), Ok("Applied".into()));
        assert_eq!(
            said(r#"{"userHook":"on","locked":true,"lockCurrent":true}"#),
            Ok("Applied and locked".into())
        );
        assert_eq!(
            said(r#"{"userHook":"on","locked":true,"lockCurrent":false}"#),
            Ok("Applied; the Lock is from an older build: Lock again in Settings → Safety".into())
        );
        assert_eq!(
            said(r#"{"userHook":"off","agents":["claude-code"]}"#),
            Err("disableAllHooks is on in ~/.claude/settings.json: Install turns it off".into())
        );
        assert_eq!(
            said(r#"{"userHook":"missing","agents":["claude-code"]}"#),
            Err(NOT_APPLIED.into())
        );
        assert_eq!(
            said(r#"{"userHook":"missing","agents":["codex"]}"#),
            Err(NO_CLAUDE.into())
        );
        assert_eq!(
            said(r#"{"applied":true}"#),
            Err(OLDER.into()),
            "a CLI from before your own hook"
        );
        assert!(said("runtime missing").is_err_and(|e| e.contains("can't be read")));
        let lock_of = |s: &str| lock(&Ok(Some(s.into())));
        assert_eq!(
            lock_of(r#"{"userHook":"on","locked":true,"lockCurrent":true}"#),
            Lock::On
        );
        assert_eq!(
            lock_of(r#"{"userHook":"on","locked":true,"lockCurrent":false}"#),
            Lock::Stale,
            "Health says Lock again: Safety must offer it"
        );
        assert_eq!(lock_of(on), Lock::Off);
        assert_eq!(lock(&Ok(None)), Lock::Off);
    }

    #[test]
    fn install_is_offered_only_where_it_ends_the_problem() {
        let offered = |json: &str| offers(&said(json));
        assert!(offers(&health(&Ok(None), false)));
        assert!(offered(
            r#"{"userHook":"missing","agents":["claude-code"]}"#
        ));
        assert!(offered(r#"{"userHook":"off","agents":["claude-code"]}"#));
        assert_eq!(said(r#"{"agents":[]}"#), Err(OLDER.into()));
        assert!(offered(r#"{"agents":[]}"#), "an older CLI has no userHook");
        let rules = r#"{"userHook":"missing","localRulesError":"bad","agents":["claude-code"]}"#;
        assert_eq!(
            said(rules),
            Err("This Mac's rules.json can't be read: bad".into())
        );
        assert!(!offered(rules));
        let none = r#"{"userHook":"missing","agents":[]}"#;
        assert_eq!(said(none), Err(NO_CLAUDE.into()));
        assert!(!offered(none));
        assert!(
            offers(&health(&Err("runtime missing".into()), false)),
            "a broken install: apply rewrites node, bundle and wrapper"
        );
        assert!(offers(&said("not json")), "an old CLI's status");
        assert!(!offered(r#"{"userHook":"on"}"#));
        let codex = r#"{"userHook":"missing","agents":["codex"]}"#;
        assert_eq!(said(codex), Err(NO_CLAUDE.into()));
        assert!(
            !offered(codex),
            "userHook reads Claude Code's settings: Install would loop"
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
        // What apply left alone in your settings, and what an agent needs from you: else Install
        // loops on "Not applied" with no reason, and Codex skips the hook unsaid.
        let settings = "not changed /h/.claude/settings.json: it isn't JSON Blockodile can read\n\
            not registered /h/Chrome/app.blockodile.host.json: /h/Chrome is not owned by you or root\n\
            turned disableAllHooks off in /h/.claude/settings.json\n\
            Codex runs a hook from your settings only once you trust it: open /hooks in Codex and trust Blockodile's.\n\
            not on your PATH: /h/.local/bin (add it in your shell's profile to type blockodile)\n";
        assert_eq!(notes(settings).len(), 5);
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
        assert_eq!(says(r#"{"userHook":"on"}"#), "Blockodile installed");
        assert_eq!(
            says(r#"{"userHook":"on","locked":true,"lockCurrent":false}"#),
            "Blockodile installed; the Lock is from an older build: Lock again in Settings → Safety"
        );
        assert_eq!(
            says(r#"{"userHook":"missing","agents":["claude-code"]}"#),
            "Blockodile installed, but its policy hook: Not applied"
        );
        assert_eq!(
            done(&said(r#"{"userHook":"on"}"#), &["no agents found".into()]),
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
            "apply --lock",
            "Blockodile locks its policy hook for your coding agents.",
        );
        assert_eq!(
            s,
            "do shell script \"/usr/bin/env -i PATH='/opt/homebrew/bin:/bin' SUDO_USER='pitis' \
             SUDO_UID=501 '/Users/a b/.nvm/node' '/r/it'\\\\''s/blockodile.mjs' apply --lock\" with \
             administrator privileges with prompt \
             \"Blockodile locks its policy hook for your coding agents.\""
        );
        // A quote can't end the AppleScript string: it reaches sh as a character.
        let quote = script(
            Path::new("/n\"x"),
            Path::new("/b"),
            "u",
            1,
            "/bin",
            "apply",
            "p",
        );
        assert!(quote.contains(r#"'/n\"x'"#));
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
        assert_eq!(failed(""), Some("Blockodile's apply failed".into()));
        assert_eq!(
            failed("0:9: execution error: a line\rapply said (-128) here (1)"),
            Some("apply said (-128) here".into()),
            "the shell's own words are never a cancel; \\r splits lines"
        );
    }

    // The CLI's own paths (`userDir`, `nativeHostManifestPath`): the window looks where apply wrote.
    #[cfg(target_os = "macos")]
    #[test]
    fn your_install_and_chromes_host_are_in_your_home() {
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
        assert_eq!(dir(), home.join("Library/Application Support/Blockodile"));
        assert_eq!(
            chrome_host(),
            home.join(
                "Library/Application Support/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json"
            )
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
    fn the_cli_and_engine_are_the_bundles_else_the_checkouts() {
        let root = std::env::temp_dir().join(format!("blockodile-bundle-{}", std::process::id()));
        let contents = root.join("Blockodile.app/Contents");
        let exe = contents.join("MacOS/blockodile");
        let checkout = "cli/dist/blockodile.mjs";
        assert!(
            bundle_of(Some(&exe)).ends_with(checkout),
            "no bundle: the checkout's"
        );
        assert!(bundle_of(None).ends_with(checkout));
        assert_eq!(bundled_engine(Some(&exe)), None);
        assert_eq!(bundled_engine(None), None);
        let lib = contents.join("Resources/lib");
        std::fs::create_dir_all(lib.join("agent")).unwrap();
        assert_eq!(
            bundled_engine(Some(&exe)),
            None,
            "a folder without autopilot.sh"
        );
        std::fs::write(lib.join("blockodile.mjs"), "").unwrap();
        std::fs::write(lib.join("agent/autopilot.sh"), "").unwrap();
        assert_eq!(bundle_of(Some(&exe)), lib.join("blockodile.mjs"));
        assert_eq!(bundled_engine(Some(&exe)), Some(lib.join("agent")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_install_unlike_what_the_app_carries_is_older() {
        let root = std::env::temp_dir().join(format!("blockodile-older-{}", std::process::id()));
        let exe = root.join("Blockodile.app/Contents/MacOS/blockodile");
        let app = root.join("Blockodile.app/Contents/Resources");
        let install = root.join("mine");
        let put = |at: &Path, cli: &str, hook: &str| {
            std::fs::create_dir_all(at.join("lib/agent/hooks")).unwrap();
            std::fs::write(at.join("lib/blockodile.mjs"), cli).unwrap();
            std::fs::write(at.join("lib/agent/hooks/guard.sh"), hook).unwrap();
        };
        put(&app, "cli", "hook");
        // No install to compare: its status says so.
        assert!(!outdated_of(Some(&exe), &install));
        put(&install, "cli", "hook");
        assert!(!outdated_of(Some(&exe), &install), "the same files");
        // What only your install has (nothing today) doesn't make it older.
        std::fs::write(install.join("lib/agent/yours"), "").unwrap();
        assert!(!outdated_of(Some(&exe), &install));
        put(&install, "an older cli", "hook");
        assert!(outdated_of(Some(&exe), &install));
        // A release that changed the engine alone: the CLI is the same bytes.
        put(&install, "cli", "an older hook");
        assert!(outdated_of(Some(&exe), &install));
        std::fs::remove_file(install.join("lib/agent/hooks/guard.sh")).unwrap();
        // A file the app has and you don't.
        assert!(outdated_of(Some(&exe), &install));
        // A window run from a checkout carries nothing to compare.
        let built = root.join("target/release/blockodile");
        assert!(!outdated_of(Some(&built), &install));
        assert!(!outdated_of(None, &install));
        std::fs::remove_dir_all(&root).unwrap();

        let on = Ok(Some(r#"{"userHook":"on","locked":false}"#.to_string()));
        assert_eq!(health(&on, false), Ok("Applied".into()));
        assert_eq!(health(&on, true), Err(OLDER.into()));
        assert!(offers(&health(&on, true)));
        // No install, or a broken one, keeps its own words.
        assert_eq!(health(&Ok(None), true), Err(NOT_INSTALLED.into()));
        assert_eq!(
            health(&Err("runtime missing".into()), true),
            Err("blockodile status failed: runtime missing".into())
        );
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

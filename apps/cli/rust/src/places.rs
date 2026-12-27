//! Where Blockodile and its files are on this Mac.

use crate::js::re;
use crate::local::{env, passwd_home};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const MAC: bool = cfg!(target_os = "macos");

/// The native messaging host's name: the host manifest and the extension's connect call both use it.
pub const NATIVE_HOST: &str = "app.blockodile.host";
/// The one caller the host answers. The extension's `key` pins its ID (core's `extension.ts`).
pub const EXTENSION_ORIGIN: &str = "chrome-extension://fgnmfkhakhajabhcjipchhncbibhfhkg/";

/// An environment variable that is set to something.
pub fn set(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// `$HOME`, else the passwd entry's.
pub fn home() -> PathBuf {
    set("HOME").map_or_else(|| passwd_home().unwrap_or_else(|_| "/".into()), Into::into)
}

/// The invoking user's home: under sudo, the user who ran it (root's own home holds nothing of theirs).
pub fn user_home() -> PathBuf {
    env("SUDO_USER")
        .filter(|u| re!(r"^[\w.-]+$").test(u))
        .map_or_else(home, |u| {
            Path::new(if MAC { "/Users" } else { "/home" }).join(u)
        })
}

/// The filesystem root `apply` writes under. `BLOCKODILE_ROOT` exists for tests.
pub fn root_dir() -> PathBuf {
    std::env::var_os("BLOCKODILE_ROOT").map_or_else(|| "/".into(), Into::into)
}

/// Your own install: the CLI and the engine, in a folder you own (`blockodile apply`, no sudo).
pub fn user_dir() -> PathBuf {
    user_home().join(if MAC {
        "Library/Application Support/Blockodile"
    } else {
        ".local/share/blockodile"
    })
}

/// The Lock's root-owned folder (`sudo blockodile apply --lock`), as the real system names it: see
/// `under`.
pub fn lock_dir() -> &'static Path {
    Path::new(if MAC {
        "/Library/Application Support/Blockodile"
    } else {
        "/opt/blockodile"
    })
}

/// `path`, an absolute one, under `root`.
pub fn under(root: &Path, path: &Path) -> PathBuf {
    root.join(path.strip_prefix("/").unwrap_or(path))
}

/// Where Autopilot's engine is installed: beside the CLI's program, as `../blockodile` tells it.
pub fn engine_dir() -> PathBuf {
    user_dir().join("lib/agent")
}

pub fn engine() -> PathBuf {
    engine_dir().join("autopilot.sh")
}

/// The command as others start it: the launcher, never the program behind it.
pub fn launcher() -> PathBuf {
    user_dir().join("bin/blockodile")
}

/// Where the installed engine keeps your files (autopilot.sh's own defaults when installed).
pub fn agent_config() -> PathBuf {
    home().join(".config/blockodile/config.env")
}

pub fn agent_state() -> PathBuf {
    home().join(".local/state/blockodile")
}

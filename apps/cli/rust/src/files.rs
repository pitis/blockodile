//! `packages/core/src/files.ts`: protected-file patterns.

use crate::js::{self, Cache, Result, UnitRe};

/// Protected whatever the policy says.
pub const BUILT_IN_PROTECTED: &str = "~/.blockodile/**";

thread_local!(static COMPILED: Cache<UnitRe> = Cache::default());

/// `*` within one name, `**` across folders (`**/` also matches no folder).
fn to_re(glob: &str) -> Result<UnitRe> {
    // A folder pattern (`~/.ssh/`) means everything in it; repeated `**/` would backtrack.
    let mut glob = if glob.ends_with('/') {
        format!("{glob}**")
    } else {
        glob.to_string()
    };
    while glob.contains("**/**/") {
        glob = glob.replace("**/**/", "**/");
    }
    // ...and the folder itself: `tar -czf - ~/.ssh` names no file inside it.
    let (mut rest, folder) = match glob.strip_suffix("/**") {
        Some(rest) => (rest, "(?:/.*)?"),
        None => (glob.as_str(), ""),
    };
    let mut out = String::new();
    while let Some(c) = rest.chars().next() {
        let len = if rest.starts_with("**/") {
            out.push_str("(?:.*/)?");
            3
        } else if rest.starts_with("**") {
            out.push_str(".*");
            2
        } else if c == '*' {
            out.push_str("[^/]*");
            1
        } else {
            js::escape_re(&mut out, c);
            c.len_utf8()
        };
        rest = &rest[len..];
    }
    // Case-insensitive on every platform: macOS opens `.ENV` as `.env`.
    UnitRe::new(&format!("^{out}{folder}$"), "i")
}

/// `~/x` with the home in it, without the home's trailing slashes.
pub fn in_home(pattern: &str, home: &str) -> Option<String> {
    Some(format!(
        "{}/{}",
        home.trim_end_matches('/'),
        pattern.strip_prefix("~/")?
    ))
}

/// Does `path` (absolute, symlinks resolved by the caller) match `pattern`? A relative pattern with
/// a `/` (`config/master.key`) is a path suffix at any depth, as Claude Code's native rule reads it.
pub fn file_matches(pattern: &str, path: &str, home: &str) -> Result<bool> {
    let test = |glob: &str, path: &str| {
        COMPILED
            .with(|c| c.get(glob, || to_re(glob)))
            .map(|re| re.test(path))
    };
    if !pattern.contains('/') {
        return test(pattern, path.rsplit('/').next().unwrap_or_default());
    }
    if let Some(full) = in_home(pattern, home) {
        return test(&full, path);
    }
    if pattern.starts_with('/') {
        return test(pattern, path);
    }
    test(
        &format!("**/{}", pattern.strip_prefix("./").unwrap_or(pattern)),
        path,
    )
}

//! Settings → General's Health, after blockodile.dev's /docs/troubleshooting: what the window needs on
//! this machine and what is wrong with it. The docs' herdr display settings don't apply here: the
//! window streams each pane's contents, never herdr's own tab bar or sidebar.

/// The oldest herdr the docs support.
const MIN_HERDR: [u32; 3] = [0, 9, 0];

/// The docs' install command (the fix copies it: a button doesn't pipe a script into a shell unseen).
pub const INSTALL_HERDR: &str = "curl -fsSL https://herdr.dev/install.sh | sh";

/// What `herdr --version` printed (None: herdr didn't run) as Health's Terminals row: its version, or why
/// it needs installing.
pub fn herdr(printed: Option<&str>) -> Result<String, String> {
    let Some(out) = printed else {
        return Err("herdr isn't installed".into());
    };
    let v = out.split_whitespace().last().unwrap_or_default();
    // A preview (`0.9.4-preview.<build>`) is built after its base: compare the base.
    let base = v
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or_default();
    let parts: Vec<u32> = base.split('.').map_while(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return Err(format!(
            "herdr --version said {:?}: not a version",
            out.trim()
        ));
    }
    if parts.as_slice() < MIN_HERDR.as_slice() {
        return Err(format!("herdr {v} is older than 0.9.0"));
    }
    Ok(format!("herdr {v}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn herdr_needs_to_be_there_and_at_least_0_9_0() {
        assert_eq!(herdr(Some("herdr 0.9.5\n")), Ok("herdr 0.9.5".into()));
        assert_eq!(
            herdr(Some("herdr 0.10.0")),
            Ok("herdr 0.10.0".into()),
            "not compared as text"
        );
        assert_eq!(herdr(Some("herdr 1.0.0")), Ok("herdr 1.0.0".into()));
        assert_eq!(
            herdr(Some("herdr 0.8.9")),
            Err("herdr 0.8.9 is older than 0.9.0".into())
        );
        assert_eq!(herdr(None), Err("herdr isn't installed".into()));
        // herdr's preview channel prints its base version with a build after it (herdr's
        // build_info), and a preview is built after its base: it counts as that version.
        assert_eq!(
            herdr(Some("herdr 0.9.4-preview.2026-10-14-fbd2ae23927f")),
            Ok("herdr 0.9.4-preview.2026-10-14-fbd2ae23927f".into())
        );
        assert!(
            herdr(Some("herdr 0.8.9-preview.x"))
                .unwrap_err()
                .contains("older than 0.9.0")
        );
        assert!(
            herdr(Some("command not found"))
                .unwrap_err()
                .contains("not a version")
        );
    }
}

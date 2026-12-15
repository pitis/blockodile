//! The Specs panel (#75; ThinkRail's, the owner's 2026-11-02): every `SPEC.md` in the selected
//! session's project, listed by folder, and the one picked shown. Agents keep them current; you
//! edit one with Edit (`spec_edit.rs`).

use std::io::Read;
use std::path::Path;

use gpui::SharedString;

/// What a file shows at most: 512 KiB, 2,000 lines.
pub const MAX_BYTES: u64 = 512 << 10;
const MAX_LINES: usize = 2000;

/// A spec as drawn: its lines, styled once (not each frame), or why it can't be shown.
pub type Lines = Result<Vec<(Style, SharedString)>, String>;

/// What the panel shows: the project read, its specs (or why there are none), and the one open.
pub struct Shown {
    pub root: String,
    pub found: Result<Vec<String>, String>,
    pub open: Option<(String, Lines)>,
}

/// The project's `SPEC.md` files (paths from `root`, sorted), as git sees them: tracked and
/// untracked, without what `.gitignore` ignores (git filters them: `node_modules` is never
/// listed), and only those still on disk. Specs inside a submodule aren't listed (git can't list
/// a submodule's files with untracked ones).
pub fn find(root: &Path) -> Result<Vec<String>, String> {
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
        ":(glob)**/SPEC.md",
    ];
    let out = crate::board::run("git", &args, root).map_err(|e| match e {
        // Not a broken worktree's "not a git repository: <its gitdir>": git's own words stay for that.
        e if e.contains("not a git repository (or any of the parent directories)") => {
            "No specs: they're found with git, and this folder isn't a git repository".into()
        }
        e => e,
    })?;
    let mut specs: Vec<String> = (out.split('\0'))
        .filter(|p| (*p == "SPEC.md" || p.ends_with("/SPEC.md")) && root.join(p).is_file())
        .map(String::from)
        .collect();
    specs.sort();
    specs.dedup();
    Ok(specs)
}

/// A spec's name in the list: its folder (the project's own: "Project").
pub fn label(path: &str) -> &str {
    match path.strip_suffix("/SPEC.md") {
        Some(folder) => folder,
        None => "Project",
    }
}

/// File `path` under `root`: a regular file only (a symlink could point at `/dev/zero`, or out of
/// the project), its first 512 KiB, and whether it was cut there.
pub fn read(root: &Path, path: &str) -> Result<(String, bool), String> {
    let file = root.join(path);
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    let meta = std::fs::symlink_metadata(&file).map_err(fail)?;
    if !meta.is_file() {
        return Err(format!(
            "{path} isn't a plain file (a link, say): not shown"
        ));
    }
    let mut bytes = Vec::new();
    let f = std::fs::File::open(&file).map_err(fail)?;
    f.take(MAX_BYTES).read_to_end(&mut bytes).map_err(fail)?;
    Ok((
        String::from_utf8_lossy(&bytes).into_owned(),
        meta.len() > MAX_BYTES,
    ))
}

/// Spec `path` as the panel draws it: its styled lines, at most 2,000, with a last line saying
/// when it was cut.
pub fn open(root: &Path, path: &str) -> Lines {
    let (text, cut) = read(root, path)?;
    let all = styled(&text);
    let more = cut || all.len() > MAX_LINES;
    let mut lines: Vec<(Style, SharedString)> = (all.into_iter().take(MAX_LINES))
        .map(|(s, l)| (s, SharedString::from(l.to_string())))
        .collect();
    if more {
        lines.push((Style::Code, "— cut here: the file goes on —".into()));
    }
    Ok(lines)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Heading,
    Code,
    Text,
}

/// Each line with how it's drawn: `#` headings bright, fenced code dim, the rest plain.
pub fn styled(text: &str) -> Vec<(Style, &str)> {
    let mut code = false;
    (text.lines())
        .map(|l| {
            if l.trim_start().starts_with("```") {
                code = !code;
                return (Style::Code, l);
            }
            let style = match () {
                _ if code => Style::Code,
                _ if l.starts_with('#') => Style::Heading,
                _ => Style::Text,
            };
            (style, l)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::run;

    #[test]
    fn specs_are_found_as_git_sees_them() {
        let dir = std::env::temp_dir().join(format!("specs-{}", std::process::id()));
        for d in ["", "apps/desktop", "node_modules/x", "docs"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let git = |a: &[&str]| run("git", a, &dir).unwrap();
        git(&["init", "-q"]);
        std::fs::write(dir.join(".gitignore"), "node_modules/\n").unwrap();
        for f in [
            "SPEC.md",
            "apps/desktop/SPEC.md",
            "node_modules/x/SPEC.md",
            "docs/spec.md",
            "docs/MYSPEC.md",
        ] {
            std::fs::write(dir.join(f), "# s\n").unwrap();
        }
        git(&["add", "SPEC.md"]);
        assert_eq!(
            find(&dir).unwrap(),
            ["SPEC.md", "apps/desktop/SPEC.md"],
            "tracked and untracked; ignored and other names left out"
        );
        assert_eq!(label("SPEC.md"), "Project");
        assert_eq!(label("apps/desktop/SPEC.md"), "apps/desktop");
        assert_eq!(read(&dir, "SPEC.md").unwrap(), ("# s\n".to_string(), false));
        assert_eq!(
            find(&dir.join("apps")).unwrap(),
            ["desktop/SPEC.md"],
            "a project in a subfolder: its own, from itself"
        );
        std::fs::remove_file(dir.join("apps/desktop/SPEC.md")).unwrap();
        assert_eq!(
            find(&dir).unwrap(),
            ["SPEC.md"],
            "gone from disk: not listed"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        assert!(
            find(&dir)
                .unwrap_err()
                .ends_with("this folder isn't a git repository"),
            "said plainly, not as git's fatal"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_spec_is_read_safely_and_cut() {
        let dir = std::env::temp_dir().join(format!("specs-read-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("z")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", dir.join("z/SPEC.md")).unwrap();
        assert!(
            read(&dir, "z/SPEC.md")
                .unwrap_err()
                .contains("isn't a plain file")
        );
        std::fs::write(dir.join("SPEC.md"), "x\n".repeat(400_000)).unwrap();
        let (text, cut) = read(&dir, "SPEC.md").unwrap();
        assert!(cut && text.len() == 512 << 10, "the first 512 KiB");
        let lines = open(&dir, "SPEC.md").unwrap();
        assert_eq!(lines.len(), MAX_LINES + 1, "2,000 lines and a note");
        assert!(lines.last().unwrap().1.contains("cut here"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn headings_and_code_are_told_apart() {
        let s = styled("# Title\ntext\n```\n# not a heading\n```\n## Sub");
        let styles: Vec<Style> = s.iter().map(|(st, _)| *st).collect();
        use Style::*;
        assert_eq!(styles, [Heading, Text, Code, Code, Code, Heading]);
    }
}

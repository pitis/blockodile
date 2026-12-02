//! The Files panel (#82; ThinkRail's, the owner's screenshot, 2026-11-02): the selected session's
//! project as a tree, an All / Changed switch, git's mark per file (M modified, A added, D deleted,
//! U untracked, R renamed) and a dot on folders holding changes. A file opens read-only with line
//! numbers; a changed one as its diff.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use gpui::SharedString;

use crate::board::run;

/// The lines a file shows at most, and the bytes of a diff read.
pub const MAX_LINES: usize = 2000;
const MAX_BYTES: u64 = 512 << 10;
pub const CUT: &str = "— cut here: the file goes on —";

/// What the panel shows: the project read, git's marks (or why there are none), the folders read
/// (by path from the root, "" the root) and those open, All or Changed, and the file open.
pub struct Shown {
    pub root: String,
    pub marks: Result<BTreeMap<String, char>, String>,
    pub listings: HashMap<String, Result<Vec<Entry>, String>>,
    /// The listed paths git ignores, drawn dim (ThinkRail's).
    pub ignored: HashSet<String>,
    pub open_dirs: BTreeSet<String>,
    pub changed_only: bool,
    pub view: Option<View>,
}

/// A file open in the panel: its lines (a changed one's diff), styled once, or why not.
pub struct View {
    pub path: String,
    pub diff: bool,
    pub lines: Result<Vec<(Kind, SharedString)>, String>,
    /// The lines picked for a comment (the Review panel's, #83): where the pick began, and
    /// where it ends now, as indexes of `lines`.
    pub pick: Option<(usize, usize)>,
}

/// A click on line `i` with the pick at `pick`: it picks that line, ⇧ (`extend`) extends the pick
/// to it, and a click on the one line picked clears it.
pub fn pick(pick: Option<(usize, usize)>, i: usize, extend: bool) -> Option<(usize, usize)> {
    match pick {
        Some((from, _)) if extend => Some((from, i)),
        Some(p) if p == (i, i) => None,
        _ => Some((i, i)),
    }
}

impl View {
    /// The lines picked, first to last.
    pub fn picked(&self) -> Option<(usize, usize)> {
        self.pick.map(|(a, b)| (a.min(b), a.max(b)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Plain,
    Added,
    Removed,
    Hunk,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
}

/// Folder `dir`'s entries: folders first, then by name (case-insensitive); `.git` left out.
pub fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = (std::fs::read_dir(dir)?.flatten())
        .map(|e| Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            dir: e.file_type().is_ok_and(|t| t.is_dir()),
        })
        .filter(|e| e.name != ".git")
        .collect();
    entries.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok(entries)
}

/// git's mark per changed path, from `git status --porcelain=v1 -z` output: `??` is U, a rename's
/// R (its old path, the entry after it, skipped), A and D as they are, anything else M.
pub fn parse_status(out: &str) -> BTreeMap<String, char> {
    let mut marks = BTreeMap::new();
    let mut entries = out.split('\0').filter(|e| !e.is_empty());
    while let Some(e) = entries.next() {
        let (Some(xy), Some(path)) = (e.get(..2), e.get(3..)) else {
            continue;
        };
        let mark = match xy {
            "??" => 'U',
            _ if xy.contains('R') || xy.contains('C') => {
                entries.next();
                'R'
            }
            _ if xy.contains('A') => 'A',
            _ if xy.contains('D') => 'D',
            _ => 'M',
        };
        marks.insert(path.to_string(), mark);
    }
    marks
}

/// The changed paths under `root`, from `root`: git gives them from the repository's top, so a
/// project in a subfolder keeps only its own, its prefix taken off (and `-- .` keeps git from
/// walking the rest). `--no-optional-locks`: a plain `status` rewrites the index and holds its
/// lock, and an agent's `git add` in the same worktree would fail meanwhile.
pub fn status(root: &Path) -> Result<BTreeMap<String, char>, String> {
    let prefix = run("git", &["rev-parse", "--show-prefix"], root)?;
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--",
        ".",
    ];
    let out = run("git", &args, root)?;
    Ok((parse_status(&out).into_iter())
        .filter_map(|(p, m)| Some((p.strip_prefix(&prefix)?.to_string(), m)))
        .collect())
}

/// Whether folder `dir` (from the root; "" the root itself) holds a change.
pub fn holds_change(marks: &BTreeMap<String, char>, dir: &str) -> bool {
    match dir {
        "" => !marks.is_empty(),
        d => {
            let under = format!("{d}/");
            (marks.range(under.clone()..).next()).is_some_and(|(p, _)| p.starts_with(&under))
        }
    }
}

/// Which listed paths (from `root`) git ignores: `git check-ignore`, which leaves a tracked file out
/// and counts what is inside an ignored folder. On stdin, so a big folder's names can't overflow
/// argv and none is read as a flag; NUL-separated, so none is quoted; each after `./`, so none is
/// read as a pathspec (`:!x`). Not asked: what a folder `known` to be ignored holds (it's dim
/// through the folder, and git checks each name against every tracked file: an open
/// `node_modules` costs seconds in a big repository), nor what a folder with a repository of its
/// own holds (a submodule: git refuses its paths). Only dims rows, so a failure dims nothing (not a
/// repository, or git stopping partway: a submodule not checked out), as git's exit 1 ("none")
/// does.
pub fn ignored(
    root: &Path,
    listings: &HashMap<String, Result<Vec<Entry>, String>>,
    known: &HashSet<String>,
) -> HashSet<String> {
    let own_repo = |d: &str| {
        let mut at = d;
        loop {
            if root.join(at).join(".git").exists() {
                return true;
            }
            match at.rsplit_once('/') {
                Some((up, _)) => at = up,
                None => return false,
            }
        }
    };
    let asked = |d: &&String| d.is_empty() || !(is_ignored(known, d) || own_repo(d));
    let paths: Vec<String> = (listings.iter())
        .filter(|(d, _)| asked(d))
        .filter_map(|(d, read)| Some((d, read.as_ref().ok()?)))
        .flat_map(|(d, entries)| {
            entries.iter().map(move |e| match d.as_str() {
                "" => format!("./{}", e.name),
                d => format!("./{d}/{}", e.name),
            })
        })
        .collect();
    let child = Command::new("git")
        .args(["check-ignore", "-z", "--stdin"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return HashSet::new();
    };
    let mut stdin = child.stdin.take().expect("piped");
    let input = paths.join("\0");
    // Written beside the read: git answers as it reads, and a full stdout pipe would stall it.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output();
    let _ = writer.join();
    let Ok(out) = out else {
        return HashSet::new();
    };
    if !out.status.success() && out.status.code() != Some(1) {
        return HashSet::new();
    }
    (out.stdout.split(|b| *b == 0))
        .filter_map(|p| p.strip_prefix(b"./"))
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect()
}

/// Whether `path` is drawn dim: git ignores it or a folder it is in (what a folder opened since the
/// last read holds isn't checked yet).
pub fn is_ignored(ignored: &HashSet<String>, path: &str) -> bool {
    let mut at = path;
    loop {
        if ignored.contains(at) {
            return true;
        }
        match at.rsplit_once('/') {
            Some((up, _)) => at = up,
            None => return false,
        }
    }
}

/// A changed file's diff against the last commit (staged and not), from `root`: git's own
/// format whatever the user's config (no external diff tool, no colour, the path taken
/// literally), at most 512 KiB of it, and whether it was cut.
pub fn diff(root: &Path, path: &str) -> Result<(String, bool), String> {
    let mut child = Command::new("git")
        .args(["--no-optional-locks", "--literal-pathspecs", "diff"])
        .args(["--no-ext-diff", "--no-color", "HEAD", "--", path])
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git: {e}"))?;
    let mut bytes = Vec::new();
    let stdout = child.stdout.take().expect("piped");
    (stdout.take(MAX_BYTES + 1).read_to_end(&mut bytes)).map_err(|e| format!("git diff: {e}"))?;
    let cut = bytes.len() as u64 > MAX_BYTES;
    if cut {
        // The rest isn't read: git would wait on a full pipe.
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| format!("git diff: {e}"))?;
    if !cut && !status.success() {
        let mut err = String::new();
        let _ = child.stderr.take().map(|mut e| e.read_to_string(&mut err));
        let why = crate::cli::last_line(&err).unwrap_or_default();
        return Err(format!("git diff: {why}"));
    }
    bytes.truncate(MAX_BYTES as usize);
    Ok((String::from_utf8_lossy(&bytes).into_owned(), cut))
}

/// What a refresh started while `asked` was open lands as, next to `now` (what the panel has
/// meanwhile): its open folders and switch, the folders read since, and the file open now (the
/// fresh read of it only if it's still the one asked).
pub fn land(now: Option<Shown>, mut fresh: Shown, asked: Option<&str>) -> Shown {
    let Some(now) = now.filter(|n| n.root == fresh.root) else {
        return fresh;
    };
    for (dir, read) in now.listings {
        fresh.listings.entry(dir).or_insert(read);
    }
    (fresh.open_dirs, fresh.changed_only) = (now.open_dirs, now.changed_only);
    if now.view.as_ref().map(|v| v.path.as_str()) != asked {
        fresh.view = now.view;
    } else if let (Some(f), Some(n)) = (fresh.view.as_mut(), now.view)
        && f.diff == n.diff
        && f.lines == n.lines
    {
        // Read again unchanged, the lines picked stay picked; changed, the pick would point at
        // other code (an agent edited above it), so it goes.
        f.pick = n.pick;
    }
    fresh
}

/// A file's text, or its diff, as lines styled once: `MAX_LINES` of them, then a line saying it
/// goes on (`cut`: the reader stopped early too). The Files panel's, and a pull request's file's.
pub fn styled(t: &str, diff: bool, cut: bool) -> Vec<(Kind, SharedString)> {
    // A `---` before the first hunk is a header; inside one, a removed line.
    let mut hunk = false;
    let mut lines: Vec<(Kind, SharedString)> = (t.lines().take(MAX_LINES))
        .map(|l| {
            let kind = match () {
                _ if !diff => Kind::Plain,
                _ if l.starts_with("@@") => {
                    hunk = true;
                    Kind::Hunk
                }
                _ if hunk && l.starts_with('+') => Kind::Added,
                _ if hunk && l.starts_with('-') => Kind::Removed,
                _ => Kind::Plain,
            };
            (kind, SharedString::from(l.to_string()))
        })
        .collect();
    if cut || t.lines().nth(MAX_LINES).is_some() {
        lines.push((Kind::Hunk, CUT.into()));
    }
    lines
}

/// File `path` as the panel opens it: a changed one (not untracked) as its diff, anything else
/// read as Specs reads (plain files only, 512 KiB), a binary one not shown; at most 2,000 lines,
/// a last one saying when cut. In a repository with no commit yet there's no diff: shown whole.
pub fn view(root: &Path, path: &str, marks: &BTreeMap<String, char>) -> View {
    let changed = marks.get(path).is_some_and(|m| *m != 'U');
    let diffed = changed.then(|| diff(root, path)).and_then(Result::ok);
    let diff_shown = diffed.is_some();
    let text = match diffed {
        Some(d) => Ok(d),
        None => crate::specs::read(root, path),
    };
    let lines = text.and_then(|(t, cut)| {
        if !diff_shown && t.contains('\0') {
            return Err(format!("{path} looks binary: not shown"));
        }
        Ok(styled(&t, diff_shown, cut))
    });
    View {
        path: path.to_string(),
        diff: diff_shown,
        lines,
        pick: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_read_as_marks() {
        let out = " M src/a.rs\0A  new.rs\0?? notes/to do.md\0R  b.rs\0old b.rs\0 D gone.rs\0MM both.rs\0";
        let m = parse_status(out);
        let got: Vec<(&str, char)> = m.iter().map(|(p, c)| (p.as_str(), *c)).collect();
        assert_eq!(
            got,
            [
                ("b.rs", 'R'),
                ("both.rs", 'M'),
                ("gone.rs", 'D'),
                ("new.rs", 'A'),
                ("notes/to do.md", 'U'),
                ("src/a.rs", 'M'),
            ],
            "a rename's old path isn't a file of its own"
        );
        assert!(holds_change(&m, "notes") && holds_change(&m, "src") && holds_change(&m, ""));
        assert!(
            !holds_change(&m, "sr"),
            "a prefix of a name isn't its folder"
        );
    }

    #[test]
    fn a_staged_file_in_a_repository_without_commits_shows_whole() {
        let dir = std::env::temp_dir().join(format!("files-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        run("git", &["init", "-q"], &dir).unwrap();
        std::fs::write(dir.join("a.md"), "---\ntitle: x\n---\n").unwrap();
        run("git", &["add", "a.md"], &dir).unwrap();
        let m = status(&dir).unwrap();
        assert_eq!(m.get("a.md"), Some(&'A'));
        let v = view(&dir, "a.md", &m);
        assert!(
            !v.diff && v.lines.unwrap().len() == 3,
            "no HEAD: no diff, the file whole"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clicks_pick_lines_for_a_comment() {
        assert_eq!(pick(None, 4, false), Some((4, 4)));
        assert_eq!(
            pick(Some((4, 4)), 9, true),
            Some((4, 9)),
            "⇧ extends from where it began"
        );
        assert_eq!(pick(Some((4, 9)), 2, true), Some((4, 2)), "upwards too");
        assert_eq!(
            pick(Some((4, 9)), 6, false),
            Some((6, 6)),
            "a plain click starts again"
        );
        assert_eq!(
            pick(Some((6, 6)), 6, false),
            None,
            "the line picked, clicked again: cleared"
        );
    }

    #[test]
    fn a_refresh_lands_without_undoing_a_click() {
        let shown = |view: Option<&str>, dirs: &[&str]| Shown {
            root: "/r".into(),
            marks: Ok(BTreeMap::new()),
            listings: dirs.iter().map(|d| (d.to_string(), Ok(vec![]))).collect(),
            ignored: Default::default(),
            open_dirs: dirs.iter().map(|d| d.to_string()).collect(),
            changed_only: false,
            view: view.map(|p| View {
                path: p.into(),
                diff: false,
                lines: Ok(vec![]),
                pick: Some((2, 1)),
            }),
        };
        // Started with a.rs open; b.rs opened and src/ read meanwhile.
        let started = Some("a.rs");
        let landed = land(
            Some(shown(Some("b.rs"), &["", "src"])),
            shown(started, &[""]),
            started,
        );
        assert_eq!(
            landed.view.unwrap().path,
            "b.rs",
            "the file opened since stays"
        );
        assert!(landed.listings.contains_key("src") && landed.open_dirs.contains("src"));
        let back = land(Some(shown(None, &[""])), shown(started, &[""]), started);
        assert!(back.view.is_none(), "← pressed meanwhile: stays back");
        let fresh = land(Some(shown(started, &[""])), shown(started, &[""]), started);
        let fresh = fresh.view.unwrap();
        assert_eq!(fresh.path, "a.rs", "still open: the fresh read");
        assert_eq!(
            fresh.picked(),
            Some((1, 2)),
            "unchanged: its lines picked stay picked"
        );
        let mut edited = shown(started, &[""]);
        if let Some(v) = edited.view.as_mut() {
            // A fresh read: no pick of its own.
            (v.lines, v.pick) = (Ok(vec![(Kind::Plain, "new".into())]), None);
        }
        let moved = land(Some(shown(started, &[""])), edited, started)
            .view
            .unwrap();
        assert_eq!(
            moved.picked(),
            None,
            "its lines changed: the pick goes, not onto other code"
        );
    }

    #[test]
    fn what_git_ignores_is_dimmed_inside_an_ignored_folder_too_but_never_a_tracked_file() {
        let dir = std::env::temp_dir().join(format!("files-ignored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app/out/sub")).unwrap();
        std::fs::create_dir_all(dir.join("app/src")).unwrap();
        let git = |a: &[&str]| run("git", a, &dir).unwrap();
        git(&["init", "-q"]);
        std::fs::write(dir.join(".gitignore"), "out/\n*.log\n").unwrap();
        for f in [
            "app/out/sub/c.txt",
            "app/src/a.log",
            "app/src/b.rs",
            "app/kept.log",
        ] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        git(&["add", "-f", ".gitignore", "app/kept.log"]);
        let app = dir.join("app");
        let entry = |name: &str| Entry {
            name: name.into(),
            dir: false,
        };
        let listed = |dirs: &[(&str, &[&str])]| -> HashMap<String, Result<Vec<Entry>, String>> {
            let dirs = dirs
                .iter()
                .map(|(d, names)| (d.to_string(), Ok(names.iter().map(|n| entry(n)).collect())));
            dirs.chain([("gone".to_string(), Err("not there".into()))])
                .collect()
        };
        let all = listed(&[
            ("", &["out", "src", "kept.log", "-n"]),
            ("out", &["sub"]),
            ("src", &["b.rs", "a.log"]),
        ]);
        let none = HashSet::new();
        let want: HashSet<String> = ["out", "out/sub", "src/a.log"].map(String::from).into();
        assert_eq!(
            ignored(&app, &all, &none),
            want,
            "kept.log is tracked; -n is a name"
        );
        let one = listed(&[("src", &["b.rs"])]);
        assert!(ignored(&app, &one, &none).is_empty(), "none: git answers 1");
        // A name git would read as a pathspec is a name.
        let magic = listed(&[("", &["a.log", ":!c.log", ":(attr:x)d.log"])]);
        assert_eq!(ignored(&app, &magic, &none).len(), 3);
        // What a folder known to be ignored holds isn't asked again: it's dim through the folder.
        let known: HashSet<String> = ["out".to_string()].into();
        let got = ignored(&app, &all, &known);
        assert!(got.contains("out") && !got.contains("out/sub") && is_ignored(&got, "out/sub"));
        // A folder with a repository of its own (a submodule): git refuses its paths, so they aren't
        // sent; one it refuses anyway (a submodule not checked out) dims nothing, not part of it.
        git(&["init", "-q", "app/sm"]);
        let nested = listed(&[("", &["a.log", "sm"]), ("sm", &["f"])]);
        assert_eq!(ignored(&app, &nested, &none), ["a.log".to_string()].into());
        let link = format!("160000,{},app/gl", "1".repeat(40));
        git(&["update-index", "--add", "--cacheinfo", &link]);
        let refused = listed(&[("", &["a.log"]), ("gl", &["f"])]);
        assert!(ignored(&app, &refused, &none).is_empty());
        assert!(
            ignored(&std::env::temp_dir(), &all, &none).is_empty(),
            "not a repository"
        );
        // More than a pipe holds each way: written beside the read, it doesn't stall.
        let many: Vec<String> = (0..20_000).map(|i| format!("f{i}.log")).collect();
        let names: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(ignored(&app, &listed(&[("", &names)]), &none).len(), 20_000);
        // A folder opened since the last read: inside an ignored one, it's ignored too.
        assert!(is_ignored(&want, "out/sub/new/d.txt"));
        assert!(!is_ignored(&want, "outer") && !is_ignored(&want, "src"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_in_a_subfolder_sees_its_own_changes_from_itself() {
        let dir = std::env::temp_dir().join(format!("files-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("app/src")).unwrap();
        let git = |a: &[&str]| run("git", a, &dir).unwrap();
        git(&["init", "-q"]);
        std::fs::write(dir.join("top.txt"), "x").unwrap();
        std::fs::write(dir.join("app/src/main.rs"), "fn main() {}\n").unwrap();
        git(&["add", "."]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.co",
            "commit",
            "-q",
            "-m",
            "one",
        ]);
        std::fs::write(dir.join("app/src/main.rs"), "fn main() { }\n").unwrap();
        std::fs::write(dir.join("app/new.rs"), "").unwrap();
        std::fs::write(dir.join("top.txt"), "y").unwrap();
        let m = status(&dir.join("app")).unwrap();
        let got: Vec<(&str, char)> = m.iter().map(|(p, c)| (p.as_str(), *c)).collect();
        assert_eq!(
            got,
            [("new.rs", 'U'), ("src/main.rs", 'M')],
            "top.txt is outside it"
        );
        assert!(
            diff(&dir.join("app"), "src/main.rs")
                .unwrap()
                .0
                .contains("+fn main() { }")
        );
        let changed = view(&dir.join("app"), "src/main.rs", &m);
        assert!(changed.diff);
        let kinds: Vec<Kind> = changed.lines.unwrap().iter().map(|(k, _)| *k).collect();
        assert!(
            kinds.contains(&Kind::Added)
                && kinds.contains(&Kind::Removed)
                && kinds.contains(&Kind::Hunk)
        );
        let new = view(&dir.join("app"), "new.rs", &m);
        assert!(!new.diff, "untracked: shown whole");
        std::fs::write(dir.join("app/bin.dat"), b"a\0b").unwrap();
        let bin = view(&dir.join("app"), "bin.dat", &BTreeMap::new());
        assert!(bin.lines.unwrap_err().contains("binary"));
        std::fs::write(dir.join("app/bin.dat"), b"a\0b").unwrap();
        let bin = view(&dir.join("app"), "bin.dat", &BTreeMap::new());
        assert!(bin.lines.unwrap_err().contains("binary"));
        assert_eq!(
            view(&dir, "top.txt", &BTreeMap::new()).lines.unwrap(),
            [(Kind::Plain, "y".into())]
        );
        let names: Vec<(String, bool)> = (list(&dir).unwrap().into_iter())
            .map(|e| (e.name, e.dir))
            .collect();
        assert_eq!(
            names,
            [("app".to_string(), true), ("top.txt".into(), false)],
            "folders first, no .git"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

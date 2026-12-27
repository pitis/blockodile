//! From `apps/cli/src/evaluate.ts`: what a path or a glob word may open on this disk.

use crate::files::in_home;
use crate::glob::{MAX_EXPAND_LENGTH, Matcher, expand_braces, has_glob};
use crate::js::{self, Result, Set, Stop};
use crate::minimatch::matches_glob;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::rc::Rc;

const MAX_WORDS: usize = 1000;
// Entries of a protected folder (at any depth) a slash-less Grep glob is tested against.
const MAX_FOLDER_ENTRIES: usize = 200;
// Folders above a path that isn't there yet, tried for the nearest one that is.
const MAX_MISSING_LEVELS: usize = 512;
// What a glob word may walk on its own: a cheap word (`.e*`) is never starved by a costly one before it.
const MAX_GLOB_VISITS: i64 = 10_000;
// Past its own, a word draws on what the decision has to spare (a repo is more than 10,000 entries).
const MAX_SPARE_VISITS: i64 = 50_000;
// The system opens no longer path (PATH_MAX is 1024 on macOS, 4096 on Linux).
const PATH_MAX: usize = 4096;

/// A glob word read as a folder (a path, never a pattern) and the pattern to walk under it.
pub struct Reading {
    pub head: String,
    pub rest: String,
}

struct Entry {
    name: String,
    dir: bool,
    link: bool,
}

/// The disk as one decision sees it: the words of a command share their folders.
pub struct Disk {
    /// Real paths; none: not there.
    reals: HashMap<String, Option<String>>,
    /// Folder listings: a word's alternatives, and its `**` and `*` readings, walk the same folders.
    listings: HashMap<String, Rc<Vec<Entry>>>,
    /// What this decision's walks may still take past each word's own `MAX_GLOB_VISITS`.
    spare: i64,
}

impl Default for Disk {
    fn default() -> Self {
        Self {
            reals: HashMap::new(),
            listings: HashMap::new(),
            spare: MAX_SPARE_VISITS,
        }
    }
}

/// What a word expands to. `capped`: a cap was hit; what it found before stands.
pub struct Found {
    pub paths: Vec<Rc<str>>,
    pub capped: bool,
}

fn list(dir: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let kind = e.file_type().ok();
            Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                dir: kind.is_some_and(|k| k.is_dir()),
                link: kind.is_some_and(|k| k.is_symlink()),
            }
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name)); // as Node lists them
    entries
}

fn is_dir(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_dir())
}

impl Disk {
    fn realpath(&mut self, path: &str) -> Option<String> {
        if path.len() > PATH_MAX {
            return None;
        }
        if let Some(known) = self.reals.get(path) {
            return known.clone();
        }
        let real = fs::canonicalize(path)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        self.reals.insert(path.into(), real.clone());
        real
    }

    /// Every path the kernel may open for `path`: the text resolved, and the real path of the text as
    /// written (`r/../x` with `r -> /` is `/x`, which `resolve` would make `./x`). For a path not
    /// there yet, the real path of its nearest folder that is, plus the rest.
    pub fn candidates(&mut self, path: &str, cwd: &str) -> Vec<Rc<str>> {
        let raw = if js::is_absolute(path) {
            path.to_string()
        } else {
            format!("{cwd}/{path}")
        };
        let mut out = Set::default();
        out.add(js::resolve(&[cwd, path]));
        let mut end = raw.len();
        for _ in 0..=MAX_MISSING_LEVELS {
            let folder = if end == 0 { "/" } else { &raw[..end] };
            if let Some(real) = self.realpath(folder) {
                out.add(js::join(
                    std::iter::once(real.as_str()).chain(raw[end..].split('/')),
                ));
                break;
            }
            // Not there: try its folder.
            match raw[..end].rfind('/') {
                Some(slash) => end = slash,
                None => break,
            }
        }
        out.into_vec()
    }

    /// The paths a shell would expand a command word to: itself, its brace alternatives, and what
    /// their globs match, part by part under each reading's head. As the shell does, a link to a
    /// folder that a wildcard part matches is followed (Node's glob does not, so `k*` missed the key
    /// behind `keys -> ~/.ssh`), `**` walks real folders only but is also read as `*` (bash without
    /// globstar), and zsh's `***` follows links at every depth. Names are matched as a superset
    /// (`Matcher`): `*` finds `.env` too, and `**` enters dot folders (`is_install`: one level, when
    /// one part follows it). `dot`: the other engine's rules (Gemini's glob): the folders its default
    /// excludes skip are not walked, and `**` is only `**`.
    pub fn expansions(
        &mut self,
        path: &str,
        cwd: &str,
        roots: &[&str],
        dot: bool,
    ) -> Result<Found> {
        if !path.contains('{') && !has_glob(path) {
            return Ok(Found {
                paths: vec![path.into()],
                capped: false,
            });
        }
        let mut out = Set::default();
        out.add(path);
        let mut walk = Walk {
            disk: self,
            out,
            own: MAX_GLOB_VISITS,
            dot,
        };
        let capped = match walk.word(path, cwd, roots) {
            Ok(()) => false,
            Err(Stop::Limit) => true,
            Err(stop) => return Err(stop),
        };
        Ok(Found {
            paths: walk.out.into_vec(),
            capped,
        })
    }

    /// A glob word's readings: its literal start read every way the kernel may (`candidates`: `r/../x`
    /// with `r -> /` is `/x`), then the rest as written. A start that is one of `roots` (a home or cwd
    /// holding a glob character: `~`, `$HOME` and `$PWD` expand to plain text) is read as a folder
    /// too. Stops at a `..` after a wildcard: the walk would collapse `?/..` by the text, whatever `?`
    /// is.
    pub fn glob_readings(&mut self, alt: &str, cwd: &str, roots: &[&str]) -> Result<Vec<Reading>> {
        let parts: Vec<&str> = alt.split('/').collect();
        let Some(wild) = parts.iter().position(|p| has_glob(p)) else {
            return Ok(vec![]);
        };
        if parts[wild..].contains(&"..") {
            return Err(Stop::Limit);
        }
        let mut head = parts[..wild].join("/");
        if head.is_empty() {
            head = if js::is_absolute(alt) { "/" } else { "." }.into();
        }
        let mut readings = Vec::new();
        let mut read = |disk: &mut Self, head: &str, rest: &str| {
            for h in disk.candidates(head, cwd) {
                readings.push(Reading {
                    head: h.to_string(),
                    rest: rest.into(),
                });
            }
        };
        read(self, &head, &parts[wild..].join("/"));
        for root in roots {
            if let Some(rest) = alt.strip_prefix(root).and_then(|r| r.strip_prefix('/')) {
                read(self, root, rest);
            }
        }
        Ok(readings)
    }
}

/// Gemini's glob never enters these (its default excludes).
fn is_skipped(name: &str) -> bool {
    matches!(name, "node_modules" | ".git")
}

// shortcut: with one part after it (`**/package.json`, `**/*.ts`), a shell word's `**` looks one level
// into these and no deeper (an install is 100,000s of entries: every such word hit the cap and asked),
// so a protected file deeper in one is caught only by the word's text, and a link planted there to a
// protected file (`node_modules/a/c -> ~/.ssh/config`, then `cat **/c`) is not seen (an `ln -s` that
// would plant it there is blocked, `programs::link_reads`; a link moved there, a `cp -s`, a script's
// or an archive's is not); upgrade when a policy protects files inside an install, or a run must be
// held against an agent that plants links.
fn is_install(name: &str) -> bool {
    matches!(name, "node_modules" | ".pnpm-store" | ".git")
}

struct Walk<'d> {
    disk: &'d mut Disk,
    out: Set,
    own: i64,
    dot: bool,
}

impl Walk<'_> {
    fn word(&mut self, path: &str, cwd: &str, roots: &[&str]) -> Result<()> {
        if js::len(path) > MAX_EXPAND_LENGTH {
            return Err(Stop::Limit);
        }
        let alternatives = js::unique(expand_braces(path)?);
        for alt in &alternatives {
            self.out.add(Rc::clone(alt));
        }
        for alt in alternatives.iter().filter(|a| has_glob(a)) {
            for Reading { head, rest } in self.disk.glob_readings(alt, cwd, roots)? {
                // A `.` part names the folder it is in: a chain of them would be a stat each, 1,900
                // parts deep. The last one stays: `**/.` is each folder itself.
                let all: Vec<&str> = rest.split('/').collect();
                let parts: Vec<&str> = all
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| !p.is_empty() && (**p != "." || i + 1 == all.len()))
                    .map(|(_, p)| *p)
                    .collect();
                self.step(&head, &parts)?;
            }
        }
        Ok(())
    }

    /// Every step and every entry read counts: a deep `**`, or many parts, would outlast the watchdog.
    fn visit(&mut self, n: usize) -> Result<()> {
        self.own -= n as i64;
        if self.own < 0 {
            self.disk.spare += self.own;
            self.own = 0;
            if self.disk.spare < 0 {
                return Err(Stop::Limit);
            }
        }
        Ok(())
    }

    fn read(&mut self, dir: &str) -> Result<Rc<Vec<Entry>>> {
        if let Some(entries) = self.disk.listings.get(dir).cloned() {
            // Listed before: no disk this time, only the matching.
            self.visit(entries.len() >> 4)?;
            return Ok(entries);
        }
        let entries = Rc::new(list(dir));
        self.visit(entries.len())?;
        self.disk.listings.insert(dir.into(), Rc::clone(&entries));
        Ok(entries)
    }

    fn step(&mut self, dir: &str, parts: &[&str]) -> Result<()> {
        self.visit(1)?;
        let Some((part, more)) = parts.split_first() else {
            self.out.add(dir);
            return if self.out.len() > MAX_WORDS + 1 {
                Err(Stop::Limit)
            } else {
                Ok(())
            };
        };
        if part.len() > 1 && part.bytes().all(|b| b == b'*') {
            let links = !self.dot && part.len() > 2;
            // With one part left, what `**` finds deeper in an install is a file there by its name: no
            // link to a folder is walked through. With more parts a link in it may lead out
            // (`**/h/.ssh/id_rsa`), and `***` follows every link: then it is walked like any folder.
            let one_left = !links && more.len() < 2;
            let dot = self.dot;
            let skipped = |name: &str| {
                if dot {
                    is_skipped(name)
                } else {
                    one_left && is_install(name)
                }
            };
            if !more.is_empty() {
                self.step(dir, more)?;
            }
            // One pass over the folder serves `**` and its `*` reading.
            for e in self.read(dir)?.iter() {
                let next = js::join([dir, &e.name]);
                if more.is_empty() {
                    self.step(&next, &[])?;
                }
                let linked = e.link && is_dir(&next);
                if (e.dir && !skipped(&e.name)) || (links && linked) {
                    self.step(&next, parts)?;
                } else if !dot && !more.is_empty() && (e.dir || linked) {
                    // `*`: one level into a link to a folder, or a skipped one.
                    self.step(&next, more)?;
                }
            }
        } else if has_glob(part) {
            let matcher = Matcher::of(part)?;
            for e in self.read(dir)?.iter() {
                if matcher.test(&e.name)? {
                    let next = js::join([dir, &e.name]);
                    if more.is_empty() || is_dir(&next) {
                        self.step(&next, more)?;
                    }
                }
            }
        } else {
            let next = js::join([dir, part]);
            // A path that can't be stat'ed (missing, a file as a folder, a link loop) holds nothing to
            // open.
            if if more.is_empty() {
                fs::symlink_metadata(&next).is_ok()
            } else {
                is_dir(&next)
            } {
                self.step(&next, more)?;
            }
        }
        Ok(())
    }
}

/// The folder (or file) a pattern names before its first wildcard, when it names one: `~/.ssh/**` is
/// `<home>/.ssh`.
pub fn literal_prefix(pattern: &str, home: &str) -> Option<String> {
    let full = in_home(pattern, home).unwrap_or_else(|| pattern.into());
    if !full.starts_with('/') {
        return None; // a name (`.env`) is in no one folder
    }
    let literal: Vec<&str> = full
        .split('/')
        .take_while(|p| !p.contains(['*', '?']))
        .collect();
    let prefix = literal.join("/");
    let prefix = prefix.trim_end_matches('/');
    Some(if prefix.is_empty() { "/" } else { prefix }.into())
}

/// Is `path` the folder `root` or inside it? Case-insensitive, as protected files are matched.
pub fn within(path: &str, root: &str) -> bool {
    let (path, root) = (js::lower(path), js::lower(root));
    path.strip_prefix(root.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || root.ends_with('/'))
}

/// Does a search of `root` (which holds the protected `folder`) stay out of it through `glob`? Only a
/// glob anchored to a subpath (a `/` beyond a leading `**/`) whose literal start is not in or above
/// the folder, or a slash-less glob that picks no ordinary name (`x`), not the folder's own, and none
/// of the names in it (`entries`, none when there are too many to know). An exclusion (`!…`) or a `\`
/// (ripgrep unescapes it) narrows nothing.
pub fn narrows(glob: &str, root: &str, folder: &str, entries: Option<&[String]>) -> Result<bool> {
    if glob.starts_with('!') || glob.contains('\\') {
        return Ok(false);
    }
    for alt in expand_braces(glob)? {
        let rel = alt.trim_start_matches('/');
        if !rel.contains('/') {
            let Some(entries) = entries else {
                return Ok(false);
            };
            let names = entries
                .iter()
                .map(String::as_str)
                .chain(["x", js::basename(folder)]);
            for name in names {
                if matches_glob(name, rel)? {
                    return Ok(false);
                }
            }
            continue;
        }
        if !rel.trim_start_matches("**/").contains('/') {
            return Ok(false);
        }
        let literal: Vec<&str> = rel.split('/').take_while(|p| !has_glob(p)).collect();
        let start = js::resolve(&[root, &literal.join("/")]);
        if within(folder, &start) || within(&start, folder) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The names anywhere in `folder` (links not followed); none past the cap, empty when it can't be
/// read.
pub fn folder_entries(folder: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut todo = VecDeque::from([folder.to_string()]);
    while let Some(dir) = todo.pop_front() {
        for e in list(&dir) {
            if e.dir {
                todo.push_back(js::join([&*dir, &e.name]));
            }
            names.push(e.name);
            if names.len() > MAX_FOLDER_ENTRIES {
                return None;
            }
        }
    }
    Some(names)
}

//! A project's wiki as the Wiki tab reads it (#37): the markdown pages in its folder of the project's
//! checkout (`.blockodile/wiki`, or the project's own in `wikiDirByRepo`), the tree its index's links give,
//! each page's blocks and headings, the search, and how fresh it is. Pure: `wiki_view.rs` draws it.

use std::ops::Range;
use std::path::Path;

use crate::model;

/// A page: its path under the wiki's folder ("modules/cli.md"), its text, and whether that was cut
/// (`specs::read`'s cap).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub path: String,
    pub text: String,
    pub cut: bool,
}

/// What a read of the folder found: its pages by path, and how many files it left out (a link, one
/// it couldn't read, past the caps).
#[derive(Debug, Default)]
pub struct Read {
    pub pages: Vec<Page>,
    pub left_out: usize,
}

const MAX_PAGES: usize = 1000;
/// All pages' text together: past it the rest are left out (and counted).
const MAX_TOTAL: usize = 8 << 20;
/// Green while the newest generation or page update is this recent (the ticket: 7 days).
pub const FRESH_SECS: i64 = 7 * 86400;
const DAY: i64 = 86400;

/// A `wikiDirByRepo` pair the engine takes (its `WIKI_DIR_PAIR`): `owner/repo=<folder>`, the folder
/// inside the repository (no absolute path, no `..`, no dot segment, no trailing `/`).
pub fn pair(p: &str) -> bool {
    let word = |s: &str, dot: bool| {
        !s.is_empty()
            && (dot || !s.starts_with('.'))
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    let Some((repo, dir)) = p.split_once('=') else {
        return false;
    };
    (repo.split_once('/')).is_some_and(|(o, r)| word(o, true) && word(r, true))
        && (dir == ".blockodile/wiki" || dir.split('/').all(|s| word(s, false)))
}

/// The project's wiki folder, as the engine's `wiki_dir` takes it: the pair for `repo` in
/// `wikiDirByRepo` ("owner/repo=docs/vault", space separated), else `.blockodile/wiki`.
pub fn dir_of(by_repo: Option<&str>, repo: &str) -> String {
    let mut dir = ".blockodile/wiki".to_string();
    for p in by_repo.unwrap_or("").split_whitespace().filter(|p| pair(p)) {
        if let Some((r, d)) = p.split_once('=')
            && r == repo
        {
            dir = d.to_string();
        }
    }
    dir
}

/// The pages under `dir` of the project's folder `checkout`: `*.md`, in its folders too, each read as
/// `specs::read` reads a file; dot folders skipped, links left out. No folder: no pages. A folder
/// that leads out of the checkout (a link), or one it can't read, is an error.
// shortcut: at most 1000 pages and 8 MiB of text; a wiki that big gets a lazy read.
pub fn read(checkout: &Path, dir: &str) -> Result<Read, String> {
    let fail = |e: std::io::Error| format!("Couldn't read {dir}: {e}");
    let real = match checkout.join(dir).canonicalize() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Read::default()),
        r => r.map_err(fail)?,
    };
    if !real.starts_with(checkout.canonicalize().map_err(fail)?) {
        return Err(format!("{dir} leads out of the project's folder: not read"));
    }
    std::fs::read_dir(&real).map_err(fail)?;
    fn walk(root: &Path, rel: &str, out: &mut Read, bytes: &mut usize) {
        let Ok(list) = std::fs::read_dir(root.join(rel)) else {
            out.left_out += 1;
            return;
        };
        for e in list.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let Ok(meta) = std::fs::symlink_metadata(root.join(&path)) else {
                out.left_out += 1;
                continue;
            };
            if meta.is_dir() {
                walk(root, &path, out, bytes);
            } else if name.ends_with(".md") {
                let size = (meta.len() as usize).min(crate::specs::MAX_BYTES as usize);
                if out.pages.len() >= MAX_PAGES || *bytes + size > MAX_TOTAL {
                    out.left_out += 1;
                    continue;
                }
                match crate::specs::read(root, &path) {
                    Ok((text, cut)) => {
                        *bytes += text.len();
                        out.pages.push(Page { path, text, cut });
                    }
                    Err(_) => out.left_out += 1,
                }
            }
        }
    }
    let mut out = Read::default();
    walk(&real, "", &mut out, &mut 0);
    out.pages.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// A wiki read, with what the tab draws of it worked out once: its tree, its pages' titles, and
/// when it last changed.
#[derive(Debug, Default)]
pub struct Wiki {
    pub pages: Vec<Page>,
    pub left_out: usize,
    pub tree: Vec<(usize, usize)>,
    pub titles: Vec<String>,
    pub last: Option<Last>,
}

impl Wiki {
    pub fn new(read: Read, now: i64) -> Wiki {
        Wiki {
            tree: tree(&read.pages),
            titles: read.pages.iter().map(title).collect(),
            last: last(&read.pages, now),
            pages: read.pages,
            left_out: read.left_out,
        }
    }
}

/// The frontmatter's lines and the line the body starts on.
fn front(text: &str) -> (Vec<&str>, usize) {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return (vec![], 0);
    }
    let mut out = vec![];
    for (i, l) in lines.enumerate() {
        if l.trim_end() == "---" {
            return (out, i + 2);
        }
        out.push(l);
    }
    (vec![], 0)
}

/// A frontmatter key's value, its indented or `-` lines after it joined on: `sources:` written as a
/// list reads as one line.
pub fn field(text: &str, key: &str) -> Option<String> {
    let (lines, _) = front(text);
    let at = lines
        .iter()
        .position(|l| l.strip_prefix(key).is_some_and(|r| r.starts_with(':')))?;
    let mut v = lines[at][key.len() + 1..].trim().to_string();
    for l in &lines[at + 1..] {
        if !(l.starts_with([' ', '\t', '-'])) {
            break;
        }
        v = format!("{v} {}", l.trim());
    }
    let v = v.trim().trim_matches(['"', '\'']).to_string();
    (!v.is_empty()).then_some(v)
}

/// A page's title: its frontmatter's, else its first `# ` heading, else its file's name.
pub fn title(p: &Page) -> String {
    if let Some(t) = field(&p.text, "title") {
        return t;
    }
    let (_, body) = front(&p.text);
    let h1 = (p.text.lines().skip(body)).find_map(|l| l.strip_prefix("# "));
    match h1 {
        Some(h) => inline("", h).text,
        None => {
            let name = p.path.rsplit('/').next().unwrap_or(&p.path);
            name.trim_end_matches(".md").replace(['-', '_'], " ")
        }
    }
}

/// Where a link goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Href {
    /// A page of the wiki, by its path as written (`find` resolves it).
    Page(String),
    Web(String),
}

/// What part of a line is drawn how.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Code,
    Bold,
    Link(Href),
}

/// A line's text without its markdown, and its marks over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Inline {
    pub text: String,
    pub marks: Vec<(Range<usize>, Mark)>,
}

/// A link's target from the page at `from`: a page's path (relative to `from`'s folder, `/` from the
/// wiki's root, `.md` added to a name with no extension), a web address, or nothing: an anchor
/// alone, a path that climbs out of the wiki, a file that isn't markdown, another scheme.
fn href(from: &str, h: &str) -> Option<Href> {
    let h = h.trim().trim_matches(['<', '>']);
    // Only the web's own schemes are opened: a page's `file://` or an app's scheme stays text.
    if ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| h.starts_with(p))
    {
        return (!h.contains(char::is_whitespace)).then(|| Href::Web(h.to_string()));
    }
    if h.contains(':') {
        return None;
    }
    let h = h.split('#').next().unwrap_or("");
    if h.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = match h.strip_prefix('/') {
        Some(_) => vec![],
        None => from
            .rsplit_once('/')
            .map(|(d, _)| d.split('/').collect())
            .unwrap_or_default(),
    };
    for s in h.trim_start_matches('/').split('/') {
        match s {
            "" | "." => {}
            ".." => _ = parts.pop()?,
            s => parts.push(s),
        }
    }
    let path = parts.join("/");
    let ext = (parts.last()?.rsplit_once('.'))
        .map(|(_, e)| e)
        .filter(|e| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()));
    match ext {
        None => Some(Href::Page(format!("{path}.md"))),
        Some("md") => Some(Href::Page(path)),
        Some(_) => None,
    }
}

/// A line's inline markdown: `code`, **bold**, [text](link) and an Obsidian vault's [[page|text]].
pub fn inline(from: &str, s: &str) -> Inline {
    let mut out = Inline {
        text: String::new(),
        marks: vec![],
    };
    let mut rest = s;
    let mark = |out: &mut Inline, t: &str, m: Option<Mark>| {
        let at = out.text.len();
        out.text.push_str(t);
        if let Some(m) = m {
            out.marks.push((at..out.text.len(), m));
        }
    };
    while !rest.is_empty() {
        let Some(i) = rest.find(['`', '*', '[']) else {
            mark(&mut out, rest, None);
            break;
        };
        mark(&mut out, &rest[..i], None);
        rest = &rest[i..];
        let took = if let Some(r) = rest.strip_prefix('`') {
            r.find('`').map(|e| {
                mark(&mut out, &r[..e], Some(Mark::Code));
                e + 2
            })
        } else if let Some(r) = rest.strip_prefix("**") {
            r.find("**").filter(|&e| e > 0).map(|e| {
                mark(&mut out, &r[..e], Some(Mark::Bold));
                e + 4
            })
        } else if let Some(r) = rest.strip_prefix("[[") {
            r.find("]]").map(|e| {
                let (path, text) = r[..e].split_once('|').unwrap_or((&r[..e], &r[..e]));
                let shown = if text == path {
                    path.rsplit('/').next().unwrap_or(path)
                } else {
                    text
                };
                let link = href("", &format!("/{path}")).map(Mark::Link);
                mark(&mut out, shown.split('#').next().unwrap_or(shown), link);
                e + 4
            })
        } else if let Some(r) = rest.strip_prefix('[') {
            r.find("](").and_then(|m| {
                let e = m + 2 + r[m + 2..].find(')')?;
                mark(&mut out, &r[..m], href(from, &r[m + 2..e]).map(Mark::Link));
                Some(e + 2)
            })
        } else {
            None
        };
        match took {
            Some(n) => rest = &rest[n..],
            None => {
                mark(&mut out, &rest[..1], None);
                rest = &rest[1..];
            }
        }
    }
    out
}

/// The page a link names: its path, else the one page whose path ends with it (a vault's
/// `[[cli]]`).
pub fn find(pages: &[Page], path: &str) -> Option<usize> {
    let path = path.trim_start_matches('/');
    find_exact(pages, path).or_else(|| {
        let tail = format!("/{path}");
        let mut hits = (pages.iter().enumerate()).filter(|(_, p)| p.path.ends_with(&tail));
        match (hits.next(), hits.next()) {
            (Some((i, _)), None) => Some(i),
            _ => None,
        }
    })
}

fn find_exact(pages: &[Page], path: &str) -> Option<usize> {
    pages.iter().position(|p| p.path == path)
}

/// A block of a page, with the file's line it starts on.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, String),
    Para(String),
    /// A list item: its depth, its marker ("•" or "1."), its text.
    Item(usize, String, String),
    /// A fenced block, as written; a table's rows too.
    // shortcut: a table is drawn as its rows in a code block; columns of their own once a wiki needs them.
    Code(String),
    Rule,
}

/// A page's blocks after its frontmatter, each with its line in the file (0-based).
pub fn blocks(text: &str) -> Vec<(usize, Block)> {
    let (_, start) = front(text);
    let mut out: Vec<(usize, Block)> = vec![];
    let mut fence: Option<(usize, String, String)> = None;
    let mut open = false; // the last block takes the next line on
    for (n, line) in text.lines().enumerate().skip(start) {
        let t = line.trim();
        if let Some((at, ref f, ref mut code)) = fence {
            if t.starts_with(f.as_str()) {
                out.push((at, Block::Code(code.trim_end_matches('\n').to_string())));
                fence = None;
            } else {
                code.push_str(line);
                code.push('\n');
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some((n, t[..3].to_string(), String::new()));
            open = false;
            continue;
        }
        if t.is_empty() {
            open = false;
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let item = (t
            .strip_prefix("- ")
            .or(t.strip_prefix("* "))
            .or(t.strip_prefix("+ ")))
        .map(|r| ("•".to_string(), r))
        .or_else(|| {
            let (num, r) = t.split_once(". ")?;
            num.chars()
                .all(|c| c.is_ascii_digit())
                .then(|| (format!("{num}."), r))
        });
        let hashes = t.chars().take_while(|&c| c == '#').count();
        let block = if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            Block::Heading(hashes as u8, t[hashes..].trim().to_string())
        } else if t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*')) {
            Block::Rule
        } else if let Some((marker, r)) = item {
            Block::Item(indent / 2, marker, r.to_string())
        } else if t.starts_with('|') {
            if t.chars().all(|c| "|-: ".contains(c)) {
                continue;
            }
            match out.last_mut() {
                Some((_, Block::Code(rows))) if open => rows.push_str(&format!("\n{t}")),
                _ => out.push((n, Block::Code(t.to_string()))),
            }
            open = true;
            continue;
        } else {
            let t = t.trim_start_matches('>').trim();
            match out.last_mut() {
                Some((_, Block::Para(p) | Block::Item(_, _, p))) if open => {
                    p.push(' ');
                    p.push_str(t);
                    continue;
                }
                _ => Block::Para(t.to_string()),
            }
        };
        open = matches!(block, Block::Para(_) | Block::Item(..));
        out.push((n, block));
    }
    if let Some((at, _, code)) = fence {
        out.push((at, Block::Code(code.trim_end_matches('\n').to_string())));
    }
    out
}

/// "On this page": the page's headings below its title, as (block index, level, words).
pub fn headings(blocks: &[(usize, Block)]) -> Vec<(usize, u8, String)> {
    (blocks.iter().enumerate())
        .filter_map(|(i, (_, b))| match b {
            Block::Heading(l, h) if *l >= 2 => Some((i, *l, inline("", h).text)),
            _ => None,
        })
        .collect()
}

/// The block a line of the file is in: the last one starting at or before it.
pub fn block_at(blocks: &[(usize, Block)], line: usize) -> usize {
    blocks.iter().rposition(|(n, _)| *n <= line).unwrap_or(0)
}

/// The tree: the index first, then the pages its blocks link in their order, a list item under the
/// linked item above it with less indent (an unlinked label, a heading or a paragraph closes what is
/// above); the pages it doesn't link last, by path. As (page, depth).
pub fn tree(pages: &[Page]) -> Vec<(usize, usize)> {
    let mut seen = vec![false; pages.len()];
    let mut out: Vec<(usize, usize)> = vec![];
    if let Some(ix) = find_exact(pages, "index.md") {
        seen[ix] = true;
        out.push((ix, 0));
        let mut above: Vec<usize> = vec![]; // the indents of the linked items above
        for (_, b) in blocks(&pages[ix].text) {
            let (indent, text) = match &b {
                Block::Item(d, _, t) => (Some(*d), t),
                Block::Para(t) => (None, t),
                _ => {
                    above.clear();
                    continue;
                }
            };
            match indent {
                Some(d) => {
                    while above.last().is_some_and(|&o| o >= d) {
                        above.pop();
                    }
                }
                None => above.clear(),
            }
            let depth = 1 + above.len();
            let mut linked = false;
            for (_, m) in inline("index.md", text).marks {
                if let Mark::Link(Href::Page(p)) = m
                    && let Some(i) = find(pages, &p)
                    && !seen[i]
                {
                    seen[i] = true;
                    out.push((i, depth));
                    linked = true;
                }
            }
            if let (Some(d), true) = (indent, linked) {
                above.push(d);
            }
        }
    }
    let depth = usize::from(!out.is_empty());
    out.extend((0..pages.len()).filter(|&i| !seen[i]).map(|i| (i, depth)));
    out
}

/// The breadcrumbs to a page: the tree's nodes above it, then it.
pub fn crumbs(tree: &[(usize, usize)], page: usize) -> Vec<usize> {
    let Some(at) = tree.iter().position(|&(p, _)| p == page) else {
        return vec![page];
    };
    let mut depth = tree[at].1;
    let mut out = vec![page];
    for &(p, d) in tree[..at].iter().rev() {
        if d < depth {
            out.push(p);
            depth = d;
        }
    }
    out.reverse();
    out
}

/// The search: each line of a page's text (not its frontmatter) holding every word typed, any
/// case, as (page, line in the file, the line). At most 200.
pub fn search(pages: &[Page], query: &str) -> Vec<(usize, usize, String)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    for (i, p) in pages.iter().enumerate() {
        let (_, start) = front(&p.text);
        for (n, line) in p.text.lines().enumerate().skip(start) {
            let low = line.to_lowercase();
            if words.iter().all(|w| low.contains(w.as_str())) {
                out.push((i, n, line.trim().to_string()));
                if out.len() == 200 {
                    return out;
                }
            }
        }
    }
    out
}

/// The search box's keys under the Wiki tab (`shown`): `/` opens it, and a typed character opens it
/// with that character, so typing under the tab never reaches the chat's draft; while open, Esc
/// clears and closes it, ↵ closes it, ⌫ deletes. Whether the key was taken.
pub fn search_key(
    shown: bool,
    query: &mut String,
    finding: &mut bool,
    key: &str,
    typed: Option<&str>,
    plain: bool,
) -> bool {
    let typed = typed.filter(|t| plain && !t.is_empty() && !t.chars().any(char::is_control));
    if !shown {
        return false;
    }
    match (*finding, key) {
        (false, "/") if plain => *finding = true,
        (true, "escape") => {
            query.clear();
            *finding = false;
        }
        (true, "enter") => *finding = false,
        (true, "backspace") => _ = query.pop(),
        _ => match typed {
            Some(t) => {
                *finding = true;
                query.push_str(t);
            }
            None => return false,
        },
    }
    true
}

/// When the wiki last changed, and the pull request that did it when a page's date is the newest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Last {
    pub at: i64,
    /// A page's `updated` with no time: its midnight, UTC.
    pub day_only: bool,
    pub pr: Option<u64>,
}

/// A frontmatter date or time in seconds, and whether it is a day only: `2026-12-15` (its midnight,
/// UTC) or `2026-12-15T04:10:00Z`.
pub fn when(v: &str) -> Option<(i64, bool)> {
    let v = v.trim().trim_matches(['"', '\'']);
    match v.len() {
        10 => Some((model::epoch(&format!("{v}T00:00:00Z"))?, true)),
        _ => Some((model::epoch(v)?, false)),
    }
}

/// A pull request's number in a page's `sources`: `#48` or `…/pull/48`, the newest when several.
pub fn pr_of(sources: &str) -> Option<u64> {
    let after = |sep: &str| -> Vec<u64> {
        (sources.split(sep).skip(1))
            .filter_map(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
            .collect()
    };
    after("/pull/").into_iter().chain(after("#")).max()
}

/// When the wiki last changed: its record's `generatedAt` (the index's), or the newest `updated` of
/// its pages (the log's left out: a log line alone changes no page) when that day is as new or newer,
/// with the newest pull request those pages name. A date more than a day ahead is left out.
pub fn last(pages: &[Page], now: i64) -> Option<Last> {
    let sane = |(at, day): (i64, bool)| (at <= now + DAY).then_some((at, day));
    let record = find_exact(pages, "index.md")
        .and_then(|i| when(&field(&pages[i].text, "generatedAt")?))
        .and_then(sane)
        .map(|(at, _)| at);
    let dated: Vec<((i64, bool), Option<u64>)> = (pages.iter())
        .filter(|p| p.path != "log.md")
        .filter_map(|p| {
            let at = sane(when(&field(&p.text, "updated")?)?)?;
            Some((at, field(&p.text, "sources").and_then(|s| pr_of(&s))))
        })
        .collect();
    let newest = dated.iter().map(|&(at, _)| at).max_by_key(|&(at, _)| at);
    let page = newest.map(|(at, day_only)| Last {
        at,
        day_only,
        pr: (dated.iter().filter(|(a, _)| a.0 == at))
            .filter_map(|&(_, pr)| pr)
            .max(),
    });
    match (record, page) {
        (Some(r), Some(p)) if r < p.at + if p.day_only { DAY } else { 1 } => Some(p),
        (Some(r), _) => Some(Last {
            at: r,
            day_only: false,
            pr: None,
        }),
        (None, p) => p,
    }
}

/// Whether the wiki is fresh: the dot's green. A day-only date counts to that day's end.
pub fn fresh(last: &Last, now: i64) -> bool {
    now - (last.at + if last.day_only { DAY - 1 } else { 0 }) <= FRESH_SECS
}

/// How long ago, in words: "just now", "5 minutes ago", "2 hours ago", "3 days ago"; a day-only
/// date "today" or "N days ago".
pub fn ago(at: i64, now: i64, day_only: bool) -> String {
    let s = (now - at).max(0);
    let (n, unit) = match s {
        _ if day_only && s < DAY => return "today".into(),
        _ if day_only => (s / DAY, "day"),
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..DAY => (s / 3600, "hour"),
        _ => (s / DAY, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The footer's words: which pull request last updated the wiki, and when.
pub fn footer(last: Option<Last>, now: i64) -> String {
    match last {
        None => "No date in its pages".into(),
        Some(l) => {
            let ago = ago(l.at, now, l.day_only);
            match l.pr {
                Some(pr) => format!("Updated by PR #{pr} · {ago}"),
                None => format!("Updated {ago}"),
            }
        }
    }
}

/// How many files the read left out, in words.
pub fn left_words(n: usize) -> String {
    format!("{n} page{} left out", if n == 1 { "" } else { "s" })
}

/// Whether the engine is writing this project's wiki now: its `wiki` item queued, running or held.
pub fn writing(items: &[model::Item], repo: &str) -> bool {
    items.iter().any(|i| {
        i.kind == "wiki"
            && i.repo.as_deref() == Some(repo)
            && ["queued", "running", "paused", "blocked"].contains(&i.status.as_str())
    })
}

/// The pull request a finished `wiki` run of this project opened, and whether it is still open
/// (among `open`, your open PRs): its pages show in the checkout only once it is merged and pulled,
/// and the engine writes no other while it is open.
pub fn written_in(items: &[model::Item], open: &[&str], repo: &str) -> Option<(String, bool)> {
    let i = items
        .iter()
        .find(|i| i.kind == "wiki" && i.repo.as_deref() == Some(repo))?;
    let url = (i.status == "done").then(|| i.prs.as_ref()?.first().cloned())??;
    let still = open.contains(&url.as_str());
    Some((url, still))
}

/// A read that lands is kept only for the place last asked: switched from a large wiki to a small
/// one, the large one's read landing last would cover the shown project's, and nothing asks again.
pub fn keep<P: PartialEq>(asked: Option<&P>, landed: &P) -> bool {
    asked == Some(landed)
}

/// What the tab says while the wiki's folder isn't known: the engine's error when its snapshot
/// was never read, else that it's reading.
pub fn waiting(snapshot: bool, error: Option<&str>) -> &str {
    error.filter(|_| !snapshot).unwrap_or("Reading…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_for_a_place_no_longer_asked_is_dropped() {
        let (a, b) = ("A", "B");
        assert!(keep(Some(&b), &b));
        assert!(!keep(Some(&b), &a), "A's read landing after B was asked");
        assert!(!keep(None, &a));
    }

    #[test]
    fn a_snapshot_never_read_says_its_error_not_reading() {
        assert_eq!(
            waiting(false, Some("Autopilot: no engine")),
            "Autopilot: no engine"
        );
        assert_eq!(waiting(false, None), "Reading…");
        // A snapshot read once stays: the folder is what's still unknown.
        assert_eq!(waiting(true, Some("Autopilot: no engine")), "Reading…");
    }

    fn pg(path: &str, text: &str) -> Page {
        Page {
            path: path.into(),
            text: text.into(),
            cut: false,
        }
    }

    /// A scratch folder for one test, gone when it ends.
    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let d = std::env::temp_dir().join(format!("wiki-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Scratch(d)
        }
        fn put(&self, path: &str, text: &str) {
            let f = self.0.join(path);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn its_folder_is_the_projects_own_else_blockodile_wiki() {
        assert_eq!(dir_of(None, "a/b"), ".blockodile/wiki");
        assert_eq!(dir_of(Some("x/y=wiki a/b=docs/vault"), "a/b"), "docs/vault");
        assert_eq!(dir_of(Some("x/y=wiki"), "a/b"), ".blockodile/wiki");
        // Out of the checkout, or not a pair: not taken.
        for bad in [
            "a/b=../up",
            "a/b=/etc",
            "a/b=docs/.git",
            "a/b=",
            "a/b",
            "a/b=docs/vault/",
            "a=docs",
        ] {
            assert_eq!(dir_of(Some(bad), "a/b"), ".blockodile/wiki", "{bad}");
            assert!(!pair(bad), "{bad}");
        }
        assert!(pair("a/b=.blockodile/wiki"));
        assert!(!pair("a/b=.blockodile/other"));
        assert!(!pair("a/b=.blockodile/wiki/.."));
        assert_eq!(dir_of(Some("a/b=docs/wiki"), "a/b"), "docs/wiki");
        assert!(pair("a.b/c-d=docs/vault"));
    }

    #[test]
    fn reads_the_md_files_under_its_folder_and_no_other() {
        let s = Scratch::new("read");
        s.put("docs/wiki/index.md", "# Index");
        s.put("docs/wiki/modules/cli.md", "# CLI");
        s.put("docs/wiki/notes.txt", "no");
        s.put("docs/wiki/.obsidian/x.md", "no");
        let read = read(&s.0, "docs/wiki").unwrap();
        let paths: Vec<_> = read.pages.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, ["index.md", "modules/cli.md"]);
        assert_eq!(read.left_out, 0);
        // No folder: no wiki yet, not an error.
        let none = super::read(&s.0, "docs/none").unwrap();
        assert!(none.pages.is_empty());
    }

    #[test]
    fn links_are_left_out_and_never_followed_out_of_the_checkout() {
        let s = Scratch::new("links");
        let away = Scratch::new("links-away");
        away.put("secret.md", "# Secret");
        s.put("docs/wiki/index.md", "# Index");
        std::os::unix::fs::symlink(&away.0, s.0.join("docs/wiki/away")).unwrap();
        std::os::unix::fs::symlink(away.0.join("secret.md"), s.0.join("docs/wiki/s.md")).unwrap();
        let read = read(&s.0, "docs/wiki").unwrap();
        let paths: Vec<_> = read.pages.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, ["index.md"], "the pages read stay the same");
        assert_eq!(read.left_out, 1, "the linked page is counted");
        // A wiki folder that is itself a link out of the checkout isn't read.
        std::os::unix::fs::symlink(&away.0, s.0.join("docs/out")).unwrap();
        assert_eq!(
            super::read(&s.0, "docs/out").unwrap_err(),
            "docs/out leads out of the project's folder: not read"
        );
    }

    #[test]
    fn a_folder_it_cant_read_is_an_error_not_no_wiki() {
        let s = Scratch::new("unreadable");
        s.put("docs/wiki", "a file, not a folder");
        assert!(
            read(&s.0, "docs/wiki")
                .unwrap_err()
                .starts_with("Couldn't read docs/wiki: ")
        );
    }

    #[test]
    fn a_page_not_clean_utf8_or_too_big_is_read_cut_not_dropped() {
        let s = Scratch::new("big");
        std::fs::create_dir_all(s.0.join("w")).unwrap();
        std::fs::write(s.0.join("w/odd.md"), b"caf\xe9 au lait").unwrap();
        s.put(
            "w/big.md",
            &"x".repeat(crate::specs::MAX_BYTES as usize + 10),
        );
        let read = read(&s.0, "w").unwrap();
        assert_eq!(read.pages[1].text, "caf\u{fffd} au lait");
        assert!(read.pages[0].cut && !read.pages[1].cut);
        assert_eq!(
            (left_words(1), left_words(2)),
            ("1 page left out".into(), "2 pages left out".into())
        );
        assert_eq!(read.pages[0].text.len(), crate::specs::MAX_BYTES as usize);
    }

    #[test]
    fn all_pages_together_stop_at_8_mib() {
        let s = Scratch::new("total");
        let page = "x".repeat(crate::specs::MAX_BYTES as usize);
        for n in 0..17 {
            s.put(&format!("w/p{n:02}.md"), &page);
        }
        let read = read(&s.0, "w").unwrap();
        assert_eq!((read.pages.len(), read.left_out), (16, 1));
    }

    #[test]
    fn frontmatter_fields_and_titles() {
        let p = pg(
            "modules/cli.md",
            "---\ntitle: \"The CLI\"\nupdated: 2026-12-14\nsources:\n  [\n    https://github.com/a/b/pull/48,\n    apps/cli\n  ]\n---\n# Heading\n",
        );
        assert_eq!(field(&p.text, "title").as_deref(), Some("The CLI"));
        assert_eq!(field(&p.text, "updated").as_deref(), Some("2026-12-14"));
        assert!(field(&p.text, "sources").unwrap().contains("/pull/48,"));
        assert_eq!(field(&p.text, "status"), None);
        assert_eq!(title(&p), "The CLI");
        assert_eq!(
            title(&pg("a.md", "---\nx: 1\n---\n# The `a` page\n")),
            "The a page"
        );
        assert_eq!(title(&pg("run-and-test.md", "words")), "run and test");
        // No closing line: no frontmatter.
        assert_eq!(field("---\ntitle: x\n", "title"), None);
    }

    #[test]
    fn inline_marks_code_bold_and_links() {
        let i = inline(
            "modules/cli.md",
            "Run `make` **now**: see [setup](../setup.md#run), [[wiki/decisions/x|the call]] and [site](https://a.b).",
        );
        assert_eq!(i.text, "Run make now: see setup, the call and site.");
        let at = |r: &Range<usize>| &i.text[r.clone()];
        let got: Vec<_> = i.marks.iter().map(|(r, m)| (at(r), m.clone())).collect();
        assert_eq!(
            got,
            [
                ("make", Mark::Code),
                ("now", Mark::Bold),
                ("setup", Mark::Link(Href::Page("setup.md".into()))),
                (
                    "the call",
                    Mark::Link(Href::Page("wiki/decisions/x.md".into()))
                ),
                ("site", Mark::Link(Href::Web("https://a.b".into()))),
            ]
        );
        // Unclosed marks and an anchor alone stay text.
        let i = inline("a.md", "a `b and [c](#top) * d [e");
        assert_eq!(i.text, "a `b and c * d [e");
        assert!(i.marks.is_empty());
        assert_eq!(inline("", "[[wiki/a/cli]]").text, "cli");
        // Another scheme is text, never opened.
        for odd in [
            "file:///etc/passwd",
            "vscode://x",
            "javascript:alert(1)",
            "https://a b",
        ] {
            assert!(
                inline("a.md", &format!("[x]({odd})")).marks.is_empty(),
                "{odd}"
            );
        }
    }

    #[test]
    fn links_that_leave_the_wiki_or_arent_pages_are_text() {
        for odd in [
            "../../README.md",
            "../../apps/cli/src/main.ts",
            "a.png",
            "/../x",
        ] {
            assert!(
                inline("index.md", &format!("[r]({odd})")).marks.is_empty(),
                "{odd}"
            );
        }
        let page = |from: &str, h: &str| inline(from, &format!("[r]({h})")).marks[0].1.clone();
        assert_eq!(
            page("a/b.md", "../c"),
            Mark::Link(Href::Page("c.md".into()))
        );
        assert_eq!(
            page("a/b.md", "v1.2-notes"),
            Mark::Link(Href::Page("a/v1.2-notes.md".into()))
        );
        // An index linking the repository's README leaves the wiki's own README.md unlinked, last.
        let pages = vec![
            pg("README.md", "# Wiki readme"),
            pg("index.md", "- [r](../../README.md)\n"),
        ];
        assert_eq!(tree(&pages), [(1, 0), (0, 1)]);
    }

    #[test]
    fn text_with_accents_keeps_each_mark_on_its_word() {
        let i = inline("a.md", "Ça `crée` **été** [über](b.md) fin");
        assert_eq!(i.text, "Ça crée été über fin");
        let words: Vec<_> = i.marks.iter().map(|(r, _)| &i.text[r.clone()]).collect();
        assert_eq!(words, ["crée", "été", "über"]);
        assert_eq!(
            blocks("# Überblick\n- élément\n"),
            [
                (0, Block::Heading(1, "Überblick".into())),
                (1, Block::Item(0, "•".into(), "élément".into()))
            ]
        );
        let pages = vec![pg("a.md", "Das ist über alles.\n")];
        assert_eq!(
            search(&pages, "ÜBER"),
            [(0, 0, "Das ist über alles.".into())]
        );
    }

    #[test]
    fn blocks_of_a_page() {
        let text = "---\ntitle: T\n---\n# T\n\nOne line\nand more.\n\n## Modules\n\n- a\n  - b\n    goes on\n1. first\n\n```sh\nmake check\n# not a heading\n```\n\n| A | B |\n|---|---|\n| x | y |\n\n---\n> quoted\n";
        let b = blocks(text);
        assert_eq!(
            b,
            [
                (3, Block::Heading(1, "T".into())),
                (5, Block::Para("One line and more.".into())),
                (8, Block::Heading(2, "Modules".into())),
                (10, Block::Item(0, "•".into(), "a".into())),
                (11, Block::Item(1, "•".into(), "b goes on".into())),
                (13, Block::Item(0, "1.".into(), "first".into())),
                (15, Block::Code("make check\n# not a heading".into())),
                (20, Block::Code("| A | B |\n| x | y |".into())),
                (24, Block::Rule),
                (25, Block::Para("quoted".into())),
            ]
        );
        assert_eq!(headings(&b), [(2, 2, "Modules".into())]);
        assert_eq!(block_at(&b, 17), 6);
        assert_eq!(block_at(&b, 0), 0);
    }

    #[test]
    fn the_tree_follows_the_index_then_the_rest() {
        let pages = vec![
            pg("architecture.md", "# Architecture"),
            pg(
                "index.md",
                "---\ngeneratedCommit: abc\n---\n# Index\n\n- [Overview](overview.md)\n- [Architecture](architecture.md)\n  - [CLI](modules/cli.md)\n- [[setup|Run and test]]\n- [Again](overview.md)\n- [Gone](gone.md)\n",
            ),
            pg("log.md", "# Log"),
            pg("modules/cli.md", "# CLI"),
            pg("overview.md", "# Overview"),
            pg("setup.md", "# Setup"),
        ];
        let t = tree(&pages);
        assert_eq!(t, [(1, 0), (4, 1), (0, 1), (3, 2), (5, 1), (2, 1)]);
        assert_eq!(crumbs(&t, 3), [1, 0, 3]);
        assert_eq!(crumbs(&t, 1), [1]);
        // No index: every page, by path.
        assert_eq!(tree(&pages[2..4]), [(0, 0), (1, 0)]);
        // A vault's short link finds the one page it ends.
        assert_eq!(find(&pages, "cli.md"), Some(3));
        assert_eq!(find(&pages, "nope.md"), None);
    }

    #[test]
    fn a_page_under_an_unlinked_label_isnt_put_under_the_page_above() {
        let pages = vec![
            pg(
                "index.md",
                "- [Overview](overview.md)\n- Modules\n  - [CLI](modules/cli.md)\n",
            ),
            pg("modules/cli.md", "# CLI"),
            pg("overview.md", "# Overview"),
        ];
        let t = tree(&pages);
        assert_eq!(t, [(0, 0), (2, 1), (1, 1)]);
        assert_eq!(crumbs(&t, 1), [0, 1]);
    }

    #[test]
    fn the_tree_reads_the_index_as_its_blocks_do() {
        // A ~~~ fence holding backticks, a rule and a bold line are no list items.
        let pages = vec![
            pg(
                "index.md",
                "~~~\n```\n- [In code](code.md)\n~~~\n---\n**[Bold](bold.md)**\n- [A](a.md)\n",
            ),
            pg("a.md", "# A"),
            pg("bold.md", "# Bold"),
            pg("code.md", "# Code"),
        ];
        assert_eq!(tree(&pages), [(0, 0), (1, 1), (2, 1), (3, 1)]);
    }

    #[test]
    fn this_repos_own_vault_reads_as_a_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let w = Wiki::new(read(&root, ".blockodile/wiki").unwrap(), 0);
        assert_eq!(w.pages[w.tree[0].0].path, "index.md");
        assert_eq!(w.tree.len(), w.pages.len(), "each page once");
        assert_eq!(w.left_out, 0);
        // Its wikilinks name pages: the index links its wiki page and the Wiki tab's own.
        let linked = |p: &str| (w.tree.iter()).any(|&(i, d)| w.pages[i].path == p && d == 1);
        assert!(linked("wiki/architecture/project-wiki.md"));
        assert!(linked("wiki/architecture/desktop-wiki.md"));
    }

    #[test]
    fn search_finds_each_line_with_every_word() {
        let pages = vec![
            pg(
                "a.md",
                "---\ntitle: Hooks here\n---\n# Hooks\nThe hook runs first.\nNothing.\n",
            ),
            pg("b.md", "A HOOK that runs.\n"),
        ];
        assert_eq!(
            search(&pages, "hook RUNS"),
            [
                (0, 4, "The hook runs first.".into()),
                (1, 0, "A HOOK that runs.".into())
            ]
        );
        assert!(search(&pages, "  ").is_empty());
    }

    #[test]
    fn the_search_box_takes_the_keys_under_the_tab_only() {
        let (mut q, mut on) = (String::new(), false);
        let mut key = |shown, k: &str, typed: Option<&str>, plain| {
            let took = search_key(shown, &mut q, &mut on, k, typed, plain);
            (took, q.clone(), on)
        };
        assert_eq!(
            key(false, "a", Some("a"), true),
            (false, "".into(), false),
            "tab hidden"
        );
        assert_eq!(
            key(true, "/", Some("/"), true),
            (true, "".into(), true),
            "/ opens it"
        );
        assert_eq!(key(true, "h", Some("h"), true), (true, "h".into(), true));
        assert_eq!(key(true, "i", Some("i"), true), (true, "hi".into(), true));
        assert_eq!(key(true, "backspace", None, true), (true, "h".into(), true));
        assert_eq!(
            key(true, "enter", None, true),
            (true, "h".into(), false),
            "↵ leaves it"
        );
        // Typing under the tab opens it with what's typed: never into the chat's draft.
        assert_eq!(key(true, "o", Some("o"), true), (true, "ho".into(), true));
        assert_eq!(
            key(true, "escape", None, true),
            (true, "".into(), false),
            "Esc clears"
        );
        assert_eq!(
            key(true, "k", Some("k"), false),
            (false, "".into(), false),
            "a chord goes on"
        );
        assert_eq!(
            key(true, "escape", None, true),
            (false, "".into(), false),
            "closed: Esc goes on"
        );
    }

    #[test]
    fn freshness_and_footer_words() {
        let now = model::epoch("2026-12-15T12:00:00Z").unwrap();
        let pages = vec![
            pg(
                "index.md",
                "---\ngeneratedAt: 2026-12-15T10:00:00Z\nupdated: 2026-12-01\n---\n",
            ),
            pg(
                "a.md",
                "---\nupdated: 2026-12-14\nsources: [#47, https://github.com/a/b/pull/48]\n---\n",
            ),
            pg("b.md", "---\nupdated: 2026-12-10\nsources: [#50]\n---\n"),
        ];
        // The record is newer than every page: no page's PR is named.
        let l = last(&pages, now);
        assert_eq!(
            l,
            Some(Last {
                at: now - 7200,
                day_only: false,
                pr: None
            })
        );
        assert_eq!(footer(l, now), "Updated 2 hours ago");
        assert!(fresh(&l.unwrap(), now));
        // A page of the record's day is newest: the newest PR of that day's pages, as a day.
        let mut same = pages.clone();
        same.push(pg(
            "c.md",
            "---\nupdated: 2026-12-15\nsources: [#51]\n---\n",
        ));
        same.push(pg(
            "d.md",
            "---\nupdated: 2026-12-15\nsources: [#53, #52]\n---\n",
        ));
        let l = last(&same, now);
        assert_eq!(l.unwrap().pr, Some(53));
        assert_eq!(footer(l, now), "Updated by PR #53 · today");
        // Pages' dates alone, no record, no pull request.
        let old = vec![pg(
            "a.md",
            "---\nupdated: 2026-12-01\nsources: [src/]\n---\n",
        )];
        let l = last(&old, now);
        assert_eq!(footer(l, now), "Updated 14 days ago");
        assert!(!fresh(&l.unwrap(), now));
        assert_eq!(
            footer(last(&[pg("a.md", "# A")], now), now),
            "No date in its pages"
        );
        // A day counts to its end: 7 days ago is still fresh.
        let week = Last {
            at: now - 12 * 3600 - 7 * 86400,
            day_only: true,
            pr: None,
        };
        assert!(fresh(&week, now));
        assert_eq!(ago(now - 30, now, false), "just now");
        assert_eq!(ago(now - 60, now, false), "1 minute ago");
        assert_eq!(ago(now - 86400, now, false), "1 day ago");
        assert_eq!(ago(now - 3600, now, true), "today");
        assert_eq!(ago(now - 2 * 86400, now, true), "2 days ago");
        assert_eq!(pr_of("[#47, x/pull/9]"), Some(47));
        assert_eq!(pr_of("[apps/cli]"), None);
    }

    #[test]
    fn dates_ahead_and_the_log_dont_keep_it_fresh() {
        let now = model::epoch("2026-12-15T12:00:00Z").unwrap();
        let pages = vec![
            pg("index.md", "---\ngeneratedAt: 2027-06-01T00:00:00Z\n---\n"),
            pg("a.md", "---\nupdated: 2026-01-01\n---\n"),
            pg("b.md", "---\nupdated: 2030-01-01\n---\n"),
            pg("log.md", "---\nupdated: 2026-12-15\nsources: [#9]\n---\n"),
        ];
        let l = last(&pages, now).unwrap();
        assert_eq!(l.at, model::epoch("2026-01-01T00:00:00Z").unwrap());
        assert!(!fresh(&l, now));
    }

    #[test]
    fn writing_while_its_wiki_item_is_going() {
        let it = |repo: &str, status: &str| -> model::Item {
            serde_json::from_value(serde_json::json!({
                "id": "wiki-a-b", "kind": "wiki", "status": status, "repo": repo
            }))
            .unwrap()
        };
        assert!(writing(&[it("a/b", "running")], "a/b"));
        assert!(writing(&[it("a/b", "queued")], "a/b"));
        assert!(!writing(&[it("a/b", "done")], "a/b"));
        assert!(!writing(&[it("x/y", "running")], "a/b"));
        let mut done = it("a/b", "done");
        assert_eq!(written_in(&[done.clone()], &[], "a/b"), None);
        let url = "https://github.com/a/b/pull/9";
        done.prs = Some(vec![url.into()]);
        assert_eq!(
            written_in(&[done.clone()], &[], "a/b"),
            Some((url.into(), false))
        );
        assert_eq!(
            written_in(&[done.clone()], &[url], "a/b"),
            Some((url.into(), true)),
            "still open"
        );
        assert_eq!(written_in(&[done], &[], "x/y"), None);
    }
}

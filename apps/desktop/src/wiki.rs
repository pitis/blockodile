//! A project's wiki as the Wiki tab reads it (#37): the markdown pages in its folder of the project's
//! checkout (`docs/wiki`, or the project's own in `wikiDirByRepo`), the tree its index's links give,
//! each page's blocks and headings, the search, and how fresh it is. Pure: `wiki_view.rs` draws it.

use std::ops::Range;
use std::path::Path;

use crate::model;

/// A page: its path under the wiki's folder ("modules/cli.md") and its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub path: String,
    pub text: String,
}

const MAX_PAGES: usize = 1000;
const MAX_BYTES: u64 = 1 << 20;
/// Green while the newest generation or page update is this recent (the ticket: 7 days).
pub const FRESH_SECS: i64 = 7 * 86400;

/// The project's wiki folder, as the engine's `wiki_dir` takes it: the pair for `repo` in
/// `wikiDirByRepo` ("owner/repo=docs/vault", space separated), else `docs/wiki`. A folder that
/// would leave the checkout (absolute, `..`, a dot segment) isn't taken, as the engine's pattern.
pub fn dir_of(by_repo: Option<&str>, repo: &str) -> String {
    let ok = |d: &str| {
        !d.is_empty()
            && d.split('/').all(|s| {
                !s.is_empty()
                    && !s.starts_with('.')
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            })
    };
    let mut dir = "docs/wiki".to_string();
    for pair in by_repo.unwrap_or("").split_whitespace() {
        if let Some((r, d)) = pair.split_once('=')
            && r == repo
            && ok(d)
        {
            dir = d.to_string();
        }
    }
    dir
}

/// The pages under `dir`, by path: `*.md`, in its folders too; symlinks and dot folders left out.
// shortcut: at most 1000 pages of 1 MiB each; a wiki that big gets a lazy read.
pub fn read(dir: &Path) -> Vec<Page> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<Page>) {
        let Ok(list) = std::fs::read_dir(at) else {
            return;
        };
        for e in list.flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().to_string());
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if out.len() >= MAX_PAGES || name.starts_with('.') {
                continue;
            }
            if meta.is_dir() {
                walk(root, &path, out);
            } else if meta.is_file() && name.ends_with(".md") && meta.len() <= MAX_BYTES {
                let (Ok(rel), Ok(text)) = (path.strip_prefix(root), std::fs::read_to_string(&path))
                else {
                    continue;
                };
                let rel = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>();
                out.push(Page {
                    path: rel.join("/"),
                    text,
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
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
/// wiki's root, `.md` added when it has none), a web address, or nothing (an anchor alone).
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
            ".." => _ = parts.pop(),
            s => parts.push(s),
        }
    }
    let path = parts.join("/");
    Some(Href::Page(if path.ends_with(".md") {
        path
    } else {
        format!("{path}.md")
    }))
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
    (pages.iter().position(|p| p.path == path)).or_else(|| {
        let tail = format!("/{path}");
        let mut hits = (pages.iter().enumerate()).filter(|(_, p)| p.path.ends_with(&tail));
        match (hits.next(), hits.next()) {
            (Some((i, _)), None) => Some(i),
            _ => None,
        }
    })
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

/// The tree: the index first, then the pages its links name in their order, a list item's depth
/// by its indent; the pages it doesn't link last, by path. As (page, depth).
pub fn tree(pages: &[Page]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    if let Some(ix) = find_exact(pages, "index.md") {
        out.push((ix, 0));
        let (_, start) = front(&pages[ix].text);
        let mut code = false;
        for line in pages[ix].text.lines().skip(start) {
            let t = line.trim_start();
            if t.starts_with("```") || t.starts_with("~~~") {
                code = !code;
            }
            let listed = t.starts_with(['-', '*', '+'])
                || t.split_once(". ")
                    .is_some_and(|(n, _)| n.chars().all(|c| c.is_ascii_digit()));
            if code || !listed && !t.contains("](") && !t.contains("[[") {
                continue;
            }
            let depth = 1 + if listed {
                (line.len() - t.len()) / 2
            } else {
                0
            };
            for (_, m) in inline("index.md", t).marks {
                if let Mark::Link(Href::Page(p)) = m
                    && let Some(i) = find(pages, &p)
                    && !out.iter().any(|&(o, _)| o == i)
                {
                    out.push((i, depth));
                }
            }
        }
    }
    let rest: Vec<usize> = (0..pages.len())
        .filter(|i| !out.iter().any(|&(o, _)| o == *i))
        .collect();
    let depth = usize::from(!out.is_empty());
    out.extend(rest.into_iter().map(|i| (i, depth)));
    out
}

fn find_exact(pages: &[Page], path: &str) -> Option<usize> {
    pages.iter().position(|p| p.path == path)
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

/// A frontmatter date or time in seconds: `2026-12-15` (its midnight, UTC) or `2026-12-15T04:10:00Z`.
pub fn when(v: &str) -> Option<i64> {
    let v = v.trim().trim_matches(['"', '\'']);
    match v.len() {
        10 => model::epoch(&format!("{v}T00:00:00Z")),
        _ => model::epoch(v),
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

/// When the wiki was last changed: the latest of its record's `generatedAt` (the index's) and its
/// pages' `updated`, and the pull request the latest-updated page names, if it names one.
pub fn last(pages: &[Page]) -> Option<(i64, Option<u64>)> {
    let record =
        find_exact(pages, "index.md").and_then(|i| when(&field(&pages[i].text, "generatedAt")?));
    let updated = (pages.iter())
        .filter_map(|p| {
            Some((
                when(&field(&p.text, "updated")?)?,
                field(&p.text, "sources").and_then(|s| pr_of(&s)),
            ))
        })
        .max_by_key(|&(at, pr)| (at, pr.is_some()));
    match (record, updated) {
        (None, None) => None,
        (r, u) => Some((
            r.into_iter().chain(u.map(|u| u.0)).max()?,
            u.and_then(|u| u.1),
        )),
    }
}

/// Whether a wiki last changed at `at` is fresh: the dot's green.
pub fn fresh(at: i64, now: i64) -> bool {
    now - at <= FRESH_SECS
}

/// How long ago, in words: "just now", "5 minutes ago", "2 hours ago", "3 days ago".
pub fn ago(at: i64, now: i64) -> String {
    let s = (now - at).max(0);
    let (n, unit) = match s {
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86400 => (s / 3600, "hour"),
        _ => (s / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The footer's words: which pull request last updated the wiki, and when.
pub fn footer(last: Option<(i64, Option<u64>)>, now: i64) -> String {
    match last {
        None => "No date in its pages".into(),
        Some((at, Some(pr))) => format!("Updated by PR #{pr} · {}", ago(at, now)),
        Some((at, None)) => format!("Updated {}", ago(at, now)),
    }
}

/// Whether the engine is writing this project's wiki now: its `wiki` item queued, running or held.
pub fn writing(items: &[model::Item], repo: &str) -> bool {
    items.iter().any(|i| {
        i.kind == "wiki"
            && i.repo.as_deref() == Some(repo)
            && ["queued", "running", "paused", "blocked"].contains(&i.status.as_str())
    })
}

/// The pull request a finished `wiki` run of this project opened: its pages show in the checkout
/// only once that is merged and pulled.
pub fn written_in(items: &[model::Item], repo: &str) -> Option<String> {
    let i = items
        .iter()
        .find(|i| i.kind == "wiki" && i.repo.as_deref() == Some(repo))?;
    (i.status == "done").then(|| i.prs.as_ref()?.first().cloned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pg(path: &str, text: &str) -> Page {
        Page {
            path: path.into(),
            text: text.into(),
        }
    }

    #[test]
    fn its_folder_is_the_projects_own_else_docs_wiki() {
        assert_eq!(dir_of(None, "a/b"), "docs/wiki");
        assert_eq!(dir_of(Some("x/y=wiki a/b=docs/vault"), "a/b"), "docs/vault");
        assert_eq!(dir_of(Some("x/y=wiki"), "a/b"), "docs/wiki");
        // Out of the checkout, or not a pair: not taken.
        for bad in ["a/b=../up", "a/b=/etc", "a/b=docs/.git", "a/b=", "a/b"] {
            assert_eq!(dir_of(Some(bad), "a/b"), "docs/wiki", "{bad}");
        }
    }

    #[test]
    fn reads_the_md_files_under_its_folder_and_no_other() {
        let d = std::env::temp_dir().join(format!("wiki-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("modules")).unwrap();
        std::fs::create_dir_all(d.join(".obsidian")).unwrap();
        std::fs::write(d.join("index.md"), "# Index").unwrap();
        std::fs::write(d.join("modules/cli.md"), "# CLI").unwrap();
        std::fs::write(d.join("notes.txt"), "no").unwrap();
        std::fs::write(d.join(".obsidian/x.md"), "no").unwrap();
        let read = read(&d);
        let _ = std::fs::remove_dir_all(&d);
        let paths: Vec<_> = read.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, ["index.md", "modules/cli.md"]);
        assert!(super::read(Path::new("/no/such/wiki")).is_empty());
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
    fn this_repos_own_vault_reads_as_a_tree() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/vault");
        let pages = read(&dir);
        let t = tree(&pages);
        assert_eq!(pages[t[0].0].path, "index.md");
        assert_eq!(t.len(), pages.len(), "each page once");
        // Its wikilinks name pages: the index links its wiki page and the Wiki tab's own.
        let linked = |p: &str| t.iter().any(|&(i, d)| pages[i].path == p && d == 1);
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
        let l = last(&pages);
        assert_eq!(l, Some((now - 7200, Some(48))));
        assert_eq!(footer(l, now), "Updated by PR #48 · 2 hours ago");
        assert!(fresh(now - 7200, now));
        assert!(fresh(now - FRESH_SECS, now));
        assert!(!fresh(now - FRESH_SECS - 1, now));
        // Pages' dates alone, no record, no pull request.
        let old = vec![pg(
            "a.md",
            "---\nupdated: 2026-12-01\nsources: [src/]\n---\n",
        )];
        let l = last(&old);
        assert_eq!(footer(l, now), "Updated 14 days ago");
        assert!(!fresh(l.unwrap().0, now));
        assert_eq!(
            footer(last(&[pg("a.md", "# A")]), now),
            "No date in its pages"
        );
        assert_eq!(ago(now - 30, now), "just now");
        assert_eq!(ago(now - 60, now), "1 minute ago");
        assert_eq!(ago(now - 86400, now), "1 day ago");
        assert_eq!(pr_of("[#47, x/pull/9]"), Some(47));
        assert_eq!(pr_of("[apps/cli]"), None);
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
        assert_eq!(written_in(&[done.clone()], "a/b"), None);
        done.prs = Some(vec!["https://github.com/a/b/pull/9".into()]);
        assert_eq!(
            written_in(&[done.clone()], "a/b").as_deref(),
            Some("https://github.com/a/b/pull/9")
        );
        assert_eq!(written_in(&[done], "x/y"), None);
    }
}

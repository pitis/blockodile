//! Node's `path.matchesGlob`: the minimatch bundled in Node 24 (`internal/deps/minimatch`), under
//! the options Node gives it. A line-by-line port, quirks included (a `\` in the pattern is a `/`):
//! the policy's checks were written and tested against exactly these answers.
//!
//! shortcut: `ſ` and `ı` match `s` and `i` here and not in Node (regress folds them), so a pattern
//! covers slightly more; to be the same, regress would have to follow the specification.

use crate::js::{self, Cache, Result, Stop, UnitRe, re};

const MAX_PATTERN_LENGTH: usize = 1024 * 64;
const NOCASE: bool = cfg!(any(target_os = "macos", windows));

/// Does `path` match `pattern`? An error where Node throws (a pattern too long, or one whose regular
/// expression is invalid).
pub fn matches_glob(path: &str, pattern: &str) -> Result<bool> {
    thread_local!(static COMPILED: Cache<Minimatch> = Cache::default());
    let compiled = COMPILED.with(|c| c.get(pattern, || Minimatch::new(pattern)))?;
    Ok(compiled.matches(path))
}

enum Part {
    Globstar,
    Literal(String),
    Pattern(Test),
}

/// A part with a wildcard: minimatch's shortcuts where it has one, else its regular expression.
enum Test {
    Star,
    StarDotExt(String),
    /// How many `?`, and the lowercased rest.
    Qmarks(usize, String),
    StarDotStar,
    DotStar,
    Re(UnitRe),
}

impl Test {
    fn test(&self, f: &str) -> bool {
        let ends = |ext: &str| {
            if NOCASE {
                js::lower(f).ends_with(ext)
            } else {
                f.ends_with(ext)
            }
        };
        match self {
            Self::Star => !f.is_empty() && !f.starts_with('.'),
            Self::StarDotExt(ext) => !f.starts_with('.') && ends(ext),
            Self::Qmarks(n, ext) => js::len(f) == *n && !f.starts_with('.') && ends(ext),
            Self::StarDotStar => !f.starts_with('.') && f.contains('.'),
            Self::DotStar => f != "." && f != ".." && f.starts_with('.'),
            Self::Re(re) => re.test(f),
        }
    }
}

struct Minimatch {
    empty: bool,
    set: Vec<Vec<Part>>,
}

impl Minimatch {
    fn new(pattern: &str) -> Result<Self> {
        check_length(pattern)?;
        let pattern = pattern.replace('\\', "/");
        if pattern.is_empty() {
            return Ok(Self {
                empty: true,
                set: vec![],
            });
        }
        let parts = js::unique(brace_expand(&pattern)?)
            .iter()
            .map(|s| slash_split(s))
            .collect();
        let set = second_phase(first_phase(parts))
            .iter()
            .map(|parts| parts.iter().map(|p| parse_part(p)).collect())
            .collect::<Result<_>>()?;
        Ok(Self { empty: false, set })
    }

    fn matches(&self, f: &str) -> bool {
        if self.empty {
            return f.is_empty();
        }
        let file = slash_split(f);
        self.set
            .iter()
            .any(|pattern| match_one(file.clone(), pattern))
    }
}

fn check_length(pattern: &str) -> Result<()> {
    if js::len(pattern) > MAX_PATTERN_LENGTH {
        return Err(Stop::Error("pattern is too long".into()));
    }
    Ok(())
}

fn slash_split(s: &str) -> Vec<String> {
    re!(r"/+").split(s).into_iter().map(String::from).collect()
}

fn index_of(parts: &[String], want: &str, from: isize) -> Option<usize> {
    let from = usize::try_from(from).unwrap_or(0);
    parts
        .iter()
        .skip(from)
        .position(|p| p == want)
        .map(|i| i + from)
}

fn at(parts: &[String], i: isize) -> Option<&str> {
    parts.get(usize::try_from(i).ok()?).map(String::as_str)
}

/// Drops `.` and empty parts between the first and the last; whether it dropped any.
fn drop_empty(parts: &mut Vec<String>) -> bool {
    let mut did = false;
    let mut i = 1;
    while i + 1 < parts.len() {
        let skip = i == 1 && parts[1].is_empty() && parts[0].is_empty();
        if !skip && (parts[i] == "." || parts[i].is_empty()) {
            did = true;
            parts.remove(i);
        } else {
            i += 1;
        }
    }
    if parts.len() == 2 && parts[0] == "." && (parts[1] == "." || parts[1].is_empty()) {
        did = true;
        parts.pop();
    }
    did
}

/// Resolves `<p>/..`; whether it resolved any. `dot`: a pattern's `x/../**` keeps a `.` in front.
fn drop_parents(parts: &mut Vec<String>, dot: bool) -> bool {
    let mut did = false;
    let mut from = 1;
    while let Some(dd) = index_of(parts, "..", from) {
        from = dd as isize + 1;
        let p = if dd == 0 {
            None
        } else {
            Some(parts[dd - 1].as_str())
        };
        if p.is_some_and(|p| !matches!(p, "" | "." | ".." | "**")) {
            did = true;
            let keep = dot && dd == 1 && parts.get(dd + 1).is_some_and(|p| p == "**");
            parts.splice(dd - 1..=dd, keep.then(|| ".".to_string()));
            if dot && parts.is_empty() {
                parts.push(String::new());
            }
            from = dd as isize - 1;
        }
    }
    did
}

fn optimize_file(mut parts: Vec<String>) -> Vec<String> {
    loop {
        let dropped = drop_empty(&mut parts);
        if !(drop_parents(&mut parts, false) || dropped) {
            break;
        }
    }
    if parts.is_empty() {
        vec![String::new()]
    } else {
        parts
    }
}

fn first_phase(mut all: Vec<Vec<String>>) -> Vec<Vec<String>> {
    loop {
        let mut did = false;
        let mut n = 0;
        while n < all.len() {
            let mut added = Vec::new();
            let parts = &mut all[n];
            let mut from = 0;
            while let Some(gs) = index_of(parts, "**", from) {
                from = gs as isize + 1;
                while parts.get(gs + 1).is_some_and(|p| p == "**") {
                    parts.remove(gs + 1);
                }
                let gs = gs as isize;
                let real = |p: Option<&str>| p.is_some_and(|p| !matches!(p, "" | "." | ".."));
                if at(parts, gs + 1) != Some("..")
                    || !real(at(parts, gs + 2))
                    || !real(at(parts, gs + 3))
                {
                    continue;
                }
                did = true;
                parts.remove(gs as usize);
                let mut other = parts.clone();
                other[gs as usize] = "**".into();
                added.push(other);
                from = gs;
            }
            did |= drop_empty(parts);
            did |= drop_parents(parts, true);
            all.append(&mut added);
            n += 1;
        }
        if !did {
            return all;
        }
    }
}

fn second_phase(mut all: Vec<Vec<String>>) -> Vec<Vec<String>> {
    for i in 0..all.len().saturating_sub(1) {
        for j in i + 1..all.len() {
            if let Some(both) = parts_match(&all[i], &all[j]) {
                all[i] = vec![];
                all[j] = both;
                break;
            }
        }
    }
    all.retain(|parts| !parts.is_empty());
    all
}

fn parts_match(a: &[String], b: &[String]) -> Option<Vec<String>> {
    let (mut ai, mut bi) = (0, 0);
    let mut result = Vec::new();
    let mut which = ' ';
    let plain = |p: &str| !p.is_empty() && !p.starts_with('.') && p != "**";
    while ai < a.len() && bi < b.len() {
        let (x, y) = (a[ai].as_str(), b[bi].as_str());
        if x == y {
            result.push(x.to_string());
            ai += 1;
            bi += 1;
        } else if x == "**" && a.get(ai + 1).is_some_and(|n| n == y) {
            result.push(x.to_string());
            ai += 1;
        } else if y == "**" && b.get(bi + 1).is_some_and(|n| n == x) {
            result.push(y.to_string());
            bi += 1;
        } else if x == "*" && plain(y) {
            if which == 'b' {
                return None;
            }
            which = 'a';
            result.push(x.to_string());
            ai += 1;
            bi += 1;
        } else if y == "*" && plain(x) {
            if which == 'a' {
                return None;
            }
            which = 'b';
            result.push(y.to_string());
            ai += 1;
            bi += 1;
        } else {
            return None;
        }
    }
    (a.len() == b.len()).then_some(result)
}

fn match_one(file: Vec<String>, pattern: &[Part]) -> bool {
    let file = optimize_file(file);
    let hidden = |f: &str| f.starts_with('.');
    let mut i = 0;
    while i < file.len() && i < pattern.len() {
        let hit = match &pattern[i] {
            Part::Globstar => {
                let rest = &pattern[i + 1..];
                if rest.is_empty() {
                    return !file[i..].iter().any(|f| hidden(f));
                }
                for from in i..file.len() {
                    if match_one(file[from..].to_vec(), rest) {
                        return true;
                    }
                    if hidden(&file[from]) {
                        break;
                    }
                }
                return false;
            }
            Part::Literal(p) => file[i] == *p,
            Part::Pattern(t) => t.test(&file[i]),
        };
        if !hit {
            return false;
        }
        i += 1;
    }
    if i == file.len() {
        return i == pattern.len();
    }
    i == file.len() - 1 && file[i].is_empty()
}

fn parse_part(pattern: &str) -> Result<Part> {
    check_length(pattern)?;
    if pattern == "**" {
        return Ok(Part::Globstar);
    }
    if pattern.is_empty() {
        return Ok(Part::Literal(String::new()));
    }
    let ext = |s: &str| if NOCASE { js::lower(s) } else { s.to_string() };
    let fast = if re!(r"^\*+$").test(pattern) {
        Some(Test::Star)
    } else if let Some(m) = re!(r"^\*+([^+@!?\*\[\(]*)$").exec(pattern) {
        Some(Test::StarDotExt(ext(m.text(1))))
    } else if let Some(m) = re!(r"^\?+([^+@!?\*\[\(]*)?$").exec(pattern) {
        Some(Test::Qmarks(js::len(pattern), ext(m.text(1))))
    } else if re!(r"^\*+\.\*+$").test(pattern) {
        Some(Test::StarDotStar)
    } else if re!(r"^\.\*+$").test(pattern) {
        Some(Test::DotStar)
    } else {
        None
    };
    Ok(match Ast::from_glob(pattern).into_pattern()? {
        Compiled::Literal(s) => Part::Literal(s),
        Compiled::Re(re) => Part::Pattern(fast.unwrap_or(Test::Re(re))),
    })
}

// ---- brace-expansion ----

// Characters no file name holds, for the `\{` and `\}` the package writes itself (every other `\`
// is a `/` by now).
const OPEN: char = '\u{10fffd}';
const CLOSE: char = '\u{10fffe}';

fn brace_expand(pattern: &str) -> Result<Vec<String>> {
    if !re!(r"\{(?:(?!\{).)*\}").test(pattern) {
        return Ok(vec![pattern.into()]);
    }
    let text = match pattern.strip_prefix("{}") {
        Some(rest) => format!("{OPEN}{CLOSE}{rest}"),
        None => pattern.into(),
    };
    let plain = |s: String| s.replace(OPEN, "{").replace(CLOSE, "}");
    Ok(expand(&text, true)?.into_iter().map(plain).collect())
}

/// The first balanced `{…}`: what is before it, in it and after it.
fn balanced(s: &str) -> Option<(&str, &str, &str)> {
    let find = |c: char, from: usize| s.get(from..).and_then(|t| t.find(c)).map(|i| i + from);
    let first = find('{', 0)?;
    let mut open = Some(first);
    let mut close = find('}', first + 1);
    close?;
    let mut begins: Vec<usize> = Vec::new();
    let mut left = s.len();
    let mut right = None;
    let mut i = Some(first);
    let mut result = None;
    while let (Some(here), None) = (i, result) {
        if Some(here) == open {
            begins.push(here);
            open = find('{', here + 1);
        } else if begins.len() == 1 {
            result = begins.pop().zip(close);
        } else {
            if let Some(begin) = begins.pop()
                && begin < left
            {
                left = begin;
                right = close;
            }
            close = find('}', here + 1);
        }
        i = match (open, close) {
            (Some(o), Some(c)) if o < c => Some(o),
            _ => close,
        };
    }
    if !begins.is_empty()
        && let Some(right) = right
    {
        result = Some((left, right));
    }
    result.map(|(a, b)| (&s[..a], &s[a + 1..b], &s[b + 1..]))
}

fn comma_parts(s: &str) -> Vec<String> {
    if s.is_empty() {
        return vec![String::new()];
    }
    let Some((pre, body, post)) = balanced(s) else {
        return s.split(',').map(String::from).collect();
    };
    let mut parts: Vec<String> = pre.split(',').map(String::from).collect();
    let mut rest = comma_parts(post).into_iter();
    if let Some(last) = parts.last_mut() {
        last.push_str(&format!("{{{body}}}"));
        if !post.is_empty() {
            last.push_str(&rest.next().unwrap_or_default());
            parts.extend(rest);
        }
    }
    parts
}

/// The most words one pattern's braces may stand for.
const MAX_WORDS: usize = 1_000_000;

fn too_many<T>() -> Result<T> {
    Err(Stop::Error("a pattern stands for too many words".into()))
}

fn expand(s: &str, top: bool) -> Result<Vec<String>> {
    let Some((pre, body, post)) = balanced(s) else {
        return Ok(vec![s.into()]);
    };
    let after = if post.is_empty() {
        vec![String::new()]
    } else {
        expand(post, false)?
    };
    if pre.ends_with('$') {
        return Ok(after
            .iter()
            .map(|p| format!("{pre}{{{body}}}{p}"))
            .collect());
    }
    let digits = re!(r"^-?\d+\.\.-?\d+(?:\.\.-?\d+)?$").test(body);
    let letters = re!(r"^[a-zA-Z]\.\.[a-zA-Z](?:\.\.-?\d+)?$").test(body);
    let sequence = digits || letters;
    if !sequence && !body.contains(',') {
        if re!(r",(?!,).*\}").test(post) {
            return expand(&format!("{pre}{{{body}{CLOSE}{post}"), false);
        }
        return Ok(vec![s.into()]);
    }
    let mut alternatives = Vec::new();
    if sequence {
        let n: Vec<&str> = body.split("..").collect();
        let value = |t: &str| {
            t.parse::<f64>()
                .unwrap_or_else(|_| f64::from(t.chars().next().map_or(0, u32::from)))
        };
        let (from, to) = (value(n[0]), value(n[1]));
        let width = n[0].len().max(n[1].len());
        let step = n.get(2).map_or(1.0, |t| value(t).abs());
        let padded = n.iter().any(|t| re!(r"^-?0\d").test(t));
        // Node's never ends on a step of 0.
        if step == 0.0 || (to - from).abs() / step > MAX_WORDS as f64 {
            return too_many();
        }
        let mut i = from;
        while if to < from { i >= to } else { i <= to } {
            // Numbers so large that a step doesn't change them.
            if alternatives.len() > MAX_WORDS {
                return too_many();
            }
            alternatives.push(if letters {
                let c = char::from(i as u8);
                if c == '\\' { String::new() } else { c.into() }
            } else {
                let text = js::number(i);
                let need = if padded {
                    width.saturating_sub(text.len())
                } else {
                    0
                };
                match text.strip_prefix('-') {
                    Some(rest) if need > 0 => format!("-{}{rest}", "0".repeat(need)),
                    _ => format!("{}{text}", "0".repeat(need)),
                }
            });
            i += if to < from { -step } else { step };
        }
    } else {
        let mut n = comma_parts(body);
        if n.len() == 1 {
            n = expand(&n[0], false)?
                .iter()
                .map(|t| format!("{{{t}}}"))
                .collect();
            if n.len() == 1 {
                return Ok(after.iter().map(|p| format!("{pre}{}{p}", n[0])).collect());
            }
        }
        for part in &n {
            // An empty part has no braces: itself.
            alternatives.extend(expand(part, false)?);
        }
    }
    if alternatives.len().saturating_mul(after.len()) > MAX_WORDS {
        return too_many();
    }
    let mut out = Vec::new();
    for alternative in &alternatives {
        for p in &after {
            let expansion = format!("{pre}{alternative}{p}");
            if !top || sequence || !expansion.is_empty() {
                out.push(expansion);
            }
        }
    }
    Ok(out)
}

// ---- character classes ----

const POSIX: [(&str, &str, bool, bool); 14] = [
    ("[:alnum:]", r"\p{L}\p{Nl}\p{Nd}", true, false),
    ("[:alpha:]", r"\p{L}\p{Nl}", true, false),
    ("[:ascii:]", r"\x00-\x7f", false, false),
    ("[:blank:]", r"\p{Zs}\t", true, false),
    ("[:cntrl:]", r"\p{Cc}", true, false),
    ("[:digit:]", r"\p{Nd}", true, false),
    ("[:graph:]", r"\p{Z}\p{C}", true, true),
    ("[:lower:]", r"\p{Ll}", true, false),
    ("[:print:]", r"\p{C}", true, false),
    ("[:punct:]", r"\p{P}", true, false),
    ("[:space:]", r"\p{Z}\t\r\n\v\f", true, false),
    ("[:upper:]", r"\p{Lu}", true, false),
    ("[:word:]", r"\p{L}\p{Nl}\p{Nd}\p{Pc}", true, false),
    ("[:xdigit:]", "A-Fa-f0-9", false, false),
];

fn class_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            matches!(c, '[' | ']' | '\\' | '-')
                .then_some('\\')
                .into_iter()
                .chain([c])
        })
        .collect()
}

fn regexp_escape(s: &str) -> String {
    let special = |c: char| "-[]{}()*+?.,\\^$|#".contains(c) || js::is_space(c);
    s.chars()
        .flat_map(|c| special(c).then_some('\\').into_iter().chain([c]))
        .collect()
}

struct Class {
    source: String,
    unicode: bool,
    /// Characters of the glob it took; 0: no class here.
    consumed: usize,
    magic: bool,
}

/// The class at `pos`. There is no `\` in a pattern by now, so none to undo.
fn parse_class(glob: &[char], pos: usize) -> Class {
    let nothing = || Class {
        source: "$.".into(),
        unicode: false,
        consumed: glob.len() - pos,
        magic: true,
    };
    let starts = |s: &str, i: usize| {
        s.chars()
            .enumerate()
            .all(|(k, c)| glob.get(i + k) == Some(&c))
    };
    let mut ranges: Vec<String> = Vec::new();
    let mut negatives = String::new();
    let mut i = pos + 1;
    let mut started = false;
    let mut unicode = false;
    let mut negate = false;
    let mut end = pos;
    let mut range_start: Option<char> = None;
    'chars: while i < glob.len() {
        let c = glob[i];
        if (c == '!' || c == '^') && i == pos + 1 {
            negate = true;
            i += 1;
            continue;
        }
        if c == ']' && started {
            end = i + 1;
            break;
        }
        started = true;
        if c == '[' {
            for (name, source, u, negative) in POSIX {
                if starts(name, i) {
                    if range_start.is_some() {
                        return nothing();
                    }
                    i += name.len();
                    if negative {
                        negatives.push_str(source);
                    } else {
                        ranges.push(source.into());
                    }
                    unicode |= u;
                    continue 'chars;
                }
            }
        }
        if let Some(from) = range_start.take() {
            // Compared as JavaScript compares strings, by UTF-16 unit.
            let units = |c: char| c.encode_utf16(&mut [0; 2]).to_vec();
            match units(c).cmp(&units(from)) {
                std::cmp::Ordering::Greater => ranges.push(format!(
                    "{}-{}",
                    class_escape(&from.to_string()),
                    class_escape(&c.to_string())
                )),
                std::cmp::Ordering::Equal => ranges.push(class_escape(&c.to_string())),
                std::cmp::Ordering::Less => {}
            }
            i += 1;
        } else if starts("-]", i + 1) {
            ranges.push(class_escape(&format!("{c}-")));
            i += 2;
        } else if starts("-", i + 1) {
            range_start = Some(c);
            i += 2;
        } else {
            ranges.push(class_escape(&c.to_string()));
            i += 1;
        }
    }
    if end < i {
        return Class {
            source: String::new(),
            unicode: false,
            consumed: 0,
            magic: false,
        };
    }
    if ranges.is_empty() && negatives.is_empty() {
        return nothing();
    }
    let consumed = end - pos;
    if negatives.is_empty() && ranges.len() == 1 && !negate && re!(r"^\\?.$").test(&ranges[0]) {
        let only = &ranges[0];
        let c = if js::len(only) == 2 {
            only.trim_start_matches('\\')
        } else {
            only
        };
        let c = if c.is_empty() { "\\" } else { c };
        return Class {
            source: regexp_escape(c),
            unicode: false,
            consumed,
            magic: false,
        };
    }
    let positive = format!("[{}{}]", if negate { "^" } else { "" }, ranges.concat());
    let negative = format!("[{}{negatives}]", if negate { "" } else { "^" });
    let source = match (ranges.is_empty(), negatives.is_empty()) {
        (false, false) => format!("({positive}|{negative})"),
        (false, true) => positive,
        _ => negative,
    };
    Class {
        source,
        unicode,
        consumed,
        magic: true,
    }
}

/// minimatch's `unescape` of a regular expression's source.
fn unescape(s: &str) -> String {
    let brackets =
        re!(r"((?!\\).|^)\[([^\/\\])\]").replace_all(s, |m| format!("{}{}", m.text(1), m.text(2)));
    re!(r"\\([^\/])")
        .replace_all(&brackets, |m| m.text(1).into())
        .into_owned()
}

// ---- extglob ----

const NO_TRAVERSAL: &str = r"(?!(?:^|/)\.\.?(?:$|/))";
const NO_DOT: &str = r"(?!\.)";
const STAR: &str = "[^/]*?";
const STAR_NOT_EMPTY: &str = "[^/]+?";

const fn is_extglob(c: char) -> bool {
    matches!(c, '!' | '?' | '+' | '*' | '@')
}

#[derive(Clone)]
enum Piece {
    Text(String),
    Node(usize),
}

struct Node {
    kind: Option<char>,
    parts: Vec<Piece>,
    parent: Option<usize>,
    parent_index: usize,
    magic: Option<bool>,
    unicode: bool,
    empty: bool,
    text: Option<String>,
}

enum Compiled {
    Literal(String),
    Re(UnitRe),
}

/// What a node compiles to.
struct Source {
    re: String,
    body: String,
    magic: bool,
    unicode: bool,
}

/// minimatch's `AST`: its nodes in one list, the root first.
struct Ast {
    nodes: Vec<Node>,
    negatives: Vec<usize>,
    filled: bool,
}

impl Ast {
    fn from_glob(glob: &str) -> Self {
        let mut ast = Self {
            nodes: vec![],
            negatives: vec![],
            filled: false,
        };
        let root = ast.node(None, None);
        let chars: Vec<char> = glob.chars().collect();
        ast.parse(&chars, root, 0);
        ast
    }

    fn node(&mut self, kind: Option<char>, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        if kind == Some('!') && !self.filled {
            self.negatives.push(id);
        }
        self.nodes.push(Node {
            kind,
            parts: vec![],
            parent,
            parent_index: parent.map_or(0, |p| self.nodes[p].parts.len()),
            magic: kind.map(|_| true),
            unicode: false,
            empty: false,
            text: None,
        });
        id
    }

    fn push_text(&mut self, id: usize, text: &mut String) {
        if !text.is_empty() {
            self.nodes[id].parts.push(Piece::Text(std::mem::take(text)));
        }
    }

    /// Reads `s` from `pos` into `id`; for an extglob `pos` is at its `(`. Where it stopped.
    fn parse(&mut self, s: &[char], id: usize, pos: usize) -> usize {
        let typed = self.nodes[id].kind.is_some();
        let mut i = if typed { pos + 1 } else { pos };
        let mut part = if typed { self.node(None, Some(id)) } else { id };
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut class: Option<(usize, bool)> = None; // where it starts, and whether it is negated
        while i < s.len() {
            let c = s[i];
            i += 1;
            if let Some((start, negated)) = class {
                if i == start + 1 {
                    if c == '^' || c == '!' {
                        class = Some((start, true));
                    }
                } else if c == ']' && !(i == start + 2 && negated) {
                    class = None;
                }
                text.push(c);
                continue;
            }
            if c == '[' {
                class = Some((i, false));
            } else if is_extglob(c) && s.get(i) == Some(&'(') {
                self.push_text(part, &mut text);
                let ext = self.node(Some(c), Some(part));
                // Its place is taken before it is read, or after: nothing reads it in between.
                self.nodes[part].parts.push(Piece::Node(ext));
                i = self.parse(s, ext, i);
                continue;
            } else if typed && c == '|' {
                self.push_text(part, &mut text);
                parts.push(Piece::Node(part));
                part = self.node(None, Some(id));
                continue;
            } else if typed && c == ')' {
                if text.is_empty() && self.nodes[id].parts.is_empty() {
                    self.nodes[id].empty = true;
                }
                self.push_text(part, &mut text);
                parts.push(Piece::Node(part));
                self.nodes[id].parts.append(&mut parts);
                return i;
            }
            text.push(c);
        }
        if typed {
            // Never closed: plain text after all.
            let node = &mut self.nodes[id];
            node.kind = None;
            node.magic = None;
            node.parts = vec![Piece::Text(s[pos - 1..].iter().collect())];
        } else {
            self.push_text(id, &mut text);
        }
        i
    }

    fn text(&mut self, id: usize) -> String {
        if let Some(text) = &self.nodes[id].text {
            return text.clone();
        }
        let parts: Vec<String> = self.nodes[id]
            .parts
            .clone()
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t,
                Piece::Node(n) => self.text(n),
            })
            .collect();
        let text = match self.nodes[id].kind {
            None => parts.concat(),
            Some(kind) => format!("{kind}({})", parts.join("|")),
        };
        self.nodes[id].text = Some(text.clone());
        text
    }

    fn copy_in(&mut self, into: usize, piece: &Piece) {
        let copy = match piece {
            Piece::Text(t) => Piece::Text(t.clone()),
            Piece::Node(n) => {
                let copy = self.node(self.nodes[*n].kind, Some(into));
                for p in self.nodes[*n].parts.clone() {
                    self.copy_in(copy, &p);
                }
                Piece::Node(copy)
            }
        };
        self.nodes[into].parts.push(copy);
    }

    /// Gives each `!(…)` a copy of what follows it: that is what it may not match.
    fn fill_negatives(&mut self) {
        if self.filled {
            return;
        }
        self.text(0);
        self.filled = true;
        while let Some(n) = self.negatives.pop() {
            if self.nodes[n].kind != Some('!') {
                continue;
            }
            let mut p = n;
            while let Some(pp) = self.nodes[p].parent {
                let mut i = self.nodes[p].parent_index + 1;
                while self.nodes[pp].kind.is_none() && i < self.nodes[pp].parts.len() {
                    let tail = self.nodes[pp].parts[i].clone();
                    for part in self.nodes[n].parts.clone() {
                        if let Piece::Node(part) = part {
                            self.copy_in(part, &tail);
                        }
                    }
                    i += 1;
                }
                p = pp;
            }
        }
    }

    fn is_start(&self, id: usize) -> bool {
        let Some(parent) = self.nodes[id].parent else {
            return true;
        };
        self.is_start(parent)
            && self.nodes[parent]
                .parts
                .iter()
                .take(self.nodes[id].parent_index)
                .all(|p| matches!(p, Piece::Node(n) if self.nodes[*n].kind == Some('!')))
    }

    fn is_end(&self, id: usize) -> bool {
        let Some(parent) = self.nodes[id].parent else {
            return true;
        };
        if self.nodes[parent].kind == Some('!') {
            return true;
        }
        self.is_end(parent)
            && (self.nodes[id].kind.is_none()
                || self.nodes[id].parent_index + 1 == self.nodes[parent].parts.len())
    }

    fn into_pattern(mut self) -> Result<Compiled> {
        let source = self.source(0, None);
        if !source.magic {
            return Ok(Compiled::Literal(source.body));
        }
        let flags = format!(
            "{}{}",
            if NOCASE { "i" } else { "" },
            if source.unicode { "u" } else { "" }
        );
        UnitRe::new(&format!("^{}$", source.re), &flags).map(Compiled::Re)
    }

    /// `toRegExpSource`: `dots` is its `allowDot`, none where it is not given.
    fn source(&mut self, id: usize, dots: Option<bool>) -> Source {
        let dot = dots.unwrap_or(false);
        if id == 0 {
            self.fill_negatives();
        }
        let (start, end) = (self.is_start(id), self.is_end(id));
        let Some(kind) = self.nodes[id].kind else {
            return self.sequence(id, dots, start, end);
        };
        let mut body = self.alternatives(id, dot, start && end);
        if start && end && body.is_empty() && kind != '!' {
            let text = self.text(id);
            let node = &mut self.nodes[id];
            node.parts = vec![Piece::Text(text.clone())];
            node.kind = None;
            node.magic = None;
            return Source {
                body: unescape(&text),
                re: text,
                magic: false,
                unicode: false,
            };
        }
        let repeated = kind == '*' || kind == '+';
        let mut again = if !repeated || dot {
            String::new()
        } else {
            self.alternatives(id, true, start && end)
        };
        if again == body {
            again.clear();
        }
        if !again.is_empty() {
            body = format!("(?:{body})(?:{again})*?");
        }
        let no_dot = if start && !dot { NO_DOT } else { "" };
        let re = if kind == '!' && self.nodes[id].empty {
            format!("{no_dot}{STAR_NOT_EMPTY}")
        } else {
            match kind {
                '!' => format!("(?:(?!(?:{body})){no_dot}{STAR})"),
                '@' => format!("(?:{body})"),
                '+' if !again.is_empty() => format!("(?:{body})"),
                '*' if !again.is_empty() => format!("(?:{body})?"),
                _ => format!("(?:{body}){kind}"),
            }
        };
        let node = &mut self.nodes[id];
        let magic = node.magic.unwrap_or(false);
        node.magic = Some(magic);
        Source {
            re,
            body: unescape(&body),
            magic,
            unicode: node.unicode,
        }
    }

    fn sequence(&mut self, id: usize, dots: Option<bool>, start: bool, end: bool) -> Source {
        let dot = dots.unwrap_or(false);
        let mut src = String::new();
        let parts = self.nodes[id].parts.clone();
        for part in &parts {
            let (re, magic, unicode) = match part {
                Piece::Text(t) => {
                    parse_glob(t, self.nodes[id].magic.unwrap_or(false), start && end)
                }
                Piece::Node(n) => {
                    let s = self.source(*n, dots);
                    (s.re, s.magic, s.unicode)
                }
            };
            let node = &mut self.nodes[id];
            node.magic = Some(node.magic.unwrap_or(false) || magic);
            node.unicode |= unicode;
            src.push_str(&re);
        }
        let mut prefix = "";
        if start
            && let Some(Piece::Text(first)) = parts.first()
            && !(parts.len() == 1 && (first == "." || first == ".."))
        {
            let special = |i: usize| matches!(src.as_bytes().get(i), Some(b'[' | b'.'));
            let traversal = (dot && special(0))
                || (src.starts_with(r"\.") && special(2))
                || (src.starts_with(r"\.\.") && special(4));
            if traversal {
                prefix = NO_TRAVERSAL;
            } else if !dot && special(0) {
                prefix = NO_DOT;
            }
        }
        let negated = self.nodes[id]
            .parent
            .is_some_and(|p| self.nodes[p].kind == Some('!'));
        let suffix = if end && self.filled && negated {
            r"(?:$|\/)"
        } else {
            ""
        };
        let node = &mut self.nodes[id];
        let magic = node.magic.unwrap_or(false);
        node.magic = Some(magic);
        Source {
            re: format!("{prefix}{src}{suffix}"),
            body: unescape(&src),
            magic,
            unicode: node.unicode,
        }
    }

    fn alternatives(&mut self, id: usize, dot: bool, whole: bool) -> String {
        let mut out = Vec::new();
        for part in self.nodes[id].parts.clone() {
            if let Piece::Node(n) = part {
                let s = self.source(n, Some(dot));
                self.nodes[id].unicode |= s.unicode;
                if !whole || !s.re.is_empty() {
                    out.push(s.re);
                }
            }
        }
        out.join("|")
    }
}

/// A run of plain glob text as a regular expression, with whether it has magic and needs `u`.
fn parse_glob(glob: &str, mut magic: bool, not_empty: bool) -> (String, bool, bool) {
    let chars: Vec<char> = glob.chars().collect();
    let mut re = String::new();
    let mut unicode = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '[' => {
                let class = parse_class(&chars, i);
                if class.consumed > 0 {
                    re.push_str(&class.source);
                    unicode |= class.unicode;
                    magic |= class.magic;
                    i += class.consumed;
                    continue;
                }
                re.push_str(r"\[");
            }
            '*' => {
                re.push_str(if not_empty && glob == "*" {
                    STAR_NOT_EMPTY
                } else {
                    STAR
                });
                magic = true;
            }
            '?' => {
                re.push_str("[^/]");
                magic = true;
            }
            c => re.push_str(&regexp_escape(&c.to_string())),
        }
        i += 1;
    }
    (re, magic, unicode)
}

//! From `apps/cli/src/evaluate.ts`: what a command word may name by its text alone. Brace expansion,
//! curl's own globbing, and the readings and matches of `[…]` classes.

use crate::js::{self, Cache, Result, Set, Stop, UnitRe, re};
use crate::minimatch::matches_glob;
use std::rc::Rc;

// Brace alternatives per word: `{a,b}` ×9 is 512 words, and a glob matcher expands them again.
const MAX_BRACES: usize = 256;
// No path is longer (PATH_MAX is 1024 on macOS, 4096 on Linux); expanding a longer word is quadratic.
pub const MAX_EXPAND_LENGTH: usize = 4096;
// Classes in one word whose end the readers may put in different places: each multiplies its readings.
const MAX_FORKS: usize = 3;
// Readings of one word past which it asks: each is judged, and walked on disk.
pub const MAX_READINGS: usize = 64;

pub fn has_glob(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

/// Its wildcards filled in with a name.
pub fn fill(s: &str) -> String {
    s.replace("**", "x").replace(['*', '?'], "x")
}

/// `{a..e}`, `{1..9..2}`, `{01..10}`; none when `body` is no sequence (bash leaves it literal).
fn sequence(body: &str) -> Result<Option<Vec<String>>> {
    let re = re!(r"^(?:(-?\d+)\.\.(-?\d+)|([A-Za-z])\.\.([A-Za-z]))(?:\.\.(-?\d+))?$");
    let Some(m) = re.exec(body) else {
        return Ok(None);
    };
    let number = |i: usize| m.text(i).parse::<f64>().unwrap_or(f64::NAN);
    let letter = |i: usize| m.get(i).and_then(|s| s.bytes().next());
    let letters = letter(3).zip(letter(4));
    let (from, to) = letters.map_or_else(|| (number(1), number(2)), |(a, b)| (a.into(), b.into()));
    let step = m.get(5).map_or(1.0, |_| number(5).abs());
    let step = if step == 0.0 { 1.0 } else { step };
    if (to - from).abs() / step >= MAX_BRACES as f64 {
        return Err(Stop::Limit);
    }
    let padded = [1, 2].iter().any(|&i| re!(r"^-?0\d").test(m.text(i)));
    let width = if padded {
        m.text(1).len().max(m.text(2).len())
    } else {
        0
    };
    let mut out = Vec::new();
    let mut v = from;
    while if from <= to { v <= to } else { v >= to } {
        if out.len() > MAX_BRACES {
            // Numbers so large that a step doesn't change them: JavaScript never ends it.
            return Err(Stop::Error("endless brace sequence".into()));
        }
        out.push(if letters.is_some() {
            char::from(v as u8).to_string()
        } else {
            let text = js::number(v);
            format!("{}{text}", "0".repeat(width.saturating_sub(text.len())))
        });
        v += if from <= to { step } else { -step };
    }
    Ok(Some(out))
}

/// Bash brace expansion, nested; a brace with no comma and no sequence stays literal, and so does a
/// `\`-escaped one (the parser escapes quoted ones). Stops past 256 words.
pub fn expand_braces(word: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    walk_braces(word.to_string(), 0, &mut out)?;
    Ok(out)
}

fn walk_braces(s: String, from: usize, out: &mut Vec<String>) -> Result<()> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        // An escaped character of several bytes: its other bytes are none of those looked for.
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        let mut commas = vec![i];
        let mut depth = 0;
        let mut j = i;
        while j < bytes.len() {
            match bytes[j] {
                b'\\' => j += 1,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b',' if depth == 1 => commas.push(j),
                _ => {}
            }
            j += 1;
        }
        if j >= bytes.len() {
            i += 1; // unclosed: literal
            continue;
        }
        let alternatives = if commas.len() > 1 {
            let ends = commas[1..].iter().copied().chain([j]);
            Some(
                commas
                    .iter()
                    .zip(ends)
                    .map(|(at, end)| s[at + 1..end].to_string())
                    .collect(),
            )
        } else {
            sequence(&s[i + 1..j])?
        };
        if let Some(alternatives) = alternatives {
            for alternative in alternatives {
                walk_braces(format!("{}{alternative}{}", &s[..i], &s[j + 1..]), i, out)?;
            }
            return Ok(());
        }
        i += 1;
    }
    out.push(s);
    if out.len() > MAX_BRACES {
        Err(Stop::Limit)
    } else {
        Ok(())
    }
}

/// curl's URL globbing, unnested: any `{…}` is a set (`{h}` too) whose `\` escapes the next
/// character, `[a-z]`, `[01-10]` and `[1-9:2]` are ranges, and `\` before a brace or bracket outside
/// one is dropped. What curl rejects is read literally. Stops past 256 words.
pub fn expand_curl_glob(word: &str) -> Result<Vec<String>> {
    let mut out = vec![String::new()];
    let mut rest = word;
    while let Some(c) = rest.chars().next() {
        let next = rest[c.len_utf8()..].chars().next();
        let range = if c == '[' {
            re!(r"^\[([a-zA-Z]|\d{1,15})-([a-zA-Z]|\d{1,15})(?::(\d+))?\]").exec(rest)
        } else {
            None
        };
        let (alternatives, len) = if let ('\\', Some(n @ ('[' | ']' | '{' | '}'))) = (c, next) {
            (vec![n.to_string()], 2)
        } else if let Some(m) = range {
            let body = format!("{}..{}..{}", m.text(1), m.text(2), m.get(3).unwrap_or("1"));
            let all = sequence(&body)?
                .ok_or_else(|| Stop::Error("a curl range of a letter and a number".into()))?;
            (all, m.range().end)
        } else if let Some(set) = (c == '{').then(|| curl_set(rest)).flatten() {
            set
        } else {
            (vec![c.to_string()], c.len_utf8())
        };
        if let [only] = alternatives.as_slice() {
            out.iter_mut().for_each(|o| o.push_str(only));
        } else {
            out = out
                .iter()
                .flat_map(|o| alternatives.iter().map(move |a| format!("{o}{a}")))
                .collect();
        }
        if out.len() > MAX_BRACES {
            return Err(Stop::Limit);
        }
        rest = &rest[len..];
    }
    Ok(out)
}

/// The items of the set `text` starts with, and its length; none when it isn't closed.
fn curl_set(text: &str) -> Option<(Vec<String>, usize)> {
    let mut items = vec![];
    let mut item = String::new();
    let mut chars = text.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        match c {
            '}' => {
                items.push(item);
                return Some((items, at + 1));
            }
            ',' => items.push(std::mem::take(&mut item)),
            '\\' => item.push(chars.next().map_or('\\', |(_, n)| n)),
            _ => item.push(c),
        }
    }
    None
}

/// Where a `[` class ends.
enum End {
    At(usize),
    /// Not closed: the `[` is literal.
    Open,
    /// It holds an element (`[:…:]`) that never closes.
    Never,
}

/// Where the `[` class at `i` ends before `stop`: a leading `]` (`[]a]`, `[!]a]`) and a `\` escape
/// are members, and with `elements` `[:…:]`, `[=…=]` and `[.….]` one element each.
fn class_end(part: &str, i: usize, elements: bool, stop: usize) -> End {
    let bytes = part.as_bytes();
    let mut j = i + 1;
    if matches!(bytes.get(j), Some(b'!' | b'^')) {
        j += 1;
    }
    if bytes.get(j) == Some(&b']') {
        j += 1;
    }
    while j < stop {
        match bytes[j] {
            b']' => return End::At(j),
            b'\\' => j += 1,
            b'[' if elements => {
                if let Some(&kind @ (b':' | b'=' | b'.')) = bytes.get(j + 1) {
                    let close = bytes.windows(2).skip(j + 2).position(|w| w == [kind, b']']);
                    match close.map(|n| n + j + 2) {
                        Some(close) if close + 1 < stop => j = close + 1,
                        _ => return End::Never,
                    }
                }
            }
            _ => {}
        }
        j += 1;
    }
    End::Open
}

/// Adds `path` as any reader may take it to `out`: each class the matchers here could read
/// differently from that reader turned into `?` (any one character, a superset). False: a cap was
/// hit (`MAX_FORKS` classes, `MAX_READINGS` readings), and `out` holds only some of the readings.
///
/// - A negated class is `?` (lowercased, `[!S]` would miss the `s` of `.ssh`).
/// - The word is read twice, as bash does and `wide`: in zsh, `find` and git a class may hold a `/`
///   (`.s[/s]h` is `.ssh`), where bash ends the class's part and takes the `[` literally; and zsh
///   reads `[^]` that no later `]` closes as any character. A reader takes every class of a word the
///   same way, so that is two readings, not two for each class.
/// - An escaped `]` is a member to every reader (`a[x\]b]` is `a]`, `ab` and `ax`); the matchers
///   here don't all take it so: a class that closes after one is `?`. macOS's fnmatch also ends the
///   class at the escaped `]` once an earlier member has matched (`find -name '.[e\]n[v]'` matches
///   `.env`): such a class is read as ending there too, unless it is negated (a member matched: no
///   match). These readings count toward `MAX_READINGS` only.
/// - Where a class ends, readers disagree when it holds an element opener (`[:`, `[=`, `[.`: bash 5
///   and macOS's fnmatch know all three, zsh and git only `[:`, and each takes one that never closes
///   its own way), or when only an escaped `]` could close it (`find -name '.en[v\]'` matches
///   `.env`). Such a class is read as ending at each `]` after it, and as a literal `[` (`[[]`:
///   Node's matcher takes no `\[`): `.ss[[.h.][.]/id_rsa` is `.ss?/id_rsa` in bash 5.3, `.s[[.s.]h`
///   is `.s?h` in zsh.
/// - Past a cap the word is read `once` more, one way: each such class ended after its closed
///   elements, as bash 5 ends it (`[[...]][[.e.]][[.n.]][[.v.]]` is `????`, and finds `.env`). Its
///   caller judges it as written too, which `Matcher` gives to Node's matcher: zsh's and git's way.
pub fn widen_classes(path: &str, out: &mut Set) -> bool {
    // No `]`, no class: thousands of `[` are one pass, not one scan each.
    if !path.contains(']') {
        out.add(path);
        return true;
    }
    let mut widen = Widen {
        path,
        out,
        whole: true,
        early: 0,
    };
    let way = Way {
        wide: false,
        once: false,
    };
    widen.walk(0, String::new(), 0, way);
    // The same as bash's way without a `/` or a `[^]`: not walked twice.
    if widen.whole && (path.contains('/') || path.contains("[!]") || path.contains("[^]")) {
        widen.walk(
            0,
            String::new(),
            0,
            Way {
                wide: true,
                once: false,
            },
        );
    }
    // shortcut: a word past `MAX_EXPAND_LENGTH` is not read this way (a scan at each class); it asks
    // either way.
    if !widen.whole && js::len(path) <= MAX_EXPAND_LENGTH {
        widen.walk(
            0,
            String::new(),
            0,
            Way {
                wide: false,
                once: true,
            },
        );
    }
    widen.whole
}

#[derive(Clone, Copy)]
struct Way {
    wide: bool,
    once: bool,
}

struct Widen<'a> {
    path: &'a str,
    out: &'a mut Set,
    whole: bool,
    /// Readings that ended a class early, this deep.
    early: u32,
}

impl Widen<'_> {
    fn find(&self, c: char, from: usize) -> Option<usize> {
        self.path
            .get(from..)
            .and_then(|s| s.find(c))
            .map(|i| i + from)
    }

    fn walk(&mut self, from: usize, mut done: String, forks: usize, way: Way) {
        let path = self.path;
        let bytes = path.as_bytes();
        // The next `/` and `]`, found again only once passed: a long word is not scanned at each `[`.
        // The outer option: whether it was looked for yet.
        let mut slash: Option<Option<usize>> = way.wide.then_some(None);
        let mut close: Option<Option<usize>> = None;
        let mut i = from;
        while let Some(c) = path[i..].chars().next() {
            if c != '[' {
                done.push(c);
                i += c.len_utf8();
                if c == '\\'
                    && let Some(n) = path[i..].chars().next()
                {
                    done.push(n);
                    i += n.len_utf8();
                }
                continue;
            }
            if slash.is_none_or(|at| at.is_some_and(|at| at < i)) {
                slash = Some(self.find('/', i));
            }
            let stop = slash.flatten().unwrap_or(path.len());
            let negated = matches!(bytes.get(i + 1), Some(b'!' | b'^'));
            let start = i + if negated { 2 } else { 1 };
            // A `]` right after `[` or `[^` is a member to every reader, not the class's end.
            if close.is_none_or(|at| at.is_some_and(|at| at <= start)) {
                close = Some(
                    bytes
                        .iter()
                        .skip(start + 1)
                        .position(|b| *b == b']')
                        .map(|n| n + start + 1),
                );
            }
            let Some(first) = close.flatten().filter(|at| *at < stop) else {
                let any = way.wide && negated && bytes.get(start) == Some(&b']');
                done.push(if any { '?' } else { '[' });
                i = if any { start + 1 } else { i + 1 };
                continue;
            };
            let end = match class_end(path, i, false, stop) {
                End::At(end) => Some(end),
                _ => None,
            };
            let plain = end.filter(|&end| {
                let body = &path[start..end.max(start)];
                !["[:", "[=", "[."]
                    .iter()
                    .any(|opener| body.contains(opener))
            });
            if let Some(end) = plain {
                // macOS's fnmatch: the class ends at an escaped `]` that has a member before it. Each
                // doubles the readings: more of them deep than 64 readings hold is past that cap.
                if !negated && !way.once {
                    let mut at = first;
                    while at < end {
                        if at - 1 != start {
                            self.early += 1;
                            if self.early > MAX_READINGS.ilog2() {
                                self.whole = false;
                            } else {
                                self.walk(at + 1, format!("{done}?"), forks, way);
                            }
                            self.early -= 1;
                            if !self.whole {
                                return; // a cap: what the other readings would be is not kept
                            }
                        }
                        at = self.find(']', at + 1).unwrap_or(end);
                    }
                }
                // Every reader closes it by `end`. Past an escaped `]` (`end` is not the first `]`)
                // the matchers here take it each their own way: any character, like a negated one.
                if negated || end != first || path[start..end].contains('/') {
                    done.push('?');
                } else {
                    done.push_str(&path[i..=end]);
                }
                i = end + 1;
            } else if way.once {
                match class_end(path, i, true, stop) {
                    End::Never => return, // an element that never closes: this way reads nothing
                    End::Open => {
                        done.push('[');
                        i += 1;
                    }
                    End::At(end) => {
                        done.push('?');
                        i = end + 1;
                    }
                }
            } else if forks == MAX_FORKS {
                self.whole = false;
                return;
            } else {
                self.walk(i + 1, format!("{done}[[]"), forks + 1, way);
                for (n, _) in path[first..stop].match_indices(']') {
                    if !self.whole {
                        return; // a cap: what the other readings would be is not kept
                    }
                    self.walk(first + n + 1, format!("{done}?"), forks + 1, way);
                }
                return;
            }
        }
        if self.out.len() < MAX_READINGS || self.out.has(&done) || way.once {
            self.out.add(done);
        } else {
            self.whole = false;
        }
    }
}

/// A name against a glob part under Gemini's rules: dotfiles match `*` and `?`, case is ignored.
fn matches_dot(name: &str, part: &str) -> Result<bool> {
    let (name, part) = (js::lower(name), js::lower(part));
    if matches_glob(&name, &part)? {
        return Ok(true);
    }
    match name.strip_prefix('.') {
        Some(rest) => matches_glob(&format!("x{rest}"), &part),
        None => Ok(false),
    }
}

/// A glob part as a name test: `*`, `?`, `[…]` and `\` escapes. A superset of what a shell matches:
/// case is ignored, and a wildcard matches a leading dot (shell options can turn that on in more ways
/// than a text check keeps up with).
pub struct Matcher {
    re: UnitRe,
    /// The part, when Node's matcher has to read it too.
    nested: Option<String>,
}

impl Matcher {
    /// The matcher of `part`, made once.
    pub fn of(part: &str) -> Result<Rc<Self>> {
        thread_local!(static COMPILED: Cache<Matcher> = Cache::default());
        COMPILED.with(|c| c.get(part, || Self::new(part)))
    }

    fn new(part: &str) -> Result<Self> {
        let mut re = String::from("^");
        let mut i = 0;
        while let Some(c) = part[i..].chars().next() {
            i += c.len_utf8();
            match c {
                '\\' if i < part.len() => {
                    if let Some(n) = part[i..].chars().next() {
                        js::escape_re(&mut re, n);
                        i += n.len_utf8();
                    }
                }
                '*' => re.push_str(".*"),
                '?' => re.push('.'),
                '[' => {
                    if let End::At(end) = class_end(part, i - 1, true, part.len()) {
                        let body = &part[i..end];
                        let members = body.strip_prefix(['!', '^']);
                        let mut class = String::from(if members.is_some() { "[^" } else { "[" });
                        for c in members.unwrap_or(body).chars() {
                            if matches!(c, '\\' | ']' | '^' | '[') {
                                class.push('\\');
                            }
                            class.push(c);
                        }
                        class.push(']');
                        // A range out of order: git takes its start (`[n-a]` is `n`), bash 3.2 and
                        // `find` more.
                        re.push_str(if UnitRe::new(&class, "").is_ok() {
                            &class
                        } else {
                            "."
                        });
                        i = end + 1;
                    } else {
                        re.push_str(r"\[");
                    }
                }
                _ => js::escape_re(&mut re, c),
            }
        }
        re.push('$');
        // An element opener after a `[` is Node's matcher's too (a search's glob, or a command word
        // as written past a cap: its other readings are widened first). Node knows `[:…:]` only, and
        // reads `k[[.1.]` as one of `[`, `.`, `1`, as zsh, git and the search tools do; the regex
        // reads a literal `[` and a class, as bash 5 does.
        let nested = part.split_once('[').is_some_and(|(_, rest)| {
            ["[:", "[=", "[."]
                .iter()
                .any(|opener| rest.contains(opener))
        });
        Ok(Self {
            re: UnitRe::new(&re, "is")?,
            nested: nested.then(|| part.into()),
        })
    }

    pub fn test(&self, name: &str) -> Result<bool> {
        if self.re.test(name) {
            return Ok(true);
        }
        self.nested
            .as_ref()
            .map_or(Ok(false), |part| matches_dot(name, part))
    }
}

/// Protected patterns a glob could select, judged on names alone: each pattern's name, wildcards
/// filled in. Braces are expanded here, capped, before any matcher sees them (a matcher expands them
/// without a limit). `dot`: the tool's own glob engine matches dotfiles with `*` and `?` and ignores
/// case (Gemini's `include`): each name is also tried with its leading dots turned to `x`, both sides
/// lowercased.
pub fn glob_selects<'p>(patterns: &[&'p str], glob: &str, dot: bool) -> Result<Option<&'p str>> {
    let lower = |s: &str| if dot { js::lower(s) } else { s.to_string() };
    let dotless = |s: &str| {
        let mut before = '/';
        s.chars()
            .map(|c| {
                let start = std::mem::replace(&mut before, c) == '/';
                if start && c == '.' { 'x' } else { c }
            })
            .collect::<String>()
    };
    let alternatives: Vec<(String, String)> = expand_braces(glob)?
        .iter()
        .map(|a| (lower(a), lower(a.rsplit('/').next().unwrap_or_default())))
        .collect();
    for &pattern in patterns {
        let full = if pattern.ends_with('/') {
            format!("{pattern}**")
        } else {
            pattern.into()
        };
        let parts: Vec<&str> = full.split('/').collect();
        let last = parts.last().copied().unwrap_or_default();
        // A folder pattern (`~/.ssh/**`) selects names inside it: `.ssh/x`.
        let folder = parts.len() > 1 && !last.is_empty() && last.bytes().all(|b| b == b'*');
        let name = fill(&parts[parts.len() - if folder { 2 } else { 1 }..].join("/"));
        let mut names = vec![lower(&name)];
        if dot {
            names.push(lower(&dotless(&name)));
        }
        for (whole, last) in &alternatives {
            for name in &names {
                if matches_glob(name, whole)? || (!folder && matches_glob(name, last)?) {
                    return Ok(Some(pattern));
                }
            }
        }
        if !dot || !folder {
            continue;
        }
        // A glob naming a file inside a protected folder: any of its folder parts may be the folder.
        let dir = lower(&dotless(parts[parts.len() - 2]));
        for (whole, _) in &alternatives {
            if let Some((folders, _)) = whole.rsplit_once('/') {
                for part in folders.split('/') {
                    if matches_glob(&dir, part)? {
                        return Ok(Some(pattern));
                    }
                }
            }
        }
    }
    Ok(None)
}

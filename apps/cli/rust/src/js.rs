//! The JavaScript behaviour the policy was written against: its regular expressions, its idea of
//! white space and length, its number format and Node's POSIX paths. The rest of the crate is a port
//! of the TypeScript CLI, and a rule must decide the same in both.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

/// A stop that is not a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// A command that can't be read with certainty, and why: an ask.
    Unparsable(String),
    /// A cap was hit: what was found so far stands, and the rest is an ask.
    Limit,
    /// Anything else: the hook fails closed on it.
    Error(String),
}

pub type Result<T> = std::result::Result<T, Stop>;

/// A JavaScript regular expression over text.
pub struct Re(regress::Regex);

impl Re {
    /// `pattern` is one of ours, tested as it stands: a bad one is a bug the hook fails closed on.
    #[expect(
        clippy::expect_used,
        reason = "constant patterns: a bad one shows the first time its line runs"
    )]
    pub fn new(pattern: &str, flags: &str) -> Self {
        Self(regress::Regex::with_flags(pattern, flags).expect("a valid pattern"))
    }

    pub fn test(&self, text: &str) -> bool {
        self.0.find(text).is_some()
    }

    pub fn exec<'t>(&self, text: &'t str) -> Option<Caps<'t>> {
        self.0.find(text).map(|found| Caps { text, found })
    }

    pub fn all<'r, 't: 'r>(&'r self, text: &'t str) -> impl Iterator<Item = Caps<'t>> + 'r {
        self.0
            .find_iter(text)
            .map(move |found| Caps { text, found })
    }

    /// `text.split(re)`, for one that matches no empty text.
    pub fn split<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let mut parts = Vec::new();
        let mut at = 0;
        for caps in self.all(text) {
            parts.push(&text[at..caps.range().start]);
            at = caps.range().end;
        }
        parts.push(&text[at..]);
        parts
    }

    /// `text.replace(re, …)` with the `g` flag.
    pub fn replace_all<'t>(&self, text: &'t str, with: impl Fn(&Caps) -> String) -> Cow<'t, str> {
        self.replace_up_to(text, usize::MAX, with)
    }

    /// `text.replace(re, …)` without it.
    pub fn replace<'t>(&self, text: &'t str, with: impl Fn(&Caps) -> String) -> Cow<'t, str> {
        self.replace_up_to(text, 1, with)
    }

    fn replace_up_to<'t>(
        &self,
        text: &'t str,
        most: usize,
        with: impl Fn(&Caps) -> String,
    ) -> Cow<'t, str> {
        let mut out = String::new();
        let mut at = 0;
        for caps in self.all(text).take(most) {
            let range = caps.range();
            out.push_str(&text[at..range.start]);
            out.push_str(&with(&caps));
            at = range.end;
        }
        if at == 0 && out.is_empty() {
            return Cow::Borrowed(text);
        }
        out.push_str(&text[at..]);
        Cow::Owned(out)
    }
}

/// One match of a `Re`.
pub struct Caps<'t> {
    text: &'t str,
    found: regress::Match,
}

impl<'t> Caps<'t> {
    pub fn range(&self) -> Range<usize> {
        self.found.range()
    }

    /// Group `i` (0: the whole match), none when it took no part.
    pub fn get(&self, i: usize) -> Option<&'t str> {
        self.found.group(i).map(|r| &self.text[r])
    }

    /// Group `i`, or `""`.
    pub fn text(&self, i: usize) -> &'t str {
        self.get(i).unwrap_or_default()
    }

    pub fn named(&self, name: &str) -> Option<&'t str> {
        self.found.named_group(name).map(|r| &self.text[r])
    }
}

/// `re!(r"^a$")` or `re!("a", "i")`: compiled on first use, once.
macro_rules! re {
    ($pattern:expr) => {
        re!($pattern, "")
    };
    ($pattern:expr, $flags:expr) => {{
        static RE: std::sync::LazyLock<$crate::js::Re> =
            std::sync::LazyLock::new(|| $crate::js::Re::new($pattern, $flags));
        &*RE
    }};
}
pub(crate) use re;

/// A JavaScript regular expression made from a pattern (a glob), over text read as JavaScript reads
/// it: by UTF-16 unit without the `u` flag, by character with it.
pub struct UnitRe {
    re: regress::Regex,
    unicode: bool,
}

impl UnitRe {
    pub fn new(pattern: &str, flags: &str) -> Result<Self> {
        let unicode = flags.contains('u');
        let re = if unicode {
            regress::Regex::with_flags(pattern, flags)
        } else {
            let units: Vec<u32> = pattern.encode_utf16().map(u32::from).collect();
            regress::Regex::from_unicode(units.into_iter(), flags)
        };
        re.map(|re| Self { re, unicode })
            .map_err(|e| Stop::Error(format!("Invalid regular expression: {e}")))
    }

    pub fn test(&self, text: &str) -> bool {
        if text.is_ascii() {
            return self.re.find_iter_ascii(text).next().is_some();
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        if self.unicode {
            self.re.find_from_utf16(&units, 0).next().is_some()
        } else {
            self.re.find_from_ucs2(&units, 0).next().is_some()
        }
    }
}

/// Adds `c` to a pattern as itself.
pub fn escape_re(pattern: &mut String, c: char) {
    if ".*+?^${}()|[]\\".contains(c) {
        pattern.push('\\');
    }
    pattern.push(c);
}

/// What was made from a pattern, once per pattern: a hook checks every word against every one.
pub struct Cache<T>(RefCell<HashMap<String, Rc<T>>>);

impl<T> Default for Cache<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<T> Cache<T> {
    pub fn get(&self, key: &str, make: impl FnOnce() -> Result<T>) -> Result<Rc<T>> {
        if let Some(known) = self.0.borrow().get(key) {
            return Ok(Rc::clone(known));
        }
        let made = Rc::new(make()?);
        let mut all = self.0.borrow_mut();
        if all.len() > 1000 {
            all.clear();
        }
        all.insert(key.into(), Rc::clone(&made));
        Ok(made)
    }
}

/// `\s`, which is also what `trim` takes off.
pub fn is_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `s.split(/\s+/).filter(Boolean)`.
pub fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(is_space).filter(|w| !w.is_empty())
}

/// `s.length`: UTF-16 units.
pub fn len(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.encode_utf16().count()
    }
}

/// `s.slice(0, most)`.
pub fn first(s: &str, most: usize) -> String {
    if s.len() <= most {
        return s.into();
    }
    let units: Vec<u16> = s.encode_utf16().take(most).collect();
    String::from_utf16_lossy(&units)
}

/// How `sort` compares two strings.
pub fn order(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b.into());
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// `String(n)`.
pub fn number(n: f64) -> String {
    if n == 0.0 {
        return "0".into(); // -0 too
    }
    if !n.is_finite() {
        return if n.is_nan() {
            "NaN"
        } else if n > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .into();
    }
    let size = n.abs();
    if (1e-6..1e21).contains(&size) {
        return format!("{n}");
    }
    let text = format!("{n:e}");
    match text.split_once('e') {
        Some((digits, exp)) if !exp.starts_with('-') => format!("{digits}e+{exp}"),
        _ => text,
    }
}

/// A `Set` of strings: what was added first comes out first, and the first of equals stays.
#[derive(Default, Clone)]
pub struct Set {
    order: Vec<Rc<str>>,
    seen: HashSet<Rc<str>>,
}

#[expect(clippy::len_without_is_empty, reason = "nothing asks")]
impl Set {
    pub fn add(&mut self, s: impl Into<Rc<str>>) {
        let s = s.into();
        if self.seen.insert(Rc::clone(&s)) {
            self.order.push(s);
        }
    }

    pub fn has(&self, s: &str) -> bool {
        self.seen.contains(s)
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Rc<str>> {
        self.order.iter()
    }

    pub fn into_vec(self) -> Vec<Rc<str>> {
        self.order
    }
}

/// `[...new Set(items)]`.
pub fn unique<S: Into<Rc<str>>>(items: impl IntoIterator<Item = S>) -> Vec<Rc<str>> {
    let mut set = Set::default();
    items.into_iter().for_each(|s| set.add(s));
    set.into_vec()
}

pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

/// The parts of a path with `.`, `..` and empty ones worked out by the text.
fn collapse(path: &str, absolute: bool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => match parts.last() {
                Some(&last) if last != ".." => {
                    parts.pop();
                }
                _ if absolute => {}
                _ => parts.push(".."),
            },
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// Node's `path.join` of the parts.
pub fn join<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let joined = parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    if joined.is_empty() {
        return ".".into();
    }
    let absolute = is_absolute(&joined);
    let mut out = collapse(&joined, absolute);
    if out.is_empty() && !absolute {
        return if joined.ends_with('/') { "./" } else { "." }.into();
    }
    if !out.is_empty() && joined.ends_with('/') {
        out.push('/');
    }
    if absolute { format!("/{out}") } else { out }
}

/// Node's `path.resolve` of the parts, the last absolute one first.
pub fn resolve(parts: &[&str]) -> String {
    let mut path = String::new();
    for part in parts.iter().rev().filter(|p| !p.is_empty()) {
        path = if path.is_empty() {
            (*part).into()
        } else {
            format!("{part}/{path}")
        };
        if is_absolute(part) {
            break;
        }
    }
    if !is_absolute(&path) {
        path = format!("{}/{path}", current_dir());
    }
    format!("/{}", collapse(&path, true))
}

pub fn current_dir() -> String {
    std::env::current_dir().map_or_else(|_| "/".into(), |d| d.to_string_lossy().into_owned())
}

/// Node's `path.basename`: without trailing slashes.
pub fn basename(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or_default()
}

/// Node's `path.dirname`.
pub fn dirname(path: &str) -> &str {
    if path.is_empty() {
        return ".";
    }
    let body = path.trim_end_matches('/');
    match body.rfind('/') {
        None if is_absolute(path) => "/",
        None => ".",
        Some(0) => "/",
        // `//a`: the two slashes stay.
        Some(1) if path.starts_with("//") => "//",
        Some(at) => &path[..at],
    }
}

/// `decodeURIComponent`: none where it throws.
pub fn decode_uri_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s
                .get(i + 1..i + 3)
                .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_nodes() {
        assert_eq!(join(["a", "../b/"]), "b/");
        assert_eq!(join(["", ""]), ".");
        assert_eq!(join(["/", "../x"]), "/x");
        assert_eq!(join(["a", ".."]), ".");
        assert_eq!(join(["../a", "../.."]), "../..");
        assert_eq!(resolve(&["/a/b", "../c/"]), "/a/c");
        assert_eq!(resolve(&["/a", "/b"]), "/b");
        assert_eq!(basename("/a/b//"), "b");
        assert_eq!(basename("/"), "");
        for (path, dir) in [
            ("/a/b/", "/a"),
            ("a", "."),
            ("/a", "/"),
            ("//a", "//"),
            ("", "."),
            ("/", "/"),
            ("a//b", "a/"),
        ] {
            assert_eq!(dirname(path), dir, "{path}");
        }
    }

    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        for (n, text) in [
            (-0.0, "0"),
            (1.0, "1"),
            (1.5, "1.5"),
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (123_456_789_012_345_680_000.0, "123456789012345680000"),
        ] {
            assert_eq!(number(n), text);
        }
    }
}

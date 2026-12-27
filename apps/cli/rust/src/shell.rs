//! `apps/cli/src/shell.ts`: finds every simple command a shell string would run, for the policy's
//! prefix rules (`segments`) and protected-file checks (`words`). A security control: when it can't
//! be sure, it answers `Stop::Unparsable`, which the hook turns into an ask.

use crate::js::{Result, Stop};
use crate::policy::{
    RUN_TIME_WORD, RUN_TIME_WORDS, Word, is_assignment, is_keyword, is_run_time, is_wrapper,
    program_name, unmarked,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

#[derive(Debug, Default)]
pub struct Parsed {
    pub segments: Vec<Vec<Word>>,
    pub words: Vec<Word>,
}

struct Out {
    parsed: Parsed,
    /// Wrapper tail words left before the parse gives up (each tail is a copy).
    budget: i64,
}

const MAX_DEPTH: usize = 5;
const MAX_RUNS: usize = 16;
const TAIL_BUDGET: i64 = 200_000;

/// Per word: the run-time sentinel, or none for a literal word.
type Mark = Option<char>;

fn unparsable<T>(reason: impl Into<String>) -> Result<T> {
    Err(Stop::Unparsable(reason.into()))
}

fn is_shell(name: &str) -> bool {
    matches!(
        name,
        "bash" | "sh" | "zsh" | "dash" | "ksh" | "ash" | "mksh" | "fish" | "csh" | "tcsh"
    )
}

/// A compound command's last word: a heredoc on it feeds every command inside.
fn is_closer(word: &str) -> bool {
    matches!(word, "done" | "fi" | "esac")
}

/// May come before `case` in command position.
fn before_keyword(word: &str) -> bool {
    is_keyword(word)
        || is_wrapper(program_name(word))
        || word.starts_with('-')
        || is_assignment(word)
}

/// A quoted or escaped character, as a glob pattern writes it: literal, never expanded.
pub fn escape_glob(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | '{' | '}' | ',') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One shell word: single quotes, with each inner quote written as `'\''`.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Does one segment run a program whose name `is` it? Assignments, keywords and options come before
/// it; after a wrapper every word is a candidate (`timeout 5 x`, an over-match on the safe side).
/// `rg apply_patch src` and `git commit -m "apply_patch"` run something else.
pub fn runs_program(seg: &[Word], is: impl Fn(&str) -> bool) -> bool {
    let mut wrapped = false;
    for raw in seg {
        let word = unmarked(raw);
        if is(program_name(word)) {
            return true;
        }
        if is_assignment(word)
            || is_keyword(word)
            || matches!(word, "{" | "}" | "(" | "for" | "case" | "in")
            || word.starts_with('-')
        {
            continue;
        }
        if is_wrapper(program_name(word)) {
            wrapped = true;
        } else if !wrapped {
            return false;
        }
    }
    false
}

pub fn parse_command(command: &str) -> Result<Parsed> {
    let mut out = Out {
        parsed: Parsed::default(),
        budget: TAIL_BUDGET,
    };
    parse(command, 0, &mut out, Input::default())?;
    Ok(out.parsed)
}

/// A `{` with a `,` or `..` anywhere before its matching `}`, nested groups included: the shell
/// expands `{x{y},.env}`.
fn braces_expand(bare: &str) -> bool {
    // Per open `{`: whether a `,` or `..` has been seen inside it.
    let mut open: Vec<bool> = Vec::new();
    let bytes = bare.as_bytes();
    for (i, c) in bytes.iter().enumerate() {
        match c {
            b'{' => open.push(false),
            b'}' => {
                if open.pop() == Some(true) {
                    return true;
                }
            }
            b',' => open.last_mut().into_iter().for_each(|o| *o = true),
            b'.' if bytes.get(i + 1) == Some(&b'.') => {
                open.last_mut().into_iter().for_each(|o| *o = true);
            }
            _ => {}
        }
    }
    false
}

// A word whose value exists only at run time ($X, $(…), a backtick, a glob, a brace expansion) goes
// into a masked copy of its command as RUN_TIME_WORDS (unquoted: it splits) or RUN_TIME_WORD
// (double-quoted: one word) followed by its text, so a rule that needs it to match asks; the command
// also goes in as written, so a written match (`$HOME/bin/git push`) blocks. `words` gets the text,
// and for a word with quoted glob or brace characters also the pattern form (`{x\{y,.env}`), so a
// quoted `{` stays literal.
// shortcut: runners such as `parallel` and `python -c`, and a pipe into `sudo -s`, `su` or a later
// command of a group or loop body, are not seen; add a runner to `expand` when a policy needs it.
#[derive(Clone, Copy, Default)]
struct Input {
    /// An unquoted heredoc body, where only `$(…)` and backticks run.
    substitutions_only: bool,
    /// It runs with a pipe on its stdin, so a shell in it may run what the pipe carries.
    piped: bool,
}

fn parse(src: &str, depth: usize, out: &mut Out, input: Input) -> Result<()> {
    if src.bytes().any(|b| b < 0x20 && b != b'\t' && b != b'\n') {
        return unparsable("control character");
    }
    let mut parser = Parser {
        src,
        i: 0,
        heredocs: vec![],
        out,
    };
    if input.substitutions_only {
        check_depth(depth)?;
        parser.double_quoted(&mut Level::new(depth, false, false), false)?;
    } else {
        parser.list(depth, false, input.piped)?;
    }
    if parser.heredocs.is_empty() {
        Ok(())
    } else {
        unparsable("unclosed heredoc")
    }
}

fn check_depth(depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return unparsable(format!("nested more than {MAX_DEPTH} deep"));
    }
    Ok(())
}

/// What a heredoc has to know of the command it is in, which may not be read to its end yet.
#[derive(Default)]
struct Owner {
    first: RefCell<Option<Word>>,
    /// A shell in the command reads its heredocs and here-strings as its script.
    script: Cell<bool>,
}

struct Heredoc {
    delim: String,
    strip: bool,
    quoted: bool,
    level: usize,
    owner: Rc<Owner>,
}

enum Source {
    Heredoc,
    Text(String),
    /// A file, a dup or `<(…)`.
    Other,
}

struct Redirect {
    fd: f64,
    source: Source,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Heredoc { strip: bool },
    HereString,
    Other,
}

/// The word being read.
#[derive(Default)]
struct Current {
    text: String,
    /// The word as a glob pattern: quoted and escaped characters escaped.
    pattern: String,
    /// Its unquoted literal characters, for globs and brace expansion.
    bare: String,
    started: bool,
    /// Some part of it was quoted or escaped.
    quoted: bool,
    /// It holds an expansion (`$X`, `$(…)`, a backtick); `splits`: an unquoted one.
    expanded: bool,
    splits: bool,
}

/// One list of commands: the whole string, or what is inside `(…)` or `$(…)`.
struct Level {
    level: usize,
    closes: bool,
    /// Its stdin is a pipe (a subshell or substitution in a piped command), so every command in it
    /// gets the pipe check.
    inherits: bool,
    piped: bool,
    seg: Vec<Word>,
    marks: Vec<Mark>,
    owner: Rc<Owner>,
    word: Current,
    /// Inside "…", where an expansion does not split.
    in_quotes: bool,
    redirects: Vec<Redirect>,
    /// The redirection whose target is the next word.
    redirect: Option<(Vec<f64>, Op)>,
}

impl Level {
    fn new(level: usize, closes: bool, inherits: bool) -> Self {
        Self {
            level,
            closes,
            inherits,
            piped: inherits,
            seg: vec![],
            marks: vec![],
            owner: Rc::default(),
            word: Current::default(),
            in_quotes: false,
            redirects: vec![],
            redirect: None,
        }
    }

    /// An expansion in the word: unquoted, it splits.
    fn expansion(&mut self) {
        self.word.expanded = true;
        if !self.in_quotes {
            self.word.splits = true;
        }
    }
}

struct Parser<'a> {
    src: &'a str,
    /// Where it is, in bytes: always at a character.
    i: usize,
    heredocs: Vec<Heredoc>,
    out: &'a mut Out,
}

impl Parser<'_> {
    fn at(&self, i: usize) -> Option<u8> {
        self.src.as_bytes().get(i).copied()
    }

    fn char_at(&self, i: usize) -> Option<char> {
        self.src.get(i..).and_then(|s| s.chars().next())
    }

    /// After a newline: the bodies of the heredocs opened on that line. Inside `$(…)` (`nested`), a
    /// terminator directly followed by `)` also ends one.
    fn read_heredocs(&mut self, nested: bool) -> Result<()> {
        let src = self.src;
        for doc in std::mem::take(&mut self.heredocs) {
            let start = self.i;
            let mut end = None;
            while end.is_none() && self.i < src.len() {
                let line_end = src[self.i..].find('\n').map_or(src.len(), |n| n + self.i);
                let line = &src[self.i..line_end];
                let text = if doc.strip {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                match text.strip_prefix(doc.delim.as_str()) {
                    Some("") => {
                        end = Some(self.i);
                        self.i = line_end + 1;
                    }
                    Some(rest) if nested && rest.starts_with(')') => {
                        end = Some(self.i);
                        self.i = line_end - rest.len();
                    }
                    _ => self.i = line_end + 1,
                }
            }
            let Some(end) = end else {
                return unparsable("unclosed heredoc");
            };
            let body = &src[start..end];
            let level = doc.level + 1;
            if doc.owner.script.get() {
                // A shell runs its heredoc as a script; unquoted, the outer shell expands it first.
                let script = if doc.quoted {
                    body.to_string()
                } else {
                    unescape_heredoc(body)
                };
                parse(&script, level, self.out, Input::default())?;
            } else if doc
                .owner
                .first
                .borrow()
                .as_ref()
                .is_none_or(|w| is_closer(w))
            {
                return unparsable("heredoc into a compound command");
            } else if !doc.quoted {
                let input = Input {
                    substitutions_only: true,
                    piped: false,
                };
                parse(body, level, self.out, input)?;
            }
        }
        Ok(())
    }

    fn finish_segment(&mut self, l: &mut Level) -> Result<()> {
        let redirects = std::mem::take(&mut l.redirects);
        let has_strings = redirects
            .iter()
            .any(|r| matches!(r.source, Source::Text(_)));
        let Some(first) = l.seg.first() else {
            if has_strings {
                return unparsable("here-string into a compound command");
            }
            return Ok(());
        };
        let fds = script_fds(&l.seg, &l.marks)?;
        // What a shell, or a program known only at run time, reads from a pipe can't be seen.
        if l.piped && (!fds.is_empty() || hides_program(&l.seg, &l.marks)) {
            return unparsable("pipe into a shell");
        }
        // A file, a dup or `<(…)` on the fd a shell reads its script from hides the script, and so
        // does an fd named but not given (`bash /dev/fd/3`).
        for (fd, named) in &fds {
            let mut on = redirects.iter().filter(|r| r.fd == *fd).peekable();
            if (*named && on.peek().is_none()) || on.any(|r| matches!(r.source, Source::Other)) {
                return unparsable("shell runs a script from a stream");
            }
        }
        // zsh joins every input on one fd (MULTIOS): every heredoc and here-string of a segment that
        // runs a shell is read as script, whatever its fd. Over-matching is the safe side.
        let script = !fds.is_empty();
        l.owner.script.set(script);
        if is_closer(first) && has_strings && !script {
            return unparsable("here-string into a compound command");
        }
        self.out.parsed.words.extend(l.seg.iter().cloned());
        expand(&l.seg, &l.marks, l.level, self.out, l.piped)?;
        if script {
            for r in &redirects {
                if let Source::Text(text) = &r.source {
                    parse(text, l.level + 1, self.out, Input::default())?;
                }
            }
        }
        l.piped = l.inherits;
        l.seg.clear();
        l.marks.clear();
        l.owner = Rc::default();
        Ok(())
    }

    fn end_word(&mut self, l: &mut Level) -> Result<()> {
        if !l.word.started {
            return Ok(());
        }
        let word = std::mem::take(&mut l.word);
        let differs = word.pattern != word.text;
        if let Some((fds, op)) = l.redirect.take() {
            if let Op::Heredoc { strip } = op {
                self.heredocs.push(Heredoc {
                    delim: word.text,
                    strip,
                    quoted: word.quoted,
                    level: l.level,
                    owner: Rc::clone(&l.owner),
                });
                l.redirects.extend(fds.iter().map(|&fd| Redirect {
                    fd,
                    source: Source::Heredoc,
                }));
                return Ok(());
            }
            self.out.parsed.words.push(word.text.as_str().into());
            if differs {
                self.out.parsed.words.push(word.pattern.into());
            }
            for fd in fds {
                let source = match op {
                    Op::HereString => Source::Text(word.text.clone()),
                    _ => Source::Other,
                };
                l.redirects.push(Redirect { fd, source });
            }
            return Ok(());
        }
        // The braces of a group (`{ …; }`, `f() {`, `function f {`) are not words: a bare `{` ends
        // the command before it, a bare `}` at a command's start is dropped.
        if !word.quoted {
            match word.text.as_str() {
                "{" => return self.finish_segment(l),
                "case" | "esac" if l.seg.iter().all(|w| before_keyword(w)) => {
                    return unparsable("case statement");
                }
                "}" if l.seg.is_empty() => return Ok(()),
                _ => {}
            }
        }
        // zsh runs `=git` as git.
        let text: Word = match word.text.strip_prefix('=') {
            Some(rest) if !word.quoted && !rest.is_empty() && !rest.starts_with('\n') => {
                rest.into()
            }
            _ => word.text.into(),
        };
        if l.seg.is_empty() {
            *l.owner.first.borrow_mut() = Some(Rc::clone(&text));
        }
        l.seg.push(text);
        if differs {
            self.out.parsed.words.push(word.pattern.into());
        }
        let glob = word.bare.contains(['*', '?', '[']) || braces_expand(&word.bare);
        l.marks.push(match (word.expanded, word.splits || glob) {
            (_, true) => Some(RUN_TIME_WORDS),
            (true, false) => Some(RUN_TIME_WORD),
            (false, false) => None,
        });
        Ok(())
    }

    fn end_segment(&mut self, l: &mut Level) -> Result<()> {
        self.end_word(l)?;
        l.redirect = None;
        self.finish_segment(l)
    }

    /// `$(…)`, `<(…)`, `>(…)`: their commands are segments, their text stays in the word.
    fn substitution(&mut self, l: &Level, opener: &str) -> Result<String> {
        let start = self.i;
        self.i += opener.len();
        if !self.list(l.level + 1, true, l.piped)? {
            return unparsable(format!("unclosed {opener}"));
        }
        Ok(self.src[start..self.i].into())
    }

    fn backtick(&mut self, l: &mut Level) -> Result<String> {
        l.expansion();
        let mut inner = String::new();
        let mut j = self.i + 1;
        loop {
            let Some(c) = self.char_at(j) else {
                return unparsable("unclosed backtick");
            };
            if c == '`' {
                break;
            }
            match self.char_at(j + 1) {
                Some(n @ ('$' | '`' | '\\')) if c == '\\' => {
                    inner.push(n);
                    j += 2;
                }
                _ => {
                    inner.push(c);
                    j += c.len_utf8();
                }
            }
        }
        let text = self.src[self.i..=j].to_string();
        self.i = j + 1;
        parse(
            &inner,
            l.level + 1,
            self.out,
            Input {
                substitutions_only: false,
                piped: l.piped,
            },
        )?;
        Ok(text)
    }

    /// `$((…))`, `((…))` and `$[…]` run nothing, and their `<<` is a shift, not a heredoc. The index
    /// after the closer, or none when a lone `)` shows that `((` opened two subshells.
    fn arithmetic_end(&self, opener: &str, closer: &str) -> Result<Option<usize>> {
        let start = self.i + opener.len();
        let (open, close) = (opener.as_bytes()[opener.len() - 1], closer.as_bytes()[0]);
        let mut depth = 0_usize;
        for (j, &b) in self.src.as_bytes().iter().enumerate().skip(start) {
            if b == open {
                depth += 1;
            } else if b != close {
            } else if depth > 0 {
                depth -= 1;
            } else if !self.src[j..].starts_with(closer) {
                return Ok(None);
            } else {
                // The scan ignores quotes, so a span holding one (or a command) may not be arithmetic.
                let span = &self.src[start..j];
                if span.contains(['`', '\'', '"', ';', '|', '&', '\n']) || span.contains("$(") {
                    return unparsable(format!(
                        "quote, operator or command inside {opener}…{closer}"
                    ));
                }
                return Ok(Some(j + closer.len()));
            }
        }
        unparsable(format!("unclosed {opener}"))
    }

    /// A "…" string, or (`closed` false) an unquoted heredoc body: only `$`, backticks and `\` are
    /// special there.
    fn double_quoted(&mut self, l: &mut Level, closed: bool) -> Result<String> {
        let mut s = String::new();
        if closed {
            self.i += 1;
        }
        l.in_quotes = closed;
        loop {
            let n = self.char_at(self.i + 1);
            match self.at(self.i) {
                Some(b'"') if closed => {
                    self.i += 1;
                    l.in_quotes = false;
                    return Ok(s);
                }
                Some(b'\\') if n.is_some() => {
                    let n = n.unwrap_or_default();
                    if n != '\n' {
                        if !matches!(n, '$' | '`' | '"' | '\\') {
                            s.push('\\');
                        }
                        s.push(n);
                    }
                    self.i += 1 + n.len_utf8();
                }
                None | Some(b'\\') => {
                    if closed {
                        return unparsable("unclosed double quote");
                    }
                    return Ok(s);
                }
                Some(b'`') => s.push_str(&self.backtick(l)?),
                Some(b'$') if n == Some('(') => s.push_str(&self.dollar(l)?),
                Some(c) => {
                    if c == b'$' && n.is_some_and(|n| starts_name(n) || n == '-') {
                        l.expansion();
                    }
                    let c = self.char_at(self.i).unwrap_or_default();
                    s.push(c);
                    self.i += c.len_utf8();
                }
            }
        }
    }

    fn dollar(&mut self, l: &mut Level) -> Result<String> {
        let n = self.at(self.i + 1).map(char::from);
        let start = self.i;
        // `$X`, `${…}`, `$(…)`, `$((…))`, `$[…]`, `$@`…; not `$'…'`, `$"…"` or a lone `$`.
        if n.is_some_and(|n| starts_name(n) || matches!(n, '(' | '[' | '-')) {
            l.expansion();
        }
        let end = match n {
            Some('(') if self.at(self.i + 2) == Some(b'(') => self.arithmetic_end("$((", "))")?,
            Some('[') => self.arithmetic_end("$[", "]")?,
            _ => None,
        };
        if let Some(end) = end {
            self.i = end;
            return Ok(self.src[start..end].into());
        }
        match n {
            Some('(') => self.substitution(l, "$("),
            Some('"') => {
                self.i += 1;
                self.double_quoted(l, true)
            }
            Some('\'') => {
                let mut j = self.i + 2;
                while let Some(b) = self.at(j).filter(|b| *b != b'\'') {
                    j += if b == b'\\' { 2 } else { 1 };
                }
                if j >= self.src.len() {
                    return unparsable("unclosed single quote");
                }
                // A `\` before a character of several bytes leaves `j` inside it, and never on a `'`.
                let body = &self.src[self.i + 2..j];
                self.i = j + 1;
                decode_ansi_c(body)
            }
            _ => {
                self.i += 1;
                Ok("$".into())
            }
        }
    }

    /// Reads commands to the end of the text, or through the `)` that closes this level (then true).
    fn list(&mut self, level: usize, closes: bool, inherits: bool) -> Result<bool> {
        check_depth(level)?;
        let l = &mut Level::new(level, closes, inherits);
        while let Some(c) = self.char_at(self.i) {
            let n = self.char_at(self.i + c.len_utf8());
            match c {
                ' ' | '\t' => {
                    self.end_word(l)?;
                    self.i += 1;
                }
                '\n' => {
                    self.end_segment(l)?;
                    self.i += 1;
                    self.read_heredocs(l.closes)?;
                }
                '#' if !l.word.started => {
                    let rest = &self.src[self.i..];
                    self.i += rest.find('\n').unwrap_or(rest.len());
                }
                ';' => {
                    self.end_segment(l)?;
                    self.i += 1;
                }
                '&' if n == Some('>') => {
                    self.end_word(l)?;
                    self.i += if self.at(self.i + 2) == Some(b'>') {
                        3
                    } else {
                        2
                    };
                    l.redirect = Some((vec![1.0, 2.0], Op::Other));
                }
                '&' | '|' => {
                    self.end_segment(l)?;
                    self.i += if n == Some('&') || (c == '|' && n == Some('|')) {
                        2
                    } else {
                        1
                    };
                    l.piped = (c == '|' && n != Some('|')) || l.inherits;
                }
                '(' => {
                    // `f()` defines a function; any other `(` inside a word is a zsh glob qualifier,
                    // which can run code (`*(e:'cmd':)`).
                    let name = |b: u8| b.is_ascii_alphanumeric() || b"_.:-".contains(&b);
                    if l.word.started
                        && (l.word.quoted || n != Some(')') || !l.word.text.bytes().all(name))
                    {
                        return unparsable("( inside a word");
                    }
                    self.end_segment(l)?; // `f()`: the body that follows is a command of its own
                    let end = if n == Some('(') {
                        self.arithmetic_end("((", "))")?
                    } else {
                        None
                    };
                    if let Some(end) = end {
                        self.i = end;
                    } else {
                        self.i += 1;
                        if !self.list(l.level + 1, true, l.piped)? {
                            return unparsable("unclosed (");
                        }
                    }
                }
                ')' => {
                    if !l.closes {
                        return unparsable("unmatched )");
                    }
                    self.end_segment(l)?;
                    self.i += 1;
                    return Ok(true);
                }
                '<' | '>' if n == Some('(') => {
                    self.end_word(l)?;
                    let text = self.substitution(l, if c == '<' { "<(" } else { ">(" })?;
                    // One word (a /dev/fd path), known only at run time.
                    l.word = Current {
                        pattern: escape_glob(&text),
                        text,
                        started: true,
                        expanded: true,
                        ..Current::default()
                    };
                }
                '<' | '>' => self.redirection(l, c)?,
                '\\' => {
                    let Some(n) = n else {
                        return unparsable("trailing backslash");
                    };
                    if n != '\n' {
                        l.word.text.push(n);
                        l.word
                            .pattern
                            .push_str(&escape_glob(n.encode_utf8(&mut [0; 4])));
                        l.word.started = true;
                        l.word.quoted = true;
                    }
                    self.i += 1 + n.len_utf8();
                }
                '\'' => {
                    let start = self.i + 1;
                    let Some(len) = self.src[start..].find('\'') else {
                        return unparsable("unclosed single quote");
                    };
                    let text = &self.src[start..start + len];
                    l.word.text.push_str(text);
                    l.word.pattern.push_str(&escape_glob(text));
                    l.word.started = true;
                    l.word.quoted = true;
                    self.i = start + len + 1;
                }
                '"' | '`' | '$' => {
                    let literal = c == '"' || (c == '$' && matches!(n, Some('\'' | '"')));
                    if literal {
                        l.word.quoted = true;
                    }
                    let part = match c {
                        '"' => self.double_quoted(l, true)?,
                        '`' => self.backtick(l)?,
                        _ => self.dollar(l)?,
                    };
                    l.word.pattern.push_str(&if literal {
                        escape_glob(&part)
                    } else {
                        part.clone()
                    });
                    l.word.text.push_str(&part);
                    l.word.started = true;
                }
                _ => {
                    l.word.text.push(c);
                    l.word.pattern.push(c);
                    l.word.bare.push(c);
                    l.word.started = true;
                    self.i += c.len_utf8();
                }
            }
        }
        if !l.closes {
            self.end_segment(l)?;
        }
        Ok(false)
    }

    fn redirection(&mut self, l: &mut Level, c: char) -> Result<()> {
        // `2>file`: an unquoted all-digit word right before the operator is the fd, not an argument.
        let word = &l.word;
        let digits = word.started && !word.quoted && word.text.bytes().all(|b| b.is_ascii_digit());
        let fd = if digits {
            let fd = l.word.text.parse().unwrap_or(f64::INFINITY);
            l.word = Current::default();
            fd
        } else {
            self.end_word(l)?;
            if c == '<' { 0.0 } else { 1.0 }
        };
        let rest = &self.src[self.i..];
        let (len, op) = [
            ("<<<", Op::HereString),
            ("<<-", Op::Heredoc { strip: true }),
            ("<<", Op::Heredoc { strip: false }),
            (">>", Op::Other),
            (">|", Op::Other),
            (">&", Op::Other),
            ("<&", Op::Other),
            ("<>", Op::Other),
        ]
        .into_iter()
        .find(|(op, _)| rest.starts_with(op))
        .map_or((1, Op::Other), |(op, kind)| (op.len(), kind));
        self.i += len;
        l.redirect = Some((vec![fd], op));
        Ok(())
    }
}

/// After a `$`: a name, `{` or a special parameter (`-` and the brackets are the caller's).
fn starts_name(n: char) -> bool {
    n.is_ascii_alphanumeric() || matches!(n, '_' | '{' | '@' | '*' | '#' | '?' | '$' | '!')
}

/// What the outer shell makes of `\` in an unquoted heredoc body.
fn unescape_heredoc(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(&n @ ('$' | '`' | '\\' | '\n')) if c == '\\' => {
                chars.next();
                if n != '\n' {
                    out.push(n);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn decode_ansi_c(body: &str) -> Result<String> {
    let mut out = String::new();
    let mut rest = body;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let Some(c) = rest.chars().next() else {
            out.push('\\');
            break;
        };
        let number = |from: usize, most: usize, radix: u32| {
            let digits = &rest.as_bytes()[from..];
            let len = digits
                .iter()
                .take(most)
                .take_while(|b| char::from(**b).is_digit(radix))
                .count();
            u32::from_str_radix(&rest[from..from + len], radix)
                .ok()
                .map(|n| (n, from + len))
        };
        let code = match c {
            'x' => number(1, 2, 16),
            'u' => number(1, 4, 16),
            'U' => number(1, 8, 16),
            '0'..='7' => number(0, 3, 8),
            _ => None,
        };
        if let Some((code, len)) = code {
            if code > 0x0010_ffff {
                return unparsable("invalid escape in $'…'");
            }
            // Half a surrogate pair is no character: no path has one either.
            out.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
            rest = &rest[len..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c == 'c'
            && let Some(control) = rest.chars().next()
        {
            let unit = control.encode_utf16(&mut [0; 2])[0];
            out.push(char::from((unit & 0x1f) as u8));
            rest = &rest[control.len_utf8()..];
            continue;
        }
        match c {
            'a' => out.push('\x07'),
            'b' => out.push('\x08'),
            'e' | 'E' => out.push('\x1b'),
            'f' => out.push('\x0c'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\x0b'),
            '\\' | '\'' | '"' | '?' => out.push(c),
            _ => out.extend(['\\', c]),
        }
    }
    out.push_str(rest);
    out.truncate(out.find('\0').unwrap_or(out.len())); // the shell cuts the string at a NUL
    if out.contains(RUN_TIME_WORDS) {
        return unparsable("control character"); // our sentinel
    }
    Ok(out)
}

/// The command in a short option group (`-ic 'x'`, `-cx`): what follows the command flag, when only
/// flags without operands (`before`) precede it.
fn short_command<'w>(program: &str, word: &'w str) -> Option<&'w str> {
    let (before, flags) = match program {
        "fish" => ("ilnNPS", "cC"),
        "su" => ("flmpPT", "c"),
        _ => ("adefqr", "c"),
    };
    let rest = word
        .strip_prefix('-')?
        .trim_start_matches(|c| before.contains(c));
    rest.strip_prefix(|c| flags.contains(c))
}

fn fish_takes_value(option: &str) -> bool {
    matches!(
        option,
        "-C" | "--init-command"
            | "-d"
            | "--debug"
            | "-o"
            | "--debug-output"
            | "-p"
            | "--profile"
            | "--profile-startup"
            | "-f"
            | "--features"
            | "-D"
            | "--debug-stack-frames"
    )
}

/// Whether a wrapper's option takes the next word, or none for a wrapper whose operands we don't
/// know.
fn wrapper_takes_value(wrapper: &str, option: &str) -> Option<bool> {
    Some(match wrapper {
        "sudo" => {
            matches!(
                option,
                "-u" | "-g"
                    | "-C"
                    | "-h"
                    | "-p"
                    | "-r"
                    | "-t"
                    | "-U"
                    | "-D"
                    | "-R"
                    | "--user"
                    | "--group"
                    | "--close-from"
                    | "--host"
                    | "--prompt"
                    | "--role"
                    | "--type"
                    | "--other-user"
                    | "--chdir"
                    | "--chroot"
            )
        }
        "time" => matches!(option, "-f" | "-o" | "--format" | "--output"),
        "timeout" => matches!(option, "-k" | "-s" | "--kill-after" | "--signal"),
        "env" => matches!(option, "-u" | "-C" | "--unset" | "--chdir"),
        "nice" => matches!(option, "-n" | "--adjustment"),
        "exec" => option == "-a",
        "nohup" | "command" => false,
        _ => return None,
    })
}

/// `-abc` with at least one flag, all of them in `flags`.
fn only_flags(word: &str, flags: &str) -> bool {
    word.strip_prefix('-')
        .is_some_and(|w| !w.is_empty() && w.chars().all(|c| flags.contains(c)))
}

/// Where the command behind the wrapper at `at` starts, when the wrapper's operands are known; else
/// the end, which keeps the conservative scan of every tail.
fn wrapped_command(seg: &[Word], marks: &[Mark], at: usize, name: &str) -> usize {
    let mut i = at + 1;
    if wrapper_takes_value(name, "").is_none() {
        return seg.len();
    }
    while let Some(option) = seg.get(i) {
        if &**option == "--" {
            i += 1;
            break;
        }
        if !option.starts_with('-') {
            break;
        }
        let holds_value = option.starts_with("--") && option[2..].find('=').is_some_and(|n| n > 0);
        if wrapper_takes_value(name, option) == Some(true) {
            i += 1;
        } else if !holds_value
            && !(name == "sudo" && only_flags(option, "AbEHiklnPSvV"))
            && !(name == "time" && only_flags(option, "apv"))
        {
            return seg.len();
        }
        i += 1;
    }
    if name == "timeout" {
        i += 1;
    }
    while seg.get(i).is_some_and(|w| is_assignment(w)) {
        i += 1;
    }
    // A computed word could expand to a wrapper or additional options.
    if marks.iter().take(i + 1).skip(at + 1).any(Option::is_some) {
        seg.len()
    } else {
        i
    }
}

/// watch normally joins its operands for sh. With -x it executes the argv directly.
fn watch_input(seg: &[Word], mut at: usize) -> (usize, bool) {
    let mut exec = false;
    while let Some(word) = seg.get(at) {
        if &**word == "--" {
            return (at + 1, exec);
        }
        let Some(flags) = word.strip_prefix('-') else {
            break;
        };
        if word.starts_with("--") {
            exec |= &**word == "--exec";
            if matches!(&**word, "--interval" | "--equexit") {
                at += 1;
            }
        } else {
            // -n and -q consume the next word unless the number is attached.
            let value = flags.find(['n', 'q']);
            exec |= flags[..value.unwrap_or(flags.len())].contains('x');
            if value.is_some_and(|v| v + 1 == flags.len()) {
                at += 1;
            }
        }
        at += 1;
    }
    (at, exec)
}

fn slice(seg: &[Word], from: usize, to: usize) -> &[Word] {
    seg.get(from.min(seg.len())..to.min(seg.len()))
        .unwrap_or_default()
}

/// A command being expanded: `seg` as written, `masked` with its run-time words marked.
struct Expansion<'a> {
    seg: &'a [Word],
    marks: &'a [Mark],
    masked: Vec<Word>,
    depth: usize,
    piped: bool,
    runs: usize,
}

impl Expansion<'_> {
    /// Records the command masked and, when that differs, as written.
    fn both(&self, from: usize, to: usize, out: &mut Out) -> Result<()> {
        let (masked, seg) = (slice(&self.masked, from, to), slice(self.seg, from, to));
        record(masked, out)?;
        if masked != seg {
            record(seg, out)?;
        }
        Ok(())
    }

    fn parse(&self, command: &str, out: &mut Out) -> Result<()> {
        parse(
            command,
            self.depth + 1,
            out,
            Input {
                substitutions_only: false,
                piped: self.piped,
            },
        )
    }

    /// A command string that is, or is in, the word at `at`.
    fn read_string(&self, at: usize, command: Option<&str>, out: &mut Out) -> Result<()> {
        if self.marks.get(at).is_some_and(Option::is_some) {
            return unparsable("-c string built at run time");
        }
        command.map_or(Ok(()), |c| self.parse(c, out))
    }

    fn run(&mut self, reason: &str) -> Result<()> {
        self.runs += 1;
        if self.runs > MAX_RUNS {
            unparsable(reason)
        } else {
            Ok(())
        }
    }

    /// su, script and fish: the commands in their options, and BSD script's argv.
    fn command_options(
        &self,
        name: &str,
        k: usize,
        starts: &mut HashSet<usize>,
        out: &mut Out,
    ) -> Result<()> {
        let mut file = false;
        let mut options = true;
        let mut j = k + 1;
        while let Some(word) = self.seg.get(j) {
            let w: &str = word;
            if options && w == "--" && name != "su" {
                options = false;
            } else if options && w.starts_with('-') && w != "-" {
                let short = short_command(name, w);
                if let Some(command) = short.filter(|c| !c.is_empty()) {
                    self.read_string(j, Some(command), out)?;
                } else if short.is_some()
                    || matches!(w, "--command" | "--session-command")
                    || (name == "fish" && w == "--init-command")
                {
                    j += 1;
                    self.read_string(j, self.seg.get(j).map(|w| &**w), out)?;
                } else if let Some((_, command)) = w.split_once('=').filter(|(option, _)| {
                    matches!(
                        *option,
                        "--command" | "--session-command" | "--init-command"
                    )
                }) {
                    self.read_string(j, Some(command), out)?;
                } else if (name == "script"
                    && w.strip_suffix('t')
                        .is_some_and(|f| f == "-" || only_flags(f, "adeFkqr")))
                    || (name == "fish" && fish_takes_value(w))
                {
                    j += 1;
                }
            } else if name == "fish" {
                break;
            } else if name == "script" {
                // BSD script takes a log file followed by argv. Leave the child's options to it.
                if file {
                    starts.insert(j);
                    return self.both(j, self.seg.len(), out);
                }
                file = true;
            }
            j += 1;
        }
        Ok(())
    }
}

/// Records a segment, then the commands it runs through a shell string, eval, env -S, xargs or
/// find. `marks`: the run-time sentinel of each word that has one.
fn expand(seg: &[Word], marks: &[Mark], depth: usize, out: &mut Out, piped: bool) -> Result<()> {
    // An assignment's value does not change which command runs, so it is still stripped.
    let masked = seg
        .iter()
        .zip(marks)
        .map(|(w, mark)| match mark {
            Some(mark) if !is_assignment(w) => format!("{mark}{w}").into(),
            _ => Rc::clone(w),
        })
        .collect();
    let mut e = Expansion {
        seg,
        marks,
        masked,
        depth,
        piped,
        runs: 0,
    };
    e.both(0, seg.len(), out)?;
    // The last word built at run time, an assignment's value included: past k, k's text holds one.
    let last_run_time = marks.iter().rposition(Option::is_some);
    let run_time_after = |k: usize| last_run_time.is_some_and(|last| last > k);
    let head = command_head(seg, marks);
    let mut through = head;
    let mut starts = HashSet::new();
    let mut reparsed = false;
    let join = |from: usize| slice(seg, from, seg.len()).join(" ");
    // Every word, not only the first: wrappers come first (`sudo`, `timeout 5`, `docker exec x`),
    // and a runner name may be only an argument (`--name find`).
    for k in 0..seg.len() {
        let name = program_name(&seg[k]);
        let program = k <= through || starts.contains(&k);
        if program && is_wrapper(name) && through < seg.len() {
            through = through.max(wrapped_command(seg, marks, k, name));
        }
        if program && name == "watch" {
            e.run("too many command runners")?;
            let (at, exec) = watch_input(seg, k + 1);
            if exec {
                starts.insert(at);
                e.both(at, seg.len(), out)?;
                continue;
            }
            if last_run_time.is_some_and(|last| last >= at) {
                return unparsable("watch command built at run time");
            }
            e.parse(&join(at), out)?;
            if k == head {
                return Ok(());
            }
            continue;
        }
        // su accepts options after the login name. Fish accepts several command strings.
        if !program && matches!(name, "fish" | "csh" | "tcsh") {
            continue;
        }
        if program && matches!(name, "su" | "script" | "fish") {
            e.run("too many command runners")?;
            e.command_options(name, k, &mut starts, out)?;
            continue;
        }
        // A run-time program word may be a shell too (`$SHELL -c '…'`).
        if is_shell(name) || is_run_time(&e.masked[k]) {
            let input = shell_input(seg, k + 1);
            if let Some(command) = input.command {
                e.read_string(input.at, Some(command), out)?;
            }
        } else if name == "eval" {
            // A builtin, so it runs only in command position: as an argument (`grep -rn eval $DIR`)
            // it is a word. Its rest is parsed again once either way, over-matching, and the scan
            // goes on, since the joined words have lost their quoting.
            if run_time_after(k) {
                if k <= head {
                    return unparsable("eval of text built at run time");
                }
            } else if !reparsed {
                reparsed = true;
                e.parse(&join(k + 1), out)?;
            }
        } else if name == "env" {
            let Some(command) = env_split_string(seg, k + 1) else {
                continue;
            };
            if run_time_after(k) {
                return unparsable("env of text built at run time");
            }
            // Its string is made of the rest of the line, so parsing it covers every later word.
            return e.parse(&command, out);
        } else if name == "xargs" || name == "find" {
            // Each copies a tail of the segment: a cap keeps that linear.
            e.run(&format!("more than {MAX_RUNS} xargs and find"))?;
            let spans = if name == "xargs" {
                vec![(xargs_command_start(seg, k + 1), seg.len())]
            } else {
                find_commands(seg, k + 1)
            };
            // Only recorded: this loop scans their words too.
            for (from, to) in spans {
                if to > from {
                    starts.insert(from);
                    e.both(from, to, out)?;
                }
            }
        }
    }
    Ok(())
}

/// Adds a command, and when its program (after assignments and keywords) is a wrapper, every tail
/// after the wrapper: `timeout 5 git push` holds `git push` whatever the wrapper's options are.
/// Over-matching (`timeout 5 echo git push` matches `git push`) is the safe side.
fn record(cmd: &[Word], out: &mut Out) -> Result<()> {
    out.parsed.segments.push(cmd.to_vec());
    let Some(k) = cmd.iter().position(|w| !is_assignment(w) && !is_keyword(w)) else {
        return Ok(());
    };
    if is_run_time(&cmd[k]) || !is_wrapper(program_name(&cmd[k])) {
        return Ok(());
    }
    // Every tail is checked, so the work is quadratic: past the budget it asks rather than cut.
    let tail = i64::try_from(cmd.len() - k - 1).unwrap_or(i64::MAX);
    out.budget = out
        .budget
        .saturating_sub(tail.saturating_mul(tail.saturating_add(1)) / 2);
    if out.budget < 0 {
        return unparsable("command too large");
    }
    out.parsed
        .segments
        .extend((k + 1..cmd.len()).map(|j| cmd[j..].to_vec()));
    Ok(())
}

/// How many leading words may only set up the command: keywords, assignments, precommand modifiers,
/// wrappers and their options (`repeat`'s count too), or a run-time word that may be one
/// (`"$X" eval …`).
fn command_head(seg: &[Word], marks: &[Mark]) -> usize {
    let mut h = 0;
    while h < seg.len() && (marks[h].is_some() || before_keyword(&seg[h])) {
        h += if program_name(&seg[h]) == "repeat" {
            2
        } else {
            1
        };
    }
    h
}

/// The program is a run-time word, or a run-time word comes behind a wrapper (`sudo -u root $SH`).
fn hides_program(seg: &[Word], marks: &[Mark]) -> bool {
    seg.iter()
        .position(|w| !is_assignment(w) && !is_keyword(w))
        .is_some_and(|p| {
            (marks[p].is_some() || before_keyword(&seg[p]))
                && marks[p..].iter().any(Option::is_some)
        })
}

/// What a shell runs: its `-c` string (at `at`), or its script operand (none: stdin).
#[derive(Default)]
struct ShellInput<'s> {
    command: Option<&'s str>,
    at: usize,
    script: Option<&'s str>,
    stdin: bool,
}

/// What the shell word before `from` runs.
fn shell_input(seg: &[Word], from: usize) -> ShellInput<'_> {
    let get = |j: usize| seg.get(j).map(|w| &**w);
    let fish = program_name(&seg[from - 1]) == "fish";
    let (mut command, mut stdin, mut dash) = (false, false, false);
    let mut j = from;
    while let Some(w) = get(j) {
        if w == "--" || w == "-" {
            dash = w == "-";
            j += 1;
            break;
        }
        if !w.starts_with(['-', '+']) {
            break;
        }
        if fish {
            let string = w.strip_prefix("--command=").or_else(|| {
                w.strip_prefix('-')?
                    .trim_start_matches(|c| "ilnNPS".contains(c))
                    .strip_prefix('c')
            });
            if let Some(string) = string.filter(|s| !s.is_empty()) {
                return ShellInput {
                    command: Some(string),
                    at: j,
                    ..ShellInput::default()
                };
            }
            if string.is_some() || w == "--command" {
                return ShellInput {
                    command: get(j + 1),
                    at: j + 1,
                    ..ShellInput::default()
                };
            }
        }
        if (fish && fish_takes_value(w)) || matches!(w, "--rcfile" | "--init-file") {
            j += 1;
        } else if !w.starts_with("--") {
            command |= w.contains('c');
            stdin |= w.contains('s');
            if w.ends_with(['o', 'O']) {
                j += 1; // `-o pipefail`, `-eo pipefail`
            }
        }
        j += 1;
    }
    if command {
        return ShellInput {
            command: get(j),
            at: j,
            ..ShellInput::default()
        };
    }
    let script = get(j).or(dash.then_some("-"));
    ShellInput {
        command: None,
        at: j,
        script,
        stdin: stdin || script.is_none(),
    }
}

/// A shell script operand that is an fd: `-`, `/dev/stdin`, `/dev/fd/3`, `/proc/self/fd/0`.
fn stream(script: &str) -> Option<f64> {
    if script == "-" || script == "/dev/stdin" {
        return Some(0.0);
    }
    let fd = script
        .strip_prefix("/dev/fd/")
        .or_else(|| script.strip_prefix("/proc/self/fd/"))?;
    (!fd.is_empty() && fd.bytes().all(|b| b.is_ascii_digit()))
        .then(|| fd.parse().ok())
        .flatten()
}

/// The fds the segment's shells read their script from, each with whether it was named (`-`,
/// `/dev/stdin`, `/dev/fd/N`) rather than implied (no script operand, `-s`).
fn script_fds(seg: &[Word], marks: &[Mark]) -> Result<Vec<(f64, bool)>> {
    let mut fds: Vec<(f64, bool)> = Vec::new();
    let head = command_head(seg, marks);
    let mut through = head;
    for (k, w) in seg.iter().enumerate() {
        let name = program_name(w);
        if k <= through && matches!(name, "find" | "xargs" | "script" | "watch") {
            through = seg.len();
        }
        if k <= through && is_wrapper(name) && through < seg.len() {
            through = through.max(wrapped_command(seg, marks, k, name));
        }
        if k > through && matches!(name, "fish" | "csh" | "tcsh") {
            continue;
        }
        // Builtins that run a script file the way a shell does, in command position only.
        if !is_shell(name) && !(matches!(&**w, "source" | ".") && k <= head) {
            continue;
        }
        let input = shell_input(seg, k + 1);
        if input.command.is_some() {
            continue;
        }
        if input.stdin {
            if !fds.iter().any(|(fd, _)| *fd == 0.0) {
                fds.push((0.0, false));
            }
            continue;
        }
        let Some(script) = input.script else { continue };
        if let Some(fd) = stream(script) {
            match fds.iter_mut().find(|(known, _)| *known == fd) {
                Some(known) => known.1 = true,
                None => fds.push((fd, true)),
            }
            continue;
        }
        // Another process's fd, or the output of `<(…)`: out of sight.
        let other = script
            .strip_prefix("/proc/")
            .and_then(|s| s.split_once('/'))
            .is_some_and(|(pid, rest)| !pid.is_empty() && rest.starts_with("fd/"));
        if other || script.starts_with("<(") {
            return unparsable("shell runs a script from a stream");
        }
        // shortcut: a script file (`bash scripts/test.sh`) runs unread (asking on every one would be
        // noise; native deny rules are the backstop); upgrade when a policy needs scripts read.
    }
    Ok(fds)
}

/// `env -S s args…` runs `s` split into words, then args: returned as one string to parse.
fn env_split_string(seg: &[Word], from: usize) -> Option<String> {
    let get = |j: usize| seg.get(j).map(|w| &**w);
    let mut j = from;
    while let Some(w) = get(j) {
        let mut string = None;
        let mut rest = j + 1;
        if w == "--split-string" {
            (string, rest) = (get(j + 1), j + 2);
        } else if let Some(s) = w.strip_prefix("--split-string=") {
            string = Some(s);
        } else if matches!(w, "--unset" | "--chdir") {
            j += 1;
        } else if w.len() > 1 && w.starts_with('-') && !w.starts_with("--") {
            // A cluster of short options: `-iS 'cmd'`, `-Scmd`, `-u NAME`.
            if let Some(p) = w.find(['S', 'u', 'C', 'P', 'L', 'U']) {
                let value = &w[p + 1..];
                if w.as_bytes()[p] != b'S' {
                    if value.is_empty() {
                        j += 1;
                    }
                } else if value.is_empty() {
                    (string, rest) = (get(j + 1), j + 2);
                } else {
                    string = Some(value);
                }
            }
        } else if !w.starts_with('-') && !is_assignment(w) {
            return None;
        }
        if let Some(s) = string {
            let args = slice(seg, rest, seg.len()).iter().map(|w| quote(w));
            return Some(
                std::iter::once(s.to_string())
                    .chain(args)
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        j += 1;
    }
    None
}

fn xargs_command_start(seg: &[Word], from: usize) -> usize {
    let mut j = from;
    while let Some(w) = seg.get(j).filter(|w| w.starts_with('-')) {
        j += 1;
        if &**w == "--" {
            break;
        }
        if matches!(
            &**w,
            "-a" | "-d"
                | "-E"
                | "-I"
                | "-J"
                | "-L"
                | "-n"
                | "-P"
                | "-R"
                | "-S"
                | "-s"
                | "--arg-file"
                | "--delimiter"
                | "--max-args"
                | "--max-chars"
                | "--max-procs"
                | "--process-slot-var"
        ) {
            j += 1;
        }
    }
    j
}

/// Where the commands of `-exec cmd … ;` (or `{} +`), `-execdir`, `-ok`, `-okdir` start and end.
fn find_commands(seg: &[Word], from: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut j = from;
    while let Some(w) = seg.get(j) {
        j += 1;
        if !matches!(&**w, "-exec" | "-execdir" | "-ok" | "-okdir") {
            continue;
        }
        let start = j;
        while seg
            .get(j)
            .is_some_and(|w| &**w != ";" && !(&**w == "+" && &*seg[j - 1] == "{}"))
        {
            j += 1;
        }
        spans.push((start, j));
        j += 1;
    }
    spans
}

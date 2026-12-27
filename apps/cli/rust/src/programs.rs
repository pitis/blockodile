//! From `apps/cli/src/evaluate.ts`: what a program does with its words. Which are a filter or a body
//! rather than a path, what curl reads and writes, where `cd` goes and what `ln` links.

use crate::glob::{expand_braces, has_glob};
use crate::js::{self, Result, Stop, re};
use crate::policy::{Word, is_run_time, unmarked};
use crate::shell::runs_program;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

// A single-dash word's option letters: positions a value may start at are checked one by one; a longer
// cluster asks.
const MAX_CLUSTER: usize = 16;
// Past this many starts of a value inside the word it asks: each is a check, and a 1 MB word would
// outlast the watchdog.
const MAX_VALUES: usize = 2048;
// Folders a command's words may be read from: its cwd and every `cd` target before them.
const MAX_BASES: usize = 32;
// A folder and a word to read from it by its text, counted per command, a deep folder for more (about
// 0.15 s of them at worst): one `ln` of 280 names was 157,000, each looked up on disk.
const MAX_LINK_READS: usize = 32768;

/// A value known only at run time.
pub fn has_run_time(s: &str) -> bool {
    s.contains(['$', '`'])
}

/// A flag names no file; a `-` word with a `/` may (`-/../.env`, with a folder named `-`).
fn is_flag(s: &str) -> bool {
    s.starts_with('-') && !s.contains('/')
}

/// `~`, `$HOME` or `${HOME}` at the start as `home`.
pub fn with_home(path: &str, home: &str) -> String {
    ["~", "$HOME", "${HOME}"]
        .iter()
        .find_map(|p| {
            path.strip_prefix(p)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .map_or_else(|| path.into(), |rest| format!("{home}{rest}"))
}

/// `~` at the start, with `~+` (the cwd) and `~name` (that user's home, beside this one: `~dev` is
/// `/Users/dev`), and `$HOME`/`${HOME}` and `$PWD`/`${PWD}` anywhere: the values the hook knows. `~-`
/// and `~1` are the shell's own state, as a `$VAR`: they name no file here.
/// shortcut: `~name` is read beside this home, not looked up, so a login whose home is elsewhere is
/// not seen; upgrade when one is reported.
pub fn expand_known(word: &str, home: &str, cwd: &str) -> String {
    let starts = |rest: &str| rest.is_empty() || rest.starts_with('/');
    let text = match word.strip_prefix('~') {
        Some(rest) if starts(rest) => format!("{home}{rest}"),
        Some(rest) if rest.strip_prefix('+').is_some_and(starts) => format!("{cwd}{}", &rest[1..]),
        Some(rest) if re!(r"^\w[\w.-]*(?:\/|$)").test(rest) => {
            format!("{}/{rest}", js::dirname(home))
        }
        _ => word.into(),
    };
    variable(&variable(&text, "HOME", home), "PWD", cwd)
}

/// `$name` (up to a word's end) and `${name}` replaced.
fn variable(text: &str, name: &str, value: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let braced = rest
            .strip_prefix('{')
            .and_then(|r| r.strip_prefix(name)?.strip_prefix('}'));
        let ends = |r: &&str| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        match braced.or_else(|| rest.strip_prefix(name).filter(ends)) {
            Some(after) => {
                out.push_str(value);
                rest = after;
            }
            None => out.push('$'),
        }
    }
    out + rest
}

/// A run-time word's last path part when it can be read from the text: cut at the last `/` outside
/// every `${…}`. None for a word with `$(…)` or a backtick, or an unclosed `${`. The parser has already
/// removed quotes, so a quoted `}` inside `${…}` ends it early; the tail is then only an extra literal
/// check, since a run-time path is the spec's accepted gap either way.
fn literal_tail(word: &str) -> Option<&str> {
    if word.contains("$(") || word.contains('`') {
        return None;
    }
    let bytes = word.as_bytes();
    let (mut open, mut cut, mut i) = (0_usize, 0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'$' if bytes.get(i + 1) == Some(&b'{') => {
                open += 1;
                i += 1;
            }
            b'}' if open > 0 => open -= 1,
            b'/' if open == 0 => cut = i + 1,
            _ => {}
        }
        i += 1;
    }
    (open == 0).then(|| &word[cut..])
}

/// The paths a command word may name.
pub struct Paths {
    pub full: Vec<String>,
    /// None: too many to check.
    pub suffixes: Option<Vec<String>>,
}

/// The paths a command word may name, to match against protected files. A flag names none; an option
/// value is checked too: `--file=.env`, `if=.env`, curl's `@.env` and `<.env`, and in a single-dash
/// word the rest after each option letter (`-sd@.env`, `-#T.env`, `-xzf.env.tgz`; junk suffixes match
/// nothing) and after each `,` `=` `:` `!` `-` (`-Wl,@.env`, `-i!.env`), as `suffixes`. `~` at the
/// start, and `$HOME` and `$PWD` anywhere, are expanded. For a word with another run-time part only
/// its literal last part can be judged (`$DIR/.env` is still `.env`).
/// shortcut: a run-time last part (`"$FILE"`) or a word with `$(…)` is not checked (native deny rules
/// are the backstop; Cursor has none); upgrade when Cursor needs it.
pub fn word_paths(word: &str, home: &str, cwd: &str) -> Paths {
    let clean = |w: &str| -> Option<String> {
        let known = expand_known(w.strip_prefix(['@', '<']).unwrap_or(w), home, cwd);
        let path = if has_run_time(&known) {
            literal_tail(&known)?.to_string()
        } else {
            known
        };
        (!path.is_empty() && !is_flag(&path) && !has_run_time(&path)).then_some(path)
    };
    let value = word.split_once('=').map_or(word, |(_, value)| value);
    let full = js::unique([word, value])
        .iter()
        .filter_map(|w| clean(w))
        .collect();
    // Bundled short options, any of which may take the rest as its value (`-4d@.env`). Its option
    // letters: up to the first that is no letter, digit, `#` or `:` (`-fno-…` is `fno`).
    let Some(options) = word
        .strip_prefix('-')
        .filter(|o| !o.is_empty() && !o.starts_with('-'))
    else {
        return Paths {
            full,
            suffixes: Some(vec![]),
        };
    };
    let letters = options
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || b"#:".contains(b))
        .count();
    // A value inside the word may also start after one of these (`-Wl,@.env`, `-i!.env`, `-Fa=<.env`).
    let starts: Vec<usize> = word
        .match_indices([',', '=', ':', '!', '-'])
        .map(|(at, _)| at + 1)
        .take(MAX_VALUES + 1)
        .collect();
    if letters > MAX_CLUSTER || starts.len() > MAX_VALUES {
        return Paths {
            full,
            suffixes: None,
        };
    }
    let after_letter = (0..letters.min(word.len() - 2)).map(|i| i + 2);
    let mut seen = HashSet::new();
    let suffixes = after_letter
        .chain(starts)
        .filter(|at| seen.insert(*at))
        .filter_map(|at| clean(&word[at..]))
        .collect();
    Paths {
        full,
        suffixes: Some(suffixes),
    }
}

/// The programs that expand no glob in what they're given (a filter, a regex, a body), run nothing
/// from it, and open no file it names but as written. Not awk or sed, which hand words to sh
/// (`system`, sed's `e`), nor find, whose `-regex` picks files.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Body {
    Jq,
    Grep,
    Rg,
    Curl,
    Gh,
}

impl Body {
    fn of(program: &str) -> Option<Self> {
        Some(match program {
            "jq" => Self::Jq,
            "grep" | "egrep" | "fgrep" => Self::Grep,
            "rg" => Self::Rg,
            "curl" => Self::Curl,
            "gh" => Self::Gh,
            _ => return None,
        })
    }

    /// Its words outside an option are such a text.
    const fn free(self) -> bool {
        matches!(self, Self::Jq | Self::Grep | Self::Rg)
    }

    /// An option whose value is one, when the option is not itself another's value (`curl -o -d
    /// <url>`).
    fn takes(self, option: &str) -> bool {
        match self {
            Self::Jq => false,
            Self::Grep | Self::Rg => matches!(option, "-e" | "--regexp"),
            Self::Curl => matches!(
                option,
                "-d" | "--data"
                    | "--data-raw"
                    | "--data-binary"
                    | "--data-ascii"
                    | "--data-urlencode"
                    | "--json"
            ),
            Self::Gh => matches!(option, "-q" | "--jq"),
        }
    }

    /// An option holding one (`--data=…`).
    fn holds(self, word: &str) -> bool {
        word.starts_with("--")
            && word
                .split_once('=')
                .is_some_and(|(option, _)| self.takes(option))
    }

    /// An option of its that takes no value.
    fn is_flag(self, word: &str) -> bool {
        self == Self::Curl
            && (short_flags(word, "sSLfkvqiIN#")
                || matches!(
                    word,
                    "--silent"
                        | "--show-error"
                        | "--fail"
                        | "--fail-with-body"
                        | "--location"
                        | "--compressed"
                        | "--insecure"
                        | "--verbose"
                        | "--include"
                        | "--no-progress-meter"
                ))
    }
}

/// `-abc` with at least one flag, all of them in `flags`.
fn short_flags(word: &str, flags: &str) -> bool {
    word.strip_prefix('-')
        .is_some_and(|w| !w.is_empty() && w.chars().all(|c| flags.contains(c)))
}

/// The programs a command may hold beside `Body`'s for any word of it to be a body: none can change
/// what a name runs. That takes a function, an alias, `eval`, a sourced or startup file (`BASH_ENV`,
/// `ZDOTDIR`), PATH (`read PATH`, `printf -v PATH`), zsh's tables or `autoload`: a builtin, an
/// assignment or a shell, so any other program, an assignment, a program named by a path or known only
/// at run time, or a `()` anywhere (`name() {…}` leaves no word of its own) and nothing is.
fn is_plain(program: &str) -> bool {
    matches!(
        program,
        "cat" | "head" | "tail" | "sort" | "uniq" | "wc" | "cut" | "tr" | "echo"
    )
}

/// gh's own commands: an alias or an extension may run a shell, but neither can take these names.
fn is_gh_command(word: &str) -> bool {
    matches!(
        word,
        "api"
            | "pr"
            | "issue"
            | "run"
            | "repo"
            | "release"
            | "search"
            | "workflow"
            | "label"
            | "project"
            | "gist"
            | "cache"
            | "org"
            | "status"
    )
}

/// The only options a curl may have beside its `Body` ones for the command to have bodies: any other
/// may read stdin or a file into its options (`jq … | curl -K -`, `--variable x@-` with
/// `--expand-upload-file`), where curl expands braces.
fn is_curl_plain(word: &str) -> bool {
    matches!(
        word,
        "-H" | "-X" | "-o" | "--header" | "--request" | "--output"
    )
}

/// An option word: `-x`, `--x`, `--x=y` (a lone `-` is stdin).
fn is_option(word: &str) -> bool {
    word.len() > 1 && word.starts_with('-')
}

/// `--x=y`: an option holding its value, so the next word is not it.
fn holds_value(word: &str) -> bool {
    word.strip_prefix("--")
        .and_then(|w| w.find('='))
        .is_some_and(|at| at > 0)
}

/// curl's attached upload (`-T<file>`) or output (`-o<file>`): the flags before it, which it is, and
/// its value. Only flags that take no argument can precede it.
pub fn curl_transfer(word: &str) -> Option<(&str, char, &str)> {
    let rest = word.strip_prefix('-')?;
    let after = rest.trim_start_matches(|c| "012346aBfgGiIjJkLlMnNOpqRsSvV#".contains(c));
    let which = after.chars().next().filter(|c| matches!(c, 'T' | 'o'))?;
    Some((&rest[..rest.len() - after.len()], which, &after[1..]))
}

/// What a command's curls read and write, by word.
#[derive(Default)]
pub struct Curl {
    pub words: HashSet<Rc<str>>,
    pub outputs: HashSet<Word>,
    pub urls: HashSet<Rc<str>>,
    pub uploads: HashSet<Rc<str>>,
    /// Inputs curl reads without globbing (`-g`).
    pub globoff: Vec<Word>,
}

impl Curl {
    /// Exempts only a direct curl with unambiguous options from globbing. In particular, "-o -g" names
    /// an output file, and --next, config files or a runtime option can change the reading.
    pub fn read(&mut self, args: &[Word]) {
        self.words.extend(args.iter().map(|w| unmarked(w).into()));
        let mut inputs: Vec<&Word> = Vec::new();
        let mut off = false;
        let mut i = args
            .iter()
            .position(|w| js::basename(unmarked(w)) == "curl")
            .map_or(0, |start| start + 1);
        while let Some(w) = args.get(i) {
            let known = !is_run_time(w);
            let body = Body::Curl;
            if let Some((flags, which, attached)) = curl_transfer(w).filter(|_| known) {
                off |= flags.contains('g');
                let value = if attached.is_empty() {
                    i += 1;
                    args.get(i)
                } else {
                    Some(w)
                };
                if let Some(value) = value.filter(|v| !v.is_empty() && which == 'T') {
                    inputs.push(value);
                    self.uploads.insert(unmarked(value).into());
                } else if !attached.is_empty() {
                    self.outputs.insert(Rc::clone(w));
                }
            } else if &**w == "--globoff" {
                off = true;
            } else if short_flags(w, "gsSLfkvqiIN#") {
                off |= w.contains('g');
            } else if is_curl_plain(w) || body.takes(w) {
                i += 1;
            } else if matches!(&**w, "--upload-file" | "--url") {
                i += 1;
                if let Some(value) = args.get(i).filter(|v| !v.is_empty()) {
                    inputs.push(value);
                    let set = if &**w == "--url" {
                        &mut self.urls
                    } else {
                        &mut self.uploads
                    };
                    set.insert(unmarked(value).into());
                }
            } else if known
                && (!is_option(w) || w.starts_with("--upload-file=") || w.starts_with("--url="))
            {
                inputs.push(w);
                let upload = w.starts_with("--upload-file=");
                (if upload {
                    &mut self.uploads
                } else {
                    &mut self.urls
                })
                .insert(Rc::clone(w));
            } else if !known
                || !(body.is_flag(w)
                    || body.holds(w)
                    || ["--header=", "--request=", "--output="]
                        .iter()
                        .any(|o| w.starts_with(o)))
            {
                // A word the shell expands can supply options or extra arguments from here on, and an
                // option we don't know has an arity we don't: any remaining argument might be a URL.
                self.urls
                    .extend(args[i..].iter().map(|w| unmarked(w).into()));
                return;
            }
            i += 1;
        }
        if off
            && args.first().is_some_and(|w| &**w == "curl")
            && !args.iter().any(|w| is_run_time(w))
        {
            self.globoff.extend(inputs.into_iter().cloned());
        }
    }
}

/// The quoted words no reader takes as a pattern: each one's only place in the command is a text a
/// program in `Body` reads as no glob (`jq '<filter>'`, `curl -d '<body>'`, `grep '<regex>'`). A word
/// anywhere else too stays a pattern, and a command with anything but `Body` and `is_plain` programs
/// has none (`xargs jq …`, `bash -c "jq …"`, `PATH=. jq …`). Over-matching is the safe side.
pub fn body_words(segments: &[Vec<Word>], command: &str) -> HashSet<Word> {
    let mut bodies = HashSet::new();
    let mut patterns = HashSet::new();
    let curl_plain = |w: &str| {
        let c = Body::Curl;
        !is_option(w) || c.takes(w) || c.holds(w) || c.is_flag(w) || is_curl_plain(w)
    };
    // A plain program with no option at all: `sort --compress-program=sh` runs what it sorts.
    let plain = |seg: &Vec<Word>| {
        let Some((program, args)) = seg.split_first() else {
            return false;
        };
        match Body::of(program) {
            Some(Body::Curl) => seg.iter().all(|w| curl_plain(unmarked(w))),
            Some(_) => true,
            None => is_plain(program) && !args.iter().any(|w| is_option(unmarked(w))),
        }
    };
    if re!(r"\(\s*\)").test(command) || !segments.iter().all(plain) {
        return bodies;
    }
    for seg in segments {
        let words: Vec<&str> = seg.iter().map(|w| unmarked(w)).collect();
        // jq's `--arg` and the like make every word data it may print, as into `xargs sh -c`.
        let prints = |w: &&str| {
            ["--arg", "--jsonargs", "--slurpfile", "--rawfile"]
                .iter()
                .any(|o| w.starts_with(o))
        };
        let program = Body::of(&seg[0]).filter(|p| match p {
            Body::Gh => seg.get(1).is_some_and(|w| is_gh_command(w)),
            Body::Jq => !words.iter().any(prints),
            _ => true,
        });
        let is_body = |p: Body, i: usize| {
            if p.holds(words[i]) {
                return true;
            }
            if is_option(words[i]) {
                return false;
            }
            let before = if i > 1 { words[i - 1] } else { "" };
            let no_value = |w: &str| !is_option(w) || holds_value(w) || p.is_flag(w);
            if p.takes(before) && (i == 2 || no_value(words[i - 2])) {
                return true;
            }
            if !is_option(before) || holds_value(before) {
                return p.free();
            }
            // Any other long option, and the word after it, are no such text (grep reads `--incl` as
            // `--include`), nor is the glob of `rg -g`.
            let glob = p == Body::Rg
                && before[1..]
                    .split('-')
                    .next()
                    .is_some_and(|o| o.contains('g'));
            !before.starts_with("--") && p.free() && !glob
        };
        for (i, raw) in seg.iter().enumerate() {
            let body = i > 0 && program.is_some_and(|p| is_body(p, i));
            (if body { &mut bodies } else { &mut patterns }).insert(Rc::clone(raw));
        }
    }
    bodies.retain(|w| !patterns.contains(w));
    bodies
}

/// The folders a command's words may be read from: `cwd`, then every literal `cd` or `pushd` target
/// and a program's own (`env -C`, `tar -C`, `--chdir`, `--directory`; the next word, or joined as
/// `-C/x` and `--chdir=x`), a relative one from every folder before it; a `cd` with no target is home,
/// read with each of `homes`. A target known only at run time leaves the name checks. Over-matching is
/// the safe side. None past the cap.
pub fn cd_bases(segments: &[Vec<Word>], homes: &[String], cwd: &str) -> Option<Vec<String>> {
    let mut bases = vec![cwd.to_string()];
    for seg in segments {
        for (k, word) in seg.iter().enumerate() {
            let cd = matches!(js::basename(word), "cd" | "pushd");
            // Another program's `-C` may name no folder (`grep -C 3`): it is one more to read from.
            let word = unmarked(word);
            let own = word.strip_prefix("-C").or_else(|| {
                let rest = word
                    .strip_prefix("--chdir")
                    .or_else(|| word.strip_prefix("--directory"))?;
                if rest.is_empty() {
                    Some(rest)
                } else {
                    rest.strip_prefix('=')
                }
            });
            if !cd && own.is_none() {
                continue;
            }
            let mut args = own
                .filter(|o| !o.is_empty())
                .into_iter()
                .chain(seg[k + 1..].iter().map(|w| unmarked(w)))
                .peekable();
            while let Some(option) = args.next_if(|w| w.starts_with('-') && *w != "-") {
                if option == "--" {
                    break;
                }
            }
            let target = args.next();
            // Only a `cd` with no target is home (`git diff -C` is not).
            if !cd && target.is_none() {
                continue;
            }
            for home in homes {
                let target = target.map_or_else(|| home.clone(), |t| expand_known(t, home, cwd));
                if has_run_time(&target)
                    || has_glob(&target)
                    || target.contains('{')
                    || target.starts_with(['-', '+'])
                {
                    continue;
                }
                let from = if js::is_absolute(&target) {
                    1
                } else {
                    bases.len()
                };
                for i in 0..from {
                    let dir = if js::is_absolute(&target) {
                        target.clone()
                    } else {
                        format!("{}/{target}", bases[i])
                    };
                    if !bases.contains(&dir) {
                        bases.push(dir);
                        if bases.len() > MAX_BASES {
                            return None;
                        }
                    }
                }
            }
        }
    }
    Some(bases)
}

/// GNU's (as Homebrew names it) and zsh's builtin too; in any case, as this Mac's file system reads a
/// name.
fn is_ln(program: &str) -> bool {
    ["ln", "gln", "zf_ln"]
        .iter()
        .any(|ln| program.eq_ignore_ascii_case(ln))
}

/// Folders, in the order they were met, and the words to read from each.
#[derive(Default)]
pub struct Reads {
    pub folders: Vec<(String, Vec<Word>)>,
    at: HashMap<String, (usize, HashSet<Word>)>,
}

impl Reads {
    fn add(&mut self, folder: &str, words: &[Word]) {
        let next = self.folders.len();
        let (at, seen) = self
            .at
            .entry(folder.into())
            .or_insert_with(|| (next, HashSet::new()));
        if *at == next {
            self.folders.push((folder.into(), vec![]));
        }
        for word in words {
            if seen.insert(Rc::clone(word)) {
                self.folders[*at].1.push(Rc::clone(word));
            }
        }
    }
}

/// Every folder a symbolic `ln`'s link may go in, with the words that may be its targets, to read from
/// there by their text. The system reads a link's relative target from the link's folder, not the cwd:
/// `ln -s ../../../.ssh/config node_modules/a/c` would plant a way to the key. A name gives itself
/// (`ln -s T DIR`) and its own folder, from every base, for the names before it: a target comes before
/// its link, unless a `-t DIR` may be there (GNU's, also `-tDIR` and `--target-directory=DIR`) or a
/// name is said twice, when it is for every name. An unquoted brace is expanded, as the shell does
/// before `ln` runs. A wildcard in a folder is read as a name: part for part, a target's `..` climb out
/// of it the same (not where it matches a link to a folder at another depth). A `$VAR` gives no folder,
/// as a `cd` to one.
pub fn link_reads(segments: &[Vec<Word>], homes: &[String], bases: &[String]) -> Result<Reads> {
    let mut reads = Reads::default();
    let mut count = 0;
    for seg in segments {
        if !runs_program(seg, is_ln) {
            continue;
        }
        let ln = seg
            .iter()
            .position(|w| is_ln(js::basename(unmarked(w))))
            .unwrap_or(0);
        // The shell expands a brace before `ln` runs: `.ss{h,}` is `.ssh`, `-{s,f}` is `-s -f`. A
        // quoted one is a name (the parser leaves its word unmarked).
        let mut args: Vec<String> = Vec::new();
        for w in &seg[ln + 1..] {
            if is_run_time(w) {
                args.extend(expand_braces(unmarked(w))?);
            } else {
                args.push(w.to_string());
            }
        }
        // A flag may hide in a variable or a wildcard: then it may be there.
        let may = |flag: char| {
            args.iter()
                .any(|w| has_run_time(w) || has_glob(w) || (w.starts_with('-') && w.contains(flag)))
        };
        // A hard link's source is the cwd's to read.
        if !may('s') {
            continue;
        }
        // An option may carry a name, and a folder may be named like one (`-t/a`); a flag names none,
        // but `-` is a name, and so is every word after `--`.
        let end = args.iter().position(|w| w == "--").unwrap_or(args.len());
        let mut words: Vec<Word> = Vec::new();
        for (i, w) in args.iter().enumerate() {
            let named = w == "-" || (i > end && w.starts_with('-'));
            let word: Word = if named {
                format!("./{w}").into()
            } else {
                w.as_str().into()
            };
            let option = re!(r"^(?:--[\w-]+=|-\w*?t(?=.))")
                .exec(&word)
                .map(|m| m.range().end);
            let carried = option.map(|at| Word::from(&word[at..]));
            words.push(word);
            words.extend(carried);
        }
        let mut names = js::unique(words.iter().cloned());
        // A name said twice is kept at its first place, before a target that follows it there.
        let any_order = may('t') || names.len() < words.len();
        names.retain(|w| !w.is_empty() && !is_flag(w));
        for (at, name) in names.iter().enumerate() {
            // As written: quoted, `~/..` starts in a folder named `~`.
            let targets = if any_order { &names[..] } else { &names[..at] };
            for base in bases {
                for home in homes {
                    let known = expand_known(name, home, base);
                    if has_run_time(&known) {
                        continue;
                    }
                    let path = if js::is_absolute(&known) {
                        known
                    } else {
                        format!("{base}/{known}")
                    };
                    for from in [path.as_str(), js::dirname(&path)] {
                        // A deep folder costs more, to resolve and for each read: once for each 32
                        // folders.
                        let deep = from.split('/').count().div_ceil(32);
                        count += (targets.len() + deep) * deep;
                        if count > MAX_LINK_READS {
                            return Err(Stop::Limit);
                        }
                        reads.add(from, targets);
                    }
                }
            }
        }
    }
    Ok(reads)
}

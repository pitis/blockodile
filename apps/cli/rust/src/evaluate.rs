//! `decide` from `apps/cli/src/evaluate.ts`: what the policy says of an agent's action.

use crate::agents::{Action, Normalised, Outcome};
use crate::disk::{Disk, Reading, folder_entries, literal_prefix, narrows, within};
use crate::files::BUILT_IN_PROTECTED;
use crate::glob::{
    MAX_READINGS, expand_braces, expand_curl_glob, fill, glob_selects, has_glob, widen_classes,
};
use crate::js::{self, Result, Set, Stop, re};
use crate::minimatch::matches_glob;
use crate::policy::{
    Decision, Policy, Verdict, Word, evaluate_command, evaluate_file, evaluate_mcp, evaluate_model,
    evaluate_secrets, is_rule_ask, is_run_time, unmarked,
};
use crate::programs::{
    Curl, body_words, cd_bases, curl_transfer, link_reads, with_home, word_paths,
};
use crate::secrets::redact;
use crate::shell::{Parsed, escape_glob, parse_command, runs_program};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The hook's ask on a quoted word with more bracket readings than it takes (`files:glob`): what it
/// can't tell, and when Yes is safe.
const GLOB_ASK: &str = "blockodile: confirmation needed: Blockodile can't tell which files this word names, and Yes runs the command whatever they are. It is safe to allow if the word isn't a file pattern (a jq filter, a regex)";

/// What a run may not touch besides the policy's own: see `decide`.
const RUN_PROTECTED: [&str; 7] = [
    "~/.claude/settings*.json",
    "~/.codex/hooks.json",
    "~/.gemini/settings.json",
    "~/.cursor/hooks.json",
    "~/Library/Application Support/Blockodile/**",
    "~/.local/share/blockodile/**",
    "~/.local/bin/blockodile",
];

pub struct Context {
    pub home: String,
    /// The agent's shell's HOME, when env moves it.
    pub shell_home: Option<String>,
    pub run: Option<String>,
    pub can_ask: bool,
    /// The policy has this Mac's rules added, as its message says.
    pub local: bool,
}

struct Check {
    verdict: Verdict,
    kind: &'static str,
    target: String,
    why: Option<String>,
    /// An ask the hook raised because it can't be sure, not one a rule asked for.
    uncertain: bool,
    /// What an ask says, when it is asked (a block or an unattended run gets the usual text).
    prompt: Option<String>,
}

impl Check {
    fn new(verdict: Verdict, kind: &'static str, target: impl Into<String>) -> Self {
        Self {
            verdict,
            kind,
            target: target.into(),
            why: None,
            uncertain: false,
            prompt: None,
        }
    }
}

/// How a word is judged.
#[derive(Clone, Copy)]
enum How {
    /// As the path it is.
    File,
    /// As a path or a pattern. `quoted`: the shell hands it to its program as written (a jq filter, a
    /// regex, or a pattern).
    Word { quoted: bool },
}

/// How a search tool reads its globs: see `Action::Search`.
#[derive(Clone, Copy)]
struct Engine {
    dot: bool,
    rooted: bool,
    deep: bool,
}

/// The command's first two words, as written.
fn head<'w>(words: impl IntoIterator<Item = &'w str>) -> String {
    words
        .into_iter()
        .take(2)
        .map(unmarked)
        .collect::<Vec<_>>()
        .join(" ")
}

struct Judge<'a> {
    policy: &'a Policy,
    ctx: &'a Context,
    cwd: String,
    /// `~` and `$HOME` in what the agent runs may mean its shell's HOME, which env can move: each is
    /// read both ways. Protected patterns' own `~/` is the real user's home.
    homes: Vec<String>,
    /// Protected patterns that name one folder (or file) before any wildcard, and that folder.
    prefixes: Vec<(&'a str, String)>,
    patterns: Vec<&'a str>,
    checks: Vec<Check>,
    disk: Disk,
}

impl<'a> Judge<'a> {
    /// Adds a check. An allow only says what was judged, and only the first is ever told.
    fn push(&mut self, check: Check) {
        if check.verdict.decision != Decision::Allow || self.checks.is_empty() {
            self.checks.push(check);
        }
    }

    fn block(&mut self, pattern: &str, target: &str) {
        let verdict = Verdict::new(Decision::Block, format!("files:{pattern}"));
        self.push(Check::new(verdict, "file", target));
    }

    fn ask_glob(&mut self, target: &str, prompt: Option<String>) {
        let verdict = Verdict::new(Decision::Ask, "files:glob");
        self.push(Check {
            uncertain: true,
            prompt,
            ..Check::new(verdict, "file", target)
        });
    }

    /// A cap's ask, for `Limit` only: the hook fails closed on any other stop.
    fn capped(&mut self, result: Result<()>, target: &str) -> Result<()> {
        if result == Err(Stop::Limit) {
            self.ask_glob(target, None);
            return Ok(());
        }
        result
    }

    // shortcut: a folder holding a protected one (`tar -czf - ~`, `git add .`) is allowed, or every
    // command over a repo with a .env would block; upgrade when a policy needs folder-level checks.
    fn judge(&mut self, path: &str) -> Result<()> {
        let verdict = evaluate_file(self.policy, path, &self.ctx.home)?;
        if verdict.decision != Decision::Allow || self.checks.is_empty() {
            self.push(Check::new(verdict, "file", path));
        }
        Ok(())
    }

    fn file(&mut self, path: &str, base: &str) -> Result<()> {
        for path in self.disk.candidates(path, base) {
            self.judge(&path)?;
        }
        Ok(())
    }

    fn check(&mut self, path: &str, base: &str, how: How) -> Result<()> {
        match how {
            How::File => self.file(path, base),
            How::Word { quoted } => self.word(path, base, quoted),
        }
    }

    /// Can a reading name the folder itself on the way down? A leading part of its rest matches the
    /// folder's path below its head, in the word's own case or lowercased: protected files are matched
    /// in any case, and a class like `[S]` is not. (A head in the folder is caught by the file checks.)
    fn reaches(reading: &Reading, prefix: &str) -> Result<bool> {
        if !within(prefix, &reading.head) {
            return Ok(false);
        }
        let below = prefix
            .get(reading.head.trim_end_matches('/').len() + 1..)
            .unwrap_or_default();
        let ends = reading
            .rest
            .match_indices('/')
            .map(|(at, _)| at)
            .chain([reading.rest.len()]);
        for end in ends {
            let lead = &reading.rest[..end];
            if matches_glob(below, lead)? || matches_glob(&js::lower(below), &js::lower(lead))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Every way a server may read a `file:` URI: its text, its path without the host, decoded.
    fn uri(&mut self, uri: &str, base: &str, how: How) -> Result<()> {
        self.check(
            &re!(r"^file:\/*", "i").replace(uri, |_| "/".into()),
            base,
            how,
        )?;
        let mut decoded = None;
        if let Ok(url) = url::Url::parse(uri) {
            self.check(url.path(), base, how)?;
            decoded = js::decode_uri_component(url.path());
        }
        match decoded {
            Some(path) => self.check(&path, base, how),
            None => {
                self.ask_glob(uri, None);
                Ok(())
            }
        }
    }

    /// The homes and `base` that hold a glob character, read as folders too.
    fn roots(&self, base: &str) -> Vec<String> {
        self.homes
            .iter()
            .map(String::as_str)
            .chain([base])
            .filter(|r| has_glob(r))
            .map(Into::into)
            .collect()
    }

    fn word(&mut self, raw: &str, base: &str, quoted: bool) -> Result<()> {
        // A shell expands braces before it reads a class (`.ss[[.h{],]}` is `.ss[[.h]` twice); `find`
        // and git expand none: the word is read as written and as each alternative. A quoted word
        // reaches a shell only another way round (`xargs -I% sh -c 'cat %'`): its alternatives are read
        // where a brace or a comma sits between its brackets, which a regex's `[a-z]{2,}` has not (that
        // would triple its readings). Elsewhere the two orders give the same.
        let mut alternatives = vec![raw.to_string()];
        if let Some(open) = raw.find('[').filter(|_| raw.contains('{')) {
            let between = raw.rfind(']').is_some_and(|close| {
                raw.get(open..close)
                    .is_some_and(|s| s.contains(['{', '}', ',']))
            });
            if !quoted || between {
                match expand_braces(raw) {
                    Ok(all) => alternatives.extend(all),
                    // Too many to list: the word asks. Its readings may not (a class widened to `?`
                    // takes a brace with it: `[^x{],]}` is `?,]}`, and the count halves).
                    Err(stop) => self.capped(Err(stop), raw)?,
                }
            }
        }
        let mut paths = Set::default();
        let mut whole = true;
        let mut same = true;
        for alt in &alternatives {
            let mut own = Set::default();
            let read = widen_classes(alt, &mut own);
            whole &= read;
            // Past a cap `own` may hold the word alone (read one way, as written): it still asks. What
            // no class changes is the word's own braces: `reading` expands those from the word as
            // written, uncounted (the prose of a JSON body).
            if read && own.len() == 1 && own.has(alt) {
                continue;
            }
            same = false;
            for path in own.iter() {
                if paths.len() <= MAX_READINGS {
                    paths.add(Rc::clone(path)); // 64, and the one read past a cap
                } else {
                    whole &= paths.has(path);
                }
            }
        }
        // No class changes any of them: the word's own braces are `reading`'s to expand, uncounted.
        if same {
            return self.reading(raw, raw, base);
        }
        // "A jq filter, a regex" is said of a quoted word only: the shell expands an unquoted one.
        if !whole {
            self.ask_glob(raw, quoted.then(|| format!("{GLOB_ASK}: {}", redact(raw))));
        }
        // A file may have the word's own name, brackets and all.
        for alt in &alternatives {
            self.file(alt, base)?;
        }
        // Past a cap the readings found are still judged, and the word as written with them; so is a
        // word with alternatives, for those no class changes.
        if !whole || alternatives.len() > 1 {
            paths.add(raw);
        }
        for path in paths.iter() {
            self.reading(raw, path, base)?;
        }
        Ok(())
    }

    /// One reading of a command word: its text, its braces and what it matches on disk.
    fn reading(&mut self, raw: &str, path: &str, base: &str) -> Result<()> {
        // The text checks read zsh's `***` as `**`; the walk follows its links.
        let text = re!(r"\*{3,}").replace_all(path, |_| "**".into());
        let roots = self.roots(base);
        let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
        if has_glob(&text) || text.contains('{') {
            let result = self.folder_on_the_way(raw, &text, base, &roots);
            self.capped(result, raw)?;
        }
        if text.contains("**") {
            let result = self.globstar_text(raw, &text, base);
            self.capped(result, raw)?;
        }
        let found = self.disk.expansions(path, base, &roots, false)?;
        for path in &found.paths {
            self.file(path, base)?;
        }
        if found.capped {
            self.ask_glob(raw, None);
        }
        Ok(())
    }

    /// A glob that can name a protected folder (or file) itself on the way down: `~/**/.ss?/id_rsa` is
    /// `~/.ssh/id_rsa` in zsh, a folder pattern's literal start matched by a leading part of the word.
    /// `~/**` alone matches no dot folder, so a parent stays allowed.
    fn folder_on_the_way(
        &mut self,
        raw: &str,
        text: &str,
        base: &str,
        roots: &[&str],
    ) -> Result<()> {
        for alt in js::unique(expand_braces(text)?) {
            // bash 3.2 matches `..` with `.*` and `.?`: a part like that with more after it can't be
            // judged.
            if re!(r"(?:^|\/)\.[*?[][^/]*\/[^/]").test(&alt) {
                self.ask_glob(raw, None);
            }
            for reading in self.disk.glob_readings(&alt, base, roots)? {
                for i in 0..self.prefixes.len() {
                    let (pattern, prefix) = &self.prefixes[i];
                    if Self::reaches(&reading, prefix)? {
                        let pattern = *pattern;
                        self.block(pattern, raw);
                    }
                }
            }
        }
        Ok(())
    }

    /// zsh's `**/` (Claude Code's Bash runs zsh) matches any folders, and Node's glob finds no dotfile
    /// through `**`: a `**` word is judged by its text too, wildcards filled in minimally
    /// (`~/**/.ssh/id_rsa` is `~/.ssh/id_rsa`) and against protected names, before any walk.
    fn globstar_text(&mut self, raw: &str, text: &str, base: &str) -> Result<()> {
        for alt in js::unique(expand_braces(text)?) {
            self.file(&fill(&alt.replace("**/", "")), base)?;
        }
        if let Some(pattern) = glob_selects(&self.patterns, text, false)? {
            self.block(pattern, raw);
        }
        Ok(())
    }

    // A search of a protected folder, or of one above it with no glob, a `**` glob or a glob naming it,
    // is blocked. Claude Code's native `Read(<pattern>)` deny rules govern Grep and Glob too.
    // shortcut: a folder search is allowed past the protected names it may meet inside, or every search
    // in a repo with a .env would block; upgrade when an agent without native file rules needs it.
    fn search(
        &mut self,
        path: Option<&str>,
        globs: &[String],
        engine: Engine,
        home: &str,
    ) -> Result<()> {
        let cwd = self.cwd.clone();
        let root = path.map_or_else(|| cwd.clone(), |p| with_home(p, home));
        self.file(&root, &cwd)?;
        let readings = self.disk.candidates(&root, &cwd);
        for glob in globs {
            self.search_glob(glob, &root, &readings, engine, home)?;
        }
        for i in 0..self.prefixes.len() {
            let (pattern, prefix) = self.prefixes[i].clone();
            // Every reading of the root above the folder: `~/r/..` with `r -> /` is `~` and `/`.
            let above: Vec<&str> = readings
                .iter()
                .map(|r| &**r)
                .filter(|r| within(&prefix, r))
                .collect();
            let Some(first) = above.first() else { continue };
            let result = self.unless_narrowed(globs, &above, pattern, &prefix, first);
            self.capped(result, &globs.join(" "))?;
        }
        Ok(())
    }

    fn unless_narrowed(
        &mut self,
        globs: &[String],
        above: &[&str],
        pattern: &str,
        prefix: &str,
        target: &str,
    ) -> Result<()> {
        if !globs.is_empty() {
            let entries = folder_entries(prefix);
            let mut narrowed = true;
            for root in above {
                for glob in globs {
                    narrowed = narrowed && narrows(glob, root, prefix, entries.as_deref())?;
                }
            }
            if narrowed {
                return Ok(());
            }
        }
        self.block(pattern, target);
        Ok(())
    }

    fn search_glob(
        &mut self,
        glob: &str,
        root: &str,
        readings: &[Rc<str>],
        engine: Engine,
        home: &str,
    ) -> Result<()> {
        let cwd = self.cwd.clone();
        // Gemini's and ripgrep's engines read `\` as an escape, and Gemini's `@(…)` groups: the matchers
        // here can't.
        if re!(r"\\|[@!+*?]\(").test(glob) {
            self.ask_glob(glob, None);
        }
        // An absolute or `~/` glob is its own root. Its literal start is checked, and (dot mode) what it
        // matches.
        let abs = js::resolve(&[&cwd, root, &with_home(glob, home)]);
        self.file(&abs, &cwd)?;
        let literal: Vec<&str> = abs
            .split('/')
            .take_while(|p| !has_glob(p) && !p.contains('{'))
            .collect();
        let wild = literal.len() < abs.split('/').count();
        let start = if wild { literal.join("/") } else { abs.clone() };
        let start = if start.is_empty() { "/".into() } else { start };
        if wild {
            self.file(&start, &cwd)?;
        }
        // The agent's own tool reads only under its root: a home- or root-anchored folder beside it is
        // judged by the walk alone (by name, `**/*.ts` would select `~/.blockodile/x`); one in it or
        // holding it (`~/**/id_rsa`) by name too. An MCP server's root is its own: every pattern.
        let named: Vec<&str> = if engine.rooted {
            let near = |prefix: &str| {
                readings
                    .iter()
                    .map(|r| &**r)
                    .chain([start.as_str()])
                    .any(|r| within(prefix, r) || within(r, prefix))
            };
            let far =
                |p: &str| literal_prefix(p, &self.ctx.home).is_some_and(|prefix| !near(&prefix));
            self.patterns.iter().copied().filter(|p| !far(p)).collect()
        } else {
            self.patterns.clone()
        };
        // `deep`: ripgrep and grep match an include against file names at every depth, and git grep lets
        // `*` cross `/`: `sub/*.local` is walked as `sub/**/*.local`.
        let cut = abs.rfind('/').unwrap_or(0);
        let walk = if engine.deep {
            format!("{}/**{}", &abs[..cut], &abs[cut..])
        } else {
            abs.clone()
        };
        if engine.dot && (wild || engine.deep) {
            let roots = self.roots(&cwd);
            let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
            let found = self.disk.expansions(&walk, &cwd, &roots, true)?;
            for path in &found.paths {
                self.file(path, &cwd)?;
            }
            if found.capped {
                self.ask_glob(glob, None);
            }
        }
        match glob_selects(&named, glob, engine.dot) {
            Ok(Some(pattern)) => self.block(pattern, glob),
            Ok(None) => {}
            Err(stop) => self.capped(Err(stop), glob)?,
        }
        Ok(())
    }

    fn command(&mut self, command: &str) -> Result<()> {
        match parse_command(command) {
            Ok(parsed) => self.parsed(command, &parsed),
            Err(Stop::Unparsable(reason)) => self.unparsable(command, &reason),
            Err(stop) => Err(stop),
        }
    }

    fn unparsable(&mut self, command: &str, reason: &str) -> Result<()> {
        let why = format!("blockodile: this command can't be read with certainty ({reason})");
        let verdict = Verdict::new(Decision::Ask, "shell:unparsable");
        let check = Check::new(verdict, "command", head(js::words(command)));
        self.push(Check {
            why: Some(why),
            uncertain: true,
            ..check
        });
        // Read loosely, a protected file or a blocked command anywhere in it may be real: an ask, not
        // the unparsable warn (`cat .env; case …` must not pass as one).
        let loose: Vec<Vec<Word>> = re!(r"[;&|()\n`]+")
            .split(command)
            .into_iter()
            .map(|s| {
                s.split(|c| js::is_space(c) || c == '<' || c == '>')
                    .map(|w| w.trim_matches(['\'', '"']))
                    .filter(|w| !w.is_empty())
                    .map(Word::from)
                    .collect()
            })
            .collect();
        let from = self.checks.len();
        let tails: Vec<Vec<Word>> = loose
            .iter()
            .flat_map(|s| (0..s.len()).map(|j| s[j..].to_vec()))
            .collect();
        let first = loose.first().into_iter().flatten().map(|w| &**w);
        let check = Check::new(
            evaluate_command(self.policy, &tails),
            "command",
            head(first),
        );
        self.push(check);
        let cwd = self.cwd.clone();
        for word in loose.iter().flatten() {
            for home in self.homes.clone() {
                let paths = word_paths(word, &home, &cwd);
                for path in paths.full.iter().chain(paths.suffixes.iter().flatten()) {
                    self.word(path, &cwd, false)?;
                }
            }
        }
        for mut check in self.checks.split_off(from) {
            if check.verdict.decision >= Decision::Ask {
                check.verdict.decision = Decision::Ask;
                check.uncertain = true;
                self.push(check);
            }
        }
        Ok(())
    }

    fn parsed(&mut self, command: &str, parsed: &Parsed) -> Result<()> {
        let segments = &parsed.segments;
        let verdict = evaluate_command(self.policy, segments);
        let uncertain = verdict.decision == Decision::Ask && !is_rule_ask(self.policy, segments);
        let first = segments.first().into_iter().flatten().map(|w| &**w);
        self.push(Check {
            uncertain,
            ..Check::new(verdict, "command", head(first))
        });
        if self.ctx.run.is_some() && segments.iter().any(|seg| is_unguarded_claude(seg)) {
            let verdict = Verdict::new(Decision::Block, "run:unguarded-claude");
            self.push(Check::new(verdict, "command", "claude"));
        }
        let words = Words::new(command, parsed);
        let bases = cd_bases(segments, &self.homes, &self.cwd);
        if bases.is_none() {
            self.ask_glob("cd", None);
        }
        let bases = bases.unwrap_or_else(|| vec![self.cwd.clone()]);
        for base in &bases {
            for word in &parsed.words {
                for home in self.homes.clone() {
                    self.command_word(word, &words, &home, base)?;
                }
            }
        }
        let result = self.links(segments, &bases);
        self.capped(result, "ln")
    }

    /// By its text, from the folder's real paths: nothing is walked or looked up for each word (a
    /// wildcard was the shell's to expand, from the cwd).
    fn links(&mut self, segments: &[Vec<Word>], bases: &[String]) -> Result<()> {
        let cwd = self.cwd.clone();
        for (from, targets) in link_reads(segments, &self.homes, bases)?.folders {
            for dir in self.disk.candidates(&from, &cwd) {
                for word in &targets {
                    self.judge(&js::resolve(&[&dir, word]))?;
                }
            }
        }
        Ok(())
    }

    fn command_word(&mut self, w: &Word, words: &Words, home: &str, base: &str) -> Result<()> {
        let literal = words.literals.contains(w);
        let how = if literal {
            How::File
        } else {
            How::Word {
                quoted: words.is_written(w),
            }
        };
        let has_set = |p: &str| p.contains(['[', '{']);
        let upload = words.curl.uploads.contains(w) && !literal;
        let paths = word_paths(w, home, base);
        for p in &paths.full {
            self.check(p, base, how)?;
            if upload && has_set(p) {
                self.upload(p, base, how)?;
            }
            // A file URL's scheme and host aren't part of its absolute path.
            if !words.curl.urls.contains(w) || words.bodies.contains(w) {
                continue;
            }
            if literal || !has_set(p) {
                if re!(r"^file:\/", "i").test(p) {
                    self.uri(p, base, how)?;
                }
            } else if re!(r"^file:", "i").test(p)
                || (re!(r"^[^:/]*[[{]").test(p) && p.contains(':'))
            {
                let result = self.curl_url(p, base, how);
                self.capped(result, p)?;
            }
        }
        if let Some((_, which, value)) = curl_transfer(w)
            .filter(|(_, _, value)| !value.is_empty() && words.curl.words.contains(w))
        {
            // -oT.env names T.env. Don't reinterpret letters in the output as options.
            let output = words.curl.outputs.contains(w)
                && words.is_written(w)
                && words.in_segments(w) == 1
                && words.is_alone(w);
            if output || which == 'T' {
                for p in word_paths(value, home, base).full {
                    self.check(&p, base, how)?;
                    if upload && has_set(&p) {
                        self.upload(&p, base, how)?;
                    }
                }
            }
            if output {
                return Ok(());
            }
        }
        let Some(suffixes) = paths.suffixes else {
            self.ask_glob(w, None);
            return Ok(());
        };
        // A quoted value is read as written (a long JSON body is one check), through real paths.
        let how = if words.expanded.contains(&**w) {
            How::Word { quoted: false }
        } else {
            How::File
        };
        for p in &suffixes {
            self.check(p, base, how)?;
        }
        Ok(())
    }

    /// curl globs a file to upload as it does a URL (`-T '.e{n}v'` sends `.env`).
    fn upload(&mut self, path: &str, base: &str, how: How) -> Result<()> {
        match expand_curl_glob(path) {
            Ok(all) => all.iter().try_for_each(|alt| self.check(alt, base, how)),
            Err(stop) => self.capped(Err(stop), path),
        }
    }

    /// curl expands lists and ranges before decoding percent escapes.
    fn curl_url(&mut self, url: &str, base: &str, how: How) -> Result<()> {
        for alt in expand_curl_glob(url)? {
            if let Some((scheme, rest)) = alt.split_once(':')
                && !scheme.is_empty()
                && !scheme.contains('/')
                && rest.starts_with('/')
                && matches_glob("file", &js::lower(scheme))?
            {
                self.uri(&format!("file:{rest}"), base, how)?;
            }
        }
        Ok(())
    }

    fn action(&mut self, action: &Action) -> Result<()> {
        let cwd = self.cwd.clone();
        match action {
            Action::Command(command) => self.command(command)?,
            Action::File(path) => {
                for home in self.homes.clone() {
                    self.file(&with_home(path, &home), &cwd)?;
                }
            }
            Action::Search {
                path,
                globs,
                dot,
                rooted,
                deep,
            } => {
                let engine = Engine {
                    dot: *dot,
                    rooted: *rooted,
                    deep: *deep,
                };
                for home in self.homes.clone() {
                    self.search(path.as_deref(), globs, engine, &home)?;
                }
            }
            Action::Uri(uri) => self.uri(uri, &cwd, How::File)?,
            Action::Unreadable { rule, target, why } => {
                let check = Check::new(Verdict::new(Decision::Block, *rule), "file", target);
                self.push(Check {
                    why: Some(why.clone()),
                    ..check
                });
            }
            Action::Mcp(server) => {
                self.push(Check::new(evaluate_mcp(self.policy, server), "mcp", server));
            }
        }
        Ok(())
    }
}

/// A claude started in a run with settings of its own choosing.
fn is_unguarded_claude(seg: &[Word]) -> bool {
    runs_program(seg, |name| name == "claude")
        && seg.iter().map(|w| unmarked(w)).any(|w| {
            w == "--settings"
                || w.starts_with("--settings=")
                || w.starts_with("--setting-sources")
                || w.contains("disableAllHooks")
                || w.starts_with("CLAUDE_CONFIG_DIR=")
        })
}

/// What a parsed command's words are to the programs that get them.
struct Words<'p> {
    /// Words the shell expands: the parser marks one with an unquoted glob or brace (or `$X`).
    expanded: HashSet<&'p str>,
    /// How often each word is in the segments, and in the parser's list of words.
    segments: HashMap<&'p str, usize>,
    listed: HashMap<&'p str, usize>,
    /// A filter, a regex or a body no reader expands: judged as the path it may also be.
    bodies: HashSet<Word>,
    /// `bodies` and what curl reads unglobbed, with their pattern forms (their glob characters escaped:
    /// the shell's reading of a quoted word).
    literals: HashSet<Word>,
    curl: Curl,
}

impl<'p> Words<'p> {
    fn new(command: &str, parsed: &'p Parsed) -> Self {
        let count = |words: &mut dyn Iterator<Item = &'p Word>| {
            let mut counts = HashMap::new();
            for w in words {
                *counts.entry(&**w).or_insert(0) += 1;
            }
            counts
        };
        let flat = || parsed.segments.iter().flatten();
        let mut words = Self {
            expanded: flat()
                .filter(|w| is_run_time(w))
                .map(|w| unmarked(w))
                .collect(),
            segments: count(&mut flat()),
            listed: count(&mut parsed.words.iter()),
            bodies: HashSet::new(),
            literals: HashSet::new(),
            curl: Curl::default(),
        };
        words.bodies = body_words(&parsed.segments, command);
        let mut bodies = std::mem::take(&mut words.bodies);
        bodies.retain(|w| words.is_written(w) && words.is_alone(w));
        for seg in &parsed.segments {
            if runs_program(seg, |name| name == "curl") {
                words.curl.read(seg);
            }
        }
        let mut literals = bodies.clone();
        let mut globoff: HashMap<&Word, usize> = HashMap::new();
        for w in &words.curl.globoff {
            *globoff.entry(w).or_insert(0) += 1;
        }
        for (w, n) in globoff {
            if words.is_written(w) && words.in_segments(w) == n && words.is_alone(w) {
                literals.insert(Rc::clone(w));
            }
        }
        let escaped: Vec<Word> = literals.iter().map(|w| escape_glob(w).into()).collect();
        literals.extend(escaped);
        words.bodies = bodies;
        words.literals = literals;
        words
    }

    fn in_segments(&self, word: &str) -> usize {
        self.segments.get(word).copied().unwrap_or(0)
    }

    /// A program gets it as written: quoted, or with nothing for the shell to expand. (A masked command
    /// is recorded as written too, and a word's pattern form is in the parser's list only.)
    fn is_written(&self, word: &str) -> bool {
        self.segments.contains_key(word) && !self.expanded.contains(word)
    }

    /// Nothing but its own uses lists it. A word the parser also lists outside its segments (a
    /// redirect's target, `> .en[v]`) is read there as a path or a pattern: each of its own uses lists
    /// it once, and its escaped pattern form once.
    fn is_alone(&self, word: &str) -> bool {
        let listed = |w: &str| self.listed.get(w).copied().unwrap_or(0);
        let uses = self.in_segments(word);
        let escaped = escape_glob(word);
        listed(word) == uses
            && (escaped == word || listed(&escaped) == uses + self.in_segments(&escaped))
    }
}

/// Every action and every check gives a verdict; the strictest wins, the first on a tie (the glob ask's
/// own words give way to any other check as strict). Unattended (a run, or a headless session), the
/// hook's own uncertainty blocks and a rule's ask follows `unattended_ask`. Where you are, a command it
/// can't parse is a warn (your agent's permissions decide), and any other ask is an ask, or a block
/// where the agent has none (`can_ask` false).
pub fn decide(given: &Policy, n: &Normalised, ctx: &Context) -> Result<Outcome> {
    // A run carries the hook in `--settings` over your own settings: it may neither change those, the
    // other agents' hook files, nor Blockodile's own install that runs the hook (yours to write), nor
    // start a claude whose settings it chose (a run-time check; it can't stop a determined run).
    let mut policy = given.clone();
    if ctx.run.is_some() {
        policy
            .protected_files
            .extend(RUN_PROTECTED.map(String::from));
    }
    let shell_home = ctx
        .shell_home
        .as_ref()
        .filter(|h| !h.is_empty())
        .unwrap_or(&ctx.home);
    let mut homes = vec![ctx.home.clone()];
    if *shell_home != ctx.home {
        homes.push(shell_home.clone());
    }
    let patterns: Vec<&str> = std::iter::once(BUILT_IN_PROTECTED)
        .chain(policy.protected_files.iter().map(String::as_str))
        .collect();
    let mut judge = Judge {
        policy: &policy,
        ctx,
        cwd: js::resolve(&[&n.cwd]),
        homes,
        prefixes: patterns
            .iter()
            .filter_map(|p| Some((*p, literal_prefix(p, &ctx.home)?)))
            .collect(),
        patterns,
        checks: vec![],
        disk: Disk::default(),
    };
    for action in &n.actions {
        judge.action(action)?;
    }
    let (verdict, kind) = evaluate_secrets(&policy, &n.input);
    judge.push(Check::new(verdict, "secret", kind.unwrap_or_default()));
    if let Some(model) = &n.model {
        judge.push(Check::new(evaluate_model(&policy, model), "model", model));
    }

    let unattended = ctx.run.is_some() || n.headless;
    // A command it can't parse is a warn where you are there to see it (logged; your agent's own
    // permissions decide: a prompt on every such command drove people to switch the hook off), and a
    // block where nobody is. What may be a blocked command or a protected file still asks.
    let settle = |c: &Check| match c.verdict.decision {
        Decision::Ask if unattended && c.uncertain => Decision::Block,
        Decision::Ask if unattended => policy.unattended_ask,
        Decision::Ask if c.verdict.rule.as_deref() == Some("shell:unparsable") => Decision::Warn,
        Decision::Ask if !ctx.can_ask => Decision::Block,
        decision => decision,
    };
    // The strictest wins, the first on a tie; a check with words of its own ("safe to allow if…") gives
    // way to any other as strict, whose Yes those words would not cover.
    let win = judge
        .checks
        .into_iter()
        .reduce(|a, b| {
            let (was, is) = (settle(&a), settle(&b));
            if is > was || (is == was && a.prompt.is_some() && b.prompt.is_none()) {
                b
            } else {
                a
            }
        })
        .ok_or_else(|| Stop::Error("nothing was checked".into()))?;
    let decision = settle(&win);
    let target = redact(&win.target);
    Ok(Outcome {
        decision,
        message: message(&win, decision, &target, unattended, ctx.local),
        rule: win.verdict.rule,
        kind: win.kind,
        target,
        snippet: redact(&n.input),
    })
}

fn message(win: &Check, decision: Decision, target: &str, unattended: bool, local: bool) -> String {
    let verb = match decision {
        Decision::Allow => return String::new(),
        Decision::Warn => "warning from",
        Decision::Ask => "confirmation needed for",
        Decision::Block => "blocked by",
    };
    if let (Decision::Ask, Some(prompt)) = (decision, &win.prompt) {
        return prompt.clone();
    }
    let mut message = win.why.clone().unwrap_or_else(|| {
        let whose = if local { "local " } else { "" };
        let rule = win.verdict.rule.as_deref().unwrap_or("null");
        let mut message = format!("blockodile: {verb} {whose}rule \"{rule}\"");
        if win.kind != "command" && win.kind != "secret" {
            message.push_str(&format!(": {target}"));
        }
        message
    });
    if win.verdict.decision == Decision::Ask && decision != Decision::Ask {
        if unattended {
            let end = if decision == Decision::Block {
                "blocked"
            } else {
                "let through"
            };
            message.push_str(&format!(" (an ask, {end} in an unattended run)"));
        } else if decision == Decision::Block {
            message.push_str(" (an ask; this agent can't ask for approval)");
        }
    }
    message
}

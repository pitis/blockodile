import {
  BUILT_IN_PROTECTED,
  evaluateCommandSegments,
  evaluateFile,
  evaluateMcp,
  evaluateModel,
  evaluateSecrets,
  isRuleAsk,
  isRunTimeWord,
  redact,
  type AuditKind,
  type Decision,
  type Policy,
  type Verdict,
} from '@blockodile/core';
import { lstatSync, readdirSync, realpathSync, statSync, type Dirent } from 'node:fs';
import { basename, dirname, isAbsolute, join, matchesGlob, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Normalised, Outcome } from './agents/types.js';
import { escapeGlob, parseCommand, runsProgram } from './shell.js';

/** `uncertain`: an ask the hook raised because it can't be sure, not one a rule asked for. */
/** `prompt`: what an ask says, when it is asked (a block or an unattended run gets the usual text). */
type Check = Verdict & {
  kind: AuditKind;
  target: string;
  why?: string;
  uncertain?: boolean;
  prompt?: string;
};

export const RANK: Record<Decision, number> = { allow: 0, warn: 1, ask: 2, block: 3 };
const VERB = { block: 'blocked by', ask: 'confirmation needed for', warn: 'warning from' } as const;
/** The hook's ask on a quoted word with more bracket readings than it takes (`files:glob`): what it can't tell, and when Yes is safe. */
const GLOB_ASK =
  "blockodile: confirmation needed: Blockodile can't tell which files this word names, and Yes runs the command whatever they are. It is safe to allow if the word isn't a file pattern (a jq filter, a regex)";
const RUN_TIME = /[$`]/;
const GLOB = /[*?[]/;
const MAX_WORDS = 1000;
// Brace alternatives per word: `{a,b}` ×9 is 512 words, and a glob matcher expands them again.
const MAX_BRACES = 256;
// Entries of a protected folder (at any depth) a slash-less Grep glob is tested against.
const MAX_FOLDER_ENTRIES = 200;
// Folders above a path that isn't there yet, tried for the nearest one that is (PATH_MAX allows ~512).
const MAX_MISSING_LEVELS = 512;
// A single-dash word: bundled short options, any of which may take the rest as its value (`-4d@.env`).
const SHORT_OPTIONS = /^-[^-]/;
// Its option letters: up to the first that is no letter, digit, `#` or `:` (`-fno-…` is `fno`).
const CLUSTER = /^-([A-Za-z0-9#:]*)/;
// Positions a value may start at are checked one by one; a longer cluster asks.
const MAX_CLUSTER = 16;
// A value inside the word may also start after one of these (`-Wl,@.env`, `-i!.env`, `-Fa=<.env`).
const VALUE_START = /[,=:!-]/g;
// Past this many such starts the word asks: each is a check, and a 1 MB word would outlast the watchdog.
const MAX_VALUES = 2048;
// Folders a command's words may be read from: its cwd and every `cd` target before them.
const MAX_BASES = 32;
const HOME_PREFIX = /^(?:~|\$HOME|\$\{HOME\})(?=\/|$)/;
// What a glob word may walk on its own: a cheap word (`.e*`) is never starved by a costly one before it.
const MAX_GLOB_VISITS = 10_000;
// Past its own, a word draws on what the decision has to spare (a repo is more than 10,000 entries).
const MAX_SPARE_VISITS = 50_000;
// Gemini's glob never enters these (its default excludes).
const SKIPPED_DIRS = new Set(['node_modules', '.git']);
// shortcut: with one part after it (`**/package.json`, `**/*.ts`), a shell word's `**` looks one level into these and no deeper (an install is 100,000s of entries: every such word hit the cap and asked), so a protected file deeper in one is caught only by the word's text, and a link planted there to a protected file (`node_modules/a/c -> ~/.ssh/config`, then `cat **/c`) is not seen (an `ln -s` that would plant it there is blocked, `linkReads`; a link moved there, a `cp -s`, a script's or an archive's is not); upgrade when a policy protects files inside an install, or a run must be held against an agent that plants links.
const INSTALLS = new Set(['node_modules', '.pnpm-store', '.git']);
/** A name against a glob part under Gemini's rules: dotfiles match `*` and `?`, case is ignored. */
const matchesDot = (name: string, part: string) => {
  const [n, g] = [name.toLowerCase(), part.toLowerCase()];
  return matchesGlob(n, g) || matchesGlob(n.replace(/^\./, 'x'), g);
};
// No path is longer (PATH_MAX is 1024 on macOS, 4096 on Linux); expanding a longer word is quadratic.
const MAX_EXPAND_LENGTH = 4096;

/** A cap the checks hit: what they found so far stands, and the rest is an ask. Any other throw is a bug. */
class Limit extends Error {}
const tooMany = () => new Limit('too many words');

/** A glob word read as a folder (a path, never a pattern) and the pattern to walk under it. */
type Reading = { head: string; rest: string };

/** `{a..e}`, `{1..9..2}`, `{01..10}`; `null` when `body` is no sequence (bash leaves it literal). */
function sequence(body: string): string[] | null {
  const m = /^(?:(-?\d+)\.\.(-?\d+)|([A-Za-z])\.\.([A-Za-z]))(?:\.\.(-?\d+))?$/.exec(body);
  if (!m) return null;
  const [, a, b, x, y, inc] = m;
  const from = x ? x.charCodeAt(0) : Number(a);
  const to = y ? y.charCodeAt(0) : Number(b);
  const step = Math.abs(Number(inc ?? 1)) || 1;
  if (Math.abs(to - from) / step >= MAX_BRACES) throw tooMany();
  const width =
    /^-?0\d/.test(a ?? '') || /^-?0\d/.test(b ?? '') ? Math.max(a!.length, b!.length) : 0;
  const out: string[] = [];
  for (let v = from; from <= to ? v <= to : v >= to; v += from <= to ? step : -step)
    out.push(x ? String.fromCharCode(v) : String(v).padStart(width, '0'));
  return out;
}

/**
 * Bash brace expansion, nested; a brace with no comma and no sequence stays literal, and so does a
 * `\`-escaped one (the parser escapes quoted ones). Throws past 256 words.
 */
export function expandBraces(word: string): string[] {
  const out: string[] = [];
  const walk = (s: string, from: number): void => {
    for (let i = from; i < s.length; i++) {
      if (s[i] === '\\') {
        i++;
        continue;
      }
      if (s[i] !== '{') continue;
      const commas: number[] = [];
      let depth = 0;
      let j = i;
      for (; j < s.length; j++) {
        if (s[j] === '\\') j++;
        else if (s[j] === '{') depth++;
        else if (s[j] === '}' && --depth === 0) break;
        else if (s[j] === ',' && depth === 1) commas.push(j);
      }
      if (j >= s.length) continue; // unclosed: literal
      const alts = commas.length
        ? [i, ...commas].map((at, k) => s.slice(at + 1, commas[k] ?? j))
        : sequence(s.slice(i + 1, j));
      if (!alts) continue;
      for (const alt of alts) walk(s.slice(0, i) + alt + s.slice(j + 1), i);
      return;
    }
    if (out.push(s) > MAX_BRACES) throw tooMany();
  };
  walk(word, 0);
  return out;
}

/**
 * curl's URL globbing, unnested: any `{…}` is a set (`{h}` too) whose `\` escapes the next character,
 * `[a-z]`, `[01-10]` and `[1-9:2]` are ranges, and `\` before a brace or bracket outside one is
 * dropped. What curl rejects is read literally. Throws past 256 words.
 */
export function expandCurlGlob(word: string): string[] {
  let out = [''];
  for (let i = 0; i < word.length;) {
    let alts = [word[i]!];
    let end = i + 1;
    const range = /^\[([a-zA-Z]|\d{1,15})-([a-zA-Z]|\d{1,15})(?::(\d+))?\]/.exec(word.slice(i));
    if (word[i] === '\\' && /[[\]{}]/.test(word[i + 1] ?? ''))
      [alts, end] = [[word[i + 1]!], i + 2];
    else if (range)
      [alts, end] = [sequence(`${range[1]}..${range[2]}..${range[3] ?? 1}`)!, i + range[0].length];
    else if (word[i] === '{') {
      const items = [''];
      let j = i + 1;
      for (; j < word.length && word[j] !== '}'; j++)
        if (word[j] === ',') items.push('');
        else
          items[items.length - 1] += word[j] === '\\' && j + 1 < word.length ? word[++j] : word[j];
      if (j < word.length) [alts, end] = [items, j + 1];
    }
    out = out.flatMap((o) => alts.map((a) => o + a));
    if (out.length > MAX_BRACES) throw tooMany();
    i = end;
  }
  return out;
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\/-]/g, '\\$&');

/**
 * Where the `[` class at `i` ends before `stop` (how far it may run): a leading `]` (`[]a]`,
 * `[!]a]`) and a `\` escape are members, and `[:…:]`, `[=…=]` and `[.….]` one element each. -1:
 * not closed (the `[` is literal); -2: such an element never closes before `stop`. `elements`: the openers this
 * reading knows (`''`: none, the first `]` ends it).
 */
function classEnd(part: string, i: number, elements = ':=.', stop = part.length): number {
  let j = i + 1;
  if (part[j] === '!' || part[j] === '^') j++;
  if (part[j] === ']') j++;
  for (; j < stop; j++) {
    if (part[j] === ']') return j;
    if (part[j] === '\\') j++;
    else if (part[j] === '[' && elements.includes(part[j + 1] || '/')) {
      const close = part.indexOf(`${part[j + 1]}]`, j + 2);
      if (close < 0 || close + 1 >= stop) return -2;
      j = close + 1;
    }
  }
  return -1;
}

// Classes in one word whose end the readers may put in different places: each multiplies its readings.
const MAX_FORKS = 3;
// Readings of one word past which it asks: each is judged, and walked on disk.
const MAX_READINGS = 64;
const NESTED = /\[[:=.]/;

/**
 * Adds `path` as any reader may take it to `out`: each class the matchers here could read
 * differently from that reader turned into `?` (any one character, a superset). `false`: a cap was
 * hit (`MAX_FORKS` classes, `MAX_READINGS` readings), and `out` holds only some of the readings.
 *
 * - A negated class is `?` (lowercased, `[!S]` would miss the `s` of `.ssh`).
 * - The word is read twice, as bash does and `wide`: in zsh, `find` and git a class may hold a `/`
 *   (`.s[/s]h` is `.ssh`), where bash ends the class's part and takes the `[` literally; and zsh
 *   reads `[^]` that no later `]` closes as any character. A reader takes every class of a word the
 *   same way, so that is two readings, not two for each class.
 * - An escaped `]` is a member to every reader (`a[x\]b]` is `a]`, `ab` and `ax`); the matchers
 *   here don't all take it so: a class that closes after one is `?`. macOS's fnmatch also ends
 *   the class at the escaped `]` once an earlier member has matched (`find -name '.[e\]n[v]'`
 *   matches `.env`): such a class is read as ending there too, unless it is negated (a member
 *   matched: no match). These readings count toward `MAX_READINGS` only.
 * - Where a class ends, readers disagree when it holds an element opener (`[:`, `[=`, `[.`: bash 5
 *   and macOS's fnmatch know all three, zsh and git only `[:`, and each takes one that never closes
 *   its own way), or when only an escaped `]` could close it (`find -name '.en[v\]'` matches
 *   `.env`). Such a class is read as ending at each `]` after it, and as a literal `[`
 *   (`[[]`: Node's matcher takes no `\[`):
 *   `.ss[[.h.][.]/id_rsa` is `.ss?/id_rsa` in bash 5.3, `.s[[.s.]h` is `.s?h` in zsh.
 * - Past a cap the word is read `once` more, one way: each such class ended after its closed
 *   elements, as bash 5 ends it (`[[...]][[.e.]][[.n.]][[.v.]]` is `????`, and finds `.env`). Its
 *   caller judges it as written too, which `compile` gives to Node's matcher: zsh's and git's way.
 */
function widenClasses(path: string, out: Set<string>): boolean {
  // No `]`, no class: thousands of `[` are one pass, not one scan each.
  if (!path.includes(']')) {
    out.add(path);
    return true;
  }
  let whole = true;
  let early = 0;
  const walk = (from: number, done: string, forks: number, wide: boolean, once = false): void => {
    // The next `/` and `]`, found again only once passed: a long word is not scanned at each `[`.
    let slash = wide ? -1 : -2;
    let close = -2;
    for (let i = from; i < path.length; i++) {
      if (path[i] === '\\') done += path[i] + (path[++i] ?? '');
      else if (path[i] !== '[') done += path[i];
      else {
        if (slash !== -1 && slash < i) slash = path.indexOf('/', i);
        const stop = slash < 0 ? path.length : slash;
        const negated = path[i + 1] === '!' || path[i + 1] === '^';
        const start = i + (negated ? 2 : 1);
        // A `]` right after `[` or `[^` is a member to every reader, not the class's end.
        if (close !== -1 && close <= start) close = path.indexOf(']', start + 1);
        if (close < 0 || close >= stop) {
          const any = wide && negated && path[start] === ']';
          done += any ? '?' : '[';
          if (any) i = start;
          continue;
        }
        const end = classEnd(path, i, '', stop);
        const body = path.slice(start, Math.max(end, start));
        if (end > 0 && !NESTED.test(body)) {
          // macOS's fnmatch: the class ends at an escaped `]` that has a member before it. Each
          // doubles the readings: more of them deep than 64 readings hold is past that cap.
          if (!negated && !once)
            for (let at = close; at < end; at = path.indexOf(']', at + 1)) {
              if (at - 1 === start) continue;
              if (++early > Math.log2(MAX_READINGS)) whole = false;
              else walk(at + 1, `${done}?`, forks, wide);
              early--;
              if (!whole) return; // a cap: what the other readings would be is not kept
            }
          // Every reader closes it by `end`. Past an escaped `]` (`end` is not the first `]`) the
          // matchers here take it each their own way: any character, like a negated one.
          const any = negated || end !== close || body.includes('/');
          done += any ? '?' : path.slice(i, end + 1);
          i = end;
        } else if (once) {
          const one = classEnd(path, i, ':=.', stop);
          if (one === -2) return; // an element that never closes: this way reads nothing
          done += one < 0 ? '[' : '?';
          if (one >= 0) i = one;
        } else if (forks === MAX_FORKS) {
          whole = false;
          return;
        } else {
          const closes = [...path.slice(close, stop).matchAll(/]/g)].map((m) => close + m.index);
          for (const at of [i, ...closes]) {
            if (!whole) return; // a cap: what the other readings would be is not kept
            walk(at + 1, done + (at === i ? '[[]' : '?'), forks + 1, wide);
          }
          return;
        }
      }
    }
    if (out.size < MAX_READINGS || out.has(done) || once) out.add(done);
    else whole = false;
  };
  walk(0, '', 0, false);
  // The same as bash's way without a `/` or a `[^]`: not walked twice.
  if (whole && /\/|\[[!^]]/.test(path)) walk(0, '', 0, true);
  // shortcut: a word past `MAX_EXPAND_LENGTH` is not read this way (a scan at each class); it asks either way.
  if (!whole && path.length <= MAX_EXPAND_LENGTH) walk(0, '', 0, false, true);
  return whole;
}

/**
 * A glob part as a name test: `*`, `?`, `[…]` and `\` escapes. A superset of what a shell matches:
 * case is ignored, and a wildcard matches a leading dot (shell options can turn that on in more
 * ways than a text check keeps up with).
 */
function compile(part: string): (name: string) => boolean {
  let re = '';
  for (let i = 0; i < part.length; i++) {
    const c = part[i]!;
    const end = c === '[' ? classEnd(part, i) : -1;
    if (c === '\\' && i + 1 < part.length) re += escapeRe(part[++i]!);
    else if (c === '*') re += '.*';
    else if (c === '?') re += '.';
    else if (end > 0) {
      const body = part.slice(i + 1, end);
      const neg = body[0] === '!' || body[0] === '^';
      let cls = `[${neg ? '^' : ''}${body.slice(neg ? 1 : 0).replace(/[\\\]^[]/g, '\\$&')}]`;
      try {
        RegExp(cls);
      } catch {
        cls = '.'; // a range out of order: git takes its start (`[n-a]` is `n`), bash 3.2 and `find` more
      }
      re += cls;
      i = end;
    } else re += escapeRe(c);
  }
  const r = new RegExp(`^${re}$`, 'is');
  // An element opener after a `[` is Node's matcher's too (a search's glob, or a command word as
  // written past a cap: its other readings are widened first). Node knows `[:…:]` only, and reads
  // `k[[.1.]` as one of `[`, `.`, `1`, as zsh, git and the search tools do; the regex reads a
  // literal `[` and a class, as bash 5 does.
  return /\[.*\[[:=.]/s.test(part)
    ? (name) => r.test(name) || matchesDot(name, part)
    : (name) => r.test(name);
}

const compiled = new Map<string, (name: string) => boolean>();
/** `compile`, once per part: matching a long part against every entry of a big folder is what the walk does. */
function matcher(part: string): (name: string) => boolean {
  let m = compiled.get(part);
  if (!m) {
    if (compiled.size > 1000) compiled.clear();
    compiled.set(part, (m = compile(part)));
  }
  return m;
}

/** What this decision's walks may still take past each word's own `MAX_GLOB_VISITS`: `decide` refills it. */
let spare = 0;
/** This decision's folder listings: a word's alternatives, and its `**` and `*` readings, walk the same folders. */
const listings = new Map<string, Dirent[]>();

/**
 * The paths a shell would expand a command word to: itself, its brace alternatives, and what
 * their globs match, part by part under each reading's head. As the shell does, a link to a
 * folder that a wildcard part matches is followed (Node's glob does not, so `k*` missed the key
 * behind `keys -> ~/.ssh`), `**` walks real folders only but is also read as `*` (bash without
 * globstar), and zsh's `***` follows links at every depth. Names are matched as a superset
 * (`compile`): `*` finds `.env` too, and `**` enters dot folders (`INSTALLS`: one level, when one
 * part follows it). `capped`: a cap was hit (the walk's visits, or the word's own: braces, length,
 * matches, a `..` after a wildcard); what it found before stands.
 * `dot`: the other engine's rules (Gemini's glob): the folders its default excludes skip
 * (`SKIPPED_DIRS`) are not walked, and `**` is only `**`.
 */
function expansions(
  path: string,
  cwd: string,
  roots: string[],
  dot = false,
): { paths: string[]; capped: boolean } {
  if (!path.includes('{') && !GLOB.test(path)) return { paths: [path], capped: false };
  const out = new Set([path]);
  // Every step and every entry read counts: a deep `**`, or many parts, would outlast the watchdog.
  let own = MAX_GLOB_VISITS;
  const visit = (n: number) => {
    if ((own -= n) >= 0) return;
    spare += own;
    own = 0;
    if (spare < 0) throw tooMany();
  };
  const read = (dir: string): Dirent[] => {
    let entries = listings.get(dir);
    // Listed before: no disk this time, only the matching.
    if (entries) visit(entries.length >> 4);
    else {
      entries = [];
      try {
        entries = readdirSync(dir, { withFileTypes: true });
      } catch {
        // not a folder, or unreadable: nothing matches in it
      }
      visit(entries.length);
      listings.set(dir, entries);
    }
    return entries;
  };
  // A path that can't be stat'ed (missing, a file as a folder, a link loop) holds nothing to open.
  const stat = (p: string, follow: boolean) => {
    try {
      return follow ? statSync(p) : lstatSync(p);
    } catch {
      return undefined;
    }
  };
  const isDir = (p: string) => stat(p, true)?.isDirectory() ?? false;
  const step = (dir: string, parts: string[]): void => {
    visit(1);
    const [part, ...more] = parts;
    if (part === undefined) {
      if (out.add(dir).size > MAX_WORDS + 1) throw tooMany();
    } else if (/^\*\*+$/.test(part)) {
      const links = !dot && part.length > 2;
      // With one part left, what `**` finds deeper in an install is a file there by its name: no
      // link to a folder is walked through. With more parts a link in it may lead out
      // (`**/h/.ssh/id_rsa`), and `***` follows every link: then it is walked like any folder.
      const skipped = dot ? SKIPPED_DIRS : !links && more.length < 2 ? INSTALLS : undefined;
      if (more.length) step(dir, more);
      // One pass over the folder serves `**` and its `*` reading.
      for (const e of read(dir)) {
        const next = join(dir, e.name);
        if (!more.length) step(next, []);
        const linked = e.isSymbolicLink() && isDir(next);
        if ((e.isDirectory() && !skipped?.has(e.name)) || (links && linked)) step(next, parts);
        // `*`: one level into a link to a folder, or a skipped one.
        else if (!dot && more.length && (e.isDirectory() || linked)) step(next, more);
      }
    } else if (!GLOB.test(part)) {
      const next = join(dir, part);
      if (more.length ? isDir(next) : stat(next, false)) step(next, more);
    } else {
      const match = matcher(part);
      for (const e of read(dir))
        if (match(e.name) && (!more.length || isDir(join(dir, e.name))))
          step(join(dir, e.name), more);
    }
  };
  try {
    if (path.length > MAX_EXPAND_LENGTH) throw tooMany();
    const alts = [...new Set(expandBraces(path))];
    for (const alt of alts) out.add(alt);
    for (const alt of alts)
      if (GLOB.test(alt))
        for (const { head, rest } of globReadings(alt, cwd, roots))
          // A `.` part names the folder it is in: a chain of them would be a stat each, 1,900 parts
          // deep. The last one stays: `**/.` is each folder itself.
          step(
            head,
            rest
              .split('/')
              .filter((part, i, all) => part && (part !== '.' || i === all.length - 1)),
          );
  } catch (e) {
    if (!(e instanceof Limit)) throw e;
    return { paths: [...out], capped: true };
  }
  return { paths: [...out], capped: false };
}

/**
 * A glob word's readings: its literal start read every way the kernel may (`candidates`: `r/../x`
 * with `r -> /` is `/x`), then the rest as written. A start that is one of `roots` (a home or cwd
 * holding a glob character: `~`, `$HOME` and `$PWD` expand to plain text) is read as a folder too.
 * Throws for a `..` after a wildcard: the walk would collapse `?/..` by the text, whatever `?` is.
 */
function globReadings(alt: string, cwd: string, roots: string[]): Reading[] {
  const at = (head: string, rest: string) => candidates(head, cwd).map((h) => ({ head: h, rest }));
  const parts = alt.split('/');
  const wild = parts.findIndex((p) => GLOB.test(p));
  if (wild === -1) return [];
  if (parts.slice(wild).includes('..')) throw new Limit('.. after a wildcard');
  const head = parts.slice(0, wild).join('/') || (isAbsolute(alt) ? '/' : '.');
  return [
    ...at(head, parts.slice(wild).join('/')),
    ...roots.filter((r) => alt.startsWith(`${r}/`)).flatMap((r) => at(r, alt.slice(r.length + 1))),
  ];
}

/**
 * `~` at the start, with `~+` (the cwd) and `~name` (that user's home, beside this one: `~dev` is
 * `/Users/dev`), and `$HOME`/`${HOME}` and `$PWD`/`${PWD}` anywhere: the values the hook knows.
 * `~-` and `~1` are the shell's own state, as a `$VAR`: they name no file here.
 * shortcut: `~name` is read beside this home, not looked up, so a login whose home is elsewhere is not seen; upgrade when one is reported.
 */
function expandKnown(word: string, home: string, cwd: string): string {
  return word
    .replace(/^~(?=\/|$)/, home)
    .replace(/^~\+(?=\/|$)/, cwd)
    .replace(/^~(?=\w[\w.-]*(?:\/|$))/, `${dirname(home)}/`)
    .replace(/\$(?:HOME\b|\{HOME\})/g, home)
    .replace(/\$(?:PWD\b|\{PWD\})/g, cwd);
}

// Programs that expand no glob in what they're given (a filter, a regex, a body), run nothing from
// it, and open no file it names but as written. For each: `free`, its words outside an option are
// such a text; `takes`, the options whose value is one, when the option is not itself another's
// value (`curl -o -d <url>`); `self`, an option holding one (`--data=…`); `flags`, options of
// theirs that take no value; `glob`, short options of theirs that take a glob (`rg -g`); `unless`,
// options that make every word data it may print (jq's `--arg`, as into `xargs sh -c`). Any other
// long option, and the word after it, are no such text (grep reads `--incl` as `--include`). Not
// awk or sed, which hand words to sh (`system`, sed's `e`), nor find, whose `-regex` picks files.
type Body = {
  free: boolean;
  takes?: RegExp;
  self?: RegExp;
  flags?: RegExp;
  glob?: RegExp;
  unless?: RegExp;
};
const GREP: Body = { free: true, takes: /^(?:-e|--regexp)$/, self: /^--regexp=/ };
const BODIES: Record<string, Body> = {
  jq: { free: true, unless: /^--(?:arg|args|jsonargs|slurpfile|rawfile)/ },
  grep: GREP,
  egrep: GREP,
  fgrep: GREP,
  rg: { ...GREP, glob: /^-[^-]*g/ },
  curl: {
    free: false,
    takes: /^(?:-d|--data(?:-raw|-binary|-ascii|-urlencode)?|--json)$/,
    self: /^--(?:data(?:-raw|-binary|-ascii|-urlencode)?|json)=/,
    flags:
      /^(?:-[sSLfkvqiIN#]+|--(?:silent|show-error|fail|fail-with-body|location|compressed|insecure|verbose|include|no-progress-meter))$/,
  },
  gh: { free: false, takes: /^(?:-q|--jq)$/, self: /^--jq=/ },
};

// The programs a command may hold beside `BODIES`' for any word of it to be a body: none can change
// what a name runs. That takes a function, an alias, `eval`, a sourced or startup file (`BASH_ENV`,
// `ZDOTDIR`), PATH (`read PATH`, `printf -v PATH`), zsh's tables or `autoload`: a builtin, an
// assignment or a shell, so any other program, an assignment, a program named by a path or known
// only at run time, or a `()` anywhere (`name() {…}` leaves no word of its own) and nothing is.
const PLAIN = new Set(['cat', 'head', 'tail', 'sort', 'uniq', 'wc', 'cut', 'tr', 'echo']);
// gh's own commands: an alias or an extension may run a shell, but neither can take these names.
const GH =
  /^(?:api|pr|issue|run|repo|release|search|workflow|label|project|gist|cache|org|status)$/;
// The only options a curl may have beside its `BODIES` ones for the command to have bodies: any
// other may read stdin or a file into its options (`jq … | curl -K -`, `--variable x@-` with
// `--expand-upload-file`), where curl expands braces.
const CURL_PLAIN = /^(?:-[HXo]|--(?:header|request|output))$/;

/** An option word: `-x`, `--x`, `--x=y` (a lone `-` is stdin). */
const isOption = (w: string) => w.length > 1 && w.startsWith('-');
/** `--x=y`: an option holding its value, so the next word is not it. */
const holdsValue = (w: string) => /^--[^=]+=/.test(w);

// Only flags that take no argument can precede an attached upload or output.
const CURL_TRANSFER = /^-([012346aBfgGiIjJkLlMnNOpqRsSvV#]*)([To])(.*)$/s;

// Exempt only a direct curl with unambiguous options. In particular, "-o -g" names
// an output file, and --next, config files or a runtime option can change the reading.
function curlInputs(
  args: string[],
  outputs: Set<string>,
  urls: Set<string>,
  uploads: Set<string>,
): string[] {
  const start = args.findIndex((w) => basename(unmarked(w)) === 'curl');
  const inputs: string[] = [];
  let off = false;
  for (let i = start + 1; i < args.length; i++) {
    const w = args[i]!;
    const transfer = CURL_TRANSFER.exec(w);
    if (isRunTimeWord(w)) {
      // The shell can supply options or extra arguments from here on.
      for (const arg of args.slice(i)) urls.add(unmarked(arg));
      return [];
    } else if (transfer) {
      off ||= transfer[1]!.includes('g');
      const value = transfer[3] ? w : args[++i];
      if (value && transfer[2] === 'T') {
        inputs.push(value);
        uploads.add(unmarked(value));
      } else if (transfer[3]) outputs.add(w);
    } else if (w === '--globoff') off = true;
    else if (/^-[gsSLfkvqiIN#]+$/.test(w)) off ||= w.includes('g');
    else if (CURL_PLAIN.test(w) || BODIES.curl!.takes!.test(w)) i++;
    else if (w === '--upload-file' || w === '--url') {
      const value = args[++i];
      if (value) {
        inputs.push(value);
        (w === '--url' ? urls : uploads).add(unmarked(value));
      }
    } else if (!isOption(w) || /^--(?:upload-file|url)=/.test(w)) {
      inputs.push(w);
      (w.startsWith('--upload-file=') ? uploads : urls).add(w);
    } else if (
      !BODIES.curl!.flags!.test(w) &&
      !BODIES.curl!.self!.test(w) &&
      !/^--(?:header|request|output)=/.test(w)
    ) {
      // Unknown arity. Any remaining argument might be a URL.
      for (const arg of args.slice(i)) urls.add(unmarked(arg));
      return [];
    }
  }
  return off && args[0] === 'curl' && !args.some(isRunTimeWord) ? inputs : [];
}

/**
 * The quoted words no reader takes as a pattern: each one's only place in the command is a text a
 * program in `BODIES` reads as no glob (`jq '<filter>'`, `curl -d '<body>'`, `grep '<regex>'`). A
 * word anywhere else too stays a pattern, and a command with anything but `BODIES` and `PLAIN`
 * programs has none (`xargs jq …`, `bash -c "jq …"`, `PATH=. jq …`). Over-matching is the safe side.
 */
function bodyWords(segments: string[][], command: string): Set<string> {
  const bodies = new Set<string>();
  const patterns = new Set<string>();
  const c = BODIES.curl!;
  const curlPlain = (w: string) =>
    !isOption(w) || [c.takes!, c.self!, c.flags!, CURL_PLAIN].some((r) => r.test(w));
  // A PLAIN program with no option at all: `sort --compress-program=sh` runs what it sorts.
  const plain = (seg: string[]) =>
    seg.length > 0 &&
    (seg[0]! in BODIES ||
      (PLAIN.has(seg[0]!) && !seg.slice(1).some((w) => isOption(unmarked(w))))) &&
    (seg[0] !== 'curl' || seg.every((w) => curlPlain(unmarked(w))));
  if (/\(\s*\)/.test(command) || !segments.every(plain)) return bodies;
  for (const seg of segments) {
    let program: Body | undefined = BODIES[seg[0]!];
    if (seg[0] === 'gh' && !GH.test(seg[1] ?? '')) program = undefined;
    if (program?.unless && seg.some((w) => program!.unless!.test(unmarked(w)))) program = undefined;
    const p = program;
    const noValue = (w: string) => !isOption(w) || holdsValue(w) || p?.flags?.test(w) === true;
    // Whether the word at `i`, after `before`, is a body of `p`'s.
    const after = (p: Body, before: string, i: number) => {
      if (p.takes?.test(before) && (i === 2 || noValue(unmarked(seg[i - 2]!)))) return true;
      if (!isOption(before) || holdsValue(before)) return p.free;
      if (before.startsWith('--')) return false;
      return p.free && !p.glob?.test(before);
    };
    seg.forEach((raw, i) => {
      const w = unmarked(raw);
      const before = i > 1 ? unmarked(seg[i - 1]!) : '';
      const body =
        i > 0 &&
        p !== undefined &&
        (p.self?.test(w) === true || (!isOption(w) && after(p, before, i)));
      (body ? bodies : patterns).add(raw);
    });
  }
  return new Set([...bodies].filter((w) => !patterns.has(w)));
}

/** The command's first two words, as written. */
const head = (words: string[]) =>
  words
    .slice(0, 2)
    .map((w) => (isRunTimeWord(w) ? w.slice(1) : w))
    .join(' ');

/**
 * A run-time word's last path part when it can be read from the text: cut at the last `/` outside
 * every `${…}`. `null` for a word with `$(…)` or a backtick, or an unclosed `${`. The parser has
 * already removed quotes, so a quoted `}` inside `${…}` ends it early; the tail is then only an
 * extra literal check, since a run-time path is the spec's accepted gap either way.
 */
function literalTail(word: string): string | null {
  if (word.includes('$(') || word.includes('`')) return null;
  let open = 0;
  let cut = 0;
  for (let i = 0; i < word.length; i++) {
    if (word.startsWith('${', i)) {
      open++;
      i++;
    } else if (open && word[i] === '}') open--;
    else if (!open && word[i] === '/') cut = i + 1;
  }
  return open ? null : word.slice(cut);
}

/**
 * The paths a command word may name, to match against protected files. A flag names none; an
 * option value is checked too: `--file=.env`, `if=.env`, curl's `@.env` and `<.env`, and in a
 * single-dash word the rest after each option letter (`-sd@.env`, `-#T.env`, `-xzf.env.tgz`; junk
 * suffixes match nothing) and after each `,` `=` `:` `!` `-` (`-Wl,@.env`, `-i!.env`), as
 * `suffixes`: `null` when there are too many to check. `~` at the start, and `$HOME` and `$PWD`
 * anywhere, are expanded. For a word with another run-time part only its literal last part can be
 * judged (`$DIR/.env` is still `.env`).
 * shortcut: a run-time last part (`"$FILE"`) or a word with `$(…)` is not checked (native deny rules are the backstop; Cursor has none); upgrade when Cursor needs it.
 */
/** What a run may not touch besides the policy's own: see `decide`. */
const RUN_PROTECTED = [
  '~/.claude/settings*.json',
  '~/.codex/hooks.json',
  '~/.gemini/settings.json',
  '~/.cursor/hooks.json',
  '~/Library/Application Support/Blockodile/**',
  '~/.local/share/blockodile/**',
  '~/.local/bin/blockodile',
];

function wordPaths(
  word: string,
  home: string,
  cwd: string,
): { full: string[]; suffixes: string[] | null } {
  const clean = (w: string): string[] => {
    let p: string | null = expandKnown(w.replace(/^[@<]/, ''), home, cwd);
    if (RUN_TIME.test(p)) p = literalTail(p);
    // A flag names no file; a `-` word with a `/` may (`-/../.env`, with a folder named `-`).
    return p && !/^-[^/]*$/.test(p) && !RUN_TIME.test(p) ? [p] : [];
  };
  const short = SHORT_OPTIONS.test(word);
  const letters = short ? CLUSTER.exec(word)![1]!.length : 0;
  const suffixes = Array.from({ length: Math.min(letters, word.length - 2) }, (_, i) =>
    word.slice(i + 2),
  );
  const values = short ? [...word.matchAll(VALUE_START)].map((m) => word.slice(m.index + 1)) : [];
  return {
    full: [...new Set([word, word.replace(/^[^=]*=/, '')])].flatMap(clean),
    suffixes:
      letters > MAX_CLUSTER || values.length > MAX_VALUES
        ? null
        : [...new Set([...suffixes, ...values])].flatMap(clean),
  };
}

/**
 * Protected patterns a glob could select, judged on names alone: each pattern's name, wildcards
 * filled in. Braces are expanded here, capped, before any matcher sees them (a matcher expands
 * them without a limit). Throws past the cap.
 */
function globSelects(patterns: string[], glob: string, dot = false): string | undefined {
  // `dot`: the tool's own glob engine matches dotfiles with `*` and `?` and ignores case (Gemini's
  // `include`): each name is also tried with its leading dots turned to `x`, both sides lowercased.
  const lower = (s: string) => (dot ? s.toLowerCase() : s);
  const dotless = (s: string) => s.replace(/(^|\/)\./g, '$1x');
  const alts = expandBraces(glob).map((alt) => [
    lower(alt),
    lower(alt.slice(alt.lastIndexOf('/') + 1)),
  ]);
  return patterns.find((pattern) => {
    const parts = pattern.replace(/\/$/, '/**').split('/');
    // A folder pattern (`~/.ssh/**`) selects names inside it: `.ssh/x`.
    const folder = parts.length > 1 && /^\*+$/.test(parts.at(-1)!);
    const name = parts
      .slice(folder ? -2 : -1)
      .join('/')
      .replace(/\*\*|[*?]/g, 'x');
    const names = dot ? [lower(name), lower(dotless(name))] : [name];
    const hit = alts.some(([alt, last]) =>
      names.some((n) => matchesGlob(n, alt!) || (!folder && matchesGlob(n, last!))),
    );
    if (hit || !dot || !folder) return hit;
    // A glob naming a file inside a protected folder: any of its folder parts may be the folder.
    const dir = lower(dotless(parts.at(-2)!));
    return alts.some(([alt]) =>
      alt!
        .split('/')
        .slice(0, -1)
        .some((seg) => matchesGlob(dir, seg)),
    );
  });
}

/**
 * Every path the kernel may open for `path`: the text resolved, and the real path of the text as
 * written (`r/../x` with `r -> /` is `/x`, which `resolve` would make `./x`). For a path not there
 * yet, the real path of its nearest folder that is, plus the rest. `realpathSync.native`: the JS
 * one resolves `..` by the text first.
 */
function candidates(path: string, cwd: string): string[] {
  const raw = isAbsolute(path) ? path : `${cwd}/${path}`;
  const out = new Set([resolve(cwd, path)]);
  const parts = raw.split('/');
  for (let i = parts.length; i > 0 && i >= parts.length - MAX_MISSING_LEVELS; i--) {
    const real = realpath(parts.slice(0, i).join('/') || '/');
    if (real === null) continue; // not there: try its folder
    out.add(join(real, ...parts.slice(i)));
    break;
  }
  return [...out];
}

// Real paths within one decision (`decide` clears it): the words of a command share their folders.
const reals = new Map<string, string | null>();
function realpath(p: string): string | null {
  let real = reals.get(p);
  if (real === undefined) {
    try {
      real = realpathSync.native(p);
    } catch {
      real = null;
    }
    reals.set(p, real);
  }
  return real;
}

/** The folder (or file) a pattern names before its first wildcard, when it names one: `~/.ssh/**` → `<home>/.ssh`. */
function literalPrefix(pattern: string, home: string): string | null {
  const full = pattern.startsWith('~/')
    ? `${home.replace(/\/+$/, '')}/${pattern.slice(2)}`
    : pattern;
  if (!full.startsWith('/')) return null; // a name (`.env`) is in no one folder
  const parts = full.split('/');
  const wild = parts.findIndex((p) => /[*?]/.test(p));
  return (wild === -1 ? parts : parts.slice(0, wild)).join('/').replace(/\/+$/, '') || '/';
}

/**
 * Does a search of `root` (which holds the protected `folder`) stay out of it through `glob`? Only
 * a glob anchored to a subpath (a `/` beyond a leading `**\/`) whose literal start is not in or
 * above the folder, or a slash-less glob that picks no ordinary name (`x`), not the folder's own,
 * and none of the names in it (`entries`, `null` when there are too many to know). An exclusion
 * (`!…`) or a `\` (ripgrep unescapes it) narrows nothing. Throws past the brace cap.
 */
function narrows(glob: string, root: string, folder: string, entries: string[] | null): boolean {
  if (glob.startsWith('!') || glob.includes('\\')) return false;
  return expandBraces(glob).every((alt) => {
    const rel = alt.replace(/^\/+/, '');
    if (!rel.includes('/'))
      return (
        entries !== null &&
        ![...entries, 'x', basename(folder)].some((name) => matchesGlob(name, rel))
      );
    if (!rel.replace(/^(?:\*\*\/)+/, '').includes('/')) return false;
    const parts = rel.split('/');
    const wild = parts.findIndex((p) => GLOB.test(p));
    const start = resolve(root, (wild === -1 ? parts : parts.slice(0, wild)).join('/'));
    return !within(folder, start) && !within(start, folder);
  });
}

/** The names anywhere in `folder` (links not followed); `null` past the cap, `[]` when it can't be read. */
function folderEntries(folder: string): string[] | null {
  const names: string[] = [];
  const todo = [folder];
  while (todo.length) {
    let entries;
    const dir = todo.shift()!;
    try {
      entries = readdirSync(dir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const e of entries) {
      if (names.push(e.name) > MAX_FOLDER_ENTRIES) return null;
      if (e.isDirectory()) todo.push(join(dir, e.name));
    }
  }
  return names;
}

/** Is `path` the folder `root` or inside it? Case-insensitive, as core matches. */
function within(path: string, root: string): boolean {
  const [p, r] = [path.toLowerCase(), root.toLowerCase()];
  return p === r || p.startsWith(r.endsWith('/') ? r : `${r}/`);
}

/** A word as written: the parser marks one the shell expands. */
const unmarked = (w: string) => (isRunTimeWord(w) ? w.slice(1) : w);

/**
 * The folders a command's words may be read from: `cwd`, then every literal `cd` or `pushd` target
 * and a program's own (`env -C`, `tar -C`, `--chdir`, `--directory`; the next word, or joined as
 * `-C/x` and `--chdir=x`), a relative one from every folder before it; a `cd` with no target is
 * home, read with each of `homes`. A target known only at run time leaves the name checks.
 * Over-matching is the safe side. `null` past the cap.
 */
function cdBases(segments: string[][], homes: string[], cwd: string): string[] | null {
  const bases = [cwd];
  for (const seg of segments)
    for (let k = 0; k < seg.length; k++) {
      const cd = /^(?:cd|pushd)$/.test(basename(seg[k]!));
      // Another program's `-C` may name no folder (`grep -C 3`): it is one more to read from.
      const own = /^(?:-C|--(?:chdir|directory)(?:=|$))(.*)$/s.exec(unmarked(seg[k]!));
      if (!cd && !own) continue;
      const args = [...(own?.[1] ? [own[1]] : []), ...seg.slice(k + 1).map(unmarked)];
      let i = 0;
      for (; args[i]?.startsWith('-') && args[i] !== '-'; i++)
        if (args[i] === '--') {
          i++;
          break;
        }
      // Only a `cd` with no target is home (`git diff -C` is not).
      if (!cd && args[i] === undefined) continue;
      for (const home of homes) {
        const target = args[i] === undefined ? home : expandKnown(args[i]!, home, cwd);
        if (RUN_TIME.test(target) || GLOB.test(target) || /^[-+]|\{/.test(target)) continue;
        for (const b of isAbsolute(target) ? [''] : [...bases]) {
          const dir = b ? `${b}/${target}` : target;
          if (!bases.includes(dir) && bases.push(dir) > MAX_BASES) return null;
        }
      }
    }
  return bases;
}

// GNU's (as Homebrew names it) and zsh's builtin too; in any case, as this Mac's file system reads a name.
const LN = /^(?:g|zf_)?ln$/i;

// A folder and a word to read from it by its text, counted per command, a deep folder for more
// (about 0.15 s of them at worst): one `ln` of 280 names was 157,000, each looked up on disk.
const MAX_LINK_READS = 32768;

/**
 * Every folder a symbolic `ln`'s link may go in, with the words that may be its targets, to read
 * from there by their text. The system reads a link's relative target from the link's folder, not
 * the cwd: `ln -s ../../../.ssh/config node_modules/a/c` would plant a way to the key. A name
 * gives itself (`ln -s T DIR`) and its own folder, from every base, for the names before it: a
 * target comes before its link, unless a `-t DIR` may be there (GNU's, also `-tDIR` and
 * `--target-directory=DIR`) or a name is said twice, when it is for every name. An unquoted
 * brace is expanded, as the shell does before `ln` runs. A wildcard in a folder is read as a
 * name: part for part, a target's `..` climb out of it the same (not where it matches a link to
 * a folder at another depth). A `$VAR` gives no folder, as a `cd` to one. Throws past the cap.
 */
function linkReads(
  segments: string[][],
  homes: string[],
  bases: string[],
): Map<string, Set<string>> {
  const reads = new Map<string, Set<string>>();
  let count = 0;
  for (const seg of segments) {
    if (!runsProgram(seg, LN)) continue;
    // The shell expands a brace before `ln` runs: `.ss{h,}` is `.ssh`, `-{s,f}` is `-s -f`. A
    // quoted one is a name (the parser leaves its word unmarked).
    const args = seg
      .slice(seg.findIndex((w) => LN.test(basename(unmarked(w)))) + 1)
      .flatMap((w) => (isRunTimeWord(w) ? expandBraces(w.slice(1)) : [w]));
    // A flag may hide in a variable or a wildcard: then it may be there.
    const may = (flag: string) =>
      args.some((w) => /[$`*?[]/.test(w) || (w.startsWith('-') && w.includes(flag)));
    // A hard link's source is the cwd's to read.
    if (!may('s')) continue;
    // An option may carry a name, and a folder may be named like one (`-t/a`); a flag names none,
    // but `-` is a name, and so is every word after `--`.
    const end = args.indexOf('--');
    const words = args
      .map((w, i) => (w === '-' || (end >= 0 && i > end && w.startsWith('-')) ? `./${w}` : w))
      .flatMap((w) => [...new Set([w, w.replace(/^(?:--[\w-]+=|-\w*?t(?=.))/, '')])]);
    const names = [...new Set(words)].filter((w) => w && !/^-[^/]*$/.test(w));
    // A name said twice is kept at its first place, before a target that follows it there.
    const anyOrder = may('t') || new Set(words).size < words.length;
    for (const [at, name] of names.entries()) {
      // As written: quoted, `~/..` starts in a folder named `~`.
      const targets = anyOrder ? names : names.slice(0, at);
      for (const base of bases)
        for (const home of homes) {
          const known = expandKnown(name, home, base);
          if (RUN_TIME.test(known)) continue;
          const path = isAbsolute(known) ? known : `${base}/${known}`;
          for (const from of [path, dirname(path)]) {
            // A deep folder costs more, to resolve and for each read: once for each 32 folders.
            const deep = Math.ceil(from.split('/').length / 32);
            if ((count += (targets.length + deep) * deep) > MAX_LINK_READS) throw tooMany();
            const read = reads.get(from) ?? new Set<string>();
            reads.set(from, read);
            for (const w of targets) read.add(w);
          }
        }
    }
  }
  return reads;
}

/**
 * Every action and every check gives a verdict; the strictest wins, the first on a tie (the glob
 * ask's own words give way to any other check as strict). Unattended
 * (a run, or a headless session), the hook's own uncertainty blocks and a rule's ask follows
 * `unattended.ask`. Where you are, a command it can't parse is a warn (your agent's permissions
 * decide), and any other ask is an ask, or a block where the agent has none (`canAsk` false).
 */
export function decide(
  given: Policy,
  n: Normalised,
  ctx: {
    home: string;
    shellHome?: string | null;
    run: string | null;
    canAsk?: boolean;
    /** `local`: `policy` has this Mac's rules added, as its message says. */
    whose?: 'local';
  },
): Outcome {
  reals.clear();
  listings.clear();
  spare = MAX_SPARE_VISITS;
  // A run carries the hook in `--settings` over your own settings: it may neither change those, the
  // other agents' hook files, nor Blockodile's own install that runs the hook (yours to write), nor
  // start a claude whose settings it chose (a run-time check; it can't stop a determined run).
  const policy =
    ctx.run === null
      ? given
      : {
          ...given,
          agents: {
            ...given.agents,
            protectedFiles: [...given.agents.protectedFiles, ...RUN_PROTECTED],
          },
        };
  const checks: Check[] = [];
  const cwd = resolve(n.cwd);
  // `~` and `$HOME` in what the agent runs may mean its shell's HOME, which env can move: each is
  // read both ways. Protected patterns' own `~/` is the real user's home.
  const homes = [...new Set([ctx.home, ctx.shellHome || ctx.home])];
  const patterns = [BUILT_IN_PROTECTED, ...policy.agents.protectedFiles];
  const block = (pattern: string, target: string) =>
    checks.push({ decision: 'block', rule: `files:${pattern}`, kind: 'file', target });
  const askGlob = (target: string, prompt?: string) =>
    checks.push({
      decision: 'ask',
      rule: 'files:glob',
      kind: 'file',
      target,
      uncertain: true,
      prompt,
    });
  /** A cap's ask, for `Limit` only: any other throw is a bug, and the hook fails closed on it. */
  const capped = (e: unknown, target: string) => {
    if (!(e instanceof Limit)) throw e;
    askGlob(target);
  };
  // shortcut: a folder holding a protected one (`tar -czf - ~`, `git add .`) is allowed, or every command over a repo with a .env would block; upgrade when a policy needs folder-level checks.
  const judge = (abs: string) =>
    checks.push({ ...evaluateFile(policy, abs, ctx.home), kind: 'file', target: abs });
  const file = (path: string, base = cwd) => {
    for (const abs of candidates(path, base)) judge(abs);
  };
  // Only a command word is expanded on disk; an agent's file and search tools are judged as given.
  const prefixes = patterns.flatMap((pattern) => {
    const prefix = literalPrefix(pattern, ctx.home);
    return prefix === null ? [] : [{ pattern, prefix }];
  });
  // A home or cwd holding a glob character, read as a folder too.
  const rootsOf = (base: string) => [...homes, base].filter((r) => GLOB.test(r));
  // Can a reading name the folder itself on the way down? A leading part of its rest matches the
  // folder's path below its head, in the word's own case or lowercased: core is case-insensitive,
  // and a class like `[S]` is not. (A head in the folder is caught by the file checks.)
  const reaches = ({ head, rest }: Reading, prefix: string) => {
    if (!within(prefix, head)) return false;
    const below = prefix.slice(head.replace(/\/+$/, '').length + 1);
    const parts = rest.split('/');
    return parts.some((_, i) => {
      const lead = parts.slice(0, i + 1).join('/');
      return matchesGlob(below, lead) || matchesGlob(below.toLowerCase(), lead.toLowerCase());
    });
  };
  /** Every way a server may read a `file:` URI: its text, its path without the host, decoded. */
  const uri = (u: string, check: (path: string) => void = file) => {
    check(u.replace(/^file:\/*/i, '/'));
    const pathname = URL.parse(u)?.pathname;
    let decoded: string | undefined;
    if (pathname !== undefined) {
      check(pathname);
      try {
        decoded = decodeURIComponent(pathname);
      } catch (e) {
        if (!(e instanceof URIError)) throw e;
      }
    }
    if (decoded === undefined) askGlob(u);
    else check(decoded);
    let local: string | undefined;
    try {
      local = fileURLToPath(u);
    } catch {
      // a host or an encoded `/`: the readings above
    }
    if (local !== undefined) check(local);
  };
  /** `quoted`: the shell hands the word to its program as written (a jq filter, a regex, or a pattern). */
  const word = (raw: string, base: string, quoted = false) => {
    // A shell expands braces before it reads a class (`.ss[[.h{],]}` is `.ss[[.h]` twice); `find`
    // and git expand none: the word is read as written and as each alternative. A quoted word
    // reaches a shell only another way round (`xargs -I% sh -c 'cat %'`): its alternatives are
    // read where a brace or a comma sits between its brackets, which a regex's `[a-z]{2,}` has not
    // (that would triple its readings). Elsewhere the two orders give the same.
    let alts = [raw];
    const open = raw.indexOf('[');
    const between = () => /[{},]/.test(raw.slice(open, raw.lastIndexOf(']') + 1));
    if (open >= 0 && raw.includes('{') && (!quoted || between()))
      try {
        alts = [raw, ...expandBraces(raw)];
      } catch (e) {
        // Too many to list: the word asks. Its readings may not (a class widened to `?` takes a
        // brace with it: `[^x{],]}` is `?,]}`, and the count halves).
        capped(e, raw);
      }
    const paths = new Set<string>();
    let whole = true;
    let same = true;
    for (const alt of alts) {
      const own = new Set<string>();
      const read = widenClasses(alt, own);
      whole &&= read;
      // Past a cap `own` may hold the word alone (read one way, as written): it still asks.
      const plain = read && own.size === 1 && own.has(alt);
      same &&= plain;
      // What no class changes is the word's own braces: `reading` expands those from the word as
      // written, uncounted (the prose of a JSON body).
      if (plain) continue;
      for (const p of own)
        if (paths.size <= MAX_READINGS)
          paths.add(p); // 64, and the one read past a cap
        else whole &&= paths.has(p);
    }
    // No class changes any of them: the word's own braces are `reading`'s to expand, uncounted.
    if (same) {
      reading(raw, raw, base);
      return;
    }
    // "A jq filter, a regex" is said of a quoted word only: the shell expands an unquoted one.
    if (!whole) askGlob(raw, quoted ? `${GLOB_ASK}: ${redact(raw)}` : undefined);
    // A file may have the word's own name, brackets and all.
    for (const alt of alts) file(alt, base);
    // Past a cap the readings found are still judged, and the word as written with them; so is a
    // word with alternatives, for those no class changes.
    if (!whole || alts.length > 1) paths.add(raw);
    for (const path of paths) reading(raw, path, base);
  };
  /** One reading of a command word: its text, its braces and what it matches on disk. */
  const reading = (raw: string, path: string, base: string) => {
    // The text checks read zsh's `***` as `**`; the walk follows its links.
    const text = path.replace(/\*{3,}/g, '**');
    // A glob that can name a protected folder (or file) itself on the way down: `~/**/.ss?/id_rsa`
    // is `~/.ssh/id_rsa` in zsh, a folder pattern's literal start matched by a leading part of the
    // word. `~/**` alone matches no dot folder, so a parent stays allowed.
    if (GLOB.test(text) || text.includes('{'))
      try {
        for (const alt of new Set(expandBraces(text))) {
          // bash 3.2 matches `..` with `.*` and `.?`: a part like that with more after it can't be judged.
          if (/(?:^|\/)\.[*?[][^/]*\/[^/]/.test(alt)) askGlob(raw);
          for (const reading of globReadings(alt, base, rootsOf(base)))
            for (const { pattern, prefix } of prefixes)
              if (reaches(reading, prefix)) block(pattern, raw);
        }
      } catch (e) {
        capped(e, raw);
      }
    // zsh's `**/` (Claude Code's Bash runs zsh) matches any folders, and Node's glob finds no
    // dotfile through `**`: judge a `**` word by its text too, wildcards filled in minimally
    // (`~/**/.ssh/id_rsa` is `~/.ssh/id_rsa`) and against protected names, before any walk.
    if (text.includes('**'))
      try {
        for (const alt of new Set(expandBraces(text)))
          file(alt.replace(/\*\*\//g, '').replace(/\*\*|[*?]/g, 'x'), base);
        const hit = globSelects(patterns, text);
        if (hit !== undefined) block(hit, raw);
      } catch (e) {
        capped(e, raw);
      }
    const found = expansions(path, base, rootsOf(base));
    for (const p of found.paths) file(p, base);
    if (found.capped) askGlob(raw);
  };
  // A search of a protected folder, or of one above it with no glob, a `**` glob or a glob naming
  // it, is blocked. Claude Code's native `Read(<pattern>)` deny rules govern Grep and Glob too.
  // shortcut: a folder search is allowed past the protected names it may meet inside, or every search in a repo with a .env would block; upgrade when an agent without native file rules needs it.
  const search = (
    path: string | undefined,
    globs: string[],
    { dot = false, rooted = false, deep = false } = {},
    home = ctx.home,
  ) => {
    const root = path === undefined ? cwd : path.replace(HOME_PREFIX, home);
    file(root);
    const readings = candidates(root, cwd);
    for (const g of globs) {
      // Gemini's and ripgrep's engines read `\` as an escape, and Gemini's `@(…)` groups: the matchers here can't.
      if (/\\|[@!+*?]\(/.test(g)) askGlob(g);
      // An absolute or `~/` glob is its own root. Its literal start is checked, and (dot mode) what it matches.
      const abs = resolve(cwd, root, g.replace(HOME_PREFIX, home));
      file(abs);
      const lead = abs.split('/');
      const wild = lead.findIndex((p) => /[*?[{]/.test(p));
      const start = wild === -1 ? abs : lead.slice(0, wild).join('/') || '/';
      if (wild > 0) file(start);
      // The agent's own tool reads only under its root: a home- or root-anchored folder beside it
      // is judged by the walk alone (by name, `**/*.ts` would select `~/.blockodile/x`); one in it
      // or holding it (`~/**/id_rsa`) by name too. An MCP server's root is its own: every pattern.
      const named = rooted
        ? patterns.filter((pattern) => {
            const prefix = literalPrefix(pattern, ctx.home);
            return (
              prefix === null ||
              [...readings, start].some((r) => within(prefix, r) || within(r, prefix))
            );
          })
        : patterns;
      // `deep`: ripgrep and grep match an include against file names at every depth, and git grep
      // lets `*` cross `/`: `sub/*.local` is walked as `sub/**/*.local`.
      const cut = abs.lastIndexOf('/');
      const walk = deep ? `${abs.slice(0, cut)}/**${abs.slice(cut)}` : abs;
      if (dot && (wild >= 0 || walk !== abs)) {
        const found = expansions(walk, cwd, rootsOf(cwd), true);
        for (const p of found.paths) file(p);
        if (found.capped) askGlob(g);
      }
      try {
        const hit = globSelects(named, g, dot);
        if (hit !== undefined) block(hit, g);
      } catch (e) {
        capped(e, g);
      }
    }
    for (const { pattern, prefix } of prefixes) {
      // Every reading of the root above the folder: `~/r/..` with `r -> /` is `~` and `/`.
      const above = readings.filter((r) => within(prefix, r));
      if (!above.length) continue;
      const entries = globs.length ? folderEntries(prefix) : [];
      try {
        const narrowed = (r: string) => globs.every((g) => narrows(g, r, prefix, entries));
        if (!globs.length || !above.every(narrowed)) block(pattern, above[0]!);
      } catch (e) {
        capped(e, globs.join(' '));
      }
    }
  };

  for (const a of n.actions) {
    if (a.kind === 'command') {
      const parsed = parseCommand(a.command);
      if ('unparsable' in parsed) {
        checks.push({
          decision: 'ask',
          rule: 'shell:unparsable',
          kind: 'command',
          target: head(a.command.trim().split(/\s+/)),
          why: `blockodile: this command can't be read with certainty (${parsed.unparsable})`,
          uncertain: true,
        });
        // Read loosely, a protected file or a blocked command anywhere in it may be real: an ask,
        // not the unparsable warn (`cat .env; case …` must not pass as one).
        const loose = a.command
          .split(/[;&|()\n`]+/)
          .map((s) => s.split(/[\s<>]+/).map((w) => w.replace(/^['"]+|['"]+$/g, '')))
          .map((s) => s.filter(Boolean));
        const from = checks.length;
        const verdict = evaluateCommandSegments(
          policy,
          loose.flatMap((s) => s.map((_, j) => s.slice(j))),
        );
        checks.push({ ...verdict, kind: 'command', target: head(loose[0] ?? []) });
        for (const w of loose.flat())
          for (const home of homes) {
            const { full, suffixes } = wordPaths(w, home, cwd);
            for (const p of [...full, ...(suffixes ?? [])]) word(p, cwd);
          }
        for (const c of checks.splice(from))
          if (c.decision === 'block' || c.decision === 'ask')
            checks.push({ ...c, decision: 'ask', uncertain: true });
        continue;
      }
      const verdict = evaluateCommandSegments(policy, parsed.segments);
      checks.push({
        ...verdict,
        kind: 'command',
        target: head(parsed.segments[0] ?? []),
        uncertain: verdict.decision === 'ask' && !isRuleAsk(policy, parsed.segments),
      });
      if (ctx.run !== null)
        for (const seg of parsed.segments)
          if (
            runsProgram(seg, /^claude$/) &&
            seg.some((raw) => {
              const w = isRunTimeWord(raw) ? raw.slice(1) : raw;
              return (
                w === '--settings' ||
                w.startsWith('--settings=') ||
                w.startsWith('--setting-sources') ||
                w.includes('disableAllHooks') ||
                w.startsWith('CLAUDE_CONFIG_DIR=')
              );
            })
          )
            checks.push({
              decision: 'block',
              rule: 'run:unguarded-claude',
              kind: 'command',
              target: 'claude',
            });
      // Words the shell expands: the parser marks one with an unquoted glob or brace (or `$X`).
      const expanded = new Set(
        parsed.segments.flat().flatMap((w) => (isRunTimeWord(w) ? [w.slice(1)] : [])),
      );
      // Words a program gets as written: quoted, or with nothing for the shell to expand. (A masked
      // command is recorded as written too, and a word's pattern form is in `words` only.)
      const written = new Set(parsed.segments.flat().filter((w) => !expanded.has(w)));
      // A filter, a regex or a body no reader expands is judged as the path it may also be, and
      // so is its pattern form (its glob characters escaped: the shell's reading of a quoted word).
      // A word the parser also lists outside its segments (a redirect's target, `> .en[v]`) is
      // read there as a path or a pattern: each of its own uses lists it once, and its escaped
      // pattern form once.
      const flat = parsed.segments.flat();
      const count = (list: string[], w: string) => list.filter((x) => x === w).length;
      const alone = (w: string) => {
        const n = count(flat, w);
        const e = escapeGlob(w);
        return (
          count(parsed.words, w) === n && (e === w || count(parsed.words, e) === n + count(flat, e))
        );
      };
      const bodies = new Set(
        [...bodyWords(parsed.segments, a.command)].filter((w) => written.has(w) && alone(w)),
      );
      const curlWords = new Set<string>();
      const curlUrls = new Set<string>();
      const uploads = new Set<string>();
      const globoff: string[] = [];
      const outputs = new Set<string>();
      const literals = new Set(bodies);
      for (const seg of parsed.segments) {
        if (!runsProgram(seg, /^curl$/)) continue;
        for (const w of seg) curlWords.add(unmarked(w));
        for (const w of curlInputs(seg, outputs, curlUrls, uploads)) globoff.push(w);
      }
      for (const w of new Set(globoff))
        if (written.has(w) && count(flat, w) === count(globoff, w) && alone(w)) literals.add(w);
      for (const w of [...literals]) literals.add(escapeGlob(w));
      const bases = cdBases(parsed.segments, homes, cwd);
      if (bases === null) askGlob('cd');
      for (const base of bases ?? [cwd])
        for (const w of parsed.words)
          for (const home of homes) {
            const { full, suffixes } = wordPaths(w, home, base);
            const check = (p: string) =>
              literals.has(w) ? file(p, base) : word(p, base, written.has(w));
            // curl globs a file to upload as it does a URL (`-T '.e{n}v'` sends `.env`).
            const upload = (p: string) => {
              if (uploads.has(w) && !literals.has(w) && /[[{]/.test(p))
                try {
                  for (const alt of expandCurlGlob(p)) check(alt);
                } catch (e) {
                  capped(e, p);
                }
            };
            for (const p of full) {
              check(p);
              upload(p);
              // A file URL's scheme and host aren't part of its absolute path.
              if (!curlUrls.has(w) || bodies.has(w)) continue;
              if (literals.has(w) || !/[[{]/.test(p)) {
                if (/^file:\//i.test(p)) uri(p, check);
              } else if (/^file:/i.test(p) || (/^[^:/]*[[{]/.test(p) && p.includes(':')))
                try {
                  // curl expands lists and ranges before decoding percent escapes.
                  for (const alt of expandCurlGlob(p)) {
                    const scheme = /^([^/:]+)(:\/.*)$/s.exec(alt);
                    if (scheme && matchesGlob('file', scheme[1]!.toLowerCase()))
                      uri('file' + scheme[2], check);
                  }
                } catch (e) {
                  capped(e, p);
                }
            }
            const transfer = curlWords.has(w) && CURL_TRANSFER.exec(w);
            if (transfer && transfer[3]) {
              // -oT.env names T.env. Don't reinterpret letters in the output as options.
              const output = outputs.has(w) && written.has(w) && count(flat, w) === 1 && alone(w);
              if (output || transfer[2] === 'T')
                for (const p of wordPaths(transfer[3], home, base).full) {
                  check(p);
                  upload(p);
                }
              if (output) continue;
            }
            if (suffixes === null) askGlob(w);
            // A quoted value is read as written (a long JSON body is one check), through real paths.
            else
              for (const p of suffixes)
                if (expanded.has(w)) word(p, base);
                else file(p, base);
          }
      // By its text, from the folder's real paths: nothing is walked or looked up for each word (a
      // wildcard was the shell's to expand, from the cwd).
      try {
        for (const [from, targets] of linkReads(parsed.segments, homes, bases ?? [cwd]))
          for (const dir of candidates(from, cwd)) for (const w of targets) judge(resolve(dir, w));
      } catch (e) {
        capped(e, 'ln');
      }
    } else if (a.kind === 'file') for (const h of homes) file(a.path.replace(HOME_PREFIX, h));
    else if (a.kind === 'search') for (const h of homes) search(a.path, a.globs, a, h);
    else if (a.kind === 'uri') uri(a.uri);
    else if (a.kind === 'unreadable')
      checks.push({ decision: 'block', rule: a.rule, kind: 'file', target: a.target, why: a.why });
    else if (a.kind === 'mcp')
      checks.push({ ...evaluateMcp(policy, a.server), kind: 'mcp', target: a.server });
  }
  const secrets = evaluateSecrets(policy, n.input);
  checks.push({ ...secrets, kind: 'secret', target: secrets.types[0] ?? '' });
  if (n.model !== undefined)
    checks.push({ ...evaluateModel(policy, n.model), kind: 'model', target: n.model });

  const unattended = ctx.run !== null || n.headless;
  // A command it can't parse is a warn where you are there to see it (logged; your agent's own
  // permissions decide: a prompt on every such command drove people to switch the hook off), and a
  // block where nobody is. What may be a blocked command or a protected file still asks.
  const final = (c: Check): Decision =>
    c.decision !== 'ask'
      ? c.decision
      : unattended
        ? c.uncertain
          ? 'block'
          : policy.agents.unattended.ask
        : c.rule === 'shell:unparsable'
          ? 'warn'
          : ctx.canAsk === false
            ? 'block'
            : 'ask';
  // The strictest wins, the first on a tie; a check with words of its own ("safe to allow if…")
  // gives way to any other as strict, whose Yes those words would not cover.
  const win = checks.reduce((a, b) => {
    const [was, is] = [RANK[final(a)], RANK[final(b)]];
    return is > was || (is === was && a.prompt && !b.prompt) ? b : a;
  });
  const decision = final(win);
  const target = redact(win.target);
  let message = '';
  if (decision === 'ask' && win.prompt) message = win.prompt;
  else if (decision !== 'allow') {
    const whose = ctx.whose ? `${ctx.whose} ` : '';
    message = win.why ?? `blockodile: ${VERB[decision]} ${whose}rule "${win.rule}"`;
    if (win.kind !== 'command' && win.kind !== 'secret' && !win.why) message += `: ${target}`;
    if (win.decision === 'ask' && decision !== 'ask')
      message += unattended
        ? ` (an ask, ${decision === 'block' ? 'blocked' : 'let through'} in an unattended run)`
        : decision === 'block'
          ? " (an ask; this agent can't ask for approval)"
          : '';
  }
  return { decision, rule: win.rule, kind: win.kind, target, snippet: redact(n.input), message };
}

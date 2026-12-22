import { COMMAND_WRAPPERS, isRunTimeWord, RUN_TIME_WORD, RUN_TIME_WORDS } from '@blockodile/core';
import { shQuote } from './agents/quote.js';

/**
 * Finds every simple command a shell string would run, for the policy's prefix rules
 * (`evaluateCommandSegments`) and protected-file checks (`words`). A security control: when it
 * can't be sure, it answers `unparsable`, which the hook turns into an ask.
 */
export type ParsedCommand = { segments: string[][]; words: string[] } | { unparsable: string };

interface Out {
  segments: string[][];
  words: string[];
  /** Wrapper tail words left before the parse gives up (each tail is a copy). */
  budget: number;
}

interface Heredoc {
  delim: string;
  strip: boolean;
  quoted: boolean;
  seg: string[];
  level: number;
  /** A shell in `seg` reads it as its script. */
  script: boolean;
}

/** A redirection: a heredoc (`doc`), a here-string (`text`), or else a file, a dup or `<(…)`. */
interface Redirect {
  fd: number;
  doc?: Heredoc;
  text?: string;
  script?: boolean;
}

/** Per word: core's run-time sentinel, or none for a literal word. */
type Marks = (string | undefined)[];

class Unparsable extends Error {}

const MAX_DEPTH = 5;
const MAX_RUNS = 16;
// eslint-disable-next-line no-control-regex -- finding them is the point
const CONTROL = /[\x00-\x08\x0b-\x1f]/;
const SHELLS = new Set(['bash', 'sh', 'zsh', 'dash', 'ksh', 'ash', 'mksh', 'fish', 'csh', 'tcsh']);
// Builtins that run a script file the way a shell does, in command position only.
const SOURCES = new Set(['source', '.']);
const SHELL_VALUE_OPTIONS = new Set(['--rcfile', '--init-file']);
const ENV_VALUE_OPTIONS = new Set(['--unset', '--chdir']);
const ENV_ASSIGNMENT = /^[A-Za-z_][A-Za-z0-9_]*=/;
const XARGS_VALUE_OPTIONS = new Set([
  ...[...'adEIJLnPRSs'].map((c) => `-${c}`),
  '--arg-file',
  '--delimiter',
  '--max-args',
  '--max-chars',
  '--max-procs',
  '--process-slot-var',
]);
const FIND_ACTIONS = new Set(['-exec', '-execdir', '-ok', '-okdir']);
const WRAPPERS = new Set<string>(COMMAND_WRAPPERS);
const TAIL_BUDGET = 200_000;
const KEYWORDS = new Set(['then', 'do', 'else', 'elif', 'if', 'while', 'until', '!']);
// A compound command's last word: a heredoc on it feeds every command inside.
const CLOSERS = new Set(['done', 'fi', 'esac']);
// A shell script operand that is an fd: `-`, `/dev/stdin`, `/dev/fd/3`, `/proc/self/fd/0`.
const STREAM = /^(?:-|\/dev\/stdin|\/dev\/fd\/(\d+)|\/proc\/self\/fd\/(\d+))$/;
const REDIRECT = /^(?:<<<|<<-|<<|>>|>\||>&|<&|<>|[<>])/;
const ANSI_C: Record<string, string> = {
  a: '\x07',
  b: '\b',
  e: '\x1b',
  E: '\x1b',
  f: '\f',
  n: '\n',
  r: '\r',
  t: '\t',
  v: '\v',
  '\\': '\\',
  "'": "'",
  '"': '"',
  '?': '?',
};

const basename = (w: string) => w.slice(w.lastIndexOf('/') + 1);
// A quoted or escaped character, as a glob pattern writes it: literal, never expanded.
export const escapeGlob = (s: string) => s.replace(/[\\*?[\]{},]/g, '\\$&');

const PRE_WORDS = new Set([...KEYWORDS, '{', '}', '(', 'for', 'case', 'in']);

/**
 * Does one segment run a program named `name` (by basename)? Assignments, keywords and options
 * come before it; after a wrapper every word is a candidate (`timeout 5 x`, an over-match on the
 * safe side). `rg apply_patch src` and `git commit -m "apply_patch"` run something else.
 */
export function runsProgram(seg: string[], name: RegExp): boolean {
  let wrapped = false;
  for (const raw of seg) {
    const w = isRunTimeWord(raw) ? raw.slice(1) : raw;
    if (name.test(basename(w))) return true;
    if (ENV_ASSIGNMENT.test(w) || PRE_WORDS.has(w) || w.startsWith('-')) continue;
    if (WRAPPERS.has(basename(w))) wrapped = true;
    else if (!wrapped) return false;
  }
  return false;
}

export function parseCommand(command: string): ParsedCommand {
  const out: Out = { segments: [], words: [], budget: TAIL_BUDGET };
  try {
    parse(command, 0, out);
    return { segments: out.segments, words: out.words };
  } catch (e) {
    if (e instanceof Unparsable) return { unparsable: e.message };
    throw e;
  }
}

/**
 * A `{` with a `,` or `..` anywhere before its matching `}`, nested groups included: the shell
 * expands `{x{y},.env}`.
 */
function bracesExpand(bare: string): boolean {
  // Per open `{`: whether a `,` or `..` has been seen inside it.
  const open: boolean[] = [];
  for (let i = 0; i < bare.length; i++) {
    const c = bare[i];
    if (c === '{') open.push(false);
    else if (c === '}' && open.length) {
      if (open.pop()) return true;
    } else if (open.length && (c === ',' || bare.startsWith('..', i))) open[open.length - 1] = true;
  }
  return false;
}

function checkDepth(depth: number): void {
  if (depth > MAX_DEPTH) throw new Unparsable(`nested more than ${MAX_DEPTH} deep`);
}

// A word whose value exists only at run time ($X, $(…), a backtick, a glob, a brace expansion) goes into a masked copy of its command as core's RUN_TIME_WORDS (unquoted: it splits) or RUN_TIME_WORD (double-quoted: one word) followed by its text, so core asks when a rule needs it to match; the command also goes in as written, so a written match (`$HOME/bin/git push`) blocks. `words` gets the text, and for a word with quoted glob or brace characters also the pattern form (`{x\{y,.env}`), so a quoted `{` stays literal.
// shortcut: runners such as `parallel` and `python -c`, and a pipe into `sudo -s`, `su` or a later command of a group or loop body, are not seen; add a runner to `expand` when a policy needs it.
/**
 * `substitutionsOnly`: `src` is an unquoted heredoc body, where only `$(…)` and backticks run.
 * `piped`: `src` runs with a pipe on its stdin, so a shell in it may run what the pipe carries.
 */
function parse(
  src: string,
  depth: number,
  out: Out,
  { substitutionsOnly = false, piped = false } = {},
): void {
  if (CONTROL.test(src)) throw new Unparsable('control character');
  let i = 0;
  const heredocs: Heredoc[] = [];

  // After a newline: the bodies of the heredocs opened on that line. Inside `$(…)` (`nested`), a
  // terminator directly followed by `)` also ends one.
  const readHeredocs = (nested: boolean) => {
    for (const doc of heredocs.splice(0)) {
      const start = i;
      let end = -1;
      while (end < 0 && i < src.length) {
        const nl = src.indexOf('\n', i);
        const lineEnd = nl < 0 ? src.length : nl;
        const line = src.slice(i, lineEnd);
        const text = doc.strip ? line.replace(/^\t+/, '') : line;
        if (text === doc.delim) [end, i] = [i, lineEnd + 1];
        else if (nested && text.startsWith(`${doc.delim})`))
          [end, i] = [i, lineEnd - text.length + doc.delim.length];
        else i = lineEnd + 1;
      }
      if (end < 0) throw new Unparsable('unclosed heredoc');
      const body = src.slice(start, end);
      // A shell runs its heredoc as a script; unquoted, the outer shell expands it first.
      if (doc.script)
        parse(
          doc.quoted
            ? body
            : body.replace(/\\([$`\\\n])/g, (_, c: string) => (c === '\n' ? '' : c)),
          doc.level + 1,
          out,
        );
      else if (doc.seg.length === 0 || CLOSERS.has(doc.seg[0]!))
        throw new Unparsable('heredoc into a compound command');
      else if (!doc.quoted) parse(body, doc.level + 1, out, { substitutionsOnly: true });
    }
  };

  /**
   * Reads commands to the end of `src`, or through the `)` that closes this level (then returns
   * true). `inherits`: this level's stdin is a pipe (a subshell or substitution in a piped
   * command), so every command in it gets the pipe check.
   */
  const list = (level: number, closes: boolean, inherits: boolean): boolean => {
    checkDepth(level);
    let seg: string[] = [];
    // Per word of `seg`: the run-time sentinel (none: literal).
    let segMask: Marks = [];
    let word = '';
    // The word as a glob pattern: quoted and escaped characters escaped.
    let pattern = '';
    let inWord = false;
    // Some part of the word was quoted or escaped.
    let quoted = false;
    // The word holds an expansion (`$X`, `$(…)`, a backtick); `splits`: an unquoted one.
    let expanded = false;
    let splits = false;
    // The word's unquoted literal characters, for globs and brace expansion.
    let bare = '';
    // Inside "…", where an expansion does not split.
    let inQuotes = false;
    let piped = inherits;
    let redirects: Redirect[] = [];
    // The redirection whose target is the next word.
    let redirect: { fds: number[]; op: string } | undefined;

    const finishSegment = () => {
      const segRedirects = redirects;
      redirects = [];
      const strings = segRedirects.filter((r) => r.text !== undefined);
      if (seg.length === 0) {
        if (strings.length > 0) throw new Unparsable('here-string into a compound command');
        return;
      }
      const fds = scriptFds(seg, segMask);
      // What a shell, or a program known only at run time, reads from a pipe can't be seen.
      if (piped && (fds.size > 0 || hidesProgram(seg, segMask)))
        throw new Unparsable('pipe into a shell');
      // A file, a dup or `<(…)` on the fd a shell reads its script from hides the script, and so
      // does an fd named but not given (`bash /dev/fd/3`).
      for (const [fd, named] of fds) {
        const on = segRedirects.filter((r) => r.fd === fd);
        if (on.some((r) => !r.doc && r.text === undefined) || (named && on.length === 0))
          throw new Unparsable('shell runs a script from a stream');
      }
      // zsh joins every input on one fd (MULTIOS): every heredoc and here-string of a segment that
      // runs a shell is read as script, whatever its fd. Over-matching is the safe side.
      if (fds.size > 0)
        for (const r of segRedirects) {
          r.script = true;
          if (r.doc) r.doc.script = true;
        }
      if (CLOSERS.has(seg[0]!) && strings.some((r) => !r.script))
        throw new Unparsable('here-string into a compound command');
      for (const w of seg) out.words.push(w);
      expand(seg, segMask, level, out, piped);
      for (const r of strings) if (r.script) parse(r.text!, level + 1, out);
      piped = inherits;
      seg = [];
      segMask = [];
    };
    const endWord = () => {
      if (!inWord) return;
      if (redirect?.op === '<<' || redirect?.op === '<<-') {
        const doc = {
          delim: word,
          strip: redirect.op === '<<-',
          quoted,
          seg,
          level,
          script: false,
        };
        heredocs.push(doc);
        redirects.push({ fd: redirect.fds[0]!, doc });
      } else if (redirect) {
        out.words.push(word);
        if (pattern !== word) out.words.push(pattern);
        const text = redirect.op === '<<<' ? word : undefined;
        for (const fd of redirect.fds) redirects.push({ fd, text });
      }
      // The braces of a group (`{ …; }`, `f() {`, `function f {`) are not words: a bare `{` ends
      // the command before it, a bare `}` at a command's start is dropped.
      else if (!quoted && word === '{') finishSegment();
      else if (!quoted && (word === 'case' || word === 'esac') && seg.every(beforeKeyword))
        throw new Unparsable('case statement');
      else if (quoted || word !== '}' || seg.length > 0) {
        seg.push(!quoted && /^=./.test(word) ? word.slice(1) : word); // zsh runs `=git` as git
        if (pattern !== word) out.words.push(pattern);
        const glob = /[*?[]/.test(bare) || bracesExpand(bare);
        segMask.push(
          expanded || glob ? (splits || glob ? RUN_TIME_WORDS : RUN_TIME_WORD) : undefined,
        );
      }
      word = '';
      pattern = '';
      inWord = false;
      quoted = false;
      expanded = false;
      splits = false;
      bare = '';
      redirect = undefined;
    };
    const endSegment = () => {
      endWord();
      redirect = undefined;
      finishSegment();
    };
    // An expansion in the word: unquoted, it splits.
    const expansion = () => {
      expanded = true;
      if (!inQuotes) splits = true;
    };
    // `$(…)`, `<(…)`, `>(…)`: their commands are segments, their text stays in the word.
    const substitution = (opener: string): string => {
      const start = i;
      i += opener.length;
      if (!list(level + 1, true, piped)) throw new Unparsable(`unclosed ${opener}`);
      return src.slice(start, i);
    };
    const backtick = (): string => {
      expansion();
      let inner = '';
      let j = i + 1;
      while (src[j] !== '`') {
        if (j >= src.length) throw new Unparsable('unclosed backtick');
        const n = src[j + 1];
        if (src[j] === '\\' && n !== undefined && '$`\\'.includes(n)) {
          inner += n;
          j += 2;
        } else inner += src[j++];
      }
      const text = src.slice(i, j + 1);
      i = j + 1;
      parse(inner, level + 1, out, { piped });
      return text;
    };
    // `$((…))`, `((…))` and `$[…]` run nothing, and their `<<` is a shift, not a heredoc. Returns
    // the index after the closer, or -1 when a lone `)` shows that `((` opened two subshells.
    const arithmeticEnd = (opener: string, closer: string): number => {
      const start = i + opener.length;
      let depth = 0;
      for (let j = start; j < src.length; j++) {
        if (src[j] === opener.at(-1)) depth++;
        else if (src[j] !== closer[0]) continue;
        else if (depth > 0) depth--;
        else if (!src.startsWith(closer, j)) return -1;
        // The scan ignores quotes, so a span holding one (or a command) may not be arithmetic.
        else if (/[`'";|&\n]|\$\(/.test(src.slice(start, j)))
          throw new Unparsable(`quote, operator or command inside ${opener}…${closer}`);
        else return j + closer.length;
      }
      throw new Unparsable(`unclosed ${opener}`);
    };
    // A "…" string, or (`inQuotes` false) an unquoted heredoc body: only `$`, backticks and `\`
    // are special there.
    const doubleQuoted = (closed = true): string => {
      let s = '';
      if (closed) i++;
      inQuotes = closed;
      for (;;) {
        const c = src[i];
        const n = src[i + 1];
        if (c === undefined || (c === '\\' && n === undefined)) {
          if (closed) throw new Unparsable('unclosed double quote');
          return s;
        }
        if (c === '"' && closed) {
          i++;
          inQuotes = false;
          return s;
        }
        if (c === '\\') {
          if (n !== '\n') s += '$`"\\'.includes(n!) ? n : c + n;
          i += 2;
        } else if (c === '`') s += backtick();
        else if (c === '$' && n === '(') s += dollar();
        else {
          if (c === '$' && n !== undefined && /[\w{@*#?$!-]/.test(n)) expansion();
          s += c;
          i++;
        }
      }
    };
    const dollar = (): string => {
      const n = src[i + 1];
      const start = i;
      // `$X`, `${…}`, `$(…)`, `$((…))`, `$[…]`, `$@`…; not `$'…'`, `$"…"` or a lone `$`.
      if (n !== undefined && /[\w{@*#?$!([-]/.test(n)) expansion();
      const end =
        n === '(' && src[i + 2] === '('
          ? arithmeticEnd('$((', '))')
          : n === '['
            ? arithmeticEnd('$[', ']')
            : -1;
      if (end >= 0) {
        i = end;
        return src.slice(start, end);
      }
      if (n === '(') return substitution('$(');
      if (n === '"') {
        i++;
        return doubleQuoted();
      }
      if (n === "'") {
        let j = i + 2;
        while (j < src.length && src[j] !== "'") j += src[j] === '\\' ? 2 : 1;
        if (j >= src.length) throw new Unparsable('unclosed single quote');
        const body = src.slice(i + 2, j);
        i = j + 1;
        return decodeAnsiC(body);
      }
      i++;
      return '$';
    };

    if (substitutionsOnly && level === depth) {
      doubleQuoted(false);
      return false;
    }
    while (i < src.length) {
      const c = src[i]!;
      const n = src[i + 1];
      if (c === ' ' || c === '\t') {
        endWord();
        i++;
      } else if (c === '\n') {
        endSegment();
        i++;
        readHeredocs(closes);
      } else if (c === '#' && !inWord) {
        while (i < src.length && src[i] !== '\n') i++;
      } else if (c === ';') {
        endSegment();
        i++;
      } else if (c === '&' && n === '>') {
        endWord();
        i += src[i + 2] === '>' ? 3 : 2;
        redirect = { fds: [1, 2], op: '&>' };
      } else if (c === '&' || c === '|') {
        endSegment();
        i += n === '&' || (c === '|' && n === '|') ? 2 : 1;
        piped = (c === '|' && n !== '|') || inherits;
      } else if (c === '(') {
        // `f()` defines a function; any other `(` inside a word is a zsh glob qualifier, which can
        // run code (`*(e:'cmd':)`).
        if (inWord && (quoted || n !== ')' || !/^[\w.:-]+$/.test(word)))
          throw new Unparsable('( inside a word');
        endSegment(); // `f()`: the body that follows is a command of its own
        const end = n === '(' ? arithmeticEnd('((', '))') : -1;
        if (end >= 0) i = end;
        else {
          i++;
          if (!list(level + 1, true, piped)) throw new Unparsable('unclosed (');
        }
      } else if (c === ')') {
        if (!closes) throw new Unparsable('unmatched )');
        endSegment();
        i++;
        return true;
      } else if ((c === '<' || c === '>') && n === '(') {
        endWord();
        word = substitution(c + n);
        pattern = escapeGlob(word);
        // One word (a /dev/fd path), known only at run time.
        expanded = true;
        inWord = true;
      } else if (c === '<' || c === '>') {
        // `2>file`: an unquoted all-digit word right before the operator is the fd, not an argument.
        const isFd = inWord && !quoted && /^\d+$/.test(word);
        const fd = isFd ? Number(word) : c === '<' ? 0 : 1;
        if (isFd) inWord = false;
        endWord();
        word = '';
        pattern = '';
        const op = REDIRECT.exec(src.slice(i, i + 3))![0];
        i += op.length;
        redirect = { fds: [fd], op };
      } else if (c === '\\') {
        if (n === undefined) throw new Unparsable('trailing backslash');
        if (n !== '\n') {
          word += n;
          pattern += escapeGlob(n);
          inWord = quoted = true;
        }
        i += 2;
      } else if (c === "'") {
        const end = src.indexOf("'", i + 1);
        if (end < 0) throw new Unparsable('unclosed single quote');
        word += src.slice(i + 1, end);
        pattern += escapeGlob(src.slice(i + 1, end));
        inWord = quoted = true;
        i = end + 1;
      } else if (c === '"' || c === '`' || c === '$') {
        const lit = c === '"' || (c === '$' && (n === "'" || n === '"'));
        if (lit) quoted = true;
        const part = c === '"' ? doubleQuoted() : c === '`' ? backtick() : dollar();
        word += part;
        pattern += lit ? escapeGlob(part) : part;
        inWord = true;
      } else {
        word += c;
        pattern += c;
        bare += c;
        inWord = true;
        i++;
      }
    }
    if (closes) return false;
    endSegment();
    return false;
  };

  list(depth, false, piped);
  if (heredocs.length > 0) throw new Unparsable('unclosed heredoc');
}

function decodeAnsiC(body: string): string {
  const decoded = body.replace(
    /\\(?:x([0-9a-fA-F]{1,2})|u([0-9a-fA-F]{1,4})|U([0-9a-fA-F]{1,8})|([0-7]{1,3})|c(.)|(.))/gs,
    (m, x?: string, u?: string, U?: string, oct?: string, ctl?: string, ch?: string) => {
      if (ctl !== undefined) return String.fromCharCode(ctl.charCodeAt(0) & 0x1f);
      if (ch !== undefined) return ANSI_C[ch] ?? m;
      const hex = x ?? u ?? U;
      const cp = hex === undefined ? parseInt(oct!, 8) : parseInt(hex, 16);
      if (cp > 0x10ffff) throw new Unparsable("invalid escape in $'…'");
      return String.fromCodePoint(cp);
    },
  );
  const text = decoded.split('\0')[0]!; // the shell cuts the string at a NUL
  if (text.includes(RUN_TIME_WORDS)) throw new Unparsable('control character'); // core's sentinel
  return text;
}

// Only flags without operands can precede the command flag in a short option group.
const COMMAND_FLAGS = {
  fish: /^-[ilnNPS]*[cC](.*)$/s,
  su: /^-[flmpPT]*c(.*)$/s,
  script: /^-[adefqr]*c(.*)$/s,
};
const FISH_VALUE_OPTIONS = new Set([
  '-C',
  '--init-command',
  '-d',
  '--debug',
  '-o',
  '--debug-output',
  '-p',
  '--profile',
  '--profile-startup',
  '-f',
  '--features',
  '-D',
  '--debug-stack-frames',
]);

// Limit the runner scan to the actual command when a wrapper's operands
// are known. With unfamiliar options keep the conservative scan of every tail.
const wrapperValues: Record<string, RegExp> = {
  sudo: /^(-[ugChprtUDR]|--(user|group|close-from|host|prompt|role|type|other-user|chdir|chroot))$/,
  time: /^(-[fo]|--format|--output)$/,
  timeout: /^(-[ks]|--kill-after|--signal)$/,
  env: /^(-[uC]|--unset|--chdir)$/,
  nice: /^(-n|--adjustment)$/,
  exec: /^-a$/,
  nohup: /^$/,
  command: /^$/,
};
function wrappedCommand(seg: string[], marks: Marks, at: number, name: string): number {
  if (!Object.hasOwn(wrapperValues, name)) return seg.length;
  let i = at + 1;
  while (i < seg.length) {
    const opt = seg[i]!;
    if (opt === '--') {
      i++;
      break;
    }
    if (!opt.startsWith('-')) break;
    if (wrapperValues[name]!.test(opt)) i++;
    else if (!/^--[^=]+=/.test(opt)) {
      if (
        !(name === 'sudo' && /^-[AbEHiklnPSvV]+$/.test(opt)) &&
        !(name === 'time' && /^-[apv]+$/.test(opt))
      )
        return seg.length;
    }
    i++;
  }
  if (name === 'timeout') i++;
  while (i < seg.length && ENV_ASSIGNMENT.test(seg[i]!)) i++;
  // A computed word could expand to a wrapper or additional options.
  for (let j = at + 1; j <= i; j++) if (marks[j] !== undefined) return seg.length;
  return i;
}

// watch normally joins its operands for sh. With -x it executes the argv directly.
function watchInput(seg: string[], at: number) {
  let exec = false;
  for (; at < seg.length; at++) {
    const w = seg[at]!;
    if (w === '--') return { at: at + 1, exec };
    if (!w.startsWith('-')) break;
    if (w.startsWith('--')) {
      exec ||= w === '--exec';
      if (w === '--interval' || w === '--equexit') at++;
    } else {
      const flags = w.slice(1).split(/[nq]/, 1)[0]!;
      exec ||= flags.includes('x');
      // -n and -q consume the next word unless the number is attached.
      if (/^[^nq]*[nq]$/.test(w)) at++;
    }
  }
  return { at, exec };
}

/**
 * Records a segment, then the commands it runs through a shell string, eval, env -S, xargs or
 * find. `seg` holds the words as written, `marks` the run-time sentinel of each word that has one.
 * Each command is recorded masked and, when that differs, as written.
 */
function expand(seg: string[], marks: Marks, depth: number, out: Out, piped: boolean): void {
  // An assignment's value does not change which command runs, so core's unwrap still strips it.
  const masked = seg.map((w, x) => (marks[x] && !ENV_ASSIGNMENT.test(w) ? marks[x] + w : w));
  const both = (a: number, b: number) => {
    record(masked.slice(a, b), out);
    if (masked.slice(a, b).some((w, x) => w !== seg[a + x])) record(seg.slice(a, b), out);
  };
  both(0, seg.length);
  // The last word built at run time, an assignment's value included: past k, k's text holds one.
  const lastRunTime = marks.findLastIndex((m) => m !== undefined);
  const head = commandHead(seg, marks);
  let runs = 0;
  let through = head;
  const starts = new Set<number>();
  const readString = (at: number, command = seg[at]) => {
    if (marks[at] !== undefined) throw new Unparsable('-c string built at run time');
    if (command !== undefined) parse(command, depth + 1, out, { piped });
  };
  let reparsed = false;
  // Every word, not only the first: wrappers come first (`sudo`, `timeout 5`, `docker exec x`),
  // and a runner name may be only an argument (`--name find`).
  for (let k = 0; k < seg.length; k++) {
    const name = basename(seg[k]!);
    const program = k <= through || starts.has(k);
    if (program && WRAPPERS.has(name) && through < seg.length)
      through = Math.max(through, wrappedCommand(seg, marks, k, name));
    if (program && name === 'watch') {
      if (++runs > MAX_RUNS) throw new Unparsable('too many command runners');
      const { at, exec } = watchInput(seg, k + 1);
      if (exec) {
        starts.add(at);
        both(at, seg.length);
        continue;
      }
      if (lastRunTime >= at) throw new Unparsable('watch command built at run time');
      parse(seg.slice(at).join(' '), depth + 1, out, { piped });
      if (k === head) return;
      continue;
    }
    // su accepts options after the login name. Fish accepts several command strings.
    if (!program && (name === 'fish' || name === 'csh' || name === 'tcsh')) continue;
    if (program && (name === 'su' || name === 'script' || name === 'fish')) {
      if (++runs > MAX_RUNS) throw new Unparsable('too many command runners');
      let file = false;
      let options = true;
      for (let j = k + 1; j < seg.length; j++) {
        const w = seg[j]!;
        if (options && w === '--' && name !== 'su') {
          options = false;
          continue;
        }
        if (options && w.startsWith('-') && w !== '-') {
          const short = COMMAND_FLAGS[name].exec(w);
          if (short?.[1]) readString(j, short[1]);
          else if (
            short ||
            w === '--command' ||
            w === '--session-command' ||
            (name === 'fish' && w === '--init-command')
          )
            readString(++j);
          else if (/^--(command|session-command|init-command)=/.test(w))
            readString(j, w.slice(w.indexOf('=') + 1));
          else if (name === 'script' && /^-[adeFkqr]*t$/.test(w)) j++;
          else if (name === 'fish' && FISH_VALUE_OPTIONS.has(w)) j++;
          continue;
        }
        if (name === 'fish') break;
        // BSD script takes a log file followed by argv. Leave the child's options to it.
        if (name === 'script') {
          if (file) {
            starts.add(j);
            both(j, seg.length);
            break;
          }
          file = true;
        }
      }
      continue;
    }
    // A run-time program word may be a shell too (`$SHELL -c '…'`).
    if (SHELLS.has(name) || isRunTimeWord(masked[k])) {
      const { command, at } = shellInput(seg, k + 1);
      if (command === undefined) continue;
      readString(at, command);
    } else if (name === 'eval') {
      // A builtin, so it runs only in command position: as an argument (`grep -rn eval $DIR`) it is
      // a word. Its rest is re-parsed once either way, over-matching, and the scan goes on, since
      // the joined words have lost their quoting.
      if (lastRunTime > k) {
        if (k <= head) throw new Unparsable('eval of text built at run time');
      } else if (!reparsed) {
        reparsed = true;
        parse(seg.slice(k + 1).join(' '), depth + 1, out, { piped });
      }
    } else if (name === 'env') {
      const s = envSplitString(seg, k + 1);
      if (s === undefined) continue;
      if (lastRunTime > k) throw new Unparsable('env of text built at run time');
      // Its string is made of the rest of the line, so parsing it covers every later word.
      return parse(s, depth + 1, out, { piped });
    } else if (name === 'xargs' || name === 'find') {
      // Each copies a tail of the segment: a cap keeps that linear.
      if (++runs > MAX_RUNS) throw new Unparsable(`more than ${MAX_RUNS} xargs and find`);
      const spans =
        name === 'xargs' ? [[xargsCommandStart(seg, k + 1), seg.length]] : findCommands(seg, k + 1);
      // Only recorded: this loop scans their words too.
      for (const [a, b] of spans)
        if (b! > a!) {
          starts.add(a!);
          both(a!, b!);
        }
    }
  }
}

/**
 * Adds a command, and when its program (after assignments and keywords) is a wrapper, every tail
 * after the wrapper: `timeout 5 git push` holds `git push` whatever the wrapper's options are.
 * Over-matching (`timeout 5 echo git push` matches `git push`) is the safe side.
 */
function record(cmd: string[], out: Out): void {
  out.segments.push(cmd);
  let k = 0;
  while (k < cmd.length && (ENV_ASSIGNMENT.test(cmd[k]!) || KEYWORDS.has(cmd[k]!))) k++;
  if (k >= cmd.length || isRunTimeWord(cmd[k]) || !WRAPPERS.has(basename(cmd[k]!))) return;
  // Every tail is checked, so the work is quadratic: past the budget it asks rather than cut.
  const m = cmd.length - k - 1;
  out.budget -= (m * (m + 1)) / 2;
  if (out.budget < 0) throw new Unparsable('command too large');
  for (let j = k + 1; j < cmd.length; j++) out.segments.push(cmd.slice(j));
}

/**
 * How many leading words may only set up the command: keywords, assignments, precommand modifiers,
 * wrappers and their options (`repeat`'s count too), or a run-time word that may be one
 * (`"$X" eval …`).
 */
function commandHead(seg: string[], marks: Marks): number {
  let h = 0;
  while (h < seg.length && (marks[h] !== undefined || beforeKeyword(seg[h]!)))
    h += basename(seg[h]!) === 'repeat' ? 2 : 1;
  return h;
}

/** The program is a run-time word, or a run-time word comes behind a wrapper (`sudo -u root $SH`). */
function hidesProgram(seg: string[], marks: Marks): boolean {
  const p = seg.findIndex((w) => !ENV_ASSIGNMENT.test(w) && !KEYWORDS.has(w));
  return (
    p >= 0 &&
    (marks[p] !== undefined || beforeKeyword(seg[p]!)) &&
    marks.some((m, x) => x >= p && m !== undefined)
  );
}

/** What the shell word before `from` runs: its `-c` string (at `at`), or its script operand (none: stdin). */
function shellInput(
  seg: string[],
  from: number,
): { command?: string; at: number; script?: string; stdin: boolean } {
  const fish = basename(seg[from - 1]!) === 'fish';
  let c = false;
  let s = false;
  let j = from;
  let dash = false;
  for (; j < seg.length; j++) {
    const w = seg[j]!;
    if (w === '--' || w === '-') {
      dash = w === '-';
      j++;
      break;
    }
    if (!/^[-+]/.test(w)) break;
    if (fish) {
      const match = /^(?:--command=|-[ilnNPS]*c)(.*)$/s.exec(w);
      if (match?.[1]) return { at: j, stdin: false, command: match[1] };
      if (match || w === '--command') return { at: j + 1, stdin: false, command: seg[j + 1] };
    }
    if (fish && FISH_VALUE_OPTIONS.has(w)) j++;
    else if (SHELL_VALUE_OPTIONS.has(w)) j++;
    else if (!w.startsWith('--')) {
      c ||= w.includes('c');
      s ||= w.includes('s');
      if (/[oO]$/.test(w)) j++; // `-o pipefail`, `-eo pipefail`
    }
  }
  if (c) return { command: seg[j], at: j, stdin: false };
  const script = seg[j] ?? (dash ? '-' : undefined);
  return { at: j, script, stdin: s || script === undefined };
}

/**
 * The fds the segment's shells read their script from, each with whether it was named (`-`,
 * `/dev/stdin`, `/dev/fd/N`) rather than implied (no script operand, `-s`).
 */
function scriptFds(seg: string[], marks: Marks): Map<number, boolean> {
  const fds = new Map<number, boolean>();
  const head = commandHead(seg, marks);
  let through = head;
  seg.forEach((w, k) => {
    const name = basename(w);
    if (k <= through && ['find', 'xargs', 'script', 'watch'].includes(name)) through = seg.length;
    if (k <= through && WRAPPERS.has(name) && through < seg.length)
      through = Math.max(through, wrappedCommand(seg, marks, k, name));
    if (k > through && ['fish', 'csh', 'tcsh'].includes(name)) return;
    if (!SHELLS.has(name) && !(SOURCES.has(w) && k <= head)) return;
    const { command, script, stdin } = shellInput(seg, k + 1);
    if (command !== undefined) return;
    if (stdin) return void fds.set(0, fds.get(0) ?? false);
    const m = STREAM.exec(script!);
    if (m) return void fds.set(Number(m[1] ?? m[2] ?? 0), true);
    // Another process's fd, or the output of `<(…)`: out of sight.
    if (/^<\(|^\/proc\/[^/]+\/fd\//.test(script!))
      throw new Unparsable('shell runs a script from a stream');
    // shortcut: a script file (`bash scripts/test.sh`) runs unread (asking on every one would be noise; native deny rules are the backstop); upgrade when a policy needs scripts read.
  });
  return fds;
}

/** May come before `case` in command position. */
const beforeKeyword = (w: string) =>
  KEYWORDS.has(w) || WRAPPERS.has(basename(w)) || w.startsWith('-') || ENV_ASSIGNMENT.test(w);

/** `env -S s args…` runs `s` split into words, then args: returned as one string to parse. */
function envSplitString(seg: string[], from: number): string | undefined {
  for (let j = from; j < seg.length; j++) {
    const w = seg[j]!;
    let s: string | undefined;
    let rest = j + 1;
    if (w === '--split-string') [s, rest] = [seg[j + 1], j + 2];
    else if (w.startsWith('--split-string=')) s = w.slice('--split-string='.length);
    else if (ENV_VALUE_OPTIONS.has(w)) j++;
    else if (/^-[^-]/.test(w)) {
      // A cluster of short options: `-iS 'cmd'`, `-Scmd`, `-u NAME`.
      for (let p = 1; p < w.length; p++) {
        if (w[p] === 'S') {
          [s, rest] = p + 1 < w.length ? [w.slice(p + 1), j + 1] : [seg[j + 1], j + 2];
          break;
        }
        if ('uCPLU'.includes(w[p]!)) {
          if (p === w.length - 1) j++;
          break;
        }
      }
    } else if (!w.startsWith('-') && !ENV_ASSIGNMENT.test(w)) return undefined;
    if (s !== undefined) return [s, ...seg.slice(rest).map(shQuote)].join(' ');
  }
  return undefined;
}

function xargsCommandStart(seg: string[], from: number): number {
  let j = from;
  while (seg[j]?.startsWith('-')) {
    const w = seg[j++]!;
    if (w === '--') break;
    if (XARGS_VALUE_OPTIONS.has(w)) j++;
  }
  return j;
}

/** Where the commands of `-exec cmd … ;` (or `{} +`), `-execdir`, `-ok`, `-okdir` start and end. */
function findCommands(seg: string[], from: number): [number, number][] {
  const spans: [number, number][] = [];
  for (let j = from; j < seg.length; j++) {
    if (!FIND_ACTIONS.has(seg[j]!)) continue;
    const start = ++j;
    while (j < seg.length && seg[j] !== ';' && !(seg[j] === '+' && seg[j - 1] === '{}')) j++;
    spans.push([start, j]);
  }
  return spans;
}

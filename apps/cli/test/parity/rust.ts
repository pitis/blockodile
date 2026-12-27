import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const built = (name: string) =>
  fileURLToPath(new URL(`../../rust/target/release/${name}`, import.meta.url));

// Half of a surrogate pair is U+FFFD in Rust.
const json = (v: unknown) =>
  (JSON.stringify(v) ?? 'null').replace(/\\\\|\\ud[89a-f][0-9a-f]{2}/g, (m) =>
    m === '\\\\' ? m : '\ufffd',
  );

type Answer = { ok: unknown } | { error: string };
type Call = { line: string; expected: Answer };

/** By its line: a call repeated (to time it) is compared once. */
let queue = new Map<string, Call>();
let differences: string[] = [];

/** Rust's answers to calls, one JSON line each. */
export function ask(lines: string[]): Answer[] {
  const r = spawnSync(built('examples/batch'), {
    input: lines.join('\n') + '\n',
    encoding: 'utf8',
    maxBuffer: 2 ** 30,
  });
  const answers = (r.stdout ?? '').split('\n').filter(Boolean);
  if (r.status !== 0 || answers.length !== lines.length)
    throw new Error(
      `Rust answered ${answers.length} of ${lines.length} calls (${r.signal ?? r.status}): ${r.error ?? r.stderr}`,
    );
  return answers.map((a) => JSON.parse(a));
}

const short = (s: string) => (s.length > 1500 ? `${s.slice(0, 1500)}… (${s.length})` : s);

/** Objects with their keys in order, so two equal answers read the same. */
function sorted(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(sorted);
  if (typeof v !== 'object' || v === null) return v;
  return Object.fromEntries(
    Object.entries(v)
      .sort(([a], [b]) => (a < b ? -1 : 1))
      .map(([k, x]) => [k, sorted(x)]),
  );
}

function check(calls: Call[]): void {
  if (calls.length === 0) return;
  const answers = ask(calls.map((c) => c.line));
  for (const [i, { line, expected }] of calls.entries()) {
    // An error is an error, whatever its words (the hook's own are compared in `compareHook`).
    const [ts, rust] = [expected, answers[i]!].map((a) =>
      json('error' in a ? { error: true } : sorted(a)),
    );
    if (ts !== rust)
      differences.push(
        `${short(line)}\n  TypeScript: ${short(json(expected))}\n  Rust:       ${short(json(answers[i]))}`,
      );
  }
}

/**
 * `fn`, whose every call Rust must answer the same. `now`: it reads the disk, so Rust is asked before
 * the test goes on; the rest are asked together when it ends. `args` and `result`: what is compared (an
 * Error is what Rust must fail on).
 */
export function same<A extends unknown[], R>(
  name: string,
  fn: (...args: A) => R,
  {
    now = false,
    args = (...a: A): unknown[] => a,
    result = (r: R): unknown => r,
  }: { now?: boolean; args?: (...a: A) => unknown[]; result?: (r: R) => unknown } = {},
): (...args: A) => R {
  return (...a) => {
    const line = json([name, ...args(...a)]);
    const done = (expected: Answer) => {
      const call = { line, expected };
      if (now) check([call]);
      else queue.set(line, call);
    };
    let r: R;
    try {
      r = fn(...a);
    } catch (e) {
      done({ error: e instanceof Error ? e.message : String(e) });
      throw e;
    }
    const compared = result(r);
    done(compared instanceof Error ? { error: compared.message } : { ok: compared });
    return r;
  };
}

/** A call and TypeScript's answer to it. */
export type Compared = { call: unknown[] } & Answer;

/** The differences among many calls, asked at once. */
export function compareAll(cases: Compared[]): string[] {
  check(cases.map(({ call, ...expected }) => ({ line: json(call), expected: expected as Answer })));
  const found = differences;
  differences = [];
  return found;
}

/** Leaves out what was not compared yet. */
export function forget(): void {
  queue = new Map();
  differences = [];
}

/** The differences found since the last call. */
export function settle(): string[] {
  const calls = [...queue.values()];
  queue = new Map();
  check(calls);
  const found = differences;
  differences = [];
  return found;
}

export type Run = { status: number | null; stdout: string; stderr: string; log: unknown[] };

/** The decision log's lines, without their times. */
export function readLog(dir: string): unknown[] {
  const file = join(dir, 'decisions.jsonl');
  if (!existsSync(file)) return [];
  return readFileSync(file, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((l) => ({ ...JSON.parse(l), at: '' }));
}

/** A copy of the CLI's folder, for Rust's own run of a hook. */
export function copyHome(home: string): string {
  const copy = mkdtempSync(join(tmpdir(), 'blockodile-parity-'));
  if (existsSync(home)) cpSync(home, copy, { recursive: true });
  return copy;
}

/** Rust's hook, run as an agent runs it, in `copy`, which it removes. */
export function runHook(
  argv: string[],
  input: Buffer,
  env: Record<string, string | undefined>,
  copy: string,
  home: string,
): Run {
  try {
    const r = spawnSync(built('blockodile'), ['hook', ...argv], {
      input,
      env: { ...env, BLOCKODILE_HOME: copy },
      encoding: 'utf8',
    });
    const told = (s: string) => s.replaceAll(copy, home);
    return { status: r.status, stdout: told(r.stdout), stderr: told(r.stderr), log: readLog(copy) };
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
}

export function compareHook(what: string, ts: Run, rust: Run): void {
  // The system's own words for a file it can't read differ.
  const plain = (r: Run) =>
    json(sorted({ ...r, stderr: r.stderr.replace(/(rules can't be read \().*(\)\.)/, '$1$2') }));
  if (plain(ts) !== plain(rust))
    differences.push(
      `hook ${short(what)}\n  TypeScript: ${short(json(ts))}\n  Rust:       ${short(json(rust))}`,
    );
}

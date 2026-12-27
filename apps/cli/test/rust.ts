import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// The CLI is Rust (`rust/`). These tests run the built program, and ask one of its functions at a time
// through `rust/examples/batch.rs`.

export const built = (name: string) =>
  fileURLToPath(new URL(`../rust/target/release/${name}`, import.meta.url));

export type Said = { code: number | null; out: string; err: string };
type Options = { input?: string | Buffer; env?: Env; cwd?: string; program?: string };

/** A command of the CLI, run as you would, in this test's environment. */
export function run(args: string[], options: Options = {}): Said {
  const { input = '', env = {}, cwd, program = built('blockodile') } = options;
  const r = spawnSync(program, args, {
    input,
    cwd,
    env: { ...process.env, ...env },
    encoding: 'utf8',
    maxBuffer: 2 ** 28,
  });
  if (r.error) throw r.error;
  return { code: r.status, out: r.stdout, err: r.stderr };
}

/** The hook, as an agent runs it: only `env`, and this test's folder. */
export function hook(argv: string[], input: string | Buffer, env: Env = {}): Said {
  const r = spawnSync(built('blockodile'), ['hook', ...argv], {
    input,
    env: { ...env, BLOCKODILE_HOME: process.env.BLOCKODILE_HOME },
    encoding: 'utf8',
    timeout: 15_000,
  });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

/** The decision log's lines. */
export function readLog(): Record<string, unknown>[] {
  const file = join(process.env.BLOCKODILE_HOME!, 'decisions.jsonl');
  if (!existsSync(file)) return [];
  return readFileSync(file, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l));
}

/** What each function answers, each asked as `[name, ...args]`. An error is thrown. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- each caller below names its type
export function calls(jobs: [name: string, ...args: unknown[]][]): any[] {
  const r = spawnSync(built('examples/batch'), {
    input: jobs.map((job) => JSON.stringify(job) + '\n').join(''),
    encoding: 'utf8',
    maxBuffer: 2 ** 28,
  });
  if (r.status !== 0) throw new Error(`${jobs[0]?.[0]}: ${r.error ?? r.signal ?? r.stderr}`);
  return r.stdout
    .trimEnd()
    .split('\n')
    .map((line) => {
      const answer = JSON.parse(line) as { ok: unknown } | { error: string };
      if ('error' in answer) throw new Error(answer.error);
      return answer.ok;
    });
}
/** One function's answer. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- as above
export const call = (name: string, ...args: unknown[]): any => calls([[name, ...args]])[0];

// ---- what its functions take and give ----

export type Env = Record<string, string | undefined>;
export type Decision = 'allow' | 'ask' | 'warn' | 'block';
export type Verdict = { decision: Decision; rule: string | null };
export type Policy = {
  agents: {
    models: string[];
    mcp: { allow: string[]; block: string[] };
    commands: { block: string[]; ask: string[] };
    protectedFiles: string[];
    unattended: { ask: 'block' | 'warn' };
  };
  secrets: { action: 'block' | 'warn' | 'off' };
};
/** What the hook applies: this Mac's rules come on top. */
export const DEFAULT_POLICY: Policy = {
  agents: {
    models: [],
    mcp: { allow: [], block: [] },
    commands: { block: [], ask: [] },
    protectedFiles: [],
    unattended: { ask: 'block' },
  },
  secrets: { action: 'block' },
};
export type LocalRules = {
  commands?: { block?: string[]; ask?: string[] };
  mcp?: { block?: string[] };
  protectedFiles?: string[];
};
/** One thing an agent is about to do, as the policy sees it. */
export type Action =
  | { kind: 'unreadable'; rule: string; target: string; why: string }
  | { kind: 'command'; command: string }
  | { kind: 'mcp'; server: string }
  | { kind: 'file'; path: string }
  | {
      kind: 'search';
      path: string | undefined;
      globs: string[];
      dot?: true;
      rooted?: true;
      deep?: true;
    }
  | { kind: 'uri'; uri: string };
export type Normalised = {
  actions: Action[];
  input: string;
  model?: string;
  cwd: string;
  headless: boolean;
};
export type Outcome = {
  decision: Decision;
  rule: string | null;
  kind: string;
  target: string;
  snippet: string;
  message: string;
};
type Context = {
  home: string;
  shellHome?: string | null;
  run: string | null;
  canAsk?: boolean;
  whose?: 'local';
};

/** A word whose value exists only at run time: exactly one word, or any number of them. */
export const RUN_TIME_WORD = '\u0000';
export const RUN_TIME_WORDS = '\u0001';

type Parsed = { segments: string[][]; words: string[] } | { unparsable: string };
export const parseCommand = (command: string): Parsed => call('parseCommand', command);
export const decide = (policy: Policy, n: Normalised, context: Context): Outcome =>
  call('decide', policy, n, context);
export const decideJob = (job: object): Outcome => call('decideJob', job);
export const expandBraces = (word: string): string[] => call('expandBraces', word);
export const expandCurlGlob = (word: string): string[] => call('expandCurlGlob', word);

export type SecretType =
  | 'aws-access-key'
  | 'github-token'
  | 'stripe-live-key'
  | 'slack-token'
  | 'anthropic-key'
  | 'openai-key'
  | 'google-api-key'
  | 'private-key'
  | 'jwt';
export const findSecrets = (text: string): { type: SecretType; start: number; end: number }[] =>
  call('findSecrets', text);
export const redactWithin = (text: string, max: number, passes: number): string =>
  call('redactWithin', text, max, passes);
export const redact = (text: string): string => redactWithin(text, 300, 10);

export const fileMatches = (pattern: string, path: string, home: string): boolean =>
  call('fileMatches', pattern, path, home);
export const evaluateCommandSegments = (policy: Policy, segments: string[][]): Verdict =>
  call('evaluateCommandSegments', policy, segments);
export const isRuleAsk = (policy: Policy, segments: string[][]): boolean =>
  call('isRuleAsk', policy, segments);
export const evaluateMcp = (policy: Policy, server: string): Verdict =>
  call('evaluateMcp', policy, server);
export const evaluateModel = (policy: Policy, model: string): Verdict =>
  call('evaluateModel', policy, model);
export const evaluateSecrets = (policy: Policy, text: string): Verdict =>
  call('evaluateSecrets', policy, text);
export const evaluateFile = (policy: Policy, path: string, home: string): Verdict =>
  call('evaluateFile', policy, path, home);

/** Throws on a `rules.json` it can't read. False: none, or no rules in it. */
export const readLocalRules = (): boolean => call('readLocalRules');
export function withLocal(policy: Policy, local: LocalRules): Policy {
  const { mcpAllow, mcpBlock, block, ask, ...rest } = call('withLocal', policy, local);
  const agents = { mcp: { allow: mcpAllow, block: mcpBlock }, commands: { block, ask }, ...rest };
  return { ...policy, agents: { ...policy.agents, ...agents } };
}

type Json = Record<string, unknown>;
const agent = (name: string) => ({
  normalise: (event: string, input: unknown, env: Env): Normalised =>
    call('normalise', name, event, input, env.CLAUDE_CODE_SESSION_ATTENDED ?? null),
  respond: (event: string, o: Outcome): { stdout: string; exitCode: number } =>
    call('respond', name, event, o),
  /** The Lock's files. */
  managed: (bin: string, root: string): { path: string; content: string }[] =>
    call('managed', name, bin, root),
  /** The agent's own settings, with the hook run by `bin` in them, and without. */
  add: (settings: Json, bin: string): Json => call('withHooks', name, settings, bin),
  remove: (settings: Json): Json => call('withoutHooks', name, settings),
  /** Where they are, and what `apply` says after changing them. */
  own: (before: Json = {}): { path: string; note: string | null } =>
    call('ownSettings', name, before),
});
/** Your Claude Code settings: is the hook run by `bin` on? */
export const claudeState = (settings: Json, bin: string): string =>
  call('claudeState', settings, bin);
export const claudeCode = agent('claude-code');
export const codex = agent('codex');
export const geminiCli = agent('gemini-cli');
export const cursor = agent('cursor');

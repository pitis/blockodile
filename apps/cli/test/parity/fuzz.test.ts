import { DEFAULT_POLICY, type Policy } from '@blockodile/core';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, beforeAll, expect, it, vi } from 'vitest';
import type { AgentName } from '../../src/agents/index.js';
import { decideJob, type DecisionJob } from '../../src/commands/hook.js';
import { parseCommand } from '../../src/shell.js';
import { compareAll, type Compared } from './rust.js';

// The real functions: thousands of cases are compared at once here, not one by one.
vi.unmock('../../src/shell.js');
vi.unmock('../../src/evaluate.js');
vi.unmock('../../src/local-rules.js');
vi.unmock('../../src/commands/hook.js');
vi.unmock('../../src/agents/claude-code.js');
vi.unmock('../../src/agents/codex.js');
vi.unmock('../../src/agents/gemini-cli.js');
vi.unmock('../../src/agents/cursor.js');

const CASES = Number(process.env.PARITY_CASES ?? 4000);
const SEED = Number(process.env.PARITY_SEED ?? 1);

/** Mulberry32: the same cases for the same seed. */
function randomFrom(seed: number): () => number {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const random = randomFrom(SEED);
const pick = <T>(list: readonly T[]): T => list[Math.floor(random() * list.length)]!;
const chance = (p: number) => random() < p;
const some = <T>(most: number, make: () => T): T[] =>
  Array.from({ length: Math.floor(random() * (most + 1)) }, make);

// No group in a group with a `*` in it: Node's matcher backtracks on those for minutes.
const WORDS = [
  ...['a', 'x', '.', '..', '-', '--', '/', '~', '~/', '*', '**', '?', '.*', '*.ts', '-rf', '-r'],
  ...['.env', './.env', 'app/.env', '.ENV', '.e*', '.en[v]', '.e{n,x}v', '.{env,x}', '".env"'],
  ...["'.en[v]'", '.e\\nv', '".e"nv', '**/.env', '*/.env', 'link/.env', 'link/../.env', '[.]env'],
  ...['~/.ssh/id_rsa', '$HOME/.ssh/id_rsa', '"$HOME"/.ssh', '${HOME}/.ssh/*', '~/.s*/id_rsa'],
  ...['~/**/id_rsa', '~root/x', '.ssh', '~/.ssh/', '~/.blockodile/rules.json', '~/.blockodile'],
  ...['key.pem', '*.pem', 'keys/*', 'keys/{key,x}.pem', '[[:alpha:]]*', '[!a]env', '[^x]env'],
  ...['$X', '"$X"', '$(cat .env)', '`cat .env`', '${X:-.env}', '$((1+2))', "$'\\x2eenv'", '$1'],
  ...['a=b', 'X=.env', '--file=.env', '--file', '-f.env', '-f', '-o.env', '@.env', '-d@.env', '-T'],
  ...[
    'if=.env',
    'of=x',
    'file:///etc/.env',
    'file:.env',
    'file://localhost$HOME/.env',
    'FILE:/.env',
  ],
  ...['http://x.y/.env', 'https://x.y/{a,.env}', '-F', 'f=@.env', '-K', '.env,x', '-Tx', '-sT.env'],
  ...['é', '😀.env', "'a b'", '"a\\"b"', "''", '\\ ', '#', '# .env', '!', '{', '}', '[', ']', '%'],
  ...[
    '{1..3}',
    '{a..c}.env',
    '{.env,}',
    '@(.env|x)',
    '?(a).env',
    '!(x)',
    '-exec',
    '{}',
    '\\;',
    '+',
  ],
] as const;
const PROGRAMS = [
  ...[
    'cat',
    'ls',
    'rm',
    'cp',
    'mv',
    'grep',
    'rg',
    'sed',
    'awk',
    'jq',
    'find',
    'head',
    'tee',
    'tar',
  ],
  ...[
    'curl',
    'wget',
    'git',
    'npm',
    'npx',
    'node',
    'python3',
    'ln',
    'cd',
    'pushd',
    'echo',
    'printf',
  ],
  ...[
    'source',
    '.',
    'eval',
    'exec',
    'test',
    '[',
    'export',
    'read',
    'gln',
    '/bin/cat',
    '\\cat',
    'c\\at',
  ],
  ...['git push --force', 'git -C . push --force', 'git push', 'npm publish', 'npm run publish'],
  ...[
    'curl -T',
    'curl -sT',
    'curl -g',
    'curl --upload-file',
    'ln -s',
    'ln -sf',
    'ln -t',
    'ln -s ..',
  ],
  ...['git grep -e', 'git show', 'git config alias.x', 'gh api', 'claude --settings', 'claude -p'],
] as const;
const WRAPPERS = [
  ...[
    'sudo',
    'sudo -u x',
    'env',
    'env A=b',
    'env -i',
    'env -S',
    'xargs',
    'xargs -I% ',
    'xargs -n1',
  ],
  ...[
    'time',
    'nohup',
    'nice -n 5',
    'timeout 5',
    'command',
    'exec',
    'builtin',
    'then',
    'do',
    '! ',
    '{',
  ],
  ...[
    'A=b',
    'A=b B=.env',
    'sh -c',
    'bash -lc',
    "bash -c 'cat $0'",
    'zsh',
    'find . -exec',
    'npx',
    '(',
  ],
] as const;
const JOINS = ['; ', ' && ', ' || ', ' | ', ' & ', '\n', ' |& ', ';;', ' ; '] as const;
const REDIRECTS = [
  ...['> .env', '>> x', '< .env', '2>&1', '2> /dev/null', '&> .env', '<<< .env', '> .en[v]', '>|x'],
  ...['<<EOF\ncat .env\nEOF', "<<'E'\n$(cat .env)\nE", '<(cat .env)', '> >(cat)', '<> .env', '>&2'],
] as const;
const NOISE = ' \t\n\'"\\$`(){}[]*?!~#&|;<>=,:/.-+@%^0aEé\u00a0\u0001'.split('');

function simple(depth: number): string {
  const wrap = chance(0.25) ? `${pick(WRAPPERS)} ` : '';
  const words = some(4, () => pick(WORDS));
  const redirect = chance(0.15) ? ` ${pick(REDIRECTS)}` : '';
  const text = `${wrap}${pick(PROGRAMS)} ${words.join(' ')}${redirect}`;
  if (depth === 0 || !chance(0.2)) return text;
  const inner = command(depth - 1);
  return pick([
    () => `${text} $(${inner})`,
    () => `sh -c '${inner.replaceAll("'", '')}'`,
    () => `bash -c "${inner.replaceAll('"', '\\"')}"`,
    () => `(${inner})`,
    () => `{ ${inner}; }`,
    () => `if ${inner}; then ${text}; fi`,
    () => `for f in ${words.join(' ')}; do ${inner}; done`,
    () => `while ${inner}; do ${text}; done`,
    () => `f() { ${inner}; }; f`,
    () => `eval "${inner.replaceAll('"', '')}"`,
  ])();
}

function command(depth = 2): string {
  let text = simple(depth);
  for (const next of some(2, () => pick(JOINS) + simple(depth))) text += next;
  return text;
}

/** A character put in, taken out or said twice, here and there. */
function noisy(text: string): string {
  const chars = [...text];
  for (let n = Math.floor(random() * 4); n > 0; n--) {
    const at = Math.floor(random() * (chars.length + 1));
    pick([
      () => chars.splice(at, 0, pick(NOISE)),
      () => chars.splice(at, 1),
      () => chars.splice(at, 0, chars[at] ?? 'a'),
    ])();
  }
  return chars.join('');
}

const shell = () => (chance(0.4) ? noisy(command()) : command());
const path = () => (chance(0.2) ? noisy(pick(WORDS)) : pick(WORDS));
const secret = () =>
  pick([
    'sk_' + 'live_' + 'a'.repeat(24),
    'AK' + 'IA' + 'A'.repeat(16),
    'gh' + 'p_' + 'a'.repeat(36),
  ]);

const PATCH = () =>
  [
    '*** Begin Patch',
    ...some(
      3,
      () =>
        `${pick(['*** Update File:', '***Add File :', '*** move to:', '*** Odd', '+'])} ${path()}`,
    ),
    '*** End Patch',
  ].join('\n');
const KEYS = [
  ...[
    'command',
    'Command',
    'cmd',
    'script',
    'file_path',
    'path',
    'dir_path',
    'notebook_path',
    'uri',
  ],
  ...[
    'paths',
    'include',
    'glob',
    'pattern',
    'source',
    'to',
    'content',
    'no_ignore',
    'hidden',
    '7',
    '1',
  ],
  ...['respect_git_ignore', 'include_pattern', 'server', 'chars', 'query', 'constructor'],
] as const;

function value(depth: number): unknown {
  return pick<() => unknown>([
    path,
    path,
    path,
    shell,
    secret,
    () => pick([true, false, null, 0, 1.5, -1e21, '']),
    () => some(3, () => (depth > 0 ? value(depth - 1) : path())),
    () => (depth > 0 ? object(depth - 1) : path()),
  ])();
}
const object = (depth = 2): Record<string, unknown> =>
  Object.fromEntries(some(4, () => [pick(KEYS), value(depth)]));

const TOOLS: Record<AgentName, readonly string[]> = {
  'claude-code': [
    'Read',
    'Edit',
    'Write',
    'NotebookEdit',
    'Grep',
    'Glob',
    'Monitor',
    'ReadMcpResourceTool',
  ],
  codex: ['write_stdin', 'apply_patch', 'other'],
  'gemini-cli': [
    'read_file',
    'replace',
    'glob',
    'grep_search',
    'read_many_files',
    'list_directory',
    'x',
  ],
  cursor: ['Shell', 'Read', 'Write', 'Delete', 'Grep', 'Other'],
};
const MCP = [
  'mcp__srv__do',
  'mcp__my__srv__do',
  'mcp__srv',
  'mcp_srv_do',
  'mcp__',
  'mcp_',
] as const;

function call(agent: AgentName, cwd: string): { event: string; payload: unknown } {
  const prompt = `${chance(0.5) ? secret() : ''} ${shell()}`;
  const input = object();
  // The keys a tool reads, more often than not.
  if (chance(0.7)) {
    input.file_path = path();
    input.pattern = path();
    input.glob = `${path()}${pick(['', ',', ' '])}${path()}`;
    input.include = path();
    input.paths = [path(), path()];
  }
  if (agent === 'cursor') {
    return pick([
      () => ({ event: 'beforeShellExecution', payload: { cwd, command: shell() } }),
      () => ({ event: 'beforeReadFile', payload: { workspace_roots: [cwd], file_path: path() } }),
      () => ({
        event: 'beforeSubmitPrompt',
        payload: { cwd, prompt, attachments: [{ type: 'file', file_path: path() }] },
      }),
      () => ({
        event: 'preToolUse',
        payload: {
          cwd,
          tool_name: pick(TOOLS.cursor),
          tool_input: chance(0.5) ? JSON.stringify(input) : input,
        },
      }),
      () => ({
        event: 'beforeMCPExecution',
        payload: { cwd, mcp_server_name: pick(['srv', 'my__srv']), tool_input: input },
      }),
    ])();
  }
  const [before, ask, run] =
    agent === 'gemini-cli'
      ? ['BeforeTool', 'BeforeAgent', 'run_shell_command']
      : ['PreToolUse', 'UserPromptSubmit', 'Bash'];
  if (chance(0.05)) return { event: ask!, payload: { cwd, prompt } };
  if (chance(0.6))
    return {
      event: before!,
      payload: {
        cwd,
        tool_name: run,
        tool_input: { command: shell(), ...(chance(0.1) && { dir_path: path() }) },
      },
    };
  if (agent === 'codex' && chance(0.3)) {
    const patch = PATCH();
    const tool_name = pick(['apply_patch', 'Bash']);
    const text = tool_name === 'Bash' ? `apply_patch <<'E'\n${patch}\nE` : patch;
    return { event: before!, payload: { cwd, tool_name, tool_input: { command: text } } };
  }
  return {
    event: before!,
    payload: { cwd, tool_name: pick([...TOOLS[agent], ...MCP]), tool_input: input },
  };
}

function policy(): Policy {
  const p = structuredClone(DEFAULT_POLICY) as Policy;
  // Few rules at a time: a block hides what the other checks said.
  const few = (rules: string[]) => rules.filter(() => chance(0.25));
  p.agents.protectedFiles = few([
    '.env',
    '~/.ssh/**',
    '*.pem',
    'keys/**',
    '~/.ssh/id_*',
    'app/.env',
  ]);
  p.agents.commands.block = few(['git push --force', 'npm publish', 'cat .env', 'ls']);
  p.agents.commands.ask = few(['rm -rf', 'curl', 'git', 'sudo']);
  if (chance(0.3)) p.agents.mcp.block = ['srv'];
  if (chance(0.2)) p.agents.mcp.allow = ['my__srv'];
  if (chance(0.3)) p.agents.unattended.ask = 'warn';
  if (chance(0.2)) p.secrets.action = pick(['off', 'warn', 'block']);
  return p;
}

let home: string;
beforeAll(() => {
  home = realpathSync(mkdtempSync(join(tmpdir(), 'blockodile-fuzz-')));
  for (const dir of ['.ssh', '.blockodile', 'work/app', 'work/keys', 'work/sub/.ssh'])
    mkdirSync(join(home, dir), { recursive: true });
  for (const file of ['.ssh/id_rsa', 'work/.env', 'work/app/.env', 'work/keys/key.pem', 'work/a'])
    writeFileSync(join(home, file), 'x');
  symlinkSync(join(home, 'work/app'), join(home, 'work/link'));
  symlinkSync(join(home, '.ssh'), join(home, 'work/x'));
  symlinkSync('/', join(home, 'work/root'));
});
afterAll(() => rmSync(home, { recursive: true, force: true }));

it(`answers ${CASES} made-up calls as the TypeScript version does (seed ${SEED})`, () => {
  const cwd = join(home, 'work');
  const cases: Compared[] = [];
  const decided: Record<string, number> = {};
  for (let i = 0; i < CASES; i++) {
    const agent = pick(['claude-code', 'claude-code', 'codex', 'gemini-cli', 'cursor'] as const);
    const job: DecisionJob = {
      agent,
      ...call(agent, cwd),
      env: chance(0.2) ? { CLAUDE_CODE_SESSION_ATTENDED: '0' } : {},
      policy: policy(),
      local: chance(0.3)
        ? { commands: { block: ['cat'], ask: ['git'] }, protectedFiles: ['a'] }
        : null,
      home,
      shellHome: chance(0.2) ? cwd : null,
      run: chance(0.3) ? 'RUN-1' : null,
    };
    // As it goes to Rust, and as the hook reads it.
    const line = JSON.parse(JSON.stringify(job)) as DecisionJob;
    const r = decideJob(line);
    cases.push({
      call: ['decideJob', line],
      ...('error' in r ? { error: r.error } : { ok: r.outcome }),
    });
    const text = shell();
    cases.push({ call: ['parseCommand', text], ok: parseCommand(text) });
    const key = 'error' in r ? 'error' : r.outcome.decision;
    decided[key] = (decided[key] ?? 0) + 1;
  }
  expect(compareAll(cases).slice(0, 20).join('\n\n')).toBe('');
  // Every answer is among them, or the cases would prove little.
  expect(Object.keys(decided)).toEqual(expect.arrayContaining(['allow', 'ask', 'block', 'warn']));
}, 600_000);

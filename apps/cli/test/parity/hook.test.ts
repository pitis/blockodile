import { spawnSync } from 'node:child_process';
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { hookCommand } from '../../src/commands/hook.js';
import { paths } from '../../src/home.js';
import { useFakeCli } from '../setup.js';
import { built, readLog } from './rust.js';

useFakeCli();

const FAIL = /^blockodile: [^\n]+\. Run "blockodile status"\.\n$/;
const bash = (command: string, cwd = '/tmp') =>
  JSON.stringify({ cwd, tool_name: 'Bash', tool_input: { command } });

describe('the text an agent sends is read as Node reads it', () => {
  // Each goes to both versions (see `setup.ts`), as text: JSON.stringify would tidy it first.
  const tool = (name: string, input: string) =>
    `{"cwd":"/tmp","tool_name":"${name}","tool_input":${input}}`;
  it.each([
    [
      'number-like keys come first',
      tool('X', '{"b":"sk","10":"é","2":{"z":1,"1":2},"01":0,"-1":0}'),
    ],
    [
      'the first of two number-like paths decides',
      tool('X', '{"a":{"path":".env"},"1":{"path":"b/.env"}}'),
    ],
    ['the last of equal keys wins', tool('Read', '{"file_path":".env","file_path":"a"}')],
    ['and in its first place', tool('X', '{"a":1,"b":2,"a":3}')],
    ['numbers', tool('X', '{"n":[1.0,-0,1e21,1E-7,123456789012345678901,0.1,5e-324]}')],
    ['numbers in an argv', tool('X', '{"command":["cat",1.50,null,{},[1,[2,null]],true,"a b"]}')],
    ['escapes', tool('X', '{"a":"\\u0001\\u007f\\u2028\\/\\b\\ud83d\\ude00 \\\\ud800"}')],
    ['a byte order mark', '\ufeff' + bash('ls')],
    ['only white space', ' \n\u00a0\ufeff'],
    ['a key named __proto__', tool('X', '{"__proto__":{"path":".env"}}')],
    ...[...Object.getOwnPropertyNames(Object.prototype)].map((name): [string, string] => [
      `a tool named ${name}`,
      tool(name, '{"file_path":"a"}'),
    ]),
    ['a tool name that is no text', '{"tool_name":7,"tool_input":{}}'],
    ['an array', '[]'],
    ['an input that is an array', '{"tool_name":"X","tool_input":[]}'],
    ['more after the end', bash('ls') + '{}'],
    ['bytes that are no UTF-8', Buffer.concat([Buffer.from(bash('cat ')), Buffer.from([0xff])])],
  ])('%s', async (_, text) => {
    writeFileSync(
      paths().rules,
      JSON.stringify({ protectedFiles: ['.env'], commands: { block: ['cat 1.5'] } }),
    );
    for (const [agent, event] of [
      ['claude-code', 'PreToolUse'],
      ['codex', 'PreToolUse'],
      ['gemini-cli', 'BeforeTool'],
      ['cursor', 'preToolUse'],
    ])
      await hookCommand([agent!, event!], {
        stdin: [Buffer.from(text)],
        env: {},
        stdout: () => {},
        stderr: () => {},
        exit: () => {},
        decideOff: async (job) => (await import('../../src/commands/hook.js')).decideJob(job),
        timeoutMs: 3000,
      });
  });

  it.each([
    ['trims and dedupes', { commands: { block: [' git   push ', 'git push', ''] } }],
    ['a typo', { commands: { blok: ['x'] } }],
    ['two typos', { a: 1, b: 2 }],
    ['a wrong type', { protectedFiles: ['a', 7] }],
    ['null', { mcp: null }],
    ['an array', []],
    ['nothing', {}],
  ])("this Mac's rules: %s", async (_, rules) => {
    writeFileSync(paths().rules, JSON.stringify(rules));
    const told: string[] = [];
    const env = { BLOCKODILE_HOME: paths().dir };
    const input = bash('git push --force');
    const rust = spawnSync(built('blockodile'), ['hook', 'claude-code', 'PreToolUse'], {
      input,
      env,
    });
    rmSync(paths().decisions, { force: true });
    const status = await hookCommand(['claude-code', 'PreToolUse'], {
      stdin: [Buffer.from(input)],
      env: {},
      stdout: (s) => void told.push(s),
      stderr: (s) => void told.push(s),
      exit: () => {},
      decideOff: async (job) => (await import('../../src/commands/hook.js')).decideJob(job),
      timeoutMs: 3000,
    });
    // Its words too: they name the key to mend.
    expect([rust.status, `${rust.stdout}${rust.stderr}`]).toEqual([status, told.join('')]);
  });
});

describe('the Rust hook ends with 2, whatever goes wrong', () => {
  const run = (input: string | Buffer, more: object = {}, argv = ['claude-code', 'PreToolUse']) =>
    spawnSync(built('blockodile'), ['hook', ...argv], {
      input,
      env: { BLOCKODILE_HOME: paths().dir },
      encoding: 'utf8',
      timeout: 15_000,
      ...more,
    });
  const error = { agent: 'claude-code', kind: 'error', decision: 'block', rule: 'hook:error' };

  it('a decision that hangs', () => {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'blockodile-slow-')));
    try {
      writeFileSync(join(dir, 'a'.repeat(250)), '');
      const r = run(bash(`ls ${'*a'.repeat(6)}b`, dir));
      expect([r.status, r.signal, r.stdout, r.stderr]).toEqual([
        2,
        null,
        '',
        'blockodile: timed out. Run "blockodile status".\n',
      ]);
      expect(readLog(paths().dir)).toMatchObject([error]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('an input that never ends', async () => {
    const { spawn } = await import('node:child_process');
    const child = spawn(built('blockodile'), ['hook', 'claude-code', 'PreToolUse'], {
      env: { BLOCKODILE_HOME: paths().dir },
    });
    child.stdin.write('{"tool_name":');
    const code = await new Promise((done) => child.once('close', done));
    expect(code).toBe(2);
    expect(readLog(paths().dir)).toMatchObject([error]);
  });

  it('more memory than it may take', () => {
    const r = run(bash('sudo '.repeat(200_000)));
    expect([r.status, r.signal, r.stdout]).toEqual([2, null, '']);
    expect(r.stderr).toContain('the hook crashed. Run "blockodile status".\n');
  });

  it('a stack that overflows, and a panic', () => {
    for (const fault of ['stack', 'panic']) {
      const r = spawnSync(built('examples/fault'), [fault], {
        encoding: 'utf8',
        env: { BLOCKODILE_HOME: paths().dir },
      });
      expect([fault, r.status, r.signal]).toEqual([fault, 2, null]);
      expect(r.stderr).toContain('Run "blockodile status".\n');
    }
  });

  it('nobody to read its answer', () => {
    writeFileSync(paths().rules, JSON.stringify({ commands: { block: ['ls'] } }));
    // Its output is a pipe already closed.
    const r = spawnSync(
      '/bin/sh',
      [
        '-c',
        `(sleep 0.3; "$0" hook claude-code PreToolUse; echo $? >&2) | true`,
        built('blockodile'),
      ],
      {
        input: bash('ls'),
        env: { BLOCKODILE_HOME: paths().dir, PATH: '/usr/bin:/bin' },
        encoding: 'utf8',
      },
    );
    expect(r.stderr).toMatch(/^blockodile: internal error: [^\n]+\n2\n$/);
  });

  it('no agent, no event, or another command', () => {
    for (const argv of [[], ['claude-code'], ['vim', 'PreToolUse'], ['--help']])
      expect(run(bash('ls'), {}, argv)).toMatchObject({
        status: 2,
        stdout: '',
        stderr: expect.stringMatching(FAIL),
      });
    expect(spawnSync(built('blockodile'), ['status']).status).toBe(2);
    expect(spawnSync(built('blockodile'), []).status).toBe(2);
  });

  it('half of a character is U+FFFD in its messages, and is judged the same', () => {
    writeFileSync(paths().rules, JSON.stringify({ protectedFiles: ['.env'] }));
    const r = run('{"cwd":"/tmp","tool_name":"Read","tool_input":{"file_path":"\\ud83d/.env"}}');
    expect(JSON.parse(r.stdout).hookSpecificOutput).toMatchObject({
      permissionDecision: 'deny',
      permissionDecisionReason: 'blockodile: blocked by local rule "files:.env": /tmp/\ufffd/.env',
    });
  });

  it('JSON nested deeper than 128, or a number past the largest: stricter than Node', () => {
    for (const a of ['['.repeat(200) + ']'.repeat(200), '1e400'])
      expect(run(`{"tool_name":"X","tool_input":{"a":${a}}}`)).toMatchObject({
        status: 2,
        stdout: '',
        stderr: 'blockodile: the agent sent invalid JSON. Run "blockodile status".\n',
      });
  });
});

it('the log is trimmed as the TypeScript version trims it', () => {
  const line = JSON.stringify({ at: 'x', kind: 'command' });
  writeFileSync(paths().decisions, `${line}\n`.repeat(1100));
  writeFileSync(paths().rules, JSON.stringify({ commands: { block: ['ls'] } }));
  const r = spawnSync(built('blockodile'), ['hook', 'claude-code', 'PreToolUse'], {
    input: bash('ls'),
    env: { BLOCKODILE_HOME: paths().dir },
  });
  expect(r.status).toBe(0);
  const log = readLog(paths().dir);
  expect(log).toHaveLength(1000);
  expect(log.at(-1)).toMatchObject({ kind: 'command', decision: 'block', rule: 'local:ls' });
});

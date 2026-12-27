import { DEFAULT_POLICY, type Policy } from '@blockodile/core';
import { DateTime } from 'luxon';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir, userInfo } from 'node:os';
import { join, matchesGlob } from 'node:path';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { useFakeCli } from '../../test/setup.js';
import { claudeCode } from '../agents/claude-code.js';
import { paths } from '../home.js';
import { withLocal, type LocalRules } from '../local-rules.js';
import { decideJob, hookCommand, inWorker, type HookIo } from './hook.js';

// A real matcher, so a test can make one call of it throw like a bug would.
vi.mock('node:path', async (real) => {
  const path = await real<typeof import('node:path')>();
  return { ...path, matchesGlob: vi.fn(path.matchesGlob) };
});

useFakeCli();

const STRIPE = 'sk_' + 'live_' + 'a'.repeat(24);
const fixture = (name: string) =>
  readFileSync(new URL(`../../test/fixtures/claude-code/${name}.json`, import.meta.url), 'utf8');
const bash = (command: string) =>
  JSON.stringify({ ...JSON.parse(fixture('pretooluse-bash-git-status')), tool_input: { command } });

/** This Mac's rules.json; by default a block and an ask rule. */
const rules = (
  r: LocalRules = { commands: { block: ['git push --force'], ask: ['npm publish'] } },
) => writeFileSync(paths().rules, JSON.stringify(r));

/** The decision log, one object per line. */
const logged = (): Record<string, unknown>[] => {
  try {
    return readFileSync(paths().decisions, 'utf8')
      .split('\n')
      .filter(Boolean)
      .map((l) => JSON.parse(l));
  } catch {
    return [];
  }
};

let out: { stdout: string; stderr: string; exits: number[] };
const io = (stdin: string | HookIo['stdin'], more: Partial<HookIo> = {}): HookIo => ({
  stdin: typeof stdin === 'string' ? [Buffer.from(stdin)] : stdin,
  env: JSON.parse(fixture('env-interactive')),
  stdout: (s) => void (out.stdout += s),
  stderr: (s) => void (out.stderr += s),
  exit: (code) => void out.exits.push(code),
  decideOff: async (job) => decideJob(job),
  timeoutMs: 3000,
  ...more,
});
const hook = (stdin: string | HookIo['stdin'], more?: Partial<HookIo>, event = 'PreToolUse') =>
  hookCommand(['claude-code', event], io(stdin, more));

beforeEach(() => {
  out = { stdout: '', stderr: '', exits: [] };
});
afterEach(() => vi.restoreAllMocks());

const FAIL = /^blockodile: [^\n]+\. Run "blockodile status"\.\n$/;

describe('hook fails closed', () => {
  const cases: [string, string, string?][] = [
    ['empty stdin', ''],
    ['invalid JSON', '{"tool_name": '],
    ['a payload that is not an object', 'null'],
    ['an unknown event', fixture('pretooluse-write'), 'Stop'],
    ['a payload the adapter cannot read', bash('').replace('""', '7')],
  ];

  for (const [name, stdin, event] of cases)
    it(`on ${name}: exit 2 and an error in the log`, async () => {
      rules();
      expect(await hook(stdin, {}, event)).toBe(2);
      expect(out.stderr).toMatch(FAIL);
      expect(out.stdout).toBe('');
      expect(logged()).toEqual([
        {
          at: expect.any(String),
          agent: 'claude-code',
          kind: 'error',
          decision: 'block',
          rule: 'hook:error',
        },
      ]);
    });

  it('on a thrown error inside the adapter', async () => {
    rules();
    vi.spyOn(claudeCode, 'normalise').mockImplementation(() => {
      throw new Error('boom');
    });
    expect(await hook(bash('git status'))).toBe(2);
    expect(out.stderr).toMatch(FAIL);
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
  });

  it('on a bug inside a check: a TypeError is no "can not judge" ask', async () => {
    rules();
    vi.mocked(matchesGlob).mockImplementationOnce(() => {
      throw new TypeError('boom');
    });
    const grep = JSON.stringify({
      ...JSON.parse(fixture('pretooluse-write')),
      tool_name: 'Grep',
      tool_input: { pattern: 'x', glob: '*.ts' },
    });
    expect(await hook(grep)).toBe(2);
    expect(out.stdout).toBe('');
    expect(out.stderr).toMatch(FAIL);
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
  });

  it('on input over 1 MB', async () => {
    rules();
    expect(await hook(bash('x'.repeat(1024 * 1024)))).toBe(2);
    expect(out.stderr).toMatch(FAIL);
  });

  it('on an unknown agent, without logging (there is no agent to name)', async () => {
    rules();
    expect(await hookCommand(['vim', 'PreToolUse'], io(bash('git status')))).toBe(2);
    expect(await hookCommand(['toString', 'PreToolUse'], io(bash('git status')))).toBe(2);
    expect(await hookCommand([], io(bash('git status')))).toBe(2);
    expect(
      out.stderr
        .split('\n')
        .filter(Boolean)
        .every((l) => FAIL.test(l + '\n')),
    ).toBe(true);
    expect(logged()).toEqual([]);
  });

  it('when it runs out of time', async () => {
    rules();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    async function* stuck() {
      await held;
      yield Buffer.from(bash('git status'));
    }
    const done = hook(stuck(), { timeoutMs: 20 });
    await vi.waitFor(() => expect(out.exits).toEqual([2]));
    expect(out.stderr).toBe('blockodile: timed out. Run "blockodile status".\n');
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
    release();
    await done;
  });

  it('on an uncaught exception or rejection while it runs', async () => {
    rules();
    const before = process.listeners('uncaughtException');
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    async function* stuck() {
      await held;
      yield Buffer.from(bash('git status'));
    }
    const done = hook(stuck());
    await vi.waitFor(() =>
      expect(process.listeners('uncaughtException').length).toBe(before.length + 1),
    );
    const mine = process.listeners('uncaughtException').find((l) => !before.includes(l))!;
    mine(new Error('late'), 'uncaughtException');
    expect(out.exits).toEqual([2]);
    expect(out.stderr).toMatch(FAIL);
    release();
    await done;
    // Removed once the hook is done, so a test run doesn't pile them up.
    expect(process.listeners('uncaughtException')).toEqual(before);
  });
});

describe('hook: a decision worker that fails', () => {
  const worker = (body: string) => {
    const file = join(paths().dir, `worker-${Math.random().toString(36).slice(2)}.mjs`);
    writeFileSync(file, `import { parentPort } from 'node:worker_threads';\n${body}\n`);
    return (job: Parameters<typeof inWorker>[0]) => inWorker(job, file);
  };
  it.each([
    ['throws', "throw new Error('boom')"],
    ['exits non-zero', 'process.exit(3)'],
    ['exits with no message', 'process.exit(0)'],
    ['answers {}', 'parentPort.postMessage({})'],
  ])('exits 2 with an error in the log when the worker %s', async (_, body) => {
    rules();
    expect(await hook(bash('git status'), { decideOff: worker(body) })).toBe(2);
    expect(out.stdout).toBe('');
    expect(out.stderr).toMatch(FAIL);
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
  });
  it('exits 2 when the worker rejects', async () => {
    rules();
    const decideOff = () => Promise.reject(new Error('worker died'));
    expect(await hook(bash('git status'), { decideOff })).toBe(2);
    expect(out.stdout).toBe('');
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
  });
});

describe('hook: the home it protects', () => {
  it("also expands ~ with the agent shell's HOME, and keeps the stricter answer", async () => {
    const env = { ...JSON.parse(fixture('env-interactive')), HOME: '/' };
    await hook(bash(`cat ~${userInfo().homedir}/.blockodile/rules.json`), { env });
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    out.stdout = '';
    const wrapped = { ...env, HOME: userInfo().homedir, BLOCKODILE_SHELL_HOME: '/' };
    await hook(bash(`cat ~${userInfo().homedir}/.blockodile/rules.json`), { env: wrapped });
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
  });

  it('is the passwd entry, not $HOME (an agent can set env through project settings)', async () => {
    const saved = process.env.HOME;
    process.env.HOME = mkdtempSync(join(tmpdir(), 'blockodile-fakehome-'));
    try {
      await hook(bash(`cat ${userInfo().homedir}/.blockodile/rules.json`));
      expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
      const state = process.env.BLOCKODILE_HOME;
      delete process.env.BLOCKODILE_HOME;
      try {
        expect(paths().dir).toBe(join(userInfo().homedir, '.blockodile'));
      } finally {
        process.env.BLOCKODILE_HOME = state;
      }
    } finally {
      rmSync(process.env.HOME, { recursive: true, force: true });
      process.env.HOME = saved;
    }
  });
});

describe('hook: MCP servers and search tools', () => {
  const tool = (cwd: string, tool_name: string, tool_input: Record<string, unknown>) =>
    JSON.stringify({ ...JSON.parse(fixture('pretooluse-write')), cwd, tool_name, tool_input });
  const answer = () => {
    const d = out.stdout ? JSON.parse(out.stdout).hookSpecificOutput.permissionDecision : 'allow';
    out.stdout = '';
    return d;
  };

  it("checks an MCP tool's commands and paths like any tool's", async () => {
    rules({ protectedFiles: ['.env'], commands: { block: ['git push --force'] } });
    await hook(tool('/tmp', 'mcp__fs__read_file', { path: '.env' }));
    expect(answer()).toBe('deny');
    await hook(tool('/tmp', 'mcp__shell__run', { command: 'git push --force' }));
    expect(answer()).toBe('deny');
    expect(logged()).toMatchObject([
      { kind: 'file', rule: 'local:files:.env' },
      { kind: 'command', rule: 'local:git push --force' },
    ]);
  });

  it('blocks a server whose name contains "__", on any split', async () => {
    rules({ mcp: { block: ['my__srv'] } });
    await hook(tool('/tmp', 'mcp__my__srv__do_it', {}));
    expect(answer()).toBe('deny');
    expect(logged()).toMatchObject([{ kind: 'mcp', rule: 'local:mcp.block' }]);
  });

  it('checks what Grep and Glob name against protected files, without walking the disk', async () => {
    rules({ protectedFiles: ['.env', '.env.*'] });
    // A cwd that doesn't exist: nothing here can come from the disk.
    const cwd = '/nonexistent/blockodile';
    for (const [name, input, want] of [
      ['Grep', { pattern: 'x', glob: '.env*' }, 'deny'],
      ['Grep', { pattern: 'x', glob: '**/.env' }, 'deny'],
      ['Grep', { pattern: 'x', glob: '.env.local' }, 'deny'],
      ['Grep', { pattern: 'x', glob: '{.env, x' }, 'deny'],
      ['Grep', { pattern: 'x', path: '.env' }, 'deny'],
      ['Grep', { pattern: 'x', glob: '*.ts' }, 'allow'],
      ['Grep', { pattern: 'x', glob: '**/*.ts' }, 'allow'],
      ['Grep', { pattern: 'TODO', path: 'src' }, 'allow'],
      ['Glob', { pattern: '**/.env' }, 'deny'],
      ['Glob', { pattern: '**/*' }, 'allow'],
    ] as const) {
      await hook(tool(cwd, name, input));
      expect([name, input, answer()]).toEqual([name, input, want]);
    }
  });
});

describe('hook: the Glob tool lists names', () => {
  it('is judged on its pattern as written, never by walking the disk', async () => {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'blockodile-globtool-')));
    try {
      writeFileSync(join(dir, '.env'), 'X=1');
      rules({ protectedFiles: ['.env'] });
      const call = (name: string, input: Record<string, unknown>) =>
        JSON.stringify({
          ...JSON.parse(fixture('pretooluse-write')),
          cwd: dir,
          tool_name: name,
          tool_input: input,
        });
      await hook(call('Glob', { pattern: '.e*' }));
      expect(out.stdout).toBe('');
      // Grep reads what its glob selects: `.e*` can select `.env`.
      await hook(call('Grep', { pattern: 'x', glob: '.e*' }));
      expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('hook decisions', () => {
  it('denies a blocked command and logs it, without what was run', async () => {
    rules();
    expect(await hook(bash('git push --force'))).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput).toMatchObject({
      permissionDecision: 'deny',
      permissionDecisionReason: 'blockodile: blocked by local rule "git push --force"',
    });
    const [e] = logged();
    expect(e).toEqual({
      at: expect.any(String),
      agent: 'claude-code',
      kind: 'command',
      decision: 'block',
      rule: 'local:git push --force',
      call: 'toolu_FIXTURE',
    });
    expect(DateTime.fromISO(e!.at as string).isValid).toBe(true);
  });

  it('allows silently and logs nothing', async () => {
    rules();
    expect(await hook(bash('git status'))).toBe(0);
    expect(out).toEqual({ stdout: '', stderr: '', exits: [] });
    expect(logged()).toEqual([]);
  });

  it('asks in an attended session, and blocks the ask in a headless one', async () => {
    rules();
    const attended = JSON.parse(fixture('env-interactive'));
    delete attended.BLOCKODILE_RUN;
    expect(await hook(bash('npm publish'), { env: attended })).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('ask');
    out.stdout = '';
    const headless = JSON.parse(fixture('env-headless'));
    delete headless.BLOCKODILE_RUN;
    expect(await hook(bash('npm publish'), { env: headless })).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    expect(logged()).toMatchObject([
      { decision: 'ask', rule: 'local:npm publish' },
      { decision: 'block', rule: 'local:npm publish' },
    ]);
  });

  it('takes an empty run tag for no run: an ask stays an ask', async () => {
    rules();
    const env = { ...JSON.parse(fixture('env-interactive')), BLOCKODILE_RUN: '\u0000\n' };
    expect(await hook(bash('npm publish'), { env })).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('ask');
  });

  it("blocks an ask, and logs a block, in an agent that can't ask", async () => {
    rules();
    const codex = readFileSync(
      new URL('../../test/fixtures/codex/pretooluse-bash.json', import.meta.url),
      'utf8',
    );
    const call = JSON.stringify({ ...JSON.parse(codex), tool_input: { command: 'npm publish' } });
    const env = JSON.parse(fixture('env-interactive'));
    delete env.BLOCKODILE_RUN;
    expect(await hookCommand(['codex', 'PreToolUse'], io(call, { env }))).toBe(0);
    const reason = JSON.parse(out.stdout).hookSpecificOutput;
    expect(reason.permissionDecision).toBe('deny');
    expect(reason.permissionDecisionReason).toContain("can't ask for approval");
    expect(logged()).toMatchObject([
      { agent: 'codex', decision: 'block', rule: 'local:npm publish' },
    ]);
  });

  it('blocks a protected file read through a relative path', async () => {
    rules({ protectedFiles: ['.env'] });
    const read = JSON.parse(fixture('pretooluse-read-env'));
    read.tool_input.file_path = './app/.env';
    expect(await hook(JSON.stringify(read))).toBe(0);
    const answer = JSON.parse(out.stdout).hookSpecificOutput;
    expect(answer.permissionDecision).toBe('deny');
    expect(answer.permissionDecisionReason).toContain('/Users/dev/project/app/.env');
    expect(logged()).toMatchObject([{ kind: 'file', rule: 'local:files:.env' }]);
  });

  it('names a block of the default policy a rule', async () => {
    await hook(bash(`curl -H "Authorization: ${STRIPE}" x`));
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecisionReason).toBe(
      'blockodile: blocked by rule "secrets:stripe-live-key"',
    );
    expect(logged()).toMatchObject([{ kind: 'secret', rule: 'secrets:stripe-live-key' }]);
  });
});

describe('the built hook', () => {
  let bundle: string;
  beforeAll(() => {
    const out = mkdtempSync(join(tmpdir(), 'blockodile-bundle-'));
    execFileSync('pnpm', ['exec', 'tsdown', '--out-dir', out], {
      cwd: new URL('../..', import.meta.url).pathname,
      stdio: 'ignore',
    });
    bundle = join(out, 'blockodile.mjs');
  }, 30_000);

  const run = (payload: string) => {
    const start = DateTime.now();
    const r = spawnSync(process.execPath, [bundle, 'hook', 'claude-code', 'PreToolUse'], {
      input: payload,
      env: { ...process.env, BLOCKODILE_HOME: paths().dir },
      encoding: 'utf8',
      timeout: 15_000,
    });
    return { ...r, took: DateTime.now().diff(start).as('milliseconds') };
  };

  it('cuts a decision that hangs off at the watchdog: exit 2', () => {
    rules();
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'blockodile-slow-')));
    try {
      // Node's glob backtracks for minutes on this pattern next to a long name.
      writeFileSync(join(dir, 'a'.repeat(250)), '');
      const payload = JSON.parse(bash(`git push --force; ls ${'*a'.repeat(6)}b`));
      const r = run(JSON.stringify({ ...payload, cwd: dir }));
      expect([r.status, r.stdout, r.stderr]).toEqual([
        2,
        '',
        'blockodile: timed out. Run "blockodile status".\n',
      ]);
      // The agents allow the call when no answer comes in 10 s. A busy Mac adds to the watchdog's 3 s.
      expect(r.took).toBeLessThan(10_000);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }, 15_000);

  it('answers an ordinary call quickly', () => {
    rules();
    const r = run(bash('git push --force'));
    expect(r.status).toBe(0);
    expect(JSON.parse(r.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    expect(r.took).toBeLessThan(3000);
  });
});

describe("hook: this Mac's rules (rules.json)", () => {
  it('names a block of theirs a local rule', async () => {
    rules({ commands: { block: ['curl'] } });
    expect(await hook(bash('curl example.com'))).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput).toMatchObject({
      permissionDecision: 'deny',
      permissionDecisionReason: 'blockodile: blocked by local rule "curl"',
    });
    expect(logged()).toMatchObject([{ decision: 'block', rule: 'local:curl' }]);
  });

  it("never loosens the policy's answer", () => {
    // Unattended (the run tag), the policy's ask through a word the shell expands is unsure: blocked.
    // A local ask rule matching as written would make it a rule's ask, let through as a warn.
    const policy = structuredClone(DEFAULT_POLICY) as Policy;
    policy.agents.unattended.ask = 'warn';
    policy.agents.commands.ask = ['npm publish'];
    const local = { commands: { ask: ['npm'] } };
    const job = {
      agent: 'claude-code' as const,
      event: 'PreToolUse',
      payload: JSON.parse(bash('npm $CMD')),
      env: JSON.parse(fixture('env-interactive')),
      home: userInfo().homedir,
      shellHome: null,
      run: 'REC-1',
    };
    const merged = decideJob({ ...job, policy: withLocal(policy, local), local: null });
    expect(merged).toMatchObject({ outcome: { decision: 'warn' } });
    expect(decideJob({ ...job, policy, local })).toMatchObject({
      outcome: { decision: 'block', rule: 'npm publish' },
    });
  });

  it('fails closed on a rules file it cannot read', async () => {
    writeFileSync(paths().rules, '{"commands": {"block": "curl"}}');
    expect(await hook(bash('git status'))).toBe(2);
    expect(out.stdout).toBe('');
    expect(out.stderr).toMatch(FAIL);
    expect(out.stderr).toContain("this Mac's rules can't be read");
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
  });

  it('fails closed on an unreadable rules.json', async () => {
    mkdirSync(paths().rules);
    expect(await hook(bash('git status'))).toBe(2);
    expect(out.stdout).toBe('');
    expect(out.stderr).toContain("this Mac's rules can't be read");
  });

  it('logs an ask, a block and a hook error without what was run, and nothing for an allow', async () => {
    rules();
    await hook(bash('git status'));
    expect(logged()).toEqual([]);
    const attended = JSON.parse(fixture('env-interactive'));
    delete attended.BLOCKODILE_RUN;
    await hook(bash('npm publish # the command itself'), { env: attended });
    await hook(bash(`git push --force # ${STRIPE}`));
    await hook('{"tool_name": ');
    const [ask, block, error] = logged();
    expect(ask).toMatchObject({ kind: 'command', decision: 'ask', rule: 'local:npm publish' });
    // Claude Code's id for the call, so the window can put the decision under it (#157).
    expect(block).toEqual({
      at: expect.any(String),
      agent: 'claude-code',
      kind: 'secret',
      decision: 'block',
      rule: 'secrets:stripe-live-key',
      call: 'toolu_FIXTURE',
    });
    expect(error).toEqual({
      at: expect.any(String),
      agent: 'claude-code',
      kind: 'error',
      decision: 'block',
      rule: 'hook:error',
    });
    expect(readFileSync(paths().decisions, 'utf8')).not.toMatch(/sk_|the command itself/);
  });

  it("logs the hook's own ask on a word it can't read without the word", async () => {
    rules();
    await hook(bash('cat ~/.[]x[.y][]x[.y][]x[.y][]x[.y] # the command itself'));
    expect(logged()).toMatchObject([{ kind: 'file', rule: 'files:glob' }]);
    expect(readFileSync(paths().decisions, 'utf8')).not.toMatch(/x\[\.y|the command itself/);
  });

  it("logs the call's id only when it is an id, never other text", async () => {
    rules();
    const odd = (id: unknown) =>
      JSON.stringify({ ...JSON.parse(bash('git push --force')), tool_use_id: id });
    await hook(odd('git push --force; cat .env'));
    await hook(odd(42));
    expect(logged().map((l) => l.call)).toEqual([undefined, undefined]);
  });
});

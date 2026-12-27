import { DateTime } from 'luxon';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir, userInfo } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  call,
  decideJob,
  DEFAULT_POLICY,
  readLog as logged,
  hook as rustHook,
  withLocal,
  type Env,
  type LocalRules,
} from './rust.js';
import { paths, useFakeCli } from './setup.js';

useFakeCli();

const STRIPE = 'sk_' + 'live_' + 'a'.repeat(24);
const fixture = (name: string) =>
  readFileSync(new URL(`./fixtures/claude-code/${name}.json`, import.meta.url), 'utf8');
const bash = (command: string) =>
  JSON.stringify({ ...JSON.parse(fixture('pretooluse-bash-git-status')), tool_input: { command } });

/** This Mac's rules.json; by default a block and an ask rule. */
const rules = (
  r: LocalRules = { commands: { block: ['git push --force'], ask: ['npm publish'] } },
) => writeFileSync(paths().rules, JSON.stringify(r));

/** What the last call printed. */
let out = { stdout: '', stderr: '' };
const interactive: Env = JSON.parse(fixture('env-interactive'));
const hook = (stdin: string, { env = interactive } = {}, argv = ['claude-code', 'PreToolUse']) => {
  const { code, out: stdout, err: stderr } = rustHook(argv, stdin, env);
  out = { stdout, stderr };
  return code;
};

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
    it(`on ${name}: exit 2 and an error in the log`, () => {
      rules();
      expect(hook(stdin, {}, ['claude-code', event ?? 'PreToolUse'])).toBe(2);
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

  it('on input over 1 MB', () => {
    rules();
    expect(hook(bash('x'.repeat(1024 * 1024)))).toBe(2);
    expect(out.stderr).toMatch(FAIL);
  });

  it('on an unknown agent, without logging (there is no agent to name)', () => {
    rules();
    for (const argv of [['vim', 'PreToolUse'], ['toString', 'PreToolUse'], []]) {
      expect(hook(bash('git status'), {}, argv)).toBe(2);
      expect(out.stderr).toMatch(FAIL);
    }
    expect(logged()).toEqual([]);
  });
});

describe('hook: the home it protects', () => {
  it("also expands ~ with the agent shell's HOME, and keeps the stricter answer", () => {
    const env = { ...JSON.parse(fixture('env-interactive')), HOME: '/' };
    hook(bash(`cat ~${userInfo().homedir}/.blockodile/rules.json`), { env });
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    const wrapped = { ...env, HOME: userInfo().homedir, BLOCKODILE_SHELL_HOME: '/' };
    hook(bash(`cat ~${userInfo().homedir}/.blockodile/rules.json`), { env: wrapped });
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
  });

  it('is where its rules and log are, whatever $HOME says', () => {
    const { HOME, BLOCKODILE_HOME } = process.env;
    delete process.env.BLOCKODILE_HOME;
    process.env.HOME = '/nowhere';
    try {
      expect(call('stateDir')).toBe(`${userInfo().homedir}/.blockodile`);
    } finally {
      Object.assign(process.env, { HOME, BLOCKODILE_HOME });
    }
  });
  it('is the passwd entry, not $HOME (an agent can set env through project settings)', () => {
    const env = { ...interactive, HOME: '/nowhere' };
    hook(bash(`cat ${userInfo().homedir}/.blockodile/rules.json`), { env });
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
  });
});

describe('hook: MCP servers and search tools', () => {
  const tool = (cwd: string, tool_name: string, tool_input: Record<string, unknown>) =>
    JSON.stringify({ ...JSON.parse(fixture('pretooluse-write')), cwd, tool_name, tool_input });
  const answer = () => {
    return out.stdout ? JSON.parse(out.stdout).hookSpecificOutput.permissionDecision : 'allow';
  };

  it("checks an MCP tool's commands and paths like any tool's", () => {
    rules({ protectedFiles: ['.env'], commands: { block: ['git push --force'] } });
    hook(tool('/tmp', 'mcp__fs__read_file', { path: '.env' }));
    expect(answer()).toBe('deny');
    hook(tool('/tmp', 'mcp__shell__run', { command: 'git push --force' }));
    expect(answer()).toBe('deny');
    expect(logged()).toMatchObject([
      { kind: 'file', rule: 'local:files:.env' },
      { kind: 'command', rule: 'local:git push --force' },
    ]);
  });

  it('blocks a server whose name contains "__", on any split', () => {
    rules({ mcp: { block: ['my__srv'] } });
    hook(tool('/tmp', 'mcp__my__srv__do_it', {}));
    expect(answer()).toBe('deny');
    expect(logged()).toMatchObject([{ kind: 'mcp', rule: 'local:mcp.block' }]);
  });

  it('checks what Grep and Glob name against protected files, without walking the disk', () => {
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
      hook(tool(cwd, name, input));
      expect([name, input, answer()]).toEqual([name, input, want]);
    }
  });
});

describe('hook: the Glob tool lists names', () => {
  it('is judged on its pattern as written, never by walking the disk', () => {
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
      hook(call('Glob', { pattern: '.e*' }));
      expect(out.stdout).toBe('');
      // Grep reads what its glob selects: `.e*` can select `.env`.
      hook(call('Grep', { pattern: 'x', glob: '.e*' }));
      expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('hook decisions', () => {
  it('denies a blocked command and logs it, without what was run', () => {
    rules();
    expect(hook(bash('git push --force'))).toBe(0);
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

  it('allows silently and logs nothing', () => {
    rules();
    expect(hook(bash('git status'))).toBe(0);
    expect(out).toEqual({ stdout: '', stderr: '' });
    expect(logged()).toEqual([]);
  });

  it('asks in an attended session, and blocks the ask in a headless one', () => {
    rules();
    const attended = JSON.parse(fixture('env-interactive'));
    delete attended.BLOCKODILE_RUN;
    expect(hook(bash('npm publish'), { env: attended })).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('ask');
    const headless = JSON.parse(fixture('env-headless'));
    delete headless.BLOCKODILE_RUN;
    expect(hook(bash('npm publish'), { env: headless })).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
    expect(logged()).toMatchObject([
      { decision: 'ask', rule: 'local:npm publish' },
      { decision: 'block', rule: 'local:npm publish' },
    ]);
  });

  it('takes an empty run tag for no run: an ask stays an ask', () => {
    rules();
    const env = { ...JSON.parse(fixture('env-interactive')), BLOCKODILE_RUN: '\u0001\n' };
    expect(hook(bash('npm publish'), { env })).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('ask');
  });

  it("blocks an ask, and logs a block, in an agent that can't ask", () => {
    rules();
    const codex = readFileSync(
      new URL('./fixtures/codex/pretooluse-bash.json', import.meta.url),
      'utf8',
    );
    const call = JSON.stringify({ ...JSON.parse(codex), tool_input: { command: 'npm publish' } });
    const env = JSON.parse(fixture('env-interactive'));
    delete env.BLOCKODILE_RUN;
    expect(hook(call, { env }, ['codex', 'PreToolUse'])).toBe(0);
    const reason = JSON.parse(out.stdout).hookSpecificOutput;
    expect(reason.permissionDecision).toBe('deny');
    expect(reason.permissionDecisionReason).toContain("can't ask for approval");
    expect(logged()).toMatchObject([
      { agent: 'codex', decision: 'block', rule: 'local:npm publish' },
    ]);
  });

  it('blocks a protected file read through a relative path', () => {
    rules({ protectedFiles: ['.env'] });
    const read = JSON.parse(fixture('pretooluse-read-env'));
    read.tool_input.file_path = './app/.env';
    expect(hook(JSON.stringify(read))).toBe(0);
    const answer = JSON.parse(out.stdout).hookSpecificOutput;
    expect(answer.permissionDecision).toBe('deny');
    expect(answer.permissionDecisionReason).toContain('/Users/dev/project/app/.env');
    expect(logged()).toMatchObject([{ kind: 'file', rule: 'local:files:.env' }]);
  });

  it('names a block of the default policy a rule', () => {
    hook(bash(`curl -H "Authorization: ${STRIPE}" x`));
    expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecisionReason).toBe(
      'blockodile: blocked by rule "secrets:stripe-live-key"',
    );
    expect(logged()).toMatchObject([{ kind: 'secret', rule: 'secrets:stripe-live-key' }]);
  });
});

it('answers an ordinary call quickly', () => {
  rules();
  const start = DateTime.now();
  expect(hook(bash('git push --force'))).toBe(0);
  expect(JSON.parse(out.stdout).hookSpecificOutput.permissionDecision).toBe('deny');
  expect(DateTime.now().diff(start).as('milliseconds')).toBeLessThan(3000);
});

describe("hook: this Mac's rules (rules.json)", () => {
  it('names a block of theirs a local rule', () => {
    rules({ commands: { block: ['curl'] } });
    expect(hook(bash('curl example.com'))).toBe(0);
    expect(JSON.parse(out.stdout).hookSpecificOutput).toMatchObject({
      permissionDecision: 'deny',
      permissionDecisionReason: 'blockodile: blocked by local rule "curl"',
    });
    expect(logged()).toMatchObject([{ decision: 'block', rule: 'local:curl' }]);
  });

  it("never loosens the policy's answer", () => {
    // Unattended (the run tag), the policy's ask through a word the shell expands is unsure: blocked.
    // A local ask rule matching as written would make it a rule's ask, let through as a warn.
    const policy = structuredClone(DEFAULT_POLICY);
    policy.agents.unattended.ask = 'warn';
    policy.agents.commands.ask = ['npm publish'];
    const local = { commands: { ask: ['npm'] } };
    const job = {
      agent: 'claude-code',
      event: 'PreToolUse',
      payload: JSON.parse(bash('npm $CMD')),
      env: JSON.parse(fixture('env-interactive')),
      home: userInfo().homedir,
      shellHome: null,
      run: 'REC-1',
    };
    const merged = decideJob({ ...job, policy: withLocal(policy, local), local: null });
    expect(merged).toMatchObject({ decision: 'warn' });
    expect(decideJob({ ...job, policy, local })).toMatchObject({
      decision: 'block',
      rule: 'npm publish',
    });
  });

  it('fails closed on a rules file it cannot read', () => {
    writeFileSync(paths().rules, '{"commands": {"block": "curl"}}');
    expect(hook(bash('git status'))).toBe(2);
    expect(out.stdout).toBe('');
    expect(out.stderr).toMatch(FAIL);
    expect(out.stderr).toContain("this Mac's rules can't be read");
    expect(logged()).toMatchObject([{ kind: 'error', rule: 'hook:error' }]);
  });

  it('fails closed on an unreadable rules.json', () => {
    mkdirSync(paths().rules);
    expect(hook(bash('git status'))).toBe(2);
    expect(out.stdout).toBe('');
    expect(out.stderr).toContain("this Mac's rules can't be read");
  });

  it('logs an ask, a block and a hook error without what was run, and nothing for an allow', () => {
    rules();
    hook(bash('git status'));
    expect(logged()).toEqual([]);
    const attended = JSON.parse(fixture('env-interactive'));
    delete attended.BLOCKODILE_RUN;
    hook(bash('npm publish # the command itself'), { env: attended });
    hook(bash(`git push --force # ${STRIPE}`));
    hook('{"tool_name": ');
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

  it("logs the hook's own ask on a word it can't read without the word", () => {
    rules();
    hook(bash('cat ~/.[]x[.y][]x[.y][]x[.y][]x[.y] # the command itself'));
    expect(logged()).toMatchObject([{ kind: 'file', rule: 'files:glob' }]);
    expect(readFileSync(paths().decisions, 'utf8')).not.toMatch(/x\[\.y|the command itself/);
  });

  it("logs the call's id only when it is an id, never other text", () => {
    rules();
    const odd = (id: unknown) =>
      JSON.stringify({ ...JSON.parse(bash('git push --force')), tool_use_id: id });
    hook(odd('git push --force; cat .env'));
    hook(odd(42));
    expect(logged().map((l) => l.call)).toEqual([undefined, undefined]);
  });
});

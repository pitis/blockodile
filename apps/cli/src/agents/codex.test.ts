import { execFileSync } from 'node:child_process';
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { POLICY } from '../../test/setup.js';
import { codex } from './codex.js';
import type { Outcome } from './types.js';

const fx = (n: string) =>
  JSON.parse(readFileSync(new URL(`../../test/fixtures/codex/${n}.json`, import.meta.url), 'utf8'));
const policy = (over: object = {}) =>
  ({ ...POLICY, agents: { ...POLICY.agents, ...over } }) as never;
const BIN = '/Library/Application Support/Blockodile/bin/blockodile';

describe('Codex normalise', () => {
  it('maps Bash to a command with the model', () => {
    expect(codex.normalise('PreToolUse', fx('pretooluse-bash'), {})).toEqual({
      actions: [{ kind: 'command', command: 'git status' }],
      input: 'git status',
      model: 'gpt-5-codex',
      cwd: '/Users/dev/project',
      headless: false,
    });
  });
  it('maps UserPromptSubmit to its text, scanned as input', () => {
    expect(codex.normalise('UserPromptSubmit', fx('userpromptsubmit'), {})).toMatchObject({
      actions: [],
      input: 'Run git status and say done.',
    });
  });
  it('maps mcp__server__tool with its input read for paths', () => {
    expect(codex.normalise('PreToolUse', fx('pretooluse-mcp'), {})?.actions).toEqual([
      { kind: 'mcp', server: 'filesystem' },
      { kind: 'file', path: '/Users/dev/project/.env' },
    ]);
  });
  it('maps every file apply_patch touches to a file action', () => {
    expect(codex.normalise('PreToolUse', fx('pretooluse-apply-patch'), {})?.actions).toEqual([
      { kind: 'file', path: 'notes.txt' },
    ]);
    const patch =
      '*** Begin Patch\n*** Add File: a/.env\n+x\n*** Delete File: b.txt\n*** Update File: c.ts\n*** Move to: d/.env\n@@\n-1\n+2\n*** End Patch';
    expect(
      codex.normalise(
        'PreToolUse',
        { ...fx('pretooluse-apply-patch'), tool_input: { command: patch } },
        {},
      )?.actions,
    ).toEqual(['a/.env', 'b.txt', 'c.ts', 'd/.env'].map((path) => ({ kind: 'file', path })));
  });
  it('throws on junk', () => {
    expect(() => codex.normalise('Stop', {}, {})).toThrow();
    expect(() =>
      codex.normalise('PreToolUse', { tool_name: 'Bash', tool_input: {} }, {}),
    ).toThrow();
  });
});

const o = (decision: Outcome['decision']): Outcome => ({
  decision,
  rule: 'r',
  kind: 'command',
  target: 't',
  snippet: 's',
  message: 'nope',
});

describe('Codex respond', () => {
  it('denies on block and ask (Codex does not support ask), prints nothing on allow and warn', () => {
    for (const d of ['block', 'ask'] as const) {
      expect(JSON.parse(codex.respond('PreToolUse', o(d)).stdout).hookSpecificOutput).toEqual({
        hookEventName: 'PreToolUse',
        permissionDecision: 'deny',
        permissionDecisionReason: 'nope',
      });
      expect(JSON.parse(codex.respond('UserPromptSubmit', o(d)).stdout)).toEqual({
        decision: 'block',
        reason: 'nope',
      });
    }
    for (const d of ['allow', 'warn'] as const)
      expect(codex.respond('PreToolUse', o(d))).toEqual({ stdout: '', exitCode: 0 });
  });
});

describe('Codex managedFiles', () => {
  it('writes requirements.toml for a full policy', () => {
    const f = codex.managedFiles(
      policy({
        commands: { block: ['git push --force', 'a"b\\c'], ask: ['npm publish'] },
        noBypass: true,
        lockHooks: true,
      }),
      BIN,
      '/',
    );
    expect(f).toHaveLength(1);
    expect(f[0]!.path).toMatch(/etc\/codex\/requirements\.toml$/);
    expect(f[0]!.content).toMatchInlineSnapshot(`
      "allowed_approval_policies = ["untrusted", "on-request"]
      allowed_sandbox_modes = ["read-only", "workspace-write"]
      allow_managed_hooks_only = true

      [features]
      hooks = true
      unified_exec = false

      [hooks]
      managed_dir = "/Library/Application Support/Blockodile"

      [[hooks.PreToolUse]]
      matcher = "*"
      [[hooks.PreToolUse.hooks]]
      type = "command"
      command = "'/Library/Application Support/Blockodile/bin/blockodile' hook codex PreToolUse"
      timeout = 10

      [[hooks.UserPromptSubmit]]
      matcher = "*"
      [[hooks.UserPromptSubmit.hooks]]
      type = "command"
      command = "'/Library/Application Support/Blockodile/bin/blockodile' hook codex UserPromptSubmit"
      timeout = 10

      [rules]
      prefix_rules = [
        { pattern = [{ token = "git" }, { token = "push" }, { token = "--force" }], decision = "forbidden", justification = "blockodile rule \\"git push --force\\"" },
        { pattern = [{ token = "a\\"b\\\\c" }], decision = "forbidden", justification = "blockodile rule \\"a\\"b\\\\c\\"" },
        { pattern = [{ token = "npm" }, { token = "publish" }], decision = "prompt", justification = "blockodile rule \\"npm publish\\"" },
      ]
      "
    `);
  });
  it('writes no bypass keys, lock or rules when the policy has none', () => {
    const c = codex.managedFiles(policy(), BIN, '/')[0]!.content;
    expect(c).not.toMatch(/allowed_|allow_managed|prefix_rules/);
    expect(c).toContain('[features]\nhooks = true');
  });
  it('writes a hook command that survives a bin path with a space and a quote through sh', () => {
    const dir = mkdtempSync(join(tmpdir(), "bin dir it's-"));
    const bin = join(dir, 'bin', 'blockodile');
    execFileSync('mkdir', ['-p', join(dir, 'bin')]);
    writeFileSync(bin, '#!/bin/sh\necho "$@"\n');
    chmodSync(bin, 0o755);
    const toml = codex.managedFiles(policy(), bin, dir)[0]!.content;
    // A TOML basic string holds only \\ and \" escapes here: decode them like a TOML parser.
    const raw = /command = "(.*)"/.exec(toml)![1]!;
    const command = JSON.parse(`"${raw}"`) as string;
    expect(execFileSync('/bin/sh', ['-c', command]).toString().trim()).toBe(
      'hook codex PreToolUse',
    );
    rmSync(dir, { recursive: true, force: true });
  });
});

describe('Codex bypasses', () => {
  const tool = (tool_name: string, tool_input: object) =>
    codex.normalise('PreToolUse', { ...fx('pretooluse-bash'), tool_name, tool_input }, {})!;
  it('always writes unified_exec = false (write_stdin skips PreToolUse)', () => {
    expect(codex.managedFiles(policy(), BIN, '/')[0]!.content).toContain(
      '[features]\nhooks = true\nunified_exec = false',
    );
  });
  it('reads write_stdin chars as a command', () => {
    expect(tool('write_stdin', { session_id: 1, chars: 'git push --force\n' }).actions).toEqual([
      { kind: 'command', command: 'git push --force\n' },
    ]);
  });
  it('reads a Bash apply_patch heredoc as a patch', () => {
    const cmd =
      "apply_patch <<'EOF'\n*** Begin Patch\n*** Update File: .env\n@@\n-a\n+b\n*** End Patch\nEOF";
    expect(tool('Bash', { command: cmd }).actions).toEqual([
      { kind: 'command', command: cmd },
      { kind: 'file', path: '.env' },
    ]);
    expect(tool('Bash', { command: 'cd x && applypatch "bad"' }).actions).toContainEqual(
      expect.objectContaining({ kind: 'unreadable' }),
    );
    expect(tool('Bash', { command: 'echo apply_patching' }).actions).toHaveLength(1);
    const body = '\n*** Begin Patch\n*** Update File: .env\n*** End Patch\nEOF';
    for (const head of [
      "apply_patch<<'EOF'",
      "'apply_patch' <<'EOF'",
      "/usr/bin/apply_patch <<'EOF'",
      "cd x && applypatch <<'EOF'",
    ])
      expect(tool('Bash', { command: head + body }).actions).toContainEqual({
        kind: 'file',
        path: '.env',
      });
    const patch =
      "<<'EOF'\n*** Begin Patch\n*** Update File: .env\n*** Move to: e.txt\n*** End Patch\nEOF";
    for (const command of [
      `if true; then apply_patch ${patch}\nfi`,
      `for i in 1; do apply_patch ${patch}\ndone`,
      `while true; do apply_patch ${patch}\ndone`,
      `! apply_patch ${patch}`,
      `A=1 apply_patch ${patch}`,
      `command apply_patch ${patch}`,
      `time apply_patch ${patch}`,
      `env A=1 timeout 5 apply_patch ${patch}`,
      `{ apply_patch ${patch}\n}`,
    ])
      expect(tool('Bash', { command }).actions, command).toContainEqual({
        kind: 'file',
        path: '.env',
      });
    // Plain mentions are not patches.
    for (const command of ['rg apply_patch src', 'git commit -m "fix apply_patch"'])
      expect(tool('Bash', { command }).actions).toEqual([{ kind: 'command', command }]);
  });
});

describe('TOML strings', () => {
  it('escape quotes, backslashes and control characters', async () => {
    const { tomlStr } = await import('./quote.js');
    expect(tomlStr('a"b\\c\nd\u0001e\u007f')).toBe('"a\\"b\\\\c\\nd\\u0001e\\u007f"');
  });
});

describe('Codex apply_patch reading', () => {
  const acts = (command: string) =>
    codex.normalise('PreToolUse', { ...fx('pretooluse-apply-patch'), tool_input: { command } }, {})!
      .actions;
  const unreadable = [expect.objectContaining({ kind: 'unreadable', rule: 'patch:unreadable' })];
  const file = (path: string) => [{ kind: 'file', path }];

  it('reads odd spacing, case, indentation and CRLF', () => {
    expect(acts('***  update file: .env\n@@\n-a\n+b')).toEqual(file('.env'));
    expect(acts('*** Begin Patch\r\n*** Add File: .env\r\n+x\r\n*** End Patch\r\n')).toEqual(
      file('.env'),
    );
    expect(acts('  *** DELETE FILE :  a/.env  \n')).toEqual(file('a/.env'));
    expect(acts('***Move to: .env')).toEqual(file('.env'));
    expect(acts('*** Update File: a\n*** End of File')).toEqual(file('a'));
  });
  it('blocks a patch it cannot read: an unknown *** line, or no path at all', () => {
    expect(acts('*** Update File: a\n*** Rename File: .env')).toEqual(unreadable);
    expect(acts('*** Begin Patch\n*** End Patch')).toEqual(unreadable);
    expect(acts('nothing here')).toEqual(unreadable);
  });
  it('is blocked by decide, even when an unattended ask would be let through', async () => {
    const { decide } = await import('../evaluate.js');
    const n = codex.normalise(
      'PreToolUse',
      { ...fx('pretooluse-apply-patch'), tool_input: { command: '*** Weird: x' } },
      {},
    )!;
    const p = policy({ unattended: { ask: 'warn' } });
    expect(decide(p, { ...n, headless: true }, { home: '/h', run: 'R' })).toMatchObject({
      decision: 'block',
      rule: 'patch:unreadable',
    });
  });
});

describe('Codex MCP searches', () => {
  it("keeps the name check for a home-anchored folder under the server's root (the CLI's folder)", async () => {
    const home = realpathSync(mkdtempSync(join(tmpdir(), 'home-')));
    for (const d of ['.blockodile', 'proj']) mkdirSync(join(home, d));
    writeFileSync(join(home, '.blockodile/rules.json'), 'x');
    const { decide } = await import('../evaluate.js');
    const n = codex.normalise(
      'PreToolUse',
      {
        ...fx('pretooluse-mcp'),
        cwd: join(home, 'proj'),
        tool_name: 'mcp__filesystem__search_files',
        tool_input: { path: home, include: ['.blockod?le/*'] },
      },
      {},
    )!;
    expect(decide(policy(), n, { home, run: null })).toMatchObject({
      decision: 'block',
      rule: 'files:~/.blockodile/**',
    });
    rmSync(home, { recursive: true, force: true });
  });
});

describe('Codex file tools with no path', () => {
  it('reads an apply_patch with no patch text as unreadable, never no action', () => {
    for (const tool_input of [{}, { command: 7 }]) {
      const n = codex.normalise('PreToolUse', { ...fx('pretooluse-apply-patch'), tool_input }, {})!;
      expect(n.actions).toContainEqual(expect.objectContaining({ kind: 'unreadable' }));
    }
  });
});

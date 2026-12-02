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
import { claudeCode } from './claude-code.js';
import type { Outcome } from './types.js';

const fixture = (name: string) =>
  JSON.parse(
    readFileSync(new URL(`../../test/fixtures/claude-code/${name}.json`, import.meta.url), 'utf8'),
  ) as Record<string, unknown>;
const interactive = fixture('env-interactive') as Record<string, string>;
const headless = fixture('env-headless') as Record<string, string>;
const tool = (name: string, input: Record<string, unknown>) => ({
  ...fixture('pretooluse-write'),
  tool_name: name,
  tool_input: input,
});
const pre = (payload: unknown, env = interactive) =>
  claudeCode.normalise('PreToolUse', payload, env);

describe('Claude Code normalise', () => {
  it('reads Bash as a command, and headless from the environment', () => {
    expect(pre(fixture('pretooluse-bash-git-status-interactive'))).toEqual({
      actions: [{ kind: 'command', command: 'git status' }],
      input: 'git status',
      cwd: '/Users/dev/project',
      headless: false,
    });
    expect(pre(fixture('pretooluse-bash-git-status'), headless)?.headless).toBe(true);
    expect(pre(fixture('pretooluse-bash-git-status'), {})?.headless).toBe(false);
  });

  it('reads Read, Edit and Write as files', () => {
    expect(pre(fixture('pretooluse-read-env'))?.actions).toEqual([
      { kind: 'file', path: '/Users/dev/project/.env' },
    ]);
    expect(pre(fixture('pretooluse-edit'))?.actions).toEqual([
      { kind: 'file', path: '/Users/dev/project/notes.txt' },
    ]);
    const write = pre(fixture('pretooluse-write'));
    expect(write?.actions).toEqual([{ kind: 'file', path: '/Users/dev/project/new.txt' }]);
    // The whole tool input is scanned for secrets, the written content included.
    expect(write?.input).toContain('"content":"hi\\n"');
  });

  it('reads MultiEdit and NotebookEdit as files', () => {
    expect(pre(tool('MultiEdit', { file_path: '/p/a.ts', edits: [] }))?.actions).toEqual([
      { kind: 'file', path: '/p/a.ts' },
    ]);
    expect(pre(tool('NotebookEdit', { notebook_path: '/p/n.ipynb' }))?.actions).toEqual([
      { kind: 'file', path: '/p/n.ipynb' },
    ]);
  });

  it("reads Grep as a search of its path with its globs, and Glob's pattern as a file", () => {
    expect(pre(fixture('pretooluse-grep'))?.actions).toEqual([
      { kind: 'search', path: undefined, globs: [] },
    ]);
    expect(pre(tool('Grep', { pattern: 'x', path: '/p/.env' }))?.actions).toEqual([
      { kind: 'search', path: '/p/.env', globs: [] },
    ]);
    // Claude Code splits on whitespace, then on commas in a piece without a {…} pair.
    expect(
      pre(tool('Grep', { pattern: 'x', path: '/p', glob: '*.{ts,tsx} .env*,*.md' }))?.actions,
    ).toEqual([{ kind: 'search', path: '/p', globs: ['*.{ts,tsx}', '.env*', '*.md'] }]);
    // An unbalanced brace: every comma piece as a name, and the glob selects everything (`*`).
    expect(pre(tool('Grep', { pattern: 'x', glob: '{.env, x' }))?.actions).toEqual([
      { kind: 'search', path: undefined, globs: ['.env', 'x', '*'] },
    ]);
    expect(pre(fixture('pretooluse-glob'))?.actions).toEqual([{ kind: 'file', path: '*.txt' }]);
    expect(pre(tool('Glob', { pattern: '**/.env', path: '/p' }))?.actions).toEqual([
      { kind: 'file', path: '/p/**/.env' },
    ]);
    expect(pre(tool('Glob', { path: '/p' }))!.actions).toEqual([
      expect.objectContaining({ kind: 'unreadable', rule: 'tool:unreadable', target: 'Glob' }),
    ]);
  });

  it('reads file:// URIs, argv arrays and keys in any case', () => {
    expect(
      pre(tool('FutureTool', { uri: 'file:///p/.env', other: 'https://x/.env' }))?.actions,
    ).toEqual([{ kind: 'uri', uri: 'file:///p/.env' }]);
    expect(
      pre(tool('mcp__fs__move_file', { source: '/p/.env', destination: '/q/x', Dest: '/q/y' }))
        ?.actions,
    ).toEqual([
      { kind: 'mcp', server: 'fs' },
      ...['/p/.env', '/q/x', '/q/y'].map((path) => ({ kind: 'file', path })),
    ]);
    expect(pre(tool('FutureTool', { Command: 'cat .env' }))?.actions).toEqual([
      { kind: 'command', command: 'cat .env' },
    ]);
    // An argv array is quoted word by word, so `sh -c '<script>'` keeps its script whole.
    expect(
      pre(tool('FutureTool', { cmd: ['sh', '-c', "git push --force; echo it's"] }))?.actions,
    ).toEqual([{ kind: 'command', command: `'sh' '-c' 'git push --force; echo it'\\''s'` }]);
    expect(
      pre(tool('ReadMcpResourceTool', { server: 'fs', uri: 'file:///p/.ssh/id_rsa' }))?.actions,
    ).toEqual([
      { kind: 'mcp', server: 'fs' },
      { kind: 'uri', uri: 'file:///p/.ssh/id_rsa' },
    ]);
  });

  it('reads the commands and paths of a tool it does not know, at any depth', () => {
    expect(pre(tool('Monitor', { command: 'git push --force', timeout_ms: 1 }))?.actions).toEqual([
      { kind: 'command', command: 'git push --force' },
    ]);
    expect(
      pre(
        tool('FutureTool', {
          steps: [{ cmd: 'cat .env' }, { run: { script: 'ls' } }],
          target: { file_path: '/p/a', filePath: '/p/b', notebook_path: '/p/c.ipynb' },
          path: '/p/d',
          paths: ['/p/e', 7],
          content: 'path',
        }),
      )?.actions,
    ).toEqual(
      expect.arrayContaining([
        { kind: 'command', command: 'cat .env' },
        { kind: 'command', command: 'ls' },
        ...['/p/a', '/p/b', '/p/c.ipynb', '/p/d', '/p/e'].map((p) => ({ kind: 'file', path: p })),
      ]),
    );
    expect(pre(tool('WebFetch', { url: 'https://x.dev' }))?.actions).toEqual([]);
  });

  it('reads mcp__<server>__<tool> and the MCP resource tools as MCP calls', () => {
    expect(pre(tool('mcp__github__create_issue', { title: 't' }))?.actions).toEqual([
      { kind: 'mcp', server: 'github' },
    ]);
    // Its input gets the same command and path reading as any tool.
    expect(pre(tool('mcp__fs__read_file', { path: '.env' }))?.actions).toEqual([
      { kind: 'mcp', server: 'fs' },
      { kind: 'file', path: '.env' },
    ]);
    expect(pre(tool('mcp__shell__run', { command: 'git push --force' }))?.actions).toEqual([
      { kind: 'mcp', server: 'shell' },
      { kind: 'command', command: 'git push --force' },
    ]);
    // A server name may itself contain "__": every split is a candidate.
    expect(pre(tool('mcp__my__srv__do_it', {}))?.actions).toEqual([
      { kind: 'mcp', server: 'my' },
      { kind: 'mcp', server: 'my__srv' },
    ]);
    expect(pre(tool('ReadMcpResourceTool', { server: 'db', uri: 'x' }))?.actions).toEqual([
      { kind: 'mcp', server: 'db' },
    ]);
  });

  it('still scans an unchecked tool for secrets', () => {
    expect(pre(tool('WebFetch', { url: 'https://x.dev' }))).toEqual({
      actions: [],
      input: '{"url":"https://x.dev"}',
      cwd: '/Users/dev/project',
      headless: false,
    });
  });

  it('reads UserPromptSubmit as a prompt', () => {
    const prompt = 'Run git status with the Bash tool, then say done.';
    expect(
      claudeCode.normalise('UserPromptSubmit', fixture('userpromptsubmit-interactive'), headless),
    ).toEqual({
      actions: [],
      input: prompt,
      cwd: '/Users/dev/project',
      headless: true,
    });
  });

  it.each([
    ['Read', {}],
    ['Read', { file_path: 1 }],
    ['Edit', {}],
    ['Write', { file_path: '' }],
    ['MultiEdit', {}],
    ['NotebookEdit', { file_path: '/p/x.ipynb' }],
    ['Glob', {}],
  ])('a file tool with no path (%s %j) is unreadable, never no action', (name, input) => {
    expect(pre(tool(name, input))!.actions).toEqual([
      expect.objectContaining({ kind: 'unreadable', rule: 'tool:unreadable', target: name }),
    ]);
  });

  it('throws on an unknown event or a payload it cannot read', () => {
    expect(() => claudeCode.normalise('Stop', fixture('pretooluse-write'), interactive)).toThrow();
    expect(() => pre(null)).toThrow();
    expect(() => pre([])).toThrow();
    expect(() => pre({ ...fixture('pretooluse-write'), tool_name: 3 })).toThrow();
    expect(() => pre({ ...fixture('pretooluse-write'), tool_input: 'x' })).toThrow();
    expect(() => pre(tool('Bash', {}))).toThrow();
    expect(() =>
      claudeCode.normalise('UserPromptSubmit', fixture('pretooluse-write'), interactive),
    ).toThrow();
  });
});

const outcome = (decision: Outcome['decision']): Outcome => ({
  decision,
  rule: decision === 'allow' ? null : 'git push --force',
  kind: 'command',
  target: 'git push',
  snippet: 'git push --force',
  message: 'blockodile: blocked by rule "git push --force"',
});

describe('Claude Code respond', () => {
  it('denies a blocked tool call with exit 0 and the reason', () => {
    const r = claudeCode.respond('PreToolUse', outcome('block'));
    expect(r.exitCode).toBe(0);
    expect(JSON.parse(r.stdout)).toEqual({
      hookSpecificOutput: {
        hookEventName: 'PreToolUse',
        permissionDecision: 'deny',
        permissionDecisionReason: 'blockodile: blocked by rule "git push --force"',
      },
    });
  });

  it('asks on ask', () => {
    const r = claudeCode.respond('PreToolUse', outcome('ask'));
    expect(r.exitCode).toBe(0);
    expect(JSON.parse(r.stdout).hookSpecificOutput.permissionDecision).toBe('ask');
  });

  it('prints nothing on warn and allow, so the usual permission flow goes on', () => {
    for (const event of ['PreToolUse', 'UserPromptSubmit'])
      for (const d of ['warn', 'allow'] as const)
        expect(claudeCode.respond(event, outcome(d))).toEqual({ stdout: '', exitCode: 0 });
  });

  it('blocks a prompt on block, and on ask (prompts have no ask)', () => {
    for (const d of ['block', 'ask'] as const) {
      const r = claudeCode.respond('UserPromptSubmit', outcome(d));
      expect(r.exitCode).toBe(0);
      expect(JSON.parse(r.stdout)).toEqual({
        decision: 'block',
        reason: 'blockodile: blocked by rule "git push --force"',
      });
    }
  });

  it('throws on an unknown event', () => {
    expect(() => claudeCode.respond('Stop', outcome('block'))).toThrow();
  });
});

describe('the generated hook command', () => {
  it('survives a bin path with a space and a quote when run through sh', () => {
    const dir = mkdtempSync(join(tmpdir(), "bin dir it's-"));
    const bin = join(dir, 'blockodile');
    writeFileSync(bin, '#!/bin/sh\necho "$@"\n');
    chmodSync(bin, 0o755);
    const policy = structuredClone(POLICY) as never;
    const file = claudeCode.managedFiles(policy, bin, dir)[0]!;
    const command = JSON.parse(file.content).hooks.PreToolUse[0].hooks[0].command;
    expect(execFileSync('/bin/sh', ['-c', command]).toString().trim()).toBe(
      'hook claude-code PreToolUse',
    );
    rmSync(dir, { recursive: true, force: true });
  });
});

describe('Claude Code MCP searches', () => {
  it("keeps the name check for a home-anchored folder under the server's root", async () => {
    const home = realpathSync(mkdtempSync(join(tmpdir(), 'home-')));
    for (const d of ['.ssh', 'proj']) mkdirSync(join(home, d));
    writeFileSync(join(home, '.ssh/id_rsa'), 'x');
    const { decide } = await import('../evaluate.js');
    const n = pre({
      ...tool('mcp__filesystem__search', { path: home, include: ['*/id_rsa'] }),
      cwd: join(home, 'proj'),
    })!;
    const p = { ...POLICY, agents: { ...POLICY.agents, protectedFiles: ['~/.ssh/**'] } } as never;
    expect(decide(p, n, { home, run: null })).toMatchObject({
      decision: 'block',
      rule: 'files:~/.ssh/**',
    });
    rmSync(home, { recursive: true, force: true });
  });
});

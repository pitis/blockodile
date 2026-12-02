import { execFileSync } from 'node:child_process';
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { POLICY } from '../../test/setup.js';
import { cursor } from './cursor.js';
import type { Outcome } from './types.js';

const fx = (n: string) =>
  JSON.parse(
    readFileSync(new URL(`../../test/fixtures/cursor/${n}.json`, import.meta.url), 'utf8'),
  );
const norm = (event: string, n: string) => cursor.normalise(event, fx(n), {})!;

describe('Cursor normalise', () => {
  it('maps each hook, with the model', () => {
    expect(norm('beforeShellExecution', 'beforeshellexecution')).toEqual({
      actions: [{ kind: 'command', command: 'git status' }],
      input: 'git status',
      model: 'claude-4.5-sonnet',
      cwd: '/Users/dev/project',
      headless: false,
    });
    expect(norm('beforeReadFile', 'beforereadfile').actions).toEqual([
      { kind: 'file', path: '/Users/dev/project/.env' },
    ]);
    // The file's content is not scanned.
    expect(norm('beforeReadFile', 'beforereadfile').input).toBe('');
    expect(norm('beforeSubmitPrompt', 'beforesubmitprompt')).toMatchObject({
      actions: [],
      input: 'Run git status and say done.',
    });
    expect(norm('beforeMCPExecution', 'beforemcpexecution').actions).toEqual([
      { kind: 'mcp', server: 'github' },
    ]);
  });
  it('reads the JSON string tool_input of an MCP call for commands and paths', () => {
    const p = {
      ...fx('beforemcpexecution'),
      tool_input: '{"command":"git push --force","path":"/p/.env"}',
    };
    expect(cursor.normalise('beforeMCPExecution', p, {})?.actions).toEqual([
      { kind: 'mcp', server: 'github' },
      { kind: 'command', command: 'git push --force' },
      { kind: 'file', path: '/p/.env' },
    ]);
  });
  it('throws on junk, including an MCP input that is not JSON', () => {
    expect(() => cursor.normalise('stop', {}, {})).toThrow();
    expect(() =>
      cursor.normalise('beforeMCPExecution', { ...fx('beforemcpexecution'), tool_input: 'x{' }, {}),
    ).toThrow();
    expect(() => cursor.normalise('beforeShellExecution', null, {})).toThrow();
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
const r = (e: string, d: Outcome['decision']) => JSON.parse(cursor.respond(e, o(d)).stdout);

describe('Cursor preToolUse and attachments', () => {
  const pre = (tool_name: string, tool_input: unknown) =>
    cursor.normalise('preToolUse', { ...fx('beforeshellexecution'), tool_name, tool_input }, {})!;
  it('reads Write, Delete and Read as files, from an object or a JSON string', () => {
    expect(pre('Write', { file_path: '/p/.env', contents: 'x' }).actions).toEqual([
      { kind: 'file', path: '/p/.env' },
    ]);
    expect(pre('Delete', '{"path":"/p/.env"}').actions).toEqual([
      { kind: 'file', path: '/p/.env' },
    ]);
  });
  it('blocks a Write, Delete or Read that names no path (shape unknown)', () => {
    expect(pre('Write', { foo: 1 }).actions).toEqual([
      expect.objectContaining({ kind: 'unreadable' }),
    ]);
  });
  it('reads Grep as a search', () => {
    expect(pre('Grep', { pattern: 'x', path: '/p/.env', glob: '*.md' }).actions).toEqual([
      { kind: 'search', path: '/p/.env', globs: ['*.md'] },
      { kind: 'file', path: '/p/.env' },
    ]);
  });
  it('denies on ask (not enforced for preToolUse) and allows on warn', () => {
    expect(JSON.parse(cursor.respond('preToolUse', o('ask')).stdout)).toEqual({
      permission: 'deny',
      user_message: 'nope',
    });
    expect(JSON.parse(cursor.respond('preToolUse', o('warn')).stdout)).toEqual({
      permission: 'allow',
    });
  });
  it("reads a prompt's attached files", () => {
    const p = {
      ...fx('beforesubmitprompt'),
      attachments: [{ type: 'file', file_path: '/p/.env' }, 3],
    };
    expect(cursor.normalise('beforeSubmitPrompt', p, {})?.actions).toEqual([
      { kind: 'file', path: '/p/.env' },
    ]);
  });
});

describe('Cursor Grep and the no-path guard', () => {
  const pre = (tool_name: string, tool_input: unknown) =>
    cursor.normalise('preToolUse', { ...fx('beforeshellexecution'), tool_name, tool_input }, {})!;
  it('reads paths and file_path of a Grep as files, and an array glob like a string glob', () => {
    expect(pre('Grep', { pattern: 'S', paths: ['.env'] }).actions).toContainEqual({
      kind: 'file',
      path: '.env',
    });
    expect(pre('Grep', { pattern: 'S', file_path: '.env' }).actions).toContainEqual({
      kind: 'file',
      path: '.env',
    });
    expect(pre('Grep', { pattern: 'S', glob: ['*.md', '.env'] }).actions[0]).toEqual({
      kind: 'search',
      path: undefined,
      globs: ['*.md', '.env'],
    });
    expect(pre('Grep', { pattern: 'S', paths: ['src/**/*.ts'] }).actions).toContainEqual({
      kind: 'search',
      path: undefined,
      globs: ['src/**/*.ts'],
      dot: true,
    });
  });
  it('blocks a Grep that disables ignores', () => {
    expect(pre('Grep', { pattern: 'S', no_ignore: true }).actions).toContainEqual(
      expect.objectContaining({ rule: 'search:ignore-disabled' }),
    );
  });
  it('adds the unreadable block next to other actions when no file or uri was found', () => {
    const a = pre('Write', { command: 'x', content: 'y' }).actions;
    expect(a).toEqual([
      { kind: 'command', command: 'x' },
      expect.objectContaining({ kind: 'unreadable' }),
    ]);
    expect(pre('Write', { target_file: 'a', include: 'x' }).actions).toContainEqual(
      expect.objectContaining({ kind: 'unreadable' }),
    );
    expect(pre('Write', { file_path: '/p/a' }).actions).toEqual([{ kind: 'file', path: '/p/a' }]);
  });
});

describe('Cursor respond', () => {
  it('answers shell and MCP with permission, ask included', () => {
    for (const e of ['beforeShellExecution', 'beforeMCPExecution']) {
      expect(r(e, 'block')).toEqual({
        permission: 'deny',
        user_message: 'nope',
        agent_message: 'nope',
      });
      expect(r(e, 'ask').permission).toBe('ask');
      expect(r(e, 'warn')).toEqual({ permission: 'allow' });
      expect(r(e, 'allow')).toEqual({ permission: 'allow' });
    }
  });
  it('denies a read on block and ask', () => {
    expect(r('beforeReadFile', 'ask')).toEqual({ permission: 'deny', user_message: 'nope' });
    expect(r('beforeReadFile', 'block').permission).toBe('deny');
    expect(r('beforeReadFile', 'warn')).toEqual({ permission: 'allow' });
  });
  it('stops a prompt on block and ask', () => {
    for (const d of ['block', 'ask'] as const)
      expect(r('beforeSubmitPrompt', d)).toEqual({ continue: false, user_message: 'nope' });
    expect(r('beforeSubmitPrompt', 'warn')).toEqual({ continue: true });
  });
  it('throws on an unknown event', () =>
    expect(() => cursor.respond('stop', o('block'))).toThrow());
});

describe('Cursor managedFiles', () => {
  it('writes every hook with failClosed', () => {
    const f = cursor.managedFiles(POLICY as never, '/b/blockodile', '/');
    expect(f[0]!.path).toMatch(/(Cursor|cursor)\/hooks\.json$/);
    expect(JSON.parse(f[0]!.content)).toEqual({
      version: 1,
      hooks: Object.fromEntries(
        [
          'beforeShellExecution',
          'beforeMCPExecution',
          'beforeReadFile',
          'beforeSubmitPrompt',
          'preToolUse',
        ].map((e) => [
          e,
          [
            {
              command: `'/b/blockodile' hook cursor ${e}`,
              timeout: 10,
              failClosed: true,
              ...(e === 'preToolUse' && { matcher: 'Write|Delete|Grep|Read' }),
            },
          ],
        ]),
      ),
    });
  });
  it('writes a hook command that survives a bin path with a space and a quote through sh', () => {
    const dir = mkdtempSync(join(tmpdir(), "bin dir it's-"));
    const bin = join(dir, 'blockodile');
    writeFileSync(bin, '#!/bin/sh\necho "$@"\n');
    chmodSync(bin, 0o755);
    const command = JSON.parse(cursor.managedFiles(POLICY as never, bin, dir)[0]!.content).hooks
      .beforeShellExecution[0].command;
    expect(execFileSync('/bin/sh', ['-c', command]).toString().trim()).toBe(
      'hook cursor beforeShellExecution',
    );
    rmSync(dir, { recursive: true, force: true });
  });
});

describe('Cursor file tools with no path', () => {
  it('reads beforeReadFile and preToolUse file tools with no path as unreadable', () => {
    const read = { ...fx('beforereadfile'), file_path: undefined };
    expect(cursor.normalise('beforeReadFile', read, {})!.actions).toContainEqual(
      expect.objectContaining({ kind: 'unreadable' }),
    );
    for (const tool_name of ['Write', 'Delete', 'Read'])
      expect(
        cursor.normalise(
          'preToolUse',
          { ...fx('beforeshellexecution'), tool_name, tool_input: {} },
          {},
        )!.actions,
      ).toContainEqual(expect.objectContaining({ kind: 'unreadable' }));
  });
});

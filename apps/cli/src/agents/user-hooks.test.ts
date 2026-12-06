import { describe, expect, it } from 'vitest';
import { claudeCode, claudeUserState } from './claude-code.js';
import { codex } from './codex.js';
import { cursor } from './cursor.js';
import { geminiCli } from './gemini-cli.js';
import { eventHooks, flatHooks, isOurs, Unreadable } from './user-hooks.js';

const BIN = '/Users/a/Library/Application Support/Blockodile/bin/blockodile';
const claude = claudeCode.userHook(BIN, '/Users/a');
const ours = (event: string) => `'${BIN}' hook claude-code ${event}`;
const commands = (s: Record<string, unknown>, event: string) =>
  ((s.hooks as Record<string, { hooks: { command: string }[] }[]>)[event] ?? []).flatMap((g) =>
    g.hooks.map((h) => h.command),
  );

describe('isOurs', () => {
  it("knows Blockodile's hook commands, wherever it was installed", () => {
    expect(isOurs(ours('PreToolUse'))).toBe(true);
    expect(isOurs("'/old/place/bin/blockodile' hook codex PreToolUse")).toBe(true);
    expect(isOurs('/usr/local/bin/blockodile hook cursor beforeReadFile')).toBe(true);
    expect(isOurs('my-linter --fix')).toBe(false);
    expect(isOurs(42)).toBe(false);
  });
});

describe("the hook in an agent's own settings", () => {
  const foreign = { matcher: 'Bash', hooks: [{ type: 'command', command: 'my-linter' }] };
  const theirs = {
    model: 'opus',
    permissions: { allow: ['Bash(ls)'] },
    hooks: { PreToolUse: [foreign] },
  };

  it("keeps everything that isn't ours", () => {
    const added = claude.add(theirs);
    expect(added.model).toBe('opus');
    expect(added.permissions).toEqual(theirs.permissions);
    expect(commands(added, 'PreToolUse')).toEqual(['my-linter', ours('PreToolUse')]);
    expect(commands(added, 'UserPromptSubmit')).toEqual([ours('UserPromptSubmit')]);
    expect(claude.remove(added)).toEqual(theirs);
  });

  it('replaces our old entries instead of doubling them', () => {
    const old = "'/old/place/bin/blockodile' hook claude-code PreToolUse";
    const before = {
      hooks: { PreToolUse: [{ matcher: '*', hooks: [{ type: 'command', command: old }] }] },
    };
    const added = claude.add(before);
    expect(commands(added, 'PreToolUse')).toEqual([ours('PreToolUse')]);
    expect(claude.add(added)).toEqual(added);
  });

  it('takes our hook out of a group it shares, leaving the rest of the group', () => {
    const shared = {
      matcher: '*',
      hooks: [
        { type: 'command', command: 'my-linter' },
        { type: 'command', command: ours('PreToolUse') },
      ],
    };
    expect(claude.remove({ hooks: { PreToolUse: [shared] } })).toEqual({
      hooks: { PreToolUse: [{ matcher: '*', hooks: [{ type: 'command', command: 'my-linter' }] }] },
    });
  });

  it('remove leaves no event or hooks key it emptied, and keeps your own empty ones', () => {
    expect(claude.remove(claude.add({}))).toEqual({});
    expect(claude.remove(claude.add({ hooks: { Stop: [] } }))).toEqual({ hooks: { Stop: [] } });
  });

  it("refuses hooks it can't read rather than overwrite them", () => {
    expect(() => claude.add({ hooks: [] })).toThrow(Unreadable);
    expect(() => claude.add({ hooks: { PreToolUse: 'x' } })).toThrow(Unreadable);
  });

  it('a path with a space and a quote stays one word', () => {
    const odd = claudeCode.userHook("/Users/a b/it's/bin/blockodile", '/Users/a b');
    expect(commands(odd.add({}), 'PreToolUse')).toEqual([
      "'/Users/a b/it'\\''s/bin/blockodile' hook claude-code PreToolUse",
    ]);
  });

  it('keeps the order of your keys', () => {
    expect(Object.keys(claude.add({ a: 1, hooks: {}, z: 2 }))).toEqual(['a', 'hooks', 'z']);
  });
});

describe("Claude Code's own settings", () => {
  it('lives in ~/.claude/settings.json, with a matcher for every tool and a 10 s timeout', () => {
    expect(claude.path).toBe('/Users/a/.claude/settings.json');
    expect(claude.add({}).hooks).toEqual({
      PreToolUse: [
        { matcher: '*', hooks: [{ type: 'command', command: ours('PreToolUse'), timeout: 10 }] },
      ],
      UserPromptSubmit: [
        { hooks: [{ type: 'command', command: ours('UserPromptSubmit'), timeout: 10 }] },
      ],
    });
  });

  it('turns disableAllHooks off, and says so only then', () => {
    expect(claude.add({ disableAllHooks: true }).disableAllHooks).toBeUndefined();
    expect(claude.note?.({ disableAllHooks: true })).toBe(
      'turned disableAllHooks off in /Users/a/.claude/settings.json',
    );
    expect(claude.note?.({})).toBeUndefined();
  });

  it('is on, missing or off', () => {
    expect(claudeUserState(claude.add({}), BIN)).toBe('on');
    expect(claudeUserState({}, BIN)).toBe('missing');
    expect(claudeUserState(claude.add({}), '/elsewhere/bin/blockodile')).toBe('missing');
    expect(claudeUserState({ ...claude.add({}), disableAllHooks: true }, BIN)).toBe('off');
  });
});

describe("the other agents' own settings (from their docs, untested)", () => {
  it('Gemini CLI: ~/.gemini/settings.json, its timeout in milliseconds', () => {
    const g = geminiCli.userHook(BIN, '/Users/a');
    expect(g.path).toBe('/Users/a/.gemini/settings.json');
    expect(g.add({}).hooks).toEqual({
      BeforeTool: [
        {
          matcher: '.*',
          hooks: [
            { type: 'command', command: `'${BIN}' hook gemini-cli BeforeTool`, timeout: 10000 },
          ],
        },
      ],
      BeforeAgent: [
        {
          hooks: [
            { type: 'command', command: `'${BIN}' hook gemini-cli BeforeAgent`, timeout: 10000 },
          ],
        },
      ],
    });
  });

  it('Codex: ~/.codex/hooks.json, and a word that you must trust it', () => {
    const c = codex.userHook(BIN, '/Users/a');
    expect(c.path).toBe('/Users/a/.codex/hooks.json');
    expect(Object.keys(c.add({}).hooks as object)).toEqual(['PreToolUse', 'UserPromptSubmit']);
    expect(c.note?.({})).toBe(
      "Codex runs a hook from your settings only once you trust it: open /hooks in Codex and trust Blockodile's.",
    );
  });

  it('Cursor: ~/.cursor/hooks.json, flat, failing closed, a foreign entry kept', () => {
    const c = cursor.userHook(BIN, '/Users/a');
    expect(c.path).toBe('/Users/a/.cursor/hooks.json');
    const mine = { command: 'my-check' };
    const added = c.add({ hooks: { beforeShellExecution: [mine] } });
    expect(added.version).toBe(1);
    const hooks = added.hooks as Record<
      string,
      { command: string; failClosed?: boolean; matcher?: string }[]
    >;
    expect(hooks.beforeShellExecution).toEqual([
      mine,
      { command: `'${BIN}' hook cursor beforeShellExecution`, timeout: 10, failClosed: true },
    ]);
    expect(hooks.preToolUse![0]!.matcher).toBe('Write|Delete|Grep|Read');
    expect(Object.keys(hooks)).toEqual([
      'beforeShellExecution',
      'beforeMCPExecution',
      'beforeReadFile',
      'beforeSubmitPrompt',
      'preToolUse',
    ]);
    expect(c.remove(added)).toEqual({ version: 1, hooks: { beforeShellExecution: [mine] } });
  });
});

describe('the shapes on their own', () => {
  it('eventHooks and flatHooks append after what is there', () => {
    const e = eventHooks([{ event: 'X', command: "'/b/blockodile' hook codex X", timeout: 1 }]);
    expect(e.add({ hooks: { X: [{ hooks: [] }] } }).hooks).toEqual({
      X: [
        { hooks: [] },
        { hooks: [{ type: 'command', command: "'/b/blockodile' hook codex X", timeout: 1 }] },
      ],
    });
    const f = flatHooks([
      { event: 'y', command: "'/b/blockodile' hook cursor y", timeout: 1, failClosed: true },
    ]);
    expect(f.add({ version: 2 })).toEqual({
      version: 2,
      hooks: { y: [{ command: "'/b/blockodile' hook cursor y", timeout: 1, failClosed: true }] },
    });
  });
});

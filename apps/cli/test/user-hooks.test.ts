import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { claudeCode, claudeState, codex, cursor, geminiCli } from './rust.js';

const BIN = '/Users/a/Library/Application Support/Blockodile/bin/blockodile';
const settings = (agent: typeof claudeCode, bin = BIN) => ({
  add: (s: Record<string, unknown>) => agent.add(s, bin),
  remove: agent.remove,
  own: agent.own,
});
const claude = settings(claudeCode);
const home = process.env.HOME;
beforeEach(() => void (process.env.HOME = '/Users/a'));
afterEach(() => void (process.env.HOME = home));
const ours = (event: string) => `'${BIN}' hook claude-code ${event}`;
const commands = (s: Record<string, unknown>, event: string) =>
  ((s.hooks as Record<string, { hooks: { command: string }[] }[]>)[event] ?? []).flatMap((g) =>
    g.hooks.map((h) => h.command),
  );

it("knows Blockodile's hook commands, wherever it was installed, and no others", () => {
  const hook = (command: unknown) => ({ type: 'command', command });
  const left = (command: unknown) =>
    claude.remove({ hooks: { PreToolUse: [{ hooks: [hook(command)] }] } });
  for (const command of [
    ours('PreToolUse'),
    "'/old/place/bin/blockodile' hook codex PreToolUse",
    '/usr/local/bin/blockodile hook cursor beforeReadFile',
  ])
    expect(left(command), command).toEqual({});
  for (const command of ['my-linter --fix', 42])
    expect(left(command)).toEqual({ hooks: { PreToolUse: [{ hooks: [hook(command)] }] } });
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
    expect(() => claude.add({ hooks: [] })).toThrow('unreadable hooks');
    expect(() => claude.add({ hooks: { PreToolUse: 'x' } })).toThrow('unreadable hooks');
  });

  it('a path with a space and a quote stays one word', () => {
    const odd = settings(claudeCode, "/Users/a b/it's/bin/blockodile");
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
    expect(claude.own().path).toBe('/Users/a/.claude/settings.json');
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
    expect(claude.own({ disableAllHooks: true }).note).toBe(
      'turned disableAllHooks off in /Users/a/.claude/settings.json',
    );
    expect(claude.own().note).toBeNull();
  });

  it('is on, missing or off', () => {
    expect(claudeState(claude.add({}), BIN)).toBe('on');
    expect(claudeState({}, BIN)).toBe('missing');
    expect(claudeState(claude.add({}), '/elsewhere/bin/blockodile')).toBe('missing');
    expect(claudeState({ ...claude.add({}), disableAllHooks: true }, BIN)).toBe('off');
  });
});

describe("the other agents' own settings (from their docs, untested)", () => {
  it('Gemini CLI: ~/.gemini/settings.json, its timeout in milliseconds', () => {
    const g = settings(geminiCli);
    expect(g.own().path).toBe('/Users/a/.gemini/settings.json');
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
    const c = settings(codex);
    expect(c.own().path).toBe('/Users/a/.codex/hooks.json');
    expect(Object.keys(c.add({}).hooks as object)).toEqual(['PreToolUse', 'UserPromptSubmit']);
    expect(c.own().note).toBe(
      "Codex runs a hook from your settings only once you trust it: open /hooks in Codex and trust Blockodile's.",
    );
  });

  it('Cursor: ~/.cursor/hooks.json, flat, failing closed, a foreign entry kept', () => {
    const c = settings(cursor);
    expect(c.own().path).toBe('/Users/a/.cursor/hooks.json');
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

it('the hook goes after what is there, and a version of yours stays', () => {
  const added = claude.add({ hooks: { PreToolUse: [{ hooks: [] }] } });
  expect((added.hooks as Record<string, unknown[]>).PreToolUse).toEqual([
    { hooks: [] },
    { matcher: '*', hooks: [{ type: 'command', command: ours('PreToolUse'), timeout: 10 }] },
  ]);
  expect(settings(cursor).add({ version: 2 }).version).toBe(2);
});

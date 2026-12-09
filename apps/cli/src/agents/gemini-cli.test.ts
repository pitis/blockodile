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
import { geminiCli } from './gemini-cli.js';
import type { Outcome } from './types.js';

const fx = (n: string) =>
  JSON.parse(
    readFileSync(new URL(`../../test/fixtures/gemini-cli/${n}.json`, import.meta.url), 'utf8'),
  );
const pre = (n: string) => geminiCli.normalise('BeforeTool', fx(n), {})!;
const policy = (over: object = {}) =>
  ({ ...POLICY, agents: { ...POLICY.agents, ...over } }) as never;

describe('Gemini CLI normalise', () => {
  it('maps tools to actions', () => {
    expect(pre('beforetool-shell')).toEqual({
      actions: [{ kind: 'command', command: 'git status' }],
      input: 'git status',
      cwd: '/Users/dev/project',
      headless: false,
    });
    for (const n of ['read-file', 'write-file', 'replace'])
      expect(pre(`beforetool-${n}`).actions).toHaveLength(1);
    expect(pre('beforetool-read-file').actions).toEqual([
      { kind: 'file', path: '/Users/dev/project/.env' },
    ]);
    expect(pre('beforetool-glob').actions).toEqual([{ kind: 'file', path: '*.txt' }]);
    expect(pre('beforetool-grep-search').actions).toEqual([
      { kind: 'search', path: undefined, globs: [], dot: true, rooted: true, deep: true },
    ]);
  });
  it('maps mcp_<server>_<tool> to an MCP call, with the server from mcp_context', () => {
    expect(pre('beforetool-mcp').actions).toEqual([{ kind: 'mcp', server: 'github' }]);
    const p = { ...fx('beforetool-mcp'), mcp_context: undefined, tool_name: 'mcp_my_srv_do' };
    expect(geminiCli.normalise('BeforeTool', p, {})!.actions).toEqual([
      { kind: 'mcp', server: 'my' },
      { kind: 'mcp', server: 'my_srv' },
    ]);
  });
  it('maps BeforeAgent to a prompt, and throws on junk', () => {
    expect(geminiCli.normalise('BeforeAgent', fx('beforeagent-prompt'), {})).toMatchObject({
      actions: [],
      input: 'Run git status and say done.',
    });
    expect(() => geminiCli.normalise('Stop', {}, {})).toThrow();
    expect(() => geminiCli.normalise('BeforeTool', null, {})).toThrow();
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

describe('Gemini CLI protected reads', () => {
  const call = (tool_name: string, tool_input: object, extra: object = {}) =>
    geminiCli.normalise(
      'BeforeTool',
      { ...fx('beforetool-shell'), tool_name, tool_input, ...extra },
      {},
    )!;
  it('reads read_many_files include globs and paths', () => {
    expect(call('read_many_files', { include: ['.env', 'src/**'] }).actions).toEqual([
      { kind: 'search', path: undefined, globs: ['.env'], dot: true, rooted: true },
      { kind: 'search', path: undefined, globs: ['src/**'], dot: true, rooted: true },
    ]);
    expect(call('read_many_files', { include: '.env' }).actions).toEqual([
      { kind: 'search', path: undefined, globs: ['.env'], dot: true, rooted: true },
    ]);
    expect(call('read_many_files', { paths: ['/p/.env'], include: [] }).actions).toEqual([
      { kind: 'file', path: '/p/.env' },
    ]);
  });
  it('decides: read_many_files of .env is blocked', async () => {
    const { decide } = await import('../evaluate.js');
    const n = call('read_many_files', { include: ['.env'] });
    expect(
      decide(policy({ protectedFiles: ['.env'] }), n, { home: '/h', run: null }).decision,
    ).toBe('block');
  });
  it("runs the shell tool's command from its dir_path", () => {
    expect(call('run_shell_command', { command: 'cat x', dir_path: 'sub' }).cwd).toBe(
      '/Users/dev/project/sub',
    );
    expect(call('run_shell_command', { command: 'cat x', dir_path: '/h/.blockodile' }).cwd).toBe(
      '/h/.blockodile',
    );
    expect(call('run_shell_command', { command: 'cat x' }).cwd).toBe('/Users/dev/project');
  });
  it("reads glob's path, and mcp_context for any tool name", () => {
    // Every root it may start from: cwd, `path`, `dir_path`.
    expect(call('glob', { pattern: '.env', path: '/p', dir_path: '/q' }).actions).toEqual([
      { kind: 'file', path: '.env' },
      { kind: 'file', path: '/p/.env' },
      { kind: 'file', path: '/q/.env' },
    ]);
    expect(
      call('create_issue', { title: 'x' }, { mcp_context: { server_name: 'github' } }).actions,
    ).toEqual([{ kind: 'mcp', server: 'github' }]);
  });
});

describe('Gemini CLI dot-matching include globs and ignore-disabling searches', () => {
  const read = (input: object) =>
    geminiCli.normalise(
      'BeforeTool',
      { ...fx('beforetool-shell'), tool_name: 'read_many_files', tool_input: input },
      {},
    )!;
  const verdict = async (input: object, protectedFiles: string[]) => {
    const { decide } = await import('../evaluate.js');
    return decide(policy({ protectedFiles }), read(input), { home: '/h', run: null }).decision;
  };
  it.each([
    [['?env'], '.env'],
    [['*'], '.npmrc'],
    [['?npmrc'], '.npmrc'],
    [['**/*env'], '.env'],
    [['.ENV'], '.env'],
    [['secret?/key'], 'secrets/**'],
    [['**/key'], 'secrets/**'],
  ])('blocks include %j with %s protected', async (include, protectedFile) => {
    expect(await verdict({ include }, [protectedFile])).toBe('block');
  });
  it('still allows a glob that cannot select a protected name', async () => {
    expect(await verdict({ include: ['src/*.ts'] }, ['.env', 'secrets/**'])).toBe('allow');
  });
  it.each([
    { useDefaultExcludes: false },
    { file_filtering_options: { respect_git_ignore: false } },
    { file_filtering_options: { respect_gemini_ignore: false } },
    { no_ignore: true },
  ])('blocks a search that disables ignores: %j', async (extra) => {
    const n = read({ include: ['src/*.ts'], ...extra });
    expect(n.actions).toContainEqual(expect.objectContaining({ rule: 'search:ignore-disabled' }));
    expect(await verdict({ include: ['src/*.ts'], ...extra }, ['.env'])).toBe('block');
  });
  it('allows the defaults', async () => {
    expect(
      await verdict(
        {
          include: ['src/*.ts'],
          useDefaultExcludes: true,
          file_filtering_options: { respect_git_ignore: true },
        },
        ['.env'],
      ),
    ).toBe('allow');
  });
});

describe('Gemini CLI include globs: absolute, on disk, no noise', () => {
  const dir = mkdtempSync(join(tmpdir(), 'inc-'));
  writeFileSync(join(dir, '.env.local'), 'x');
  writeFileSync(join(dir, 'a.ts'), 'x');
  const verdict = async (input: object, protectedFiles: string[], tool = 'read_many_files') => {
    const { decide } = await import('../evaluate.js');
    const n = geminiCli.normalise(
      'BeforeTool',
      { ...fx('beforetool-shell'), cwd: dir, tool_name: tool, tool_input: input },
      {},
    )!;
    return decide(policy({ protectedFiles }), n, { home: '/h', run: null }).decision;
  };
  it.each([
    [['/h/.blockodile/*']],
    [['~/.blockodile/*']],
    [['$HOME/.blockodile/credentials.jso?']],
    [['/h/.blockodile/{rules.json,x}']],
  ])('blocks include %j, whatever the policy', async (include) => {
    expect(await verdict({ include }, [])).toBe('block');
    expect(await verdict({ paths: include }, [])).toBe('block');
  });
  it.each([['?env.*'], ['*.local'], ['?ENV.LOCAL'], ['**/*.local'], ['*']])(
    'expands include %j on disk and blocks a protected hit (.env*)',
    async (g) => {
      expect(await verdict({ include: [g] }, ['.env*'])).toBe('block');
    },
  );
  it('allows a glob that matches nothing protected', async () => {
    expect(await verdict({ include: ['*.ts'] }, ['.env*'])).toBe('allow');
  });
  it('asks when the walk is too big to finish', async () => {
    const big = mkdtempSync(join(tmpdir(), 'big-'));
    for (let i = 0; i < 60; i++) {
      mkdirSync(join(big, `d${i}`));
      for (let j = 0; j < 200; j++) writeFileSync(join(big, `d${i}`, `f${j}`), '');
    }
    const { decide } = await import('../evaluate.js');
    const n = geminiCli.normalise(
      'BeforeTool',
      {
        ...fx('beforetool-shell'),
        cwd: big,
        tool_name: 'read_many_files',
        tool_input: { include: ['**/f*'] },
      },
      {},
    )!;
    expect(
      decide(policy({ protectedFiles: ['.env*'] }), n, { home: '/h', run: null }),
    ).toMatchObject({
      decision: 'ask',
      rule: 'files:glob',
    });
    // A slash-less grep_search include is walked at every depth too.
    const grep = geminiCli.normalise(
      'BeforeTool',
      {
        ...fx('beforetool-shell'),
        cwd: big,
        tool_name: 'grep_search',
        tool_input: { pattern: 'x', include_pattern: 'f*' },
      },
      {},
    )!;
    expect(
      decide(policy({ protectedFiles: ['.env*'] }), grep, { home: '/h', run: null }),
    ).toMatchObject({ decision: 'ask', rule: 'files:glob' });
    rmSync(big, { recursive: true, force: true });
  });
  it.each([['**/*.ts'], ['src/**/*.ts'], ['*/README.md'], ['*/*'], ['**/*']])(
    'allows include %j with no protected files',
    async (g) => {
      expect(await verdict({ include: [g] }, [])).toBe('allow');
    },
  );
});

describe('Gemini CLI: anchored patterns by root, escapes and extglob, grep_search include', () => {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'home-')));
  for (const d of ['.blockodile', '.ssh', 'proj']) mkdirSync(join(home, d));
  for (const f of ['.blockodile/rules.json', '.ssh/id_rsa', 'proj/.env.local'])
    writeFileSync(join(home, f), 'x');
  const proj = join(home, 'proj');
  const verdict = async (tool: string, input: object, protectedFiles: string[], cwd = proj) => {
    const { decide } = await import('../evaluate.js');
    const n = geminiCli.normalise(
      'BeforeTool',
      { ...fx('beforetool-shell'), cwd, tool_name: tool, tool_input: input },
      {},
    )!;
    return decide(policy({ protectedFiles }), n, { home, run: null });
  };
  it('keeps the name check for an MCP tool, whose root is its own', async () => {
    const ssh = await verdict('mcp_filesystem_search', { path: home, include: ['.ss?/*'] }, [
      '~/.ssh/**',
    ]);
    expect(ssh.decision).toBe('block');
    // No path: the server may search its own root, which can be the home folder.
    const token = await verdict('mcp_filesystem_search', { include: ['*/rules.json'] }, []);
    expect(token).toMatchObject({ decision: 'block', rule: 'files:~/.blockodile/**' });
  });
  it("skips it for Gemini's own tools when their root holds no anchored folder", async () => {
    expect((await verdict('read_many_files', { include: ['**/*.ts'] }, [])).decision).toBe('allow');
    expect((await verdict('grep_search', { pattern: 'x', include: '**/*.ts' }, [])).decision).toBe(
      'allow',
    );
  });
  it("keeps it for Gemini's own tools when their root holds one", async () => {
    // The folder is not on disk, so the walk finds nothing: the root above it decides.
    const bare = realpathSync(mkdtempSync(join(tmpdir(), 'bare-')));
    const { decide } = await import('../evaluate.js');
    const n = geminiCli.normalise(
      'BeforeTool',
      {
        ...fx('beforetool-shell'),
        cwd: bare,
        tool_name: 'read_many_files',
        tool_input: { include: ['*/rules.json'] },
      },
      {},
    )!;
    expect(decide(policy(), n, { home: bare, run: null }).decision).toBe('block');
    rmSync(bare, { recursive: true, force: true });
  });
  it.each([[{ paths: ['\\.env.local'] }], [{ include: ['@(.env)'] }]])(
    'asks on an escape or an extglob: %j',
    async (input) => {
      expect(await verdict('read_many_files', input, ['.env*'])).toMatchObject({
        decision: 'ask',
        rule: 'files:glob',
      });
    },
  );
  it('blocks an escaped include whose walk finds a protected file (the walk reads `\\` as the engine does)', async () => {
    expect(await verdict('read_many_files', { include: ['\\.env*'] }, ['.env*'])).toMatchObject({
      decision: 'block',
      rule: 'files:.env*',
    });
  });
  it('judges a grep_search include as its engine does: dotfiles match ?', async () => {
    const n = await verdict('grep_search', { pattern: 'x', include: '?env' }, ['.env']);
    expect(n).toMatchObject({ decision: 'block', rule: 'files:.env' });
  });
});

describe('Gemini CLI: anchored patterns above the root, includes at every depth, every root', () => {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'home-')));
  for (const d of ['.blockodile', 'proj/keys', 'proj/sub', 'other', 'empty'])
    mkdirSync(join(home, d), { recursive: true });
  for (const f of ['.blockodile/rules.json', 'proj/keys/id_rsa', 'proj/sub/.env.local'])
    writeFileSync(join(home, f), 'x');
  const proj = join(home, 'proj');
  const verdict = async (tool: string, input: object, protectedFiles: string[], cwd = proj) => {
    const { decide } = await import('../evaluate.js');
    const n = geminiCli.normalise(
      'BeforeTool',
      { ...fx('beforetool-shell'), cwd, tool_name: tool, tool_input: input },
      {},
    )!;
    return decide(policy({ protectedFiles }), n, { home, run: null });
  };
  it.each([
    ['id_*', '~/**/id_rsa'],
    ['.e*', '~/**/.env'],
    ['id_*', '/**/id_rsa'],
  ])(
    'name-checks %s against %s, whose folder holds the root (nothing on disk)',
    async (g, pattern) => {
      const n = await verdict(
        'grep_search',
        { pattern: '.', include_pattern: g },
        [pattern],
        join(home, 'empty'),
      );
      expect(n).toMatchObject({ decision: 'block', rule: `files:${pattern}` });
    },
  );
  it('walks a slash-less grep_search include at every depth', async () => {
    // `keys/*` names no `id_*`: only the walk finds proj/keys/id_rsa.
    const key = await verdict('grep_search', { pattern: '.', include_pattern: 'id_*' }, [
      '~/**/keys/*',
    ]);
    expect(key).toMatchObject({ decision: 'block', rule: 'files:~/**/keys/*' });
    const env = await verdict('grep_search', { pattern: '.', include_pattern: '*.local' }, [
      '.env*',
    ]);
    expect(env).toMatchObject({ decision: 'block', rule: 'files:.env*' });
  });
  it('walks a read_many_files include at its own depth only', async () => {
    expect((await verdict('read_many_files', { include: ['*.local'] }, ['.env*'])).decision).toBe(
      'allow',
    );
  });
  it('judges every candidate root: cwd, path and dir_path', async () => {
    // Both given and different: both are roots.
    const both = await verdict('grep_search', { pattern: 'x', path: home, dir_path: 'sub' }, []);
    expect(both).toMatchObject({ decision: 'block', rule: 'files:~/.blockodile/**' });
    const many = await verdict(
      'read_many_files',
      { include: ['*/rules.json'], path: 'sub', dir_path: home },
      [],
    );
    expect(many).toMatchObject({ decision: 'block', rule: 'files:~/.blockodile/**' });
    // The cwd too, whatever dir_path says.
    const cwd = await verdict('grep_search', { pattern: 'x', dir_path: 'other' }, [], home);
    expect(cwd).toMatchObject({ decision: 'block', rule: 'files:~/.blockodile/**' });
    expect(
      (await verdict('grep_search', { pattern: 'x', dir_path: '../other' }, [])).decision,
    ).toBe('allow');
  });
});

describe('Gemini CLI respond', () => {
  it('denies on block and on ask, allows on allow and warn', () => {
    for (const d of ['block', 'ask'] as const)
      for (const e of ['BeforeTool', 'BeforeAgent'])
        expect(JSON.parse(geminiCli.respond(e, o(d)).stdout)).toEqual({
          decision: 'deny',
          reason: 'nope',
        });
    for (const d of ['allow', 'warn'] as const)
      // Nothing printed: the agent's own confirmation still runs.
      expect(geminiCli.respond('BeforeTool', o(d))).toEqual({ stdout: '', exitCode: 0 });
  });
});

describe('Gemini CLI managedFiles', () => {
  it('writes settings and the policy rules', () => {
    const files = geminiCli.managedFiles(
      policy({
        commands: { block: ['git push --force', 'say "hi"'], ask: [] },
        mcp: { allow: ['github'], block: ['evil'] },
        noBypass: true,
      }),
      '/Library/Application Support/Blockodile/bin/blockodile',
      '/',
    );
    const rel = files.map((f) =>
      f.path.replace(/^\/?(Library\/Application Support\/GeminiCli|etc\/gemini-cli)\//, ''),
    );
    expect(rel).toEqual(['settings.json', 'policies/blockodile.toml']);
    const s = JSON.parse(files[0]!.content);
    expect(s.mcp).toEqual({ allowed: ['github'], excluded: ['evil'] });
    expect(s.security).toEqual({ disableYoloMode: true });
    expect(Object.keys(s.hooks)).toEqual(['BeforeTool', 'BeforeAgent']);
    expect(files[1]!.content).toContain('commandPrefix = "git push --force"');
    expect(files[1]!.content).toContain('commandPrefix = "say \\"hi\\""');
    expect(files[1]!.content).toContain('decision = "deny"');
    expect(files[1]!.content).toContain(
      'deny_message = "blockodile: blocked by rule \\"git push --force\\""',
    );
  });
  it('writes no mcp, security or policy file for an empty policy', () => {
    const files = geminiCli.managedFiles(policy(), '/b', '/');
    // The policy file is always written, so emptying the list replaces old deny rules.
    expect(files.map((f) => f.content)[1]).toBe('');
    expect(JSON.parse(files[0]!.content)).toMatchObject({ hooksConfig: { enabled: true } });
    expect(Object.keys(JSON.parse(files[0]!.content))).toEqual(['hooksConfig', 'hooks']);
  });
  it('writes a hook command that survives a bin path with a space and a quote through sh', () => {
    const dir = mkdtempSync(join(tmpdir(), "bin dir it's-"));
    const bin = join(dir, 'blockodile');
    writeFileSync(bin, '#!/bin/sh\necho "$@"\n');
    chmodSync(bin, 0o755);
    const command = JSON.parse(geminiCli.managedFiles(policy(), bin, dir)[0]!.content).hooks
      .BeforeTool[0].hooks[0].command;
    expect(execFileSync('/bin/sh', ['-c', command]).toString().trim()).toBe(
      'hook gemini-cli BeforeTool',
    );
    rmSync(dir, { recursive: true, force: true });
  });
});

describe('Gemini CLI grep_search includes walked at every depth', () => {
  const grep = async (cwd: string, include_pattern: string) => {
    const { decide } = await import('../evaluate.js');
    const n = geminiCli.normalise(
      'BeforeTool',
      {
        ...fx('beforetool-shell'),
        cwd,
        tool_name: 'grep_search',
        tool_input: { pattern: 'SECRET', include_pattern },
      },
      {},
    )!;
    return decide(policy({ protectedFiles: ['.env*'] }), n, { home: '/h', run: null });
  };

  it('keeps a hit found before the walk cap: a cap never turns a block into an ask', async () => {
    const big = realpathSync(mkdtempSync(join(tmpdir(), 'cap-')));
    try {
      // Past 1,000 matches the walk is cut short.
      mkdirSync(join(big, 'd'));
      for (let j = 0; j < 1_100; j++) writeFileSync(join(big, 'd', `f${j}.local`), '');
      expect(await grep(big, '*.local')).toMatchObject({ decision: 'ask', rule: 'files:glob' });
      writeFileSync(join(big, '.env.local'), 'x');
      expect(await grep(big, '*.local')).toMatchObject({ decision: 'block', rule: 'files:.env*' });
    } finally {
      rmSync(big, { recursive: true, force: true });
    }
  });

  it('walks an include that ends in **, down to a protected folder', async () => {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'last-')));
    try {
      mkdirSync(join(dir, 'sub/a/secrets'), { recursive: true });
      writeFileSync(join(dir, 'sub/a/secrets/key'), 'x');
      const { decide } = await import('../evaluate.js');
      const n = geminiCli.normalise(
        'BeforeTool',
        {
          ...fx('beforetool-shell'),
          cwd: dir,
          tool_name: 'read_many_files',
          tool_input: { include: ['sub/**'] },
        },
        {},
      )!;
      expect(
        decide(policy({ protectedFiles: ['secrets/**'] }), n, { home: '/h', run: null }),
      ).toMatchObject({ decision: 'block', rule: 'files:secrets/**' });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('walks a slash include as git grep reads it: sub/*.local reaches sub/deep/.env.local', async () => {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'slash-')));
    try {
      mkdirSync(join(dir, 'sub/deep'), { recursive: true });
      writeFileSync(join(dir, 'sub/deep/.env.local'), 'x');
      expect(await grep(dir, 'sub/*.local')).toMatchObject({ decision: 'block' });
      expect(await grep(dir, 'sub/*.ts')).toMatchObject({ decision: 'allow' });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('Gemini CLI file tools with no path', () => {
  it.each([
    ['read_file', {}],
    ['write_file', { file_path: 7 }],
    ['replace', {}],
    ['glob', {}],
    ['read_many_files', {}],
    ['list_directory', {}],
  ])('%s %j is unreadable, never no action', (tool_name, tool_input) => {
    const n = geminiCli.normalise(
      'BeforeTool',
      { ...fx('beforetool-shell'), tool_name, tool_input },
      {},
    )!;
    expect(n.actions).toContainEqual(expect.objectContaining({ kind: 'unreadable' }));
  });
});

import { EXTENSION_ORIGIN } from '@blockodile/core';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { POLICY } from '../../test/setup.js';
import { claudeCode } from '../agents/claude-code.js';
import { geminiCli } from '../agents/gemini-cli.js';
import {
  apply,
  applyCommand,
  checkParents,
  claudeHookState,
  engineDir,
  installDir,
  nativeHostManifestPath,
  wrapperScript,
} from './apply.js';

let root: string;
let out: string[];
const saved = { argv1: process.argv[1], path: process.env.PATH, home: process.env.HOME };
const claudeFile = () =>
  join(
    root,
    process.platform === 'darwin'
      ? 'Library/Application Support/ClaudeCode/managed-settings.json'
      : 'etc/claude-code/managed-settings.json',
  );
const dir = () => join(root, installDir());
const lib = () => join(dir(), 'lib');
const sha = (b: string | Buffer) => createHash('sha256').update(b).digest('hex');

const run = (opts: Partial<Parameters<typeof apply>[0]> = {}) =>
  apply({ off: false, ...opts }, { write: (s) => void out.push(s) });

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'blockodile-apply-'));
  process.env.BLOCKODILE_ROOT = root;
  out = [];
  // a fake `claude` on PATH and a bundle to install
  const bin = join(root, 'path');
  mkdirSync(bin);
  writeFileSync(join(bin, 'claude'), '');
  chmodSync(join(bin, 'claude'), 0o755);
  process.env.PATH = bin;
  process.env.HOME = join(root, 'home');
  mkdirSync(process.env.HOME);
  process.argv[1] = join(root, 'bundle.mjs');
  writeFileSync(process.argv[1], 'console.log("bundle")');
});
afterEach(() => {
  rmSync(root, { recursive: true, force: true });
  delete process.env.BLOCKODILE_ROOT;
  process.argv[1] = saved.argv1!;
  process.env.PATH = saved.path;
  process.env.HOME = saved.home;
  vi.restoreAllMocks();
});

it('installs into a root-owned dir: bundle, pinned node, a fail-closed wrapper, a PATH link', async () => {
  expect(await run()).toBe(0);
  expect(readFileSync(join(lib(), 'blockodile.mjs'), 'utf8')).toBe('console.log("bundle")');
  const node = join(dir(), 'node');
  expect(readFileSync(node).equals(readFileSync(realpathSync(process.execPath)))).toBe(true);
  expect(statSync(node).mode & 0o777).toBe(0o755);
  const wrapper = join(dir(), 'bin/blockodile');
  const d = installDir();
  expect(readFileSync(wrapper, 'utf8')).toBe(wrapperScript(d));
  expect(statSync(wrapper).mode & 0o777).toBe(0o755);
  expect(statSync(join(lib(), 'blockodile.mjs')).mode & 0o777).toBe(0o644);
  expect(statSync(dir()).mode & 0o777).toBe(0o755);
  expect(readlinkSync(join(root, 'usr/local/bin/blockodile'))).toBe(wrapper);
});

it('sets modes whatever the umask', async () => {
  const old = process.umask(0o077);
  try {
    await run();
  } finally {
    process.umask(old);
  }
  expect(statSync(dir()).mode & 0o777).toBe(0o755);
  expect(statSync(join(lib(), 'blockodile.mjs')).mode & 0o777).toBe(0o644);
  expect(statSync(claudeFile()).mode & 0o777).toBe(0o644);
  expect(statSync(join(claudeFile(), '..')).mode & 0o777).toBe(0o755);
});

it('leaves another install at the PATH link alone', async () => {
  mkdirSync(join(root, 'usr/local/bin'), { recursive: true });
  symlinkSync('/somewhere/else', join(root, 'usr/local/bin/blockodile'));
  await run();
  expect(readlinkSync(join(root, 'usr/local/bin/blockodile'))).toBe('/somewhere/else');
  expect(out.join('')).toContain('add');
});

it('refuses to write through a symlink', async () => {
  mkdirSync(join(dir(), 'bin'), { recursive: true });
  writeFileSync(join(root, 'real'), 'real');
  symlinkSync(join(root, 'real'), join(dir(), 'bin/blockodile'));
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  expect(await run()).toBe(1);
  expect(readFileSync(join(root, 'real'), 'utf8')).toBe('real');
  expect(err).toHaveBeenCalledWith(expect.stringContaining('symlink'));
});

describe('checkParents', () => {
  const st = (uid: number, mode: number) => ({ uid, mode: 0o040000 | mode }) as never;
  const fake = (tree: Record<string, ReturnType<typeof st>>) => (p: string) => {
    if (!tree[p]) throw Object.assign(new Error('ENOENT'), { code: 'ENOENT' });
    return tree[p];
  };
  it('accepts root-owned, non-writable parents, whether or not the leaf dirs exist', () => {
    const tree = { '/': st(0, 0o755), '/opt': st(0, 0o755) };
    expect(checkParents('/opt/blockodile/bin/blockodile', fake(tree))).toBeNull();
  });
  it('refuses a parent owned by someone else', () => {
    const tree = { '/': st(0, 0o755), '/opt': st(501, 0o755) };
    expect(checkParents('/opt/x/y', fake(tree))).toContain('/opt');
  });
  it('refuses a group- or world-writable parent', () => {
    const tree = { '/': st(0, 0o755), '/opt': st(0, 0o775) };
    expect(checkParents('/opt/x', fake(tree))).toContain('/opt');
    expect(checkParents('/opt/x', fake({ '/': st(0, 0o755), '/opt': st(0, 0o757) }))).toContain(
      '/opt',
    );
  });
});

it("writes Claude Code's managed settings for a policy that sets every knob", () => {
  const agents = {
    ...POLICY.agents,
    models: ['sonnet'],
    mcp: { allow: ['github'], block: ['evil'] },
    commands: { block: ['rm -rf', 'git push --force'], ask: ['git push'] },
    noBypass: true,
    lockHooks: true,
    protectedFiles: ['.env', '~/.ssh/id_rsa', '/etc/secrets', 'config/prod.yml'],
  };
  const policy = { ...POLICY, agents } as never;
  const file = claudeCode.managedFiles(policy, `${installDir()}/bin/blockodile`, root)[0]!;
  expect(file.path).toBe(claudeFile());
  const text = file.content;
  expect(text.endsWith('}\n')).toBe(true);
  expect(JSON.parse(text.replaceAll(installDir(), '<dir>'))).toMatchSnapshot();
});

it('leaves out the keys of knobs that are off', async () => {
  await run();
  const s = JSON.parse(readFileSync(claudeFile(), 'utf8'));
  expect(Object.keys(s).sort()).toEqual(['hooks', 'permissions']);
  expect(s.permissions).toEqual({ deny: ['Read(~/.blockodile/**)', 'Edit(~/.blockodile/**)'] });
});

it('backs an existing file up, says unchanged the second time, and --off restores it', async () => {
  mkdirSync(join(claudeFile(), '..'), { recursive: true });
  writeFileSync(claudeFile(), '{"theirs":true}\n');
  await run();
  expect(out.join('')).toContain(`backed up → ${claudeFile()}.bak`);
  expect(readFileSync(`${claudeFile()}.bak`, 'utf8')).toBe('{"theirs":true}\n');
  out.length = 0;
  await run();
  expect(out.join('')).toContain(`unchanged ${claudeFile()}`);
  out.length = 0;
  expect(await run({ off: true })).toBe(0);
  expect(readFileSync(claudeFile(), 'utf8')).toBe('{"theirs":true}\n');
  expect(existsSync(`${claudeFile()}.bak`)).toBe(false);
  expect(existsSync(join(lib(), 'blockodile.mjs'))).toBe(false);
  expect(existsSync(join(dir(), 'applied.json'))).toBe(false);
  expect(existsSync(join(root, 'usr/local/bin/blockodile'))).toBe(false);
});

it('never overwrites a backup: a file rewritten after apply gets a timestamped one', async () => {
  await run();
  writeFileSync(`${claudeFile()}.bak`, 'old backup');
  writeFileSync(claudeFile(), '{"mdm":true}\n'); // rewritten by someone else
  await run();
  expect(readFileSync(`${claudeFile()}.bak`, 'utf8')).toBe('old backup');
  const baks = readdirSync(join(claudeFile(), '..')).filter((f) => f.includes('.bak.'));
  expect(baks).toHaveLength(1);
  expect(readFileSync(join(claudeFile(), '..', baks[0]!), 'utf8')).toBe('{"mdm":true}\n');
});

it('--off keeps a file changed since apply, and a bundle swapped for a user install', async () => {
  await run();
  writeFileSync(claudeFile(), '{"edited":true}\n');
  writeFileSync(join(dir(), 'bin/blockodile'), '#!/bin/sh\nmine\n');
  out.length = 0;
  await run({ off: true });
  expect(readFileSync(claudeFile(), 'utf8')).toBe('{"edited":true}\n');
  expect(out.join('')).toContain(`kept ${claudeFile()}: changed since apply`);
  expect(readFileSync(join(dir(), 'bin/blockodile'), 'utf8')).toBe('#!/bin/sh\nmine\n');
  expect(existsSync(join(lib(), 'blockodile.mjs'))).toBe(false);
});

it('--off removes a file that had no original', async () => {
  await run();
  await run({ off: true });
  expect(existsSync(claudeFile())).toBe(false);
  expect(out.join('')).toContain(`removed ${claudeFile()}`);
});

it('records a sha256 manifest of what it wrote', async () => {
  await run();
  const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8'));
  const entry = applied.files.find((f: { path: string }) => f.path === claudeFile());
  expect(entry.sha256).toBe(sha(readFileSync(claudeFile())));
});

it('refuses without root', async () => {
  delete process.env.BLOCKODILE_ROOT;
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  // not root in CI/dev: the guard is on the uid
  if (process.getuid?.() !== 0) {
    expect(await run()).toBe(1);
    expect(err).toHaveBeenCalledWith(
      expect.stringContaining('run it with sudo: sudo blockodile apply'),
    );
  }
});

it('refuses an unknown option rather than apply something else', async () => {
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  expect(await applyCommand(['--policy', join(root, 'policy.json')])).toBe(1);
  expect(err).toHaveBeenCalledWith(expect.stringContaining('unknown option "--policy"'));
  expect(existsSync(dir())).toBe(false);
});

it('what apply writes, status reads as applied, and --off takes it away', async () => {
  expect(await run()).toBe(0);
  expect(claudeHookState()).toEqual({ applied: true, hooksLocked: false });
  expect(await run({ off: true })).toBe(0);
  expect(claudeHookState()).toEqual({ applied: false, hooksLocked: false });
});

it("a failed apply still records Claude's settings it wrote", async () => {
  // Claude Code is written first; a later agent's refused write fails the apply.
  mkdirSync(join(process.env.HOME!, '.gemini'));
  const gemini = geminiCli.managedFiles(POLICY as never, '/x', root)[0]!.path;
  mkdirSync(dirname(gemini), { recursive: true });
  symlinkSync(join(root, 'elsewhere'), gemini);
  vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  expect(await run()).toBe(1);
  expect(claudeHookState()).toEqual({ applied: true, hooksLocked: false });
});

it("installs Autopilot's engine beside the CLI, root-owned, and --off takes it away", async () => {
  const repo = join(root, 'repo');
  const files: Record<string, string> = {
    'autopilot.sh': '#!/usr/bin/env bash\n',
    'config.example.env': 'TICKETS=\n',
    'hooks/protect-autopilot.sh': '#!/usr/bin/env bash\n',
    'prompts/ticket.md': '# ticket\n',
    'providers/common.sh': '# common\n',
    'providers/code/github.sh': '# gh\n',
    'providers/code/github.md': '# guide\n',
    'providers/README.txt': 'not the engine\n',
  };
  for (const [rel, body] of Object.entries(files)) {
    mkdirSync(dirname(join(repo, rel)), { recursive: true });
    writeFileSync(join(repo, rel), body);
  }
  // Planted by anything running as you: root must never read through them into the install.
  writeFileSync(join(root, 'secret'), 'root only\n');
  symlinkSync(join(root, 'secret'), join(repo, 'prompts/x.md'));
  mkdirSync(join(root, 'secretdir'));
  writeFileSync(join(root, 'secretdir/a.sh'), 'root only\n');
  symlinkSync(join(root, 'secretdir'), join(repo, 'hooks/linked'));
  process.argv[1] = join(repo, 'apps/cli/dist/bundle.mjs');
  mkdirSync(dirname(process.argv[1]), { recursive: true });
  writeFileSync(process.argv[1], 'console.log("bundle")');
  expect(await run()).toBe(0);
  for (const [rel, body] of Object.entries(files)) {
    const at = join(engineDir(), rel);
    if (rel.endsWith('.txt')) {
      expect(existsSync(at)).toBe(false);
      continue;
    }
    expect(readFileSync(at, 'utf8')).toBe(body);
    expect(statSync(at).mode & 0o777).toBe(rel.endsWith('.sh') ? 0o755 : 0o644);
  }
  expect(existsSync(join(engineDir(), 'prompts/x.md'))).toBe(false);
  expect(existsSync(join(engineDir(), 'hooks/linked'))).toBe(false);
  const applied = readFileSync(join(dir(), 'applied.json'), 'utf8');
  expect(applied).toContain(join(engineDir(), 'prompts/ticket.md'));

  // A re-apply from the installed CLI (what `sudo blockodile apply` runs) finds the engine beside it.
  process.argv[1] = join(lib(), 'blockodile.mjs');
  out = [];
  expect(await run()).toBe(0);
  expect(out.join('')).not.toContain('no Autopilot engine');
  expect(out.join('')).toContain(`unchanged ${join(engineDir(), 'autopilot.sh')}`);

  expect(await run({ off: true })).toBe(0);
  expect(existsSync(engineDir())).toBe(false);
  expect(existsSync(dir())).toBe(false);
});

it("says the agent isn't installed when no engine is beside the CLI", async () => {
  expect(await run()).toBe(0);
  expect(out.join('')).toContain("no Autopilot engine beside the CLI: the agent isn't installed");
});

it('only writes files for agents that detect', async () => {
  process.env.PATH = join(root, 'empty');
  expect(await run()).toBe(0);
  expect(existsSync(claudeFile())).toBe(false);
  expect(claudeCode.detect(root)).toBe(false);
  mkdirSync(join(process.env.HOME!, '.claude'));
  expect(claudeCode.detect(root)).toBe(true);
});

it('refuses a node that cannot run from the install dir, before any settings are written', async () => {
  const fake = join(root, 'fake-node');
  writeFileSync(fake, '#!/bin/sh\nexit 134\n');
  chmodSync(fake, 0o755);
  const real = process.execPath;
  Object.defineProperty(process, 'execPath', { value: fake, configurable: true });
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  try {
    expect(await run()).toBe(1);
  } finally {
    Object.defineProperty(process, 'execPath', { value: real, configurable: true });
  }
  expect(err).toHaveBeenCalledWith(expect.stringContaining("this node can't run from"));
  expect(existsSync(join(dir(), 'node'))).toBe(false);
  expect(existsSync(claudeFile())).toBe(false);
});

it('keeps a working runtime when a re-apply brings a node that cannot run', async () => {
  expect(await run()).toBe(0);
  const node = join(dir(), 'node');
  const before = sha(readFileSync(node));
  const fake = join(root, 'fake-node');
  writeFileSync(fake, '#!/bin/sh\nexit 134\n');
  chmodSync(fake, 0o755);
  const real = process.execPath;
  Object.defineProperty(process, 'execPath', { value: fake, configurable: true });
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  try {
    expect(await run()).toBe(1);
  } finally {
    Object.defineProperty(process, 'execPath', { value: real, configurable: true });
  }
  expect(err).toHaveBeenCalledWith(expect.stringContaining("this node can't run from"));
  expect(sha(readFileSync(node))).toBe(before);
  expect(execFileSync(node, ['-e', 'process.stdout.write("ok")'], { encoding: 'utf8' })).toBe('ok');
  expect(readdirSync(dir()).filter((f) => f.includes('.tmp'))).toEqual([]);
});

describe('parents someone else could swap', () => {
  const owned =
    (bad: string, mode = 0o755) =>
    (p: string) =>
      ({
        uid: p === bad && mode === 0o755 ? 501 : 0,
        mode: 0o040000 | (p === bad ? mode : 0o755),
      }) as never;

  it('refuses to write under a parent not owned by root, and writes nothing', async () => {
    const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
    expect(await run({ stat: owned(join(root, installDir(), '..')) })).toBe(1);
    expect(err).toHaveBeenCalledWith(expect.stringContaining('not owned by root'));
    expect(existsSync(dir())).toBe(false);
  });

  it('links nothing on PATH under a folder others can write to', async () => {
    expect(await run({ stat: owned(join(root, 'usr/local/bin'), 0o777) })).toBe(0);
    expect(out.join('')).toContain(`not linked ${join(root, 'usr/local/bin/blockodile')}`);
    expect(existsSync(join(root, 'usr/local/bin/blockodile'))).toBe(false);
  });
});

describe('--off and symlinks', () => {
  it('keeps a PATH link re-pointed since apply', async () => {
    await run();
    const link = join(root, 'usr/local/bin/blockodile');
    rmSync(link);
    symlinkSync('/somewhere/else', link);
    out.length = 0;
    await run({ off: true });
    expect(readlinkSync(link)).toBe('/somewhere/else');
    expect(out.join('')).toContain(`kept ${link}: changed since apply`);
  });

  it('keeps a written file swapped for a symlink, and leaves its target alone', async () => {
    await run();
    const target = join(root, 'target');
    writeFileSync(target, 'theirs');
    rmSync(claudeFile());
    symlinkSync(target, claudeFile());
    out.length = 0;
    await run({ off: true });
    expect(readlinkSync(claudeFile())).toBe(target);
    expect(readFileSync(target, 'utf8')).toBe('theirs');
    expect(out.join('')).toContain(`kept ${claudeFile()}: changed since apply`);
  });
});

describe('the wrapper fails closed', () => {
  // The script names absolute paths, so point it at a temp dir holding a stand-in node.
  const exitOf = (args: string[], nodeBody: string, bundle = true) => {
    const d = join(root, 'inst');
    mkdirSync(join(d, 'lib'), { recursive: true });
    writeFileSync(join(d, 'node'), `#!/bin/sh\n${nodeBody}\n`);
    chmodSync(join(d, 'node'), 0o755);
    if (bundle) writeFileSync(join(d, 'lib/blockodile.mjs'), '');
    const sh = join(root, 'wrapper.sh');
    writeFileSync(sh, wrapperScript(d));
    try {
      execFileSync('/bin/sh', [sh, ...args], { stdio: 'ignore' });
      return 0;
    } catch (e) {
      return (e as { status: number }).status;
    }
  };
  it('lets the hook exit only 0 or 2', () => {
    expect(exitOf(['hook', 'x'], 'exit 0')).toBe(0);
    expect(exitOf(['hook', 'x'], 'exit 2')).toBe(2);
    expect(exitOf(['hook', 'x'], 'exit 1')).toBe(2);
    expect(exitOf(['hook', 'x'], 'exit 134')).toBe(2);
    expect(exitOf(['hook', 'x'], 'kill -9 $$')).toBe(2);
  });
  it('runs the hook with only the env it reads; other commands keep the user env', () => {
    const seen = join(root, 'env.txt');
    const body = `/usr/bin/env > '${seen}'`;
    const env = {
      NODE_OPTIONS: '--require /tmp/z',
      DYLD_INSERT_LIBRARIES: '/tmp/x.dylib',
      LD_PRELOAD: '/tmp/x.so',
      BLOCKODILE_HOME: '/tmp/x',
      BLOCKODILE_ROOT: '/tmp/y',
      BLOCKODILE_RUN: 'PR-1',
      CLAUDE_CODE_SESSION_ATTENDED: '0',
      HOME: '/tmp/shell-home',
      TMPDIR: '/tmp/t',
    };
    const saved = { ...process.env };
    Object.assign(process.env, env);
    try {
      expect(exitOf(['hook', 'x'], body)).toBe(0);
      const vars = Object.fromEntries(
        readFileSync(seen, 'utf8')
          .trim()
          .split('\n')
          .map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]),
      );
      expect(vars).toMatchObject({
        PATH: '/usr/bin:/bin',
        BLOCKODILE_SHELL_HOME: '/tmp/shell-home',
        BLOCKODILE_RUN: 'PR-1',
        CLAUDE_CODE_SESSION_ATTENDED: '0',
        TMPDIR: '/tmp/t',
      });
      for (const k of [
        'NODE_OPTIONS',
        'DYLD_INSERT_LIBRARIES',
        'LD_PRELOAD',
        'BLOCKODILE_HOME',
        'BLOCKODILE_ROOT',
        'HOME',
      ])
        expect([k, vars[k]]).toEqual([k, undefined]);
      exitOf(['status'], body);
      expect(readFileSync(seen, 'utf8')).toContain('NODE_OPTIONS=--require /tmp/z');
    } finally {
      for (const k of Object.keys(env)) delete process.env[k];
      Object.assign(process.env, saved);
    }
  });
  it('exits 2 for a hook when the bundle is missing', () => {
    expect(exitOf(['hook', 'x'], 'exit 0', false)).toBe(2);
  });
  it('keeps the status of any other command', () => {
    expect(exitOf(['status'], 'exit 1')).toBe(1);
    expect(exitOf(['status'], 'exit 0')).toBe(0);
  });
  it('exits 2 when the runtime is missing', () => {
    const sh = join(root, 'wrapper.sh');
    writeFileSync(sh, wrapperScript(join(root, 'nowhere')));
    expect(() => execFileSync('/bin/sh', [sh, 'hook'], { stdio: 'ignore' })).toThrow(
      expect.objectContaining({ status: 2 }),
    );
  });
});

describe("the browser extension's native-messaging host", () => {
  const onPlatform = (p: NodeJS.Platform) =>
    vi.spyOn(process, 'platform', 'get').mockReturnValue(p);

  it("registers the browser extension's host", async () => {
    onPlatform('darwin');
    expect(await run()).toBe(0);
    const file = nativeHostManifestPath();
    const manifest = JSON.parse(readFileSync(file, 'utf8')) as { path: string };
    expect(manifest.path.endsWith('/Blockodile/bin/blockodile')).toBe(true);
    expect(manifest).toMatchObject({ type: 'stdio', allowed_origins: [EXTENSION_ORIGIN] });
    expect(statSync(file).mode & 0o777).toBe(0o644);
    const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8')) as {
      files: { path: string }[];
    };
    expect(applied.files.map((e) => e.path)).toContain(file);
  });

  it('skips the host under a Chrome folder others could swap, and applies the rest', async () => {
    onPlatform('darwin');
    const chrome = join(root, 'Library/Google/Chrome');
    expect(
      await run({
        stat: (p) => ({ uid: p === chrome ? 501 : 0, mode: 0o040755 }) as never,
      }),
    ).toBe(0);
    const file = nativeHostManifestPath();
    expect(out.join('')).toContain(`not registered ${file}: ${chrome} is not owned by root`);
    expect(existsSync(file)).toBe(false);
    expect(existsSync(claudeFile())).toBe(true);
    const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8')) as {
      files: { path: string }[];
    };
    expect(applied.files.map((e) => e.path)).toContain(claudeFile());
    expect(applied.files.map((e) => e.path)).not.toContain(file);
  });

  it('--off takes the host out', async () => {
    onPlatform('darwin');
    await run();
    expect(await run({ off: true })).toBe(0);
    expect(existsSync(nativeHostManifestPath())).toBe(false);
  });

  it('not on Linux', async () => {
    onPlatform('linux');
    expect(await run()).toBe(0);
    expect(existsSync(nativeHostManifestPath())).toBe(false);
  });
});

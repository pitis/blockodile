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
import { shQuote } from '../agents/quote.js';
import {
  apply,
  applyCommand,
  checkParents,
  claudeHookState,
  engineDir,
  lockAppliedPath,
  lockDir,
  nativeHostManifestPath,
  userDir,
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
// Your own install (HOME is moved into the test root), and the Lock's root-owned one.
const dir = () => userDir();
const lib = () => join(dir(), 'lib');
const lockAt = () => join(root, lockDir());
const pathLink = () => join(process.env.HOME!, '.local/bin/blockodile');
const sha = (b: string | Buffer) => createHash('sha256').update(b).digest('hex');

// Never a terminal unless a test says so: an install in one asks the engine (`trust-guards --ask`).
const run = (opts: Partial<Parameters<typeof apply>[0]> = {}) =>
  apply({ mode: 'install', tty: false, ...opts }, { write: (s) => void out.push(s) });
const lock = (opts: Partial<Parameters<typeof apply>[0]> = {}) => run({ mode: 'lock', ...opts });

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

it('installs into your own folder: bundle, pinned node, a fail-closed wrapper, a PATH link', async () => {
  expect(dir()).toBe(
    join(
      process.env.HOME!,
      process.platform === 'darwin'
        ? 'Library/Application Support/Blockodile'
        : '.local/share/blockodile',
    ),
  );
  expect(await run()).toBe(0);
  expect(readFileSync(join(lib(), 'blockodile.mjs'), 'utf8')).toBe('console.log("bundle")');
  const node = join(dir(), 'node');
  expect(readFileSync(node).equals(readFileSync(realpathSync(process.execPath)))).toBe(true);
  expect(statSync(node).mode & 0o777).toBe(0o755);
  const wrapper = join(dir(), 'bin/blockodile');
  expect(readFileSync(wrapper, 'utf8')).toBe(wrapperScript(dir(), 'blockodile apply'));
  expect(statSync(wrapper).mode & 0o777).toBe(0o755);
  expect(statSync(join(lib(), 'blockodile.mjs')).mode & 0o777).toBe(0o644);
  expect(statSync(dir()).mode & 0o777).toBe(0o755);
  expect(readlinkSync(pathLink())).toBe(wrapper);
  expect(existsSync(join(dir(), 'applied.json'))).toBe(true);
});

it('installs without root and without the test root, its own folders checked as yours', async () => {
  delete process.env.BLOCKODILE_ROOT;
  // A home as macOS makes it: yours below, root's above (the real temp folder may be /tmp, 1777).
  const home = (owner: number) => (p: string) =>
    ({ uid: p.startsWith(root) ? owner : 0, mode: 0o040755 }) as never;
  expect(await run({ stat: home(process.getuid!()) })).toBe(0);
  expect(existsSync(join(dir(), 'bin/blockodile'))).toBe(true);
  vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  expect(await run({ stat: home(4242) })).toBe(1);
});

it('refuses to install as root: the install is yours', async () => {
  vi.spyOn(process, 'getuid').mockReturnValue(0);
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  expect(await run()).toBe(1);
  expect(err).toHaveBeenCalledWith(
    expect.stringContaining(
      'run it as yourself: blockodile apply (the Lock is sudo blockodile apply --lock)',
    ),
  );
  expect(existsSync(dir())).toBe(false);
});

it('sets modes whatever the umask', async () => {
  const old = process.umask(0o077);
  try {
    await run();
    await lock();
  } finally {
    process.umask(old);
  }
  expect(statSync(dir()).mode & 0o777).toBe(0o755);
  expect(statSync(lockAt()).mode & 0o777).toBe(0o755);
  expect(statSync(join(lib(), 'blockodile.mjs')).mode & 0o777).toBe(0o644);
  expect(statSync(claudeFile()).mode & 0o777).toBe(0o644);
  expect(statSync(join(claudeFile(), '..')).mode & 0o777).toBe(0o755);
});

it('leaves another install at the PATH link alone', async () => {
  mkdirSync(dirname(pathLink()), { recursive: true });
  symlinkSync('/somewhere/else', pathLink());
  await run();
  expect(readlinkSync(pathLink())).toBe('/somewhere/else');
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
  it('accepts your own folders when you are one of the owners', () => {
    const tree = { '/': st(0, 0o755), '/Users': st(0, 0o755), '/Users/a': st(501, 0o755) };
    expect(checkParents('/Users/a/x/y', fake(tree), [0, 501])).toBeNull();
    expect(checkParents('/Users/a/x/y', fake(tree))).toContain('/Users/a');
    expect(checkParents('/Users/a/x/y', fake(tree), [0, 502])).toContain(
      'not owned by you or root',
    );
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
  const file = claudeCode.managedFiles(policy, `${lockDir()}/bin/blockodile`, root)[0]!;
  expect(file.path).toBe(claudeFile());
  const text = file.content;
  expect(text.endsWith('}\n')).toBe(true);
  expect(JSON.parse(text.replaceAll(lockDir(), '<dir>'))).toMatchSnapshot();
});

it('leaves out the keys of knobs that are off', async () => {
  await lock();
  const s = JSON.parse(readFileSync(claudeFile(), 'utf8'));
  expect(Object.keys(s).sort()).toEqual(['hooks', 'permissions']);
  expect(s.permissions).toEqual({ deny: ['Read(~/.blockodile/**)', 'Edit(~/.blockodile/**)'] });
});

it('backs an existing file up, says unchanged the second time, and --off restores it', async () => {
  mkdirSync(join(claudeFile(), '..'), { recursive: true });
  writeFileSync(claudeFile(), '{"theirs":true}\n');
  await lock();
  expect(out.join('')).toContain(`backed up → ${claudeFile()}.bak`);
  expect(readFileSync(`${claudeFile()}.bak`, 'utf8')).toBe('{"theirs":true}\n');
  out.length = 0;
  await lock();
  expect(out.join('')).toContain(`unchanged ${claudeFile()}`);
  out.length = 0;
  expect(await run({ mode: 'unlock' })).toBe(0);
  expect(readFileSync(claudeFile(), 'utf8')).toBe('{"theirs":true}\n');
  expect(existsSync(`${claudeFile()}.bak`)).toBe(false);
  expect(existsSync(join(lockAt(), 'lib/blockodile.mjs'))).toBe(false);
  expect(existsSync(lockAppliedPath())).toBe(false);
  expect(existsSync(lockAt())).toBe(false);
});

it('the Lock writes the managed hook and a root-owned CLI only', async () => {
  expect(await lock()).toBe(0);
  const wrapper = join(lockAt(), 'bin/blockodile');
  expect(readFileSync(wrapper, 'utf8')).toBe(
    wrapperScript(lockDir(), 'sudo blockodile apply --lock'),
  );
  expect(readFileSync(join(lockAt(), 'lib/blockodile.mjs'), 'utf8')).toBe('console.log("bundle")');
  expect(existsSync(join(lockAt(), 'node'))).toBe(true);
  expect(JSON.parse(readFileSync(claudeFile(), 'utf8')).hooks.PreToolUse[0].hooks[0].command).toBe(
    `'${lockDir()}/bin/blockodile' hook claude-code PreToolUse`,
  );
  expect(existsSync(join(lockAt(), 'lib/agent'))).toBe(false);
  expect(existsSync(pathLink())).toBe(false);
  expect(existsSync(nativeHostManifestPath())).toBe(false);
  expect(existsSync(dir())).toBe(false);
});

it('never overwrites a backup: a file rewritten after apply gets a timestamped one', async () => {
  await lock();
  writeFileSync(`${claudeFile()}.bak`, 'old backup');
  writeFileSync(claudeFile(), '{"mdm":true}\n'); // rewritten by someone else
  await lock();
  expect(readFileSync(`${claudeFile()}.bak`, 'utf8')).toBe('old backup');
  const baks = readdirSync(join(claudeFile(), '..')).filter((f) => f.includes('.bak.'));
  expect(baks).toHaveLength(1);
  expect(readFileSync(join(claudeFile(), '..', baks[0]!), 'utf8')).toBe('{"mdm":true}\n');
});

it('--unlock keeps a file changed since the Lock, and a wrapper swapped for another', async () => {
  await lock();
  writeFileSync(claudeFile(), '{"edited":true}\n');
  writeFileSync(join(lockAt(), 'bin/blockodile'), '#!/bin/sh\nmine\n');
  out.length = 0;
  await run({ mode: 'unlock' });
  expect(readFileSync(claudeFile(), 'utf8')).toBe('{"edited":true}\n');
  expect(out.join('')).toContain(`kept ${claudeFile()}: changed since apply`);
  expect(readFileSync(join(lockAt(), 'bin/blockodile'), 'utf8')).toBe('#!/bin/sh\nmine\n');
  expect(existsSync(join(lockAt(), 'lib/blockodile.mjs'))).toBe(false);
});

it('--off keeps a wrapper swapped for another install', async () => {
  await run();
  writeFileSync(join(dir(), 'bin/blockodile'), '#!/bin/sh\nmine\n');
  out.length = 0;
  await run({ mode: 'off' });
  expect(readFileSync(join(dir(), 'bin/blockodile'), 'utf8')).toBe('#!/bin/sh\nmine\n');
  expect(out.join('')).toContain(`kept ${join(dir(), 'bin/blockodile')}: changed since apply`);
  expect(existsSync(join(lib(), 'blockodile.mjs'))).toBe(false);
  expect(existsSync(pathLink())).toBe(false);
});

it('--unlock removes an install from before this change, engine, host and link too', async () => {
  // What `sudo blockodile apply` wrote before your own install: everything in the root-owned folder.
  const at = lockAt();
  const engine = join(at, 'lib/agent/autopilot.sh');
  const host = join(root, 'Library/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json');
  const link = join(root, 'usr/local/bin/blockodile');
  for (const f of [engine, host]) {
    mkdirSync(dirname(f), { recursive: true });
    writeFileSync(f, 'old');
  }
  mkdirSync(dirname(link), { recursive: true });
  symlinkSync(join(at, 'bin/blockodile'), link);
  const sha256 = createHash('sha256').update('old').digest('hex');
  writeFileSync(
    lockAppliedPath(),
    JSON.stringify({
      files: [
        { path: engine, sha256 },
        { path: host, sha256 },
        { path: link, symlink: join(at, 'bin/blockodile') },
      ],
    }),
  );
  expect(await run({ mode: 'unlock' })).toBe(0);
  for (const f of [engine, host, link]) expect(existsSync(f)).toBe(false);
  expect(existsSync(at)).toBe(false);
});

it('--unlock removes a file that had no original', async () => {
  await lock();
  await run({ mode: 'unlock' });
  expect(existsSync(claudeFile())).toBe(false);
  expect(out.join('')).toContain(`removed ${claudeFile()}`);
});

it('records a sha256 manifest of what it wrote', async () => {
  await lock();
  const applied = JSON.parse(readFileSync(lockAppliedPath(), 'utf8'));
  const entry = applied.files.find((f: { path: string }) => f.path === claudeFile());
  expect(entry.sha256).toBe(sha(readFileSync(claudeFile())));
});

it('the Lock refuses without root', async () => {
  delete process.env.BLOCKODILE_ROOT;
  vi.spyOn(process, 'getuid').mockReturnValue(501);
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  expect(await lock()).toBe(1);
  expect(await run({ mode: 'unlock' })).toBe(1);
  expect(err).toHaveBeenCalledWith(
    expect.stringContaining('the Lock needs sudo: sudo blockodile apply --lock'),
  );
});

it('maps --off, --lock and --unlock, and refuses two options', async () => {
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  vi.spyOn(process.stdout, 'write').mockReturnValue(true);
  expect(await applyCommand(['--lock', '--off'])).toBe(1);
  expect(err).toHaveBeenCalledWith(expect.stringContaining('unknown option "--off"'));
  expect(await applyCommand(['--lock'])).toBe(0);
  expect(existsSync(claudeFile())).toBe(true);
  expect(await applyCommand(['--unlock'])).toBe(0);
  expect(existsSync(claudeFile())).toBe(false);
});

it('refuses an unknown option rather than apply something else', async () => {
  const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
  expect(await applyCommand(['--policy', join(root, 'policy.json')])).toBe(1);
  expect(err).toHaveBeenCalledWith(expect.stringContaining('unknown option "--policy"'));
  expect(existsSync(dir())).toBe(false);
});

it('what the Lock writes, status reads as applied, and --unlock takes it away', async () => {
  expect(await lock()).toBe(0);
  expect(claudeHookState()).toEqual({ applied: true, hooksLocked: false });
  expect(await run({ mode: 'unlock' })).toBe(0);
  expect(claudeHookState()).toEqual({ applied: false, hooksLocked: false });
});

it("a failed apply still records Claude's settings it wrote", async () => {
  // Claude Code is written first; a later agent's refused write fails the apply.
  mkdirSync(join(process.env.HOME!, '.gemini'));
  const gemini = geminiCli.managedFiles(POLICY as never, '/x', root)[0]!.path;
  mkdirSync(dirname(gemini), { recursive: true });
  symlinkSync(join(root, 'elsewhere'), gemini);
  vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  expect(await lock()).toBe(1);
  expect(claudeHookState()).toEqual({ applied: true, hooksLocked: false });
});

it("installs Autopilot's engine beside the CLI, and --off takes it away", async () => {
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

  // A re-apply from the installed CLI (what `blockodile apply` runs) finds the engine beside it.
  process.argv[1] = join(lib(), 'blockodile.mjs');
  out = [];
  // An unchanged file is left untouched: a chmod moves its ctime, and the engine guards node by it.
  const stamps = () => ['node', 'bin/blockodile'].map((f) => statSync(join(dir(), f)).ctimeMs);
  const before = stamps();
  expect(await run()).toBe(0);
  expect(stamps()).toEqual(before);
  expect(out.join('')).not.toContain('no Autopilot engine');
  expect(out.join('')).toContain(`unchanged ${join(engineDir(), 'autopilot.sh')}`);

  expect(await run({ mode: 'off' })).toBe(0);
  expect(existsSync(engineDir())).toBe(false);
  expect(existsSync(dir())).toBe(false);
});

it("says the agent isn't installed when no engine is beside the CLI", async () => {
  expect(await run()).toBe(0);
  expect(out.join('')).toContain("no Autopilot engine beside the CLI: the agent isn't installed");
});

it('says so when your install finds no agent to give the hook', async () => {
  process.env.PATH = join(root, 'empty');
  expect(await run()).toBe(0);
  expect(out.join('')).toContain('no agents found');
});

it('only writes files for agents that detect', async () => {
  process.env.PATH = join(root, 'empty');
  expect(await lock()).toBe(0);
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
    expect(await lock()).toBe(1);
  } finally {
    Object.defineProperty(process, 'execPath', { value: real, configurable: true });
  }
  expect(err).toHaveBeenCalledWith(expect.stringContaining("this node can't run from"));
  expect(existsSync(join(lockAt(), 'node'))).toBe(false);
  expect(existsSync(claudeFile())).toBe(false);
});

it('keeps a working runtime when a re-apply brings a node that cannot run', async () => {
  expect(await run()).toBe(0);
  const node = join(dir(), 'node');
  const before = sha(readFileSync(node));
  // The install is left as it was, its CLI too: the window calls an install older by its files.
  const cli = join(dir(), 'lib', 'blockodile.mjs');
  writeFileSync(cli, 'an older build');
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
  expect(readFileSync(cli, 'utf8')).toBe('an older build');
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

  it('the Lock refuses to write under a parent not owned by root, and writes nothing', async () => {
    const err = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
    expect(await lock({ stat: owned(join(root, lockDir(), '..')) })).toBe(1);
    expect(err).toHaveBeenCalledWith(expect.stringContaining('not owned by root'));
    expect(existsSync(lockAt())).toBe(false);
  });

  it("says so when the link's folder isn't on your PATH (a stock Mac's isn't)", async () => {
    const path = process.env.PATH;
    const bin = dirname(pathLink());
    const said = `not on your PATH: ${bin} (add it in your shell's profile to type blockodile)`;
    try {
      process.env.PATH = '/usr/bin:/bin';
      await run();
      expect(out.join('')).toContain(said);
      out.length = 0;
      process.env.PATH = `/usr/bin:${bin}/:/bin`;
      await run();
      expect(out.join('')).not.toContain('not on your PATH');
    } finally {
      process.env.PATH = path;
    }
  });

  it('links nothing on PATH under a folder others can write to', async () => {
    expect(await run({ stat: owned(dirname(pathLink()), 0o777) })).toBe(0);
    expect(out.join('')).toContain(`not linked ${pathLink()}`);
    expect(existsSync(pathLink())).toBe(false);
  });
});

describe('--off and symlinks', () => {
  it('keeps a PATH link re-pointed since apply', async () => {
    await run();
    const link = pathLink();
    rmSync(link);
    symlinkSync('/somewhere/else', link);
    out.length = 0;
    await run({ mode: 'off' });
    expect(readlinkSync(link)).toBe('/somewhere/else');
    expect(out.join('')).toContain(`kept ${link}: changed since apply`);
  });

  it('keeps a written file swapped for a symlink, and leaves its target alone', async () => {
    await lock();
    const target = join(root, 'target');
    writeFileSync(target, 'theirs');
    rmSync(claudeFile());
    symlinkSync(target, claudeFile());
    out.length = 0;
    await run({ mode: 'unlock' });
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
    writeFileSync(sh, wrapperScript(d, 'blockodile apply'));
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
      // Use search paths. A missing injected library can kill /bin/sh before the wrapper runs.
      DYLD_LIBRARY_PATH: root,
      LD_LIBRARY_PATH: root,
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
        'DYLD_LIBRARY_PATH',
        'LD_LIBRARY_PATH',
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
  it('tells you to run blockodile apply, never sudo', () => {
    const text = wrapperScript('/x', 'blockodile apply');
    expect(text).toContain('Run "blockodile apply".');
    expect(text).not.toContain('sudo');
  });
  it('exits 2 when the runtime is missing', () => {
    const sh = join(root, 'wrapper.sh');
    writeFileSync(sh, wrapperScript(join(root, 'nowhere'), 'blockodile apply'));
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
    expect(file).toBe(
      join(
        process.env.HOME!,
        'Library/Application Support/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json',
      ),
    );
    expect(manifest.path).toBe(join(dir(), 'bin/blockodile'));
    const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8')) as {
      files: { path: string }[];
    };
    expect(applied.files.map((e) => e.path)).toContain(file);
  });

  it('skips the host under a Chrome folder others could swap, and applies the rest', async () => {
    onPlatform('darwin');
    const chrome = join(process.env.HOME!, 'Library/Application Support/Google/Chrome');
    expect(
      await run({
        stat: (p) => ({ uid: 0, mode: p === chrome ? 0o040777 : 0o040755 }) as never,
      }),
    ).toBe(0);
    const file = nativeHostManifestPath();
    expect(out.join('')).toContain(`not registered ${file}: ${chrome} is not owned by`);
    expect(existsSync(file)).toBe(false);
    const wrapper = join(dir(), 'bin/blockodile');
    expect(existsSync(wrapper)).toBe(true);
    const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8')) as {
      files: { path: string }[];
    };
    expect(applied.files.map((e) => e.path)).toContain(wrapper);
    expect(applied.files.map((e) => e.path)).not.toContain(file);
  });

  it('--off takes the host out', async () => {
    onPlatform('darwin');
    await run();
    expect(await run({ mode: 'off' })).toBe(0);
    expect(existsSync(nativeHostManifestPath())).toBe(false);
  });

  it('not on Linux', async () => {
    onPlatform('linux');
    expect(await run()).toBe(0);
    expect(existsSync(nativeHostManifestPath())).toBe(false);
  });
});

describe("the hook in your agents' own settings", () => {
  const settings = () => join(process.env.HOME!, '.claude/settings.json');
  const bin = () => join(dir(), 'bin/blockodile');
  const read = (f: string) => JSON.parse(readFileSync(f, 'utf8'));
  const write = (f: string, body: string) => {
    mkdirSync(dirname(f), { recursive: true });
    writeFileSync(f, body);
  };

  it('merges the hook into ~/.claude/settings.json, keeping your keys', async () => {
    const stop = [{ hooks: [{ type: 'command', command: 'ding' }] }];
    write(settings(), JSON.stringify({ model: 'opus', hooks: { Stop: stop } }));
    expect(await run()).toBe(0);
    const s = read(settings());
    expect(s.model).toBe('opus');
    expect(s.hooks.Stop).toEqual(stop);
    expect(s.hooks.PreToolUse[0].hooks[0].command).toBe(
      `${shQuote(bin())} hook claude-code PreToolUse`,
    );
    expect(read(join(dir(), 'applied.json')).files).toContainEqual({
      path: settings(),
      merged: 'claude-code',
    });
    out.length = 0;
    await run();
    expect(out.join('')).toContain(`unchanged ${settings()}`);
  });

  it("leaves a settings file it can't read as it is, and installs the rest", async () => {
    write(settings(), '{"model": "opus",}');
    expect(await run()).toBe(0);
    expect(readFileSync(settings(), 'utf8')).toBe('{"model": "opus",}');
    expect(out.join('')).toContain(`not changed ${settings()}: it isn't JSON Blockodile can read`);
    expect(existsSync(bin())).toBe(true);
  });

  it("says why it can't open a settings file, and leaves hooks of a shape it can't read", async () => {
    mkdirSync(dirname(settings()), { recursive: true });
    symlinkSync(join(root, 'gone.json'), settings());
    expect(await run()).toBe(0);
    expect(out.join('')).toMatch(/not changed .*settings\.json: ENOENT/);
    expect(out.join('')).not.toContain("isn't JSON");
    rmSync(settings());

    write(settings(), '{"hooks":[]}');
    out = [];
    expect(await run()).toBe(0);
    expect(out.join('')).toContain(`not changed ${settings()}: its hooks aren't in a shape`);
    expect(await run({ mode: 'off' })).toBe(0);
    expect(existsSync(join(dir(), 'applied.json'))).toBe(false);
    expect(readFileSync(settings(), 'utf8')).toBe('{"hooks":[]}');
  });

  it('an empty settings file is an empty object', async () => {
    write(settings(), '\n');
    expect(await run()).toBe(0);
    expect(read(settings()).hooks.PreToolUse[0].hooks[0].command).toBe(
      `${shQuote(bin())} hook claude-code PreToolUse`,
    );
  });

  it('--off takes out only its own hooks and never deletes the file', async () => {
    await run();
    const s = read(settings());
    const mine = { matcher: 'Bash', hooks: [{ type: 'command', command: 'mine' }] };
    s.hooks.PreToolUse.push(mine);
    writeFileSync(settings(), JSON.stringify(s));
    expect(await run({ mode: 'off' })).toBe(0);
    expect(read(settings())).toEqual({ hooks: { PreToolUse: [mine] } });
    await run();
    writeFileSync(settings(), JSON.stringify({ ...read(settings()), hooks: {} }));
    await run();
    await run({ mode: 'off' });
    expect(read(settings())).toEqual({});
  });

  it('Reinstall turns disableAllHooks off', async () => {
    write(settings(), '{"disableAllHooks":true}');
    await run();
    expect(read(settings()).disableAllHooks).toBeUndefined();
    expect(out.join('')).toContain(`turned disableAllHooks off in ${settings()}`);
  });

  it('writes through a settings file that is a symlink, keeping the link', async () => {
    const real = join(root, 'dotfiles/claude-settings.json');
    write(real, '{"model":"opus"}');
    mkdirSync(dirname(settings()), { recursive: true });
    symlinkSync(real, settings());
    expect(await run()).toBe(0);
    expect(readlinkSync(settings())).toBe(real);
    expect(read(real).model).toBe('opus');
    expect(read(real).hooks.PreToolUse).toHaveLength(1);
  });

  it('writes nothing for an agent that is not on this Mac', async () => {
    process.env.PATH = join(root, 'empty');
    expect(await run()).toBe(0);
    expect(existsSync(settings())).toBe(false);
  });

  it("writes Codex's hooks.json and says to trust it", async () => {
    writeFileSync(join(root, 'path/codex'), '');
    chmodSync(join(root, 'path/codex'), 0o755);
    expect(await run()).toBe(0);
    const s = read(join(process.env.HOME!, '.codex/hooks.json'));
    expect(Object.keys(s.hooks)).toEqual(['PreToolUse', 'UserPromptSubmit']);
    expect(out.join('')).toContain('open /hooks in Codex and trust');
  });

  it("writes Cursor's flat hooks with failClosed", async () => {
    mkdirSync(join(process.env.HOME!, '.cursor'));
    expect(await run()).toBe(0);
    const s = read(join(process.env.HOME!, '.cursor/hooks.json'));
    expect(s.version).toBe(1);
    expect(s.hooks.beforeShellExecution[0].failClosed).toBe(true);
  });

  it("writes Gemini's hook with a timeout in milliseconds", async () => {
    mkdirSync(join(process.env.HOME!, '.gemini'));
    expect(await run()).toBe(0);
    const s = read(join(process.env.HOME!, '.gemini/settings.json'));
    expect(s.hooks.BeforeTool[0].hooks[0].timeout).toBe(10000);
  });
});

describe('an install that changes a guard file', () => {
  // A stand-in engine that records how it was called: the engine's own dialog is tested in test/run.sh.
  const asked = () => join(root, 'asked');
  const withEngine = (body: string) => {
    const repo = join(root, 'repo');
    mkdirSync(repo, { recursive: true });
    writeFileSync(
      join(repo, 'autopilot.sh'),
      `#!/bin/sh\necho "$*" >> "$BLOCKODILE_ROOT/asked"\n# ${body}\n`,
    );
    process.argv[1] = join(repo, 'apps/cli/dist/bundle.mjs');
    mkdirSync(dirname(process.argv[1]), { recursive: true });
    writeFileSync(process.argv[1], `console.log(${JSON.stringify(body)})`);
  };

  it('asks the engine for your click at once, in a terminal', async () => {
    withEngine('one');
    expect(await run({ tty: true })).toBe(0);
    expect(readFileSync(asked(), 'utf8')).toBe('trust-guards --ask\n');
    rmSync(asked());
    // Nothing this install wrote changed: the engine is still asked, and it shows no dialog.
    expect(await run({ tty: true })).toBe(0);
    expect(readFileSync(asked(), 'utf8')).toBe('trust-guards --ask\n');
  });

  it('never asks without a terminal', async () => {
    withEngine('two');
    expect(await run({ tty: false })).toBe(0);
    expect(existsSync(join(engineDir(), 'autopilot.sh'))).toBe(true);
    expect(existsSync(asked())).toBe(false);
  });
});

import { EXTENSION_ORIGIN } from '@blockodile/core';
import { createHash } from 'node:crypto';
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  rmSync,
  statSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { built, run as cli, geminiCli } from './rust.js';
import { claudeManaged, engineDir, lockDir, userDir } from './setup.js';

let root: string;
/** What the last `run` printed. */
let out: string;
let err: string;
/** The program `run` starts: apply installs the one it runs as. */
let program: string;
const mac = process.platform === 'darwin';
const saved = { path: process.env.PATH, home: process.env.HOME };
const claudeFile = () => claudeManaged(root);
// Your own install (HOME is moved into the test root), and the Lock's root-owned one.
const dir = () => userDir();
const lib = () => join(dir(), 'lib');
const lockAt = () => join(root, lockDir());
const pathLink = () => join(process.env.HOME!, '.local/bin/blockodile');
const sha = (b: string | Buffer) => createHash('sha256').update(b).digest('hex');

/** `blockodile apply`, never in a terminal: an install in one asks the engine (`trust-guards --ask`). */
const run = (...args: string[]): number | null => {
  const said = cli(['apply', ...args], { program });
  ({ out, err } = said);
  return said.code;
};
const lock = () => run('--lock');
const lockAppliedPath = () => join(lockAt(), 'applied.json');
const nativeHostManifestPath = () =>
  join(
    process.env.HOME!,
    'Library/Application Support/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json',
  );
/** Is the Lock's hook in place, and are hooks locked? */
const lockState = () => {
  const { locked, hooksLocked } = JSON.parse(cli(['status', '--json']).out);
  return { locked, hooksLocked };
};
/** The program in a repository's build folder. */
const buildIn = (repo: string) => {
  const at = join(repo, 'apps/cli/dist/blockodile');
  mkdirSync(dirname(at), { recursive: true });
  copyFileSync(built('blockodile'), at);
  return at;
};

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'blockodile-apply-'));
  process.env.BLOCKODILE_ROOT = root;
  program = built('blockodile');
  // a fake `claude` on PATH
  const bin = join(root, 'path');
  mkdirSync(bin);
  writeFileSync(join(bin, 'claude'), '');
  chmodSync(join(bin, 'claude'), 0o755);
  process.env.PATH = bin;
  process.env.HOME = join(root, 'home');
  mkdirSync(process.env.HOME);
});
afterEach(() => {
  rmSync(root, { recursive: true, force: true });
  delete process.env.BLOCKODILE_ROOT;
  process.env.PATH = saved.path;
  process.env.HOME = saved.home;
});

it('installs into your own folder: the program, a fail-closed launcher, a PATH link', () => {
  expect(dir()).toBe(
    join(
      process.env.HOME!,
      process.platform === 'darwin'
        ? 'Library/Application Support/Blockodile'
        : '.local/share/blockodile',
    ),
  );
  expect(run()).toBe(0);
  const installed = join(lib(), 'blockodile');
  expect(sha(readFileSync(installed))).toBe(sha(readFileSync(program)));
  expect(statSync(installed).mode & 0o777).toBe(0o755);
  expect(readdirSync(dir()).sort()).toEqual(['applied.json', 'bin', 'lib']);
  const wrapper = join(dir(), 'bin/blockodile');
  expect(readFileSync(wrapper, 'utf8')).toContain(`B="${installed}"\n`);
  expect(cli(['--help'], { program: wrapper }).code).toBe(0);
  expect(statSync(wrapper).mode & 0o777).toBe(0o755);
  expect(statSync(dir()).mode & 0o777).toBe(0o755);
  expect(readlinkSync(pathLink())).toBe(wrapper);
  expect(existsSync(join(dir(), 'applied.json'))).toBe(true);
});

// macOS keeps a user's temp folder under folders of root's and yours, as it does a home.
it.runIf(mac)('without the test root, its own folders are checked as yours', () => {
  delete process.env.BLOCKODILE_ROOT;
  expect(run()).toBe(0);
  expect(existsSync(join(dir(), 'bin/blockodile'))).toBe(true);
  expect(run('--off')).toBe(0);
  chmodSync(process.env.HOME!, 0o777);
  expect(run()).toBe(1);
  expect(err).toContain('is not owned by you or root or is writable by others');
  expect(existsSync(dir())).toBe(false);
});

it('sets modes whatever the umask', () => {
  const old = process.umask(0o077);
  try {
    run();
    lock();
  } finally {
    process.umask(old);
  }
  expect(statSync(dir()).mode & 0o777).toBe(0o755);
  expect(statSync(lockAt()).mode & 0o777).toBe(0o755);
  expect(statSync(join(lib(), 'blockodile')).mode & 0o777).toBe(0o755);
  expect(statSync(claudeFile()).mode & 0o777).toBe(0o644);
  expect(statSync(join(claudeFile(), '..')).mode & 0o777).toBe(0o755);
});

it('leaves another install at the PATH link alone', () => {
  mkdirSync(dirname(pathLink()), { recursive: true });
  symlinkSync('/somewhere/else', pathLink());
  run();
  expect(readlinkSync(pathLink())).toBe('/somewhere/else');
  expect(out).toContain('add');
});

it('refuses to write through a symlink', () => {
  mkdirSync(join(dir(), 'bin'), { recursive: true });
  writeFileSync(join(root, 'real'), 'real');
  symlinkSync(join(root, 'real'), join(dir(), 'bin/blockodile'));
  expect(run()).toBe(1);
  expect(readFileSync(join(root, 'real'), 'utf8')).toBe('real');
  expect(err).toContain('symlink');
});

it("writes Claude Code's managed settings: the hooks, and its own folder kept from reads", () => {
  lock();
  const s = JSON.parse(readFileSync(claudeFile(), 'utf8'));
  expect(Object.keys(s).sort()).toEqual(['hooks', 'permissions']);
  expect(s.permissions).toEqual({ deny: ['Read(~/.blockodile/**)', 'Edit(~/.blockodile/**)'] });
});

it('backs an existing file up, says unchanged the second time, and --off restores it', () => {
  mkdirSync(join(claudeFile(), '..'), { recursive: true });
  writeFileSync(claudeFile(), '{"theirs":true}\n');
  lock();
  expect(out).toContain(`backed up → ${claudeFile()}.bak`);
  expect(readFileSync(`${claudeFile()}.bak`, 'utf8')).toBe('{"theirs":true}\n');
  lock();
  expect(out).toContain(`unchanged ${claudeFile()}`);
  expect(run('--unlock')).toBe(0);
  expect(readFileSync(claudeFile(), 'utf8')).toBe('{"theirs":true}\n');
  expect(existsSync(`${claudeFile()}.bak`)).toBe(false);
  expect(existsSync(join(lockAt(), 'lib/blockodile'))).toBe(false);
  expect(existsSync(lockAppliedPath())).toBe(false);
  expect(existsSync(lockAt())).toBe(false);
});

it('the Lock writes the managed hook and a root-owned CLI only', () => {
  expect(lock()).toBe(0);
  const wrapper = join(lockAt(), 'bin/blockodile');
  const script = readFileSync(wrapper, 'utf8');
  expect(script).toContain(`B="${lockDir()}/lib/blockodile"\n`);
  expect(script).toContain('Run "sudo blockodile apply --lock".');
  expect(sha(readFileSync(join(lockAt(), 'lib/blockodile')))).toBe(sha(readFileSync(program)));
  expect(JSON.parse(readFileSync(claudeFile(), 'utf8')).hooks.PreToolUse[0].hooks[0].command).toBe(
    `'${lockDir()}/bin/blockodile' hook claude-code PreToolUse`,
  );
  expect(existsSync(join(lockAt(), 'lib/agent'))).toBe(false);
  expect(existsSync(pathLink())).toBe(false);
  expect(existsSync(nativeHostManifestPath())).toBe(false);
  expect(existsSync(dir())).toBe(false);
});

it('never overwrites a backup: a file rewritten after apply gets a timestamped one', () => {
  lock();
  writeFileSync(`${claudeFile()}.bak`, 'old backup');
  writeFileSync(claudeFile(), '{"mdm":true}\n'); // rewritten by someone else
  lock();
  expect(readFileSync(`${claudeFile()}.bak`, 'utf8')).toBe('old backup');
  const baks = readdirSync(join(claudeFile(), '..')).filter((f) => f.includes('.bak.'));
  expect(baks).toHaveLength(1);
  expect(readFileSync(join(claudeFile(), '..', baks[0]!), 'utf8')).toBe('{"mdm":true}\n');
});

it('--unlock keeps a file changed since the Lock, and a wrapper swapped for another', () => {
  lock();
  writeFileSync(claudeFile(), '{"edited":true}\n');
  writeFileSync(join(lockAt(), 'bin/blockodile'), '#!/bin/sh\nmine\n');
  run('--unlock');
  expect(readFileSync(claudeFile(), 'utf8')).toBe('{"edited":true}\n');
  expect(out).toContain(`kept ${claudeFile()}: changed since apply`);
  expect(readFileSync(join(lockAt(), 'bin/blockodile'), 'utf8')).toBe('#!/bin/sh\nmine\n');
  expect(existsSync(join(lockAt(), 'lib/blockodile'))).toBe(false);
});

it('--off keeps a wrapper swapped for another install', () => {
  run();
  writeFileSync(join(dir(), 'bin/blockodile'), '#!/bin/sh\nmine\n');
  run('--off');
  expect(readFileSync(join(dir(), 'bin/blockodile'), 'utf8')).toBe('#!/bin/sh\nmine\n');
  expect(out).toContain(`kept ${join(dir(), 'bin/blockodile')}: changed since apply`);
  expect(existsSync(join(lib(), 'blockodile'))).toBe(false);
  expect(existsSync(pathLink())).toBe(false);
});

it('--unlock removes an install from before this change, engine, host and link too', () => {
  // What `sudo blockodile apply` wrote before your own install: everything in the root-owned folder.
  const at = lockAt();
  const node = join(at, 'node');
  const engine = join(at, 'lib/agent/autopilot.sh');
  const host = join(root, 'Library/Google/Chrome/NativeMessagingHosts/app.blockodile.host.json');
  const link = join(root, 'usr/local/bin/blockodile');
  for (const f of [node, engine, host]) {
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
        { path: node, sha256 },
        { path: engine, sha256 },
        { path: host, sha256 },
        { path: link, symlink: join(at, 'bin/blockodile') },
      ],
    }),
  );
  expect(run('--unlock')).toBe(0);
  for (const f of [node, engine, host, link]) expect(existsSync(f)).toBe(false);
  expect(existsSync(at)).toBe(false);
});

it.each([
  ['your install', () => dir(), () => run()],
  ['the Lock', () => lockAt(), () => lock()],
])(
  '%s from when it was Node and a bundle: both go, but not one that was changed',
  (_, at, apply) => {
    const [node, bundle] = [join(at(), 'node'), join(at(), 'lib/blockodile.mjs')];
    const old = () => {
      mkdirSync(dirname(bundle), { recursive: true });
      for (const f of [node, bundle]) writeFileSync(f, 'old');
      const files = [node, bundle].map((path) => ({ path, sha256: sha('old') }));
      writeFileSync(join(at(), 'applied.json'), JSON.stringify({ files }));
    };
    old();
    expect(apply()).toBe(0);
    for (const f of [node, bundle]) {
      expect(existsSync(f)).toBe(false);
      expect(out).toContain(`removed ${f}`);
    }
    expect(readFileSync(join(at(), 'applied.json'), 'utf8')).not.toMatch(/node"|\.mjs/);
    old();
    writeFileSync(bundle, 'mine');
    expect(apply()).toBe(0);
    expect(readFileSync(bundle, 'utf8')).toBe('mine');
  },
);

it('an upgrade puts back the file its Node had replaced', () => {
  const node = join(dir(), 'node');
  mkdirSync(dir(), { recursive: true });
  writeFileSync(node, 'old');
  writeFileSync(`${node}.bak`, 'yours');
  const files = [{ path: node, sha256: sha('old'), backup: `${node}.bak` }];
  writeFileSync(join(dir(), 'applied.json'), JSON.stringify({ files }));
  expect(run()).toBe(0);
  expect(out).toContain(`restored ${node}`);
  expect(readFileSync(node, 'utf8')).toBe('yours');
});

it('an upgrade that stops halfway leaves the old engine what it knows its install by', () => {
  const bundle = join(lib(), 'blockodile.mjs');
  mkdirSync(join(lib(), 'agent'), { recursive: true });
  writeFileSync(bundle, 'old');
  symlinkSync('/nowhere', join(lib(), 'agent/autopilot.sh'));
  const files = [{ path: bundle, sha256: sha('old') }];
  writeFileSync(join(dir(), 'applied.json'), JSON.stringify({ files }));
  const repo = join(root, 'repo');
  program = buildIn(repo);
  writeFileSync(join(repo, 'autopilot.sh'), '#!/bin/sh\n');
  expect(run()).toBe(1);
  expect(err).toContain('it is a symlink');
  expect(existsSync(bundle)).toBe(true);
  unlinkSync(join(lib(), 'agent/autopilot.sh'));
  mkdirSync(join(repo, 'hooks'), { mode: 0 });
  expect(run()).toBe(1);
  expect(err).toContain(join(repo, 'hooks'));
  chmodSync(join(repo, 'hooks'), 0o755);
  expect([run(), err]).toEqual([0, '']);
  expect(existsSync(bundle)).toBe(false);
});

it('--unlock removes a file that had no original', () => {
  lock();
  run('--unlock');
  expect(existsSync(claudeFile())).toBe(false);
  expect(out).toContain(`removed ${claudeFile()}`);
});

it('records a sha256 manifest of what it wrote', () => {
  lock();
  const applied = JSON.parse(readFileSync(lockAppliedPath(), 'utf8'));
  const entry = applied.files.find((f: { path: string }) => f.path === claudeFile());
  expect(entry.sha256).toBe(sha(readFileSync(claudeFile())));
});

it('the Lock refuses without root', () => {
  delete process.env.BLOCKODILE_ROOT;
  for (const option of ['--lock', '--unlock']) {
    expect(run(option)).toBe(1);
    expect(err).toContain('the Lock needs sudo: sudo blockodile apply --lock');
  }
});

it('maps --off, --lock and --unlock, and refuses two options', () => {
  expect(run('--lock', '--off')).toBe(1);
  expect(err).toContain('unknown option "--off"');
  expect(run('--lock')).toBe(0);
  expect(existsSync(claudeFile())).toBe(true);
  expect(run('--unlock')).toBe(0);
  expect(existsSync(claudeFile())).toBe(false);
});

it('refuses an unknown option rather than apply something else', () => {
  expect(run('--policy', join(root, 'policy.json'))).toBe(1);
  expect(err).toContain('unknown option "--policy"');
  expect(existsSync(dir())).toBe(false);
});

it('what the Lock writes, status reads as applied, and --unlock takes it away', () => {
  expect(lock()).toBe(0);
  expect(lockState()).toEqual({ locked: true, hooksLocked: false });
  expect(run('--unlock')).toBe(0);
  expect(lockState()).toEqual({ locked: false, hooksLocked: false });
});

it("a failed apply still records Claude's settings it wrote", () => {
  // Claude Code is written first; a later agent's refused write fails the apply.
  mkdirSync(join(process.env.HOME!, '.gemini'));
  const gemini = geminiCli.managed('/x', root)[0]!.path;
  mkdirSync(dirname(gemini), { recursive: true });
  symlinkSync(join(root, 'elsewhere'), gemini);
  expect(lock()).toBe(1);
  expect(lockState()).toEqual({ locked: true, hooksLocked: false });
});

it("installs Autopilot's engine beside the CLI, and --off takes it away", () => {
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
  program = buildIn(repo);
  expect(run()).toBe(0);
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
  program = join(dir(), 'bin/blockodile');
  // An unchanged file is left untouched: a chmod moves its ctime, and the engine guards the program by it.
  const stamps = () =>
    ['lib/blockodile', 'bin/blockodile'].map((f) => statSync(join(dir(), f)).ctimeMs);
  const before = stamps();
  expect(run()).toBe(0);
  expect(stamps()).toEqual(before);
  expect(out).not.toContain('no Autopilot engine');
  expect(out).toContain(`unchanged ${join(engineDir(), 'autopilot.sh')}`);

  expect(run('--off')).toBe(0);
  expect(existsSync(engineDir())).toBe(false);
  expect(existsSync(dir())).toBe(false);
});

it("says the agent isn't installed when no engine is beside the CLI", () => {
  expect(run()).toBe(0);
  expect(out).toContain("no Autopilot engine beside the CLI: the agent isn't installed");
});

it('says so when your install finds no agent to give the hook', () => {
  process.env.PATH = join(root, 'empty');
  expect(run()).toBe(0);
  expect(out).toContain('no agents found');
});

it('only writes files for agents that detect', () => {
  process.env.PATH = join(root, 'empty');
  expect(lock()).toBe(0);
  expect(existsSync(claudeFile())).toBe(false);
  mkdirSync(join(process.env.HOME!, '.claude'));
  expect(lock()).toBe(0);
  expect(existsSync(claudeFile())).toBe(true);
});

describe('the link on your PATH', () => {
  it("says so when the link's folder isn't on your PATH (a stock Mac's isn't)", () => {
    const path = process.env.PATH;
    const bin = dirname(pathLink());
    const said = `not on your PATH: ${bin} (add it in your shell's profile to type blockodile)`;
    try {
      process.env.PATH = '/usr/bin:/bin';
      run();
      expect(out).toContain(said);
      process.env.PATH = `/usr/bin:${bin}/:/bin`;
      run();
      expect(out).not.toContain('not on your PATH');
    } finally {
      process.env.PATH = path;
    }
  });

  it.runIf(mac)('links nothing on PATH under a folder others can write to', () => {
    delete process.env.BLOCKODILE_ROOT;
    mkdirSync(dirname(pathLink()), { recursive: true });
    chmodSync(dirname(pathLink()), 0o777);
    expect(run()).toBe(0);
    expect(out).toContain(`not linked ${pathLink()}`);
    expect(existsSync(pathLink())).toBe(false);
  });
});

describe('--off and symlinks', () => {
  it('keeps a PATH link re-pointed since apply', () => {
    run();
    const link = pathLink();
    rmSync(link);
    symlinkSync('/somewhere/else', link);
    run('--off');
    expect(readlinkSync(link)).toBe('/somewhere/else');
    expect(out).toContain(`kept ${link}: changed since apply`);
  });

  it('keeps a written file swapped for a symlink, and leaves its target alone', () => {
    lock();
    const target = join(root, 'target');
    writeFileSync(target, 'theirs');
    rmSync(claudeFile());
    symlinkSync(target, claudeFile());
    run('--unlock');
    expect(readlinkSync(claudeFile())).toBe(target);
    expect(readFileSync(target, 'utf8')).toBe('theirs');
    expect(out).toContain(`kept ${claudeFile()}: changed since apply`);
  });
});

describe('the launcher fails closed', () => {
  // As installed, with a stand-in for the program it names.
  const exitOf = (args: string[], body: string | null) => {
    if (!existsSync(dir())) run();
    const installed = join(lib(), 'blockodile');
    rmSync(installed, { force: true });
    if (body !== null) writeFileSync(installed, `#!/bin/sh\n${body}\n`, { mode: 0o755 });
    return cli(args, { program: join(dir(), 'bin/blockodile') }).code;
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
  it('exits 2 when the program is missing', () => {
    expect(exitOf(['hook', 'x'], null)).toBe(2);
  });
  it('keeps the status of any other command', () => {
    expect(exitOf(['status'], 'exit 1')).toBe(1);
    expect(exitOf(['status'], 'exit 0')).toBe(0);
  });
  it('tells you to run blockodile apply, never sudo', () => {
    run();
    const text = readFileSync(join(dir(), 'bin/blockodile'), 'utf8');
    expect(text).toContain('Run "blockodile apply".');
    expect(text).not.toContain('sudo');
  });
});

describe.runIf(mac)("the browser extension's native-messaging host", () => {
  it("registers the browser extension's host", () => {
    expect(run()).toBe(0);
    const file = nativeHostManifestPath();
    const manifest = JSON.parse(readFileSync(file, 'utf8')) as { path: string };
    expect(manifest.path.endsWith('/Blockodile/bin/blockodile')).toBe(true);
    expect(manifest).toMatchObject({ type: 'stdio', allowed_origins: [EXTENSION_ORIGIN] });
    expect(statSync(file).mode & 0o777).toBe(0o644);
    expect(manifest.path).toBe(join(dir(), 'bin/blockodile'));
    const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8')) as {
      files: { path: string }[];
    };
    expect(applied.files.map((e) => e.path)).toContain(file);
  });

  it('skips the host under a Chrome folder others could swap, and applies the rest', () => {
    const chrome = join(process.env.HOME!, 'Library/Application Support/Google/Chrome');
    delete process.env.BLOCKODILE_ROOT;
    mkdirSync(chrome, { recursive: true });
    chmodSync(chrome, 0o777);
    expect(run()).toBe(0);
    const file = nativeHostManifestPath();
    expect(out).toContain(`not registered ${file}: ${chrome} is not owned by`);
    expect(existsSync(file)).toBe(false);
    const wrapper = join(dir(), 'bin/blockodile');
    expect(existsSync(wrapper)).toBe(true);
    const applied = JSON.parse(readFileSync(join(dir(), 'applied.json'), 'utf8')) as {
      files: { path: string }[];
    };
    expect(applied.files.map((e) => e.path)).toContain(wrapper);
    expect(applied.files.map((e) => e.path)).not.toContain(file);
  });

  it('--off takes the host out', () => {
    run();
    expect(run('--off')).toBe(0);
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

  it('merges the hook into ~/.claude/settings.json, keeping your keys', () => {
    const stop = [{ hooks: [{ type: 'command', command: 'ding' }] }];
    write(settings(), JSON.stringify({ model: 'opus', hooks: { Stop: stop } }));
    expect(run()).toBe(0);
    const s = read(settings());
    expect(s.model).toBe('opus');
    expect(s.hooks.Stop).toEqual(stop);
    expect(s.hooks.PreToolUse[0].hooks[0].command).toBe(`'${bin()}' hook claude-code PreToolUse`);
    expect(read(join(dir(), 'applied.json')).files).toContainEqual({
      path: settings(),
      merged: 'claude-code',
    });
    run();
    expect(out).toContain(`unchanged ${settings()}`);
  });

  it("leaves a settings file it can't read as it is, and installs the rest", () => {
    write(settings(), '{"model": "opus",}');
    expect(run()).toBe(0);
    expect(readFileSync(settings(), 'utf8')).toBe('{"model": "opus",}');
    expect(out).toContain(`not changed ${settings()}: it isn't JSON Blockodile can read`);
    expect(existsSync(bin())).toBe(true);
  });

  it("says why it can't open a settings file, and leaves hooks of a shape it can't read", () => {
    mkdirSync(dirname(settings()), { recursive: true });
    symlinkSync(join(root, 'gone.json'), settings());
    expect(run()).toBe(0);
    expect(out).toMatch(/not changed .*settings\.json: No such file/);
    expect(out).not.toContain("isn't JSON");
    rmSync(settings());

    write(settings(), '{"hooks":[]}');
    expect(run()).toBe(0);
    expect(out).toContain(`not changed ${settings()}: its hooks aren't in a shape`);
    expect(run('--off')).toBe(0);
    expect(existsSync(join(dir(), 'applied.json'))).toBe(false);
    expect(readFileSync(settings(), 'utf8')).toBe('{"hooks":[]}');
  });

  it('an empty settings file is an empty object', () => {
    write(settings(), '\n');
    expect(run()).toBe(0);
    expect(read(settings()).hooks.PreToolUse[0].hooks[0].command).toBe(
      `'${bin()}' hook claude-code PreToolUse`,
    );
  });

  it('--off takes out only its own hooks and never deletes the file', () => {
    run();
    const s = read(settings());
    const mine = { matcher: 'Bash', hooks: [{ type: 'command', command: 'mine' }] };
    s.hooks.PreToolUse.push(mine);
    writeFileSync(settings(), JSON.stringify(s));
    expect(run('--off')).toBe(0);
    expect(read(settings())).toEqual({ hooks: { PreToolUse: [mine] } });
    run();
    writeFileSync(settings(), JSON.stringify({ ...read(settings()), hooks: {} }));
    run();
    run('--off');
    expect(read(settings())).toEqual({});
  });

  it('Reinstall turns disableAllHooks off', () => {
    write(settings(), '{"disableAllHooks":true}');
    run();
    expect(read(settings()).disableAllHooks).toBeUndefined();
    expect(out).toContain(`turned disableAllHooks off in ${settings()}`);
  });

  it('writes through a settings file that is a symlink, keeping the link', () => {
    const real = join(root, 'dotfiles/claude-settings.json');
    write(real, '{"model":"opus"}');
    mkdirSync(dirname(settings()), { recursive: true });
    symlinkSync(real, settings());
    expect(run()).toBe(0);
    expect(readlinkSync(settings())).toBe(real);
    expect(read(real).model).toBe('opus');
    expect(read(real).hooks.PreToolUse).toHaveLength(1);
  });

  it('writes nothing for an agent that is not on this Mac', () => {
    process.env.PATH = join(root, 'empty');
    expect(run()).toBe(0);
    expect(existsSync(settings())).toBe(false);
  });

  it("writes Codex's hooks.json and says to trust it", () => {
    writeFileSync(join(root, 'path/codex'), '');
    chmodSync(join(root, 'path/codex'), 0o755);
    expect(run()).toBe(0);
    const s = read(join(process.env.HOME!, '.codex/hooks.json'));
    expect(Object.keys(s.hooks)).toEqual(['PreToolUse', 'UserPromptSubmit']);
    expect(out).toContain('open /hooks in Codex and trust');
  });

  it("writes Cursor's flat hooks with failClosed", () => {
    mkdirSync(join(process.env.HOME!, '.cursor'));
    expect(run()).toBe(0);
    const s = read(join(process.env.HOME!, '.cursor/hooks.json'));
    expect(s.version).toBe(1);
    expect(s.hooks.beforeShellExecution[0].failClosed).toBe(true);
  });

  it("writes Gemini's hook with a timeout in milliseconds", () => {
    mkdirSync(join(process.env.HOME!, '.gemini'));
    expect(run()).toBe(0);
    const s = read(join(process.env.HOME!, '.gemini/settings.json'));
    expect(s.hooks.BeforeTool[0].hooks[0].timeout).toBe(10000);
  });
});

// `script` gives it a terminal; Linux's takes other options.
describe.runIf(mac)('an install that changes a guard file', () => {
  // A stand-in engine that records how it was called: the engine's own dialog is tested in test/run.sh.
  const asked = () => join(root, 'asked');
  const withEngine = (body: string) => {
    const repo = join(root, 'repo');
    mkdirSync(repo, { recursive: true });
    writeFileSync(
      join(repo, 'autopilot.sh'),
      `#!/bin/sh\necho "$*" >> "$BLOCKODILE_ROOT/asked"\n# ${body}\n`,
    );
    program = buildIn(repo);
  };
  // Its own input can't be the socket Node gives a child.
  const inTerminal = () =>
    cli(['-c', 'exec /usr/bin/script -q /dev/null "$0" apply < /dev/null', program], {
      program: '/bin/sh',
    });

  it('asks the engine for your click at once, in a terminal', () => {
    withEngine('one');
    expect(inTerminal().code).toBe(0);
    expect(readFileSync(asked(), 'utf8')).toBe('trust-guards --ask\n');
    rmSync(asked());
    // Nothing this install wrote changed: the engine is still asked, and it shows no dialog.
    expect(inTerminal().code).toBe(0);
    expect(readFileSync(asked(), 'utf8')).toBe('trust-guards --ask\n');
  });

  it('never asks without a terminal', () => {
    withEngine('two');
    expect(run()).toBe(0);
    expect(existsSync(join(engineDir(), 'autopilot.sh'))).toBe(true);
    expect(existsSync(asked())).toBe(false);
  });
});

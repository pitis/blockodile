import { DEFAULT_POLICY, EXTENSION_ORIGIN, NATIVE_HOST } from '@blockodile/core';
import { DateTime } from 'luxon';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  chmodSync,
  chownSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  renameSync,
  rmdirSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
  type Stats,
} from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { claudeCode, claudeSettingsPath, claudeUserState } from '../agents/claude-code.js';
import { adapters, type AgentName } from '../agents/index.js';
import { isObject } from '../agents/input.js';
import type { Json } from '../agents/types.js';
import { Unreadable } from '../agents/user-hooks.js';
import { rootDir, userHome } from '../home.js';

/** Your own install: the CLI, its node and the engine, in a folder you own (`blockodile apply`, no sudo). */
export const userDir = (home = userHome()) =>
  process.platform === 'darwin'
    ? join(home, 'Library/Application Support/Blockodile')
    : join(home, '.local/share/blockodile');

/** The Lock's root-owned folder (`sudo blockodile apply --lock`), as the real system names it: join `rootDir()`. */
export const lockDir = () =>
  process.platform === 'darwin' ? '/Library/Application Support/Blockodile' : '/opt/blockodile';

/** Where your install puts `blockodile` on your PATH. */
const pathLink = () => join(userHome(), '.local/bin/blockodile');

/** Chrome's folder for your user: the host is yours, like the CLI it starts (macOS only). */
export const nativeHostManifestPath = () =>
  join(
    userHome(),
    'Library/Application Support/Google/Chrome/NativeMessagingHosts',
    `${NATIVE_HOST}.json`,
  );

type Io = { write: (s: string) => void };
/** What a parent check reads: `statSync`, or a test's stand-in. */
type Stat = (p: string) => Pick<Stats, 'uid' | 'mode'>;
/** A parent someone else could swap, as a message; null when none. */
type ParentCheck = (path: string) => string | null;
type Ctx = { prev: Map<string, Entry>; io: Io; parents: ParentCheck };
/** `merged`: an agent's own settings file the hook was merged into; `--off` takes only ours out. */
type Entry = {
  path: string;
  sha256?: string;
  symlink?: string;
  backup?: string;
  merged?: AgentName;
};
/** What apply wrote. */
type Applied = { files: Entry[] };

const sha = (b: string | Buffer) => createHash('sha256').update(b).digest('hex');

export const appliedPath = () => join(userDir(), 'applied.json');
export const lockAppliedPath = () => join(rootDir(), lockDir(), 'applied.json');

/** Where Autopilot's engine is installed: beside the CLI's bundle, as its `../blockodile.mjs` tells it. */
export const engineDir = () => join(userDir(), 'lib', 'agent');

/**
 * The engine's files beside `bundle`: in an install (`lib/agent`), or in the repo the bundle was
 * built in (`apps/cli/dist` → the root). What the guards hash, and the example config. Plain files
 * only, never through a symlink: anything running as you can plant a link in the repo, and the
 * guards would hash what it points at. shortcut: a link swapped in between this walk and the read isn't caught; read through an
 * fd opened with O_NOFOLLOW if someone installs from a repo others can write to.
 */
export function engineFiles(bundle: string): { rel: string; abs: string }[] {
  const from = [join(dirname(bundle), 'agent'), resolve(dirname(bundle), '../../..')].find((d) =>
    existsSync(join(d, 'autopilot.sh')),
  );
  if (!from || !lstatOrNull(join(from, 'autopilot.sh'))?.isFile()) return [];
  const plain = (rel: string) => lstatOrNull(join(from, rel))?.isFile() === true;
  // Dirents are lstat'ed: a symlinked folder or file is neither a directory nor a file here.
  const walk = (d: string): string[] =>
    lstatOrNull(join(from, d))?.isDirectory()
      ? readdirSync(join(from, d), { withFileTypes: true }).flatMap((e) =>
          e.isDirectory() ? walk(join(d, e.name)) : e.isFile() ? [join(d, e.name)] : [],
        )
      : [];
  return [
    'autopilot.sh',
    ...(plain('config.example.env') ? ['config.example.env'] : []),
    ...walk('hooks'),
    ...walk('prompts'),
    ...walk('providers').filter((f) => f.endsWith('.sh') || f.endsWith('.md')),
  ]
    .sort()
    .map((rel) => ({ rel, abs: join(from, rel) }));
}

function readApplied(path: string): Applied | null {
  try {
    return JSON.parse(readFileSync(path, 'utf8')) as Applied;
  } catch {
    return null;
  }
}

/**
 * Is Claude Code's managed hook on this machine as the Lock wrote it (the file unchanged since), and
 * do its managed settings, whoever wrote them, switch off the hooks a run carries in `--settings`?
 * Autopilot starts no run while they do.
 */
export function claudeHookState(): { applied: boolean; hooksLocked: boolean } {
  const root = rootDir();
  const path = claudeSettingsPath(root);
  const entry = readApplied(lockAppliedPath())?.files?.find((e) => e.path === path);
  const file = lstatOrNull(path)?.isFile() ? readFileSync(path) : null;
  let managed: { allowManagedHooksOnly?: unknown; disableAllHooks?: unknown } = {};
  try {
    managed = file ? JSON.parse(file.toString()) : {};
  } catch {
    // Claude Code can't read it either: it locks nothing.
  }
  const hooksLocked = managed.allowManagedHooksOnly === true || managed.disableAllHooks === true;
  // Applied means the default's settings as apply writes them, not settings changed since.
  const theDefault = claudeCode.managedFiles(
    DEFAULT_POLICY,
    `${lockDir()}/bin/blockodile`,
    root,
  )[0]!;
  if (
    entry?.sha256 === undefined ||
    file === null ||
    sha(file) !== entry.sha256 ||
    file.toString() !== theDefault.content
  )
    return { applied: false, hooksLocked };
  return { applied: true, hooksLocked };
}

/**
 * The Lock (`sudo blockodile apply --lock`, or an install from before it): its managed hook in place
 * as the default's, and `current` when its CLI is the build you installed.
 */
export function lockState(): { locked: boolean; current: boolean; hooksLocked: boolean } {
  const { applied, hooksLocked } = claudeHookState();
  const bundle = (d: string) => {
    try {
      return sha(readFileSync(join(d, 'lib', 'blockodile.mjs')));
    } catch {
      return null;
    }
  };
  const lock = bundle(join(rootDir(), lockDir()));
  return {
    locked: applied,
    current: applied && lock !== null && lock === bundle(userDir()),
    hooksLocked,
  };
}

/** Your own Claude Code settings: the hook `blockodile apply` merged in, missing (or unreadable), or all hooks turned off. */
export function userHookState(): 'on' | 'missing' | 'off' {
  try {
    const s: unknown = JSON.parse(readFileSync(claudeCode.userHook('', userHome()).path, 'utf8'));
    return isObject(s) ? claudeUserState(s, join(userDir(), 'bin', 'blockodile')) : 'missing';
  } catch {
    return 'missing';
  }
}

/**
 * The first existing parent of `path` that someone else could swap under us (owned by none of
 * `owners`, or writable by group/world), as a message; null when every parent is safe. Missing
 * parents are ours to create. The Lock's owners are root only; your install's, root and you.
 */
export function checkParents(path: string, stat: Stat = statSync, owners = [0]): string | null {
  for (let d = dirname(path); ; d = dirname(d)) {
    let st;
    try {
      st = stat(d);
    } catch {
      if (dirname(d) === d) return null;
      continue;
    }
    if (!owners.includes(st.uid) || (st.mode & 0o022) !== 0)
      return `${d} is not owned by ${owners.length > 1 ? 'you or root' : 'root'} or is writable by others`;
    if (dirname(d) === d) return null;
  }
}

const asRoot = () => process.getuid?.() === 0;
const claim = (p: string, mode: number) => {
  chmodSync(p, mode); // the umask may have masked the creation mode
  if (asRoot()) chownSync(p, 0, 0);
};

/** Create `dir` and any missing parents as 0755 (root-owned under sudo). */
function mkdirs(dir: string) {
  if (existsSync(dir)) return;
  mkdirs(dirname(dir));
  mkdirSync(dir);
  claim(dir, 0o755);
}

const lstatOrNull = (p: string) => {
  try {
    return lstatSync(p);
  } catch {
    return null;
  }
};

/** `<file>.bak`, or a timestamped name when that exists: a backup is never overwritten. */
const backupName = (file: string) =>
  existsSync(`${file}.bak`) ? `${file}.bak.${DateTime.now().toMillis()}` : `${file}.bak`;

/**
 * Write `content` to `file` safely: every existing parent owned by you or root (root only, for the
 * Lock) and not writable by others,
 * no symlink at the target, a temp file in the same dir with the mode and owner set explicitly
 * (and passed to `check` first, which throws to keep the old file), a file that is not ours moved
 * to a backup, then the temp file renamed over it.
 */
function safeWrite(
  file: string,
  content: string | Buffer,
  mode: number,
  { prev, io, parents }: Ctx,
  check?: (tmp: string) => void,
): { entry: Entry } {
  const problem = parents(file);
  if (problem) throw new Error(`refusing to write ${file}: ${problem}`);
  const want = sha(content);
  const st = lstatOrNull(file);
  if (st?.isSymbolicLink()) throw new Error(`refusing to write ${file}: it is a symlink`);
  const entry: Entry = { path: file, sha256: want, backup: prev.get(file)?.backup };
  const have = st && sha(readFileSync(file));
  if (st && have === want) {
    // Only when it changes something: a chmod moves the ctime, by which the engine guards node.
    if ((st.mode & 0o7777) !== mode || (asRoot() && (st.uid !== 0 || st.gid !== 0)))
      claim(file, mode);
    io.write(`unchanged ${file}\n`);
    return { entry };
  }
  mkdirs(dirname(file));
  const tmp = `${file}.${process.pid}.tmp`;
  writeFileSync(tmp, content, { mode });
  try {
    claim(tmp, mode);
    check?.(tmp);
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
  if (have && prev.get(file)?.sha256 !== have) {
    const bak = backupName(file);
    renameSync(file, bak);
    entry.backup = bak;
    io.write(`backed up → ${bak}\n`);
  }
  renameSync(tmp, file);
  io.write(`wrote ${file}\n`);
  return { entry };
}

/**
 * Changes an agent's own settings file in place: only what `change` does to it, nothing else of
 * yours, never a backup (the file stays yours). A missing file starts empty; one that isn't a JSON
 * object, or whose hooks aren't in a shape we know, is left as it is. A symlink (a dotfiles
 * manager's) is written through, so the link stays. The entry `--off` reverses it by, or null.
 */
function mergeInto(
  file: string,
  change: (s: Json) => Json,
  merged: AgentName,
  io: Io,
  parents: ParentCheck,
  note?: (before: Json) => string | undefined,
): Entry | null {
  let real: string;
  let before: Json = {};
  try {
    real = lstatOrNull(file)?.isSymbolicLink() ? realpathSync(file) : file;
    if (existsSync(real)) {
      const text = readFileSync(real, 'utf8');
      const read: unknown = text.trim() ? JSON.parse(text) : {};
      if (!isObject(read)) throw new Unreadable();
      before = read;
    }
  } catch (e) {
    const why =
      e instanceof SyntaxError || e instanceof Unreadable
        ? "it isn't JSON Blockodile can read"
        : (e as Error).message;
    io.write(`not changed ${file}: ${why}\n`);
    return null;
  }
  const problem = parents(real);
  if (problem) {
    io.write(`not changed ${file}: ${problem}\n`);
    return null;
  }
  let after: Json;
  try {
    after = change(before);
  } catch (e) {
    if (!(e instanceof Unreadable)) throw e;
    io.write(`not changed ${file}: its hooks aren't in a shape Blockodile can read\n`);
    return null;
  }
  const entry = { path: file, merged };
  if (existsSync(real) && isDeepStrictEqual(after, before)) {
    io.write(`unchanged ${file}\n`);
    return entry;
  }
  mkdirs(dirname(real));
  const tmp = `${real}.${process.pid}.tmp`;
  writeFileSync(tmp, JSON.stringify(after, null, 2) + '\n', {
    mode: lstatOrNull(real)?.mode ?? 0o644,
  });
  renameSync(tmp, real);
  io.write(`wrote ${file}\n`);
  const said = note?.(before);
  if (said) io.write(`${said}\n`);
  return entry;
}

/**
 * The wrapper every hook calls. A missing runtime exits 2: agents read the shell's 127 as an allow.
 * `fix`: the command that puts it back (`blockodile apply`, or the Lock's).
 */
export const wrapperScript = (d: string, fix: string) =>
  [
    '#!/bin/sh',
    `N="${d}/node"`,
    `L="${d}/lib/blockodile.mjs"`,
    `[ -x "$N" ] || { echo 'blockodile: runtime missing. Run "${fix}".' >&2; exit 2; }`,
    // The hook path never exits 1 (agents read it as an allow): only 0 and 2 come out. The rest of the CLI is the user's and keeps its statuses.
    `if [ "$1" = hook ]; then`,
    `  [ -f "$L" ] || { echo 'blockodile: bundle missing. Run "${fix}".' >&2; exit 2; }`,
    // An agent can set env through project settings (NODE_OPTIONS, DYLD_*, BLOCKODILE_HOME): the
    // hook gets only what it reads. No HOME: node then takes the passwd entry's; the shell's is
    // passed on for `~` in commands. A variable an adapter starts to read must be added here.
    `  /usr/bin/env -i PATH=/usr/bin:/bin BLOCKODILE_SHELL_HOME="\${HOME-}" TMPDIR="\${TMPDIR-}" LANG="\${LANG-}" BLOCKODILE_RUN="\${BLOCKODILE_RUN-}" CLAUDE_CODE_SESSION_ATTENDED="\${CLAUDE_CODE_SESSION_ATTENDED-}" "$N" "$L" "$@"; s=$?`,
    `  if [ $s -eq 0 ] || [ $s -eq 2 ]; then exit $s; fi`,
    `  echo 'blockodile: runtime failed.' >&2; exit 2`,
    `fi`,
    `exec "$N" "$L" "$@"`,
    '',
  ].join('\n');

export type Mode = 'install' | 'off' | 'lock' | 'unlock';

/**
 * `blockodile apply`: install the CLI, its runtime and the engine into your own folder, and
 * register Chrome's host. `--off` takes it out. `sudo blockodile apply --lock` writes each detected
 * agent's managed hook with a root-owned CLI; `--unlock` takes that out. `stat`: the parent checks'
 * stand-in (they are off under a test root).
 */
export async function apply(
  opts: { mode: Mode; stat?: Stat; tty?: boolean },
  io: Io = { write: (s) => void process.stdout.write(s) },
): Promise<number> {
  const root = rootDir();
  const locking = opts.mode === 'lock' || opts.mode === 'unlock';
  if (locking && !process.env.BLOCKODILE_ROOT && !asRoot()) {
    process.stderr.write('the Lock needs sudo: sudo blockodile apply --lock\n');
    return 1;
  }
  // Under sudo your install, its link and your settings would end up root's.
  if (!locking && asRoot()) {
    process.stderr.write(
      'run it as yourself: blockodile apply (the Lock is sudo blockodile apply --lock)\n',
    );
    return 1;
  }
  const owners = locking ? [0] : [0, process.getuid?.() ?? 0];
  const { stat } = opts;
  const parents: ParentCheck = stat
    ? (p) => checkParents(p, stat, owners)
    : (p) => (process.env.BLOCKODILE_ROOT ? null : checkParents(p, statSync, owners));
  try {
    if (opts.mode === 'install') {
      const before = guardSums();
      const rc = install(io, parents);
      // In a terminal, a guard file this install changed is approved now, in the engine's own dialog.
      if (rc === 0 && (opts.tty ?? process.stdin.isTTY === true) && guardSums() !== before)
        spawnSync(join(engineDir(), 'autopilot.sh'), ['trust-guards', '--ask'], {
          stdio: 'inherit',
        });
      return rc;
    }
    if (opts.mode === 'lock') return lock(root, io, parents);
    if (opts.mode === 'off') return off(userDir(), appliedPath(), io, parents);
    return off(join(root, lockDir()), lockAppliedPath(), io, parents);
  } catch (e) {
    process.stderr.write(`blockodile apply: ${e instanceof Error ? e.message : String(e)}\n`);
    return 1;
  }
}

/** Takes out what `record` lists, then `folder`'s folders that are left empty, deepest first. */
function off(folder: string, record: string, io: Io, parents: ParentCheck): number {
  const applied = readApplied(record);
  if (!applied) {
    io.write('nothing applied\n');
    return 0;
  }
  for (const e of applied.files) {
    // An agent's own settings: only our hooks come out, the file stays.
    if (e.merged) {
      mergeInto(e.path, adapters[e.merged].userHook('', userHome()).remove, e.merged, io, parents);
      continue;
    }
    const st = lstatOrNull(e.path);
    if (!st) continue;
    if (e.symlink !== undefined) {
      if (st.isSymbolicLink() && readlinkSync(e.path) === e.symlink) {
        rmSync(e.path);
        io.write(`removed ${e.path}\n`);
      } else io.write(`kept ${e.path}: changed since apply\n`);
      continue;
    }
    if (st.isSymbolicLink() || !st.isFile() || sha(readFileSync(e.path)) !== e.sha256) {
      io.write(`kept ${e.path}: changed since apply\n`);
      continue;
    }
    rmSync(e.path);
    if (e.backup && existsSync(e.backup)) {
      renameSync(e.backup, e.path);
      io.write(`restored ${e.path}\n`);
    } else io.write(`removed ${e.path}\n`);
  }
  rmSync(record);
  io.write(`removed ${record}\n`);
  const dirsOf = (d: string): string[] =>
    lstatOrNull(d)?.isDirectory()
      ? [
          ...readdirSync(d, { withFileTypes: true })
            .filter((e) => e.isDirectory())
            .flatMap((e) => dirsOf(join(d, e.name))),
          d,
        ]
      : [];
  for (const d of dirsOf(folder)) {
    try {
      rmdirSync(d); // only when empty
    } catch {
      // not empty: something of someone else's is in it
    }
  }
  return 0;
}

type Put = (
  file: string,
  content: string | Buffer,
  mode: number,
  check?: (tmp: string) => void,
) => void;

/**
 * Runs `write` with a `put` that writes safely and records each file, then always records what was
 * written in `record`: a file left out would be taken for someone else's next time.
 */
function recording(
  record: string,
  io: Io,
  parents: ParentCheck,
  write: (put: Put, done: Entry[], ctx: Ctx) => void,
): number {
  const previous = readApplied(record);
  const prev = new Map((previous?.files ?? []).map((e) => [e.path, e]));
  const done: Entry[] = [];
  const ctx: Ctx = { prev, io, parents };
  try {
    write(
      (file, content, mode, check) => done.push(safeWrite(file, content, mode, ctx, check).entry),
      done,
      ctx,
    );
  } finally {
    const written = new Set(done.map((e) => e.path));
    const files = [...done, ...(previous?.files ?? []).filter((e) => !written.has(e.path))];
    const self = { path: record, sha256: previous ? sha(readFileSync(record)) : undefined };
    safeWrite(record, JSON.stringify({ files }, null, 2) + '\n', 0o644, {
      prev: new Map([[record, self]]),
      io: { write: () => {} },
      parents,
    });
    io.write(`wrote ${record}\n`);
  }
  return 0;
}

/**
 * The CLI into `at`: its bundle, a copy of this node and the wrapper, which names `real` (`at` as
 * the system sees it). Returns the wrapper's path as written.
 */
function runtime(at: string, real: string, fix: string, put: Put): string {
  // Copied, not referenced: a node under nvm or Homebrew can be upgraded away (or is user-writable,
  // under the Lock). A node that links a shared lib (Homebrew) crashes when copied, and an agent
  // reads a crash as an allow: the copy is run first, and only one that runs replaces the working runtime.
  put(join(at, 'node'), readFileSync(realpathSync(process.execPath)), 0o755, (tmp) => {
    try {
      execFileSync(tmp, ['-e', 'process.exit(0)'], { timeout: 10_000, stdio: 'ignore' });
    } catch (e) {
      throw new Error(
        `this node can't run from ${real} (${(e as Error).message}); install the official Node binary`,
        { cause: e },
      );
    }
  });
  // After the node: a refused one leaves the install as it was, so the window still calls it older.
  put(join(at, 'lib', 'blockodile.mjs'), readFileSync(realpathSync(process.argv[1]!)), 0o644);
  const wrapper = join(at, 'bin', 'blockodile');
  put(wrapper, wrapperScript(real, fix), 0o755);
  return wrapper;
}

/** What this install writes that the engine guards: the CLI's bundle and the engine's files. */
const guardSums = () =>
  [join(userDir(), 'lib', 'blockodile.mjs'), ...readdirTree(engineDir())]
    .map((f) => (lstatOrNull(f)?.isFile() ? sha(readFileSync(f)) : ''))
    .join();
const readdirTree = (d: string): string[] =>
  lstatOrNull(d)?.isDirectory()
    ? readdirSync(d, { withFileTypes: true }).flatMap((e) =>
        e.isDirectory() ? readdirTree(join(d, e.name)) : [join(d, e.name)],
      )
    : [];

/** `blockodile apply`: the CLI, the engine and Chrome's host, in your folder. */
function install(io: Io, parents: ParentCheck): number {
  const d = userDir();
  return recording(appliedPath(), io, parents, (put, done) => {
    const wrapper = runtime(d, d, 'blockodile apply', put);
    linkOnPath(wrapper, done, io, parents);

    const engine = engineFiles(realpathSync(process.argv[1]!));
    if (!engine.length) io.write("no Autopilot engine beside the CLI: the agent isn't installed\n");
    for (const f of engine)
      put(join(engineDir(), f.rel), readFileSync(f.abs), f.rel.endsWith('.sh') ? 0o755 : 0o644);

    // Each agent here gets the hook in its own settings, the rest of them left as you wrote it.
    let found = false;
    for (const [name, a] of Object.entries(adapters) as [
      AgentName,
      (typeof adapters)[AgentName],
    ][]) {
      if (!a.detect(rootDir())) continue;
      found = true;
      const hook = a.userHook(wrapper, userHome());
      const entry = mergeInto(hook.path, hook.add, name, io, parents, hook.note);
      if (entry) done.push(entry);
    }
    if (!found) io.write('no agents found\n');

    // Last, and skipped rather than refused: a Chrome folder others could swap costs the browser
    // extension, never the rest.
    if (process.platform === 'darwin') {
      const manifest = nativeHostManifestPath();
      const problem =
        parents(manifest) ?? (lstatOrNull(manifest)?.isSymbolicLink() ? 'it is a symlink' : null);
      if (problem) io.write(`not registered ${manifest}: ${problem}\n`);
      else
        put(
          manifest,
          JSON.stringify(
            {
              name: NATIVE_HOST,
              description: 'Blockodile',
              path: wrapper,
              type: 'stdio',
              allowed_origins: [EXTENSION_ORIGIN],
            },
            null,
            2,
          ) + '\n',
          0o644,
        );
    }
  });
}

/** `sudo blockodile apply --lock`: a root-owned CLI and each detected agent's managed hook, nothing else. */
function lock(root: string, io: Io, parents: ParentCheck): number {
  const d = lockDir();
  return recording(lockAppliedPath(), io, parents, (put) => {
    runtime(join(root, d), d, 'sudo blockodile apply --lock', put);
    const found = Object.values(adapters).filter((a) => a.detect(root));
    if (!found.length) io.write('no agents found\n');
    for (const a of found)
      for (const f of a.managedFiles(DEFAULT_POLICY, `${d}/bin/blockodile`, root))
        put(f.path, f.content, 0o644);
  });
}

/** A PATH entry for the wrapper, only where nobody else could replace it; never over another install. */
function linkOnPath(wrapper: string, done: Entry[], io: Io, parents: ParentCheck) {
  const link = pathLink();
  const hint = `add ${dirname(wrapper)} to your PATH to run blockodile`;
  const problem = parents(link);
  const st = lstatOrNull(link);
  if (problem) return io.write(`not linked ${link}: ${problem}; ${hint}\n`);
  if (st && !(st.isSymbolicLink() && readlinkSync(link) === wrapper))
    return io.write(`kept ${link}: it is another install; ${hint}\n`);
  if (!st) {
    mkdirs(dirname(link));
    symlinkSync(wrapper, link);
    io.write(`wrote ${link}\n`);
  } else io.write(`unchanged ${link}\n`);
  done.push({ path: link, symlink: wrapper });
  const bin = dirname(link);
  if (!(process.env.PATH ?? '').split(':').some((d) => d.replace(/\/+$/, '') === bin))
    io.write(`not on your PATH: ${bin} (add it in your shell's profile to type blockodile)\n`);
}

const MODES: Record<string, Mode> = { '--off': 'off', '--lock': 'lock', '--unlock': 'unlock' };

export function applyCommand(argv: string[]): Promise<number> {
  // `--policy` is gone: taken silently, the default would be applied where a file was named.
  const unknown = argv.find((a, i) => !MODES[a] || i > 0);
  if (unknown !== undefined) {
    process.stderr.write(
      `blockodile apply: unknown option "${unknown}": it applies the default policy, and the hook adds this Mac's rules\n`,
    );
    return Promise.resolve(1);
  }
  return apply({ mode: argv[0] ? MODES[argv[0]]! : 'install' });
}

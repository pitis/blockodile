import { DEFAULT_POLICY, EXTENSION_ORIGIN, NATIVE_HOST } from '@blockodile/core';
import { DateTime } from 'luxon';
import { execFileSync } from 'node:child_process';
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
import { claudeCode, claudeSettingsPath } from '../agents/claude-code.js';
import { adapters } from '../agents/index.js';
import { rootDir } from '../home.js';

/** The root-owned folder everything lives in. */
export const installDir = () =>
  process.platform === 'darwin' ? '/Library/Application Support/Blockodile' : '/opt/blockodile';
const PATH_LINK = '/usr/local/bin/blockodile';

/** Chrome's system-wide folder, so the manifest stays root-owned like the rest (macOS only). */
export const nativeHostManifestPath = () =>
  join(rootDir(), '/Library/Google/Chrome/NativeMessagingHosts', `${NATIVE_HOST}.json`);

type Io = { write: (s: string) => void };
/** What a parent check reads: `statSync`, or a test's stand-in. */
type Stat = (p: string) => Pick<Stats, 'uid' | 'mode'>;
/** A parent someone other than root could swap, as a message; null when none. */
type ParentCheck = (path: string) => string | null;
type Ctx = { prev: Map<string, Entry>; io: Io; parents: ParentCheck };
type Entry = { path: string; sha256?: string; symlink?: string; backup?: string };
/** What apply wrote. */
type Applied = { files: Entry[] };

const sha = (b: string | Buffer) => createHash('sha256').update(b).digest('hex');

export const appliedPath = () => join(rootDir(), installDir(), 'applied.json');

/** Where Autopilot's engine is installed: beside the CLI's bundle, as its `../blockodile.mjs` tells it. */
export const engineDir = () => join(rootDir(), installDir(), 'lib', 'agent');

/**
 * The engine's files beside `bundle`: in an install (`lib/agent`), or in the repo the bundle was
 * built in (`apps/cli/dist` → the root). What the guards hash, and the example config. Plain files
 * only, never through a symlink: root copies them, and anything running as you can plant a link in
 * the repo. shortcut: a link swapped in between this walk and the read isn't caught; read through an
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

function readApplied(): Applied | null {
  try {
    return JSON.parse(readFileSync(appliedPath(), 'utf8')) as Applied;
  } catch {
    return null;
  }
}

/**
 * Is Claude Code's managed hook on this machine as `apply` wrote it (the file unchanged since), and
 * does that file lock hooks? Read from the file itself. Autopilot starts a run only when it is applied and not locked.
 */
export function claudeHookState(): { applied: boolean; hooksLocked: boolean } {
  const root = rootDir();
  const path = claudeSettingsPath(root);
  const entry = readApplied()?.files?.find((e) => e.path === path);
  const file = lstatOrNull(path)?.isFile() ? readFileSync(path) : null;
  // Applied means the default's settings as apply writes them, not settings changed since.
  const theDefault = claudeCode.managedFiles(
    DEFAULT_POLICY,
    `${installDir()}/bin/blockodile`,
    root,
  )[0]!;
  if (
    entry?.sha256 === undefined ||
    file === null ||
    sha(file) !== entry.sha256 ||
    file.toString() !== theDefault.content
  )
    return { applied: false, hooksLocked: false };
  const settings = JSON.parse(file.toString()) as { allowManagedHooksOnly?: unknown };
  return { applied: true, hooksLocked: settings.allowManagedHooksOnly === true };
}

/**
 * The first existing parent of `path` that someone other than root could swap under us (not owned
 * by uid 0, or writable by group/world), as a message; null when every parent is safe. Missing
 * parents are ours to create.
 */
export function checkParents(path: string, stat: Stat = statSync): string | null {
  for (let d = dirname(path); ; d = dirname(d)) {
    let st;
    try {
      st = stat(d);
    } catch {
      if (dirname(d) === d) return null;
      continue;
    }
    if (st.uid !== 0 || (st.mode & 0o022) !== 0)
      return `${d} is not owned by root or is writable by others`;
    if (dirname(d) === d) return null;
  }
}

const asRoot = () => process.getuid?.() === 0;
const claim = (p: string, mode: number) => {
  chmodSync(p, mode); // the umask may have masked the creation mode
  if (asRoot()) chownSync(p, 0, 0);
};

/** Create `dir` and any missing parents as 0755, root-owned. */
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
 * Write `content` to `file` safely: every existing parent root-owned and not writable by others,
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
  if (have === want) {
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

/** The wrapper every hook calls. A missing runtime exits 2: agents read the shell's 127 as an allow. */
export const wrapperScript = (d: string) =>
  [
    '#!/bin/sh',
    `N="${d}/node"`,
    `L="${d}/lib/blockodile.mjs"`,
    `[ -x "$N" ] || { echo 'blockodile: runtime missing. Run "sudo blockodile apply".' >&2; exit 2; }`,
    // The hook path never exits 1 (agents read it as an allow): only 0 and 2 come out. The rest of the CLI is the user's and keeps its statuses.
    `if [ "$1" = hook ]; then`,
    `  [ -f "$L" ] || { echo 'blockodile: bundle missing. Run "sudo blockodile apply".' >&2; exit 2; }`,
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

/**
 * `sudo blockodile apply`: install the CLI and write each detected agent's managed settings.
 * `--off` takes it out. `stat`: the parent checks' stand-in (they are off under a test root).
 */
export async function apply(
  opts: { off: boolean; stat?: Stat },
  io: Io = { write: (s) => void process.stdout.write(s) },
): Promise<number> {
  const root = rootDir();
  if (!process.env.BLOCKODILE_ROOT && !asRoot()) {
    process.stderr.write('run it with sudo: sudo blockodile apply\n');
    return 1;
  }
  const { stat } = opts;
  const parents: ParentCheck = stat
    ? (p) => checkParents(p, stat)
    : (p) => (process.env.BLOCKODILE_ROOT ? null : checkParents(p));
  try {
    return opts.off ? off(root, io) : on(root, io, parents);
  } catch (e) {
    process.stderr.write(`blockodile apply: ${e instanceof Error ? e.message : String(e)}\n`);
    return 1;
  }
}

function off(root: string, io: Io): number {
  const applied = readApplied();
  if (!applied) {
    io.write('nothing applied\n');
    return 0;
  }
  for (const e of applied.files) {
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
  rmSync(appliedPath());
  io.write(`removed ${appliedPath()}\n`);
  // The engine's folders, deepest first, once their files are gone (only when empty).
  const dirsOf = (d: string): string[] =>
    lstatOrNull(d)?.isDirectory()
      ? [
          ...readdirSync(d, { withFileTypes: true })
            .filter((e) => e.isDirectory())
            .flatMap((e) => dirsOf(join(d, e.name))),
          d,
        ]
      : [];
  for (const d of dirsOf(engineDir())) {
    try {
      rmdirSync(d);
    } catch {
      // not empty: something of someone else's is in it
    }
  }
  for (const d of ['bin', 'lib', '']) {
    try {
      rmdirSync(join(root, installDir(), d)); // only when empty
    } catch {
      // not empty: something of someone else's is in it
    }
  }
  return 0;
}

function on(root: string, io: Io, parents: ParentCheck): number {
  const previous = readApplied();
  const d = installDir();
  const at = (...p: string[]) => join(root, d, ...p);
  const prev = new Map((previous?.files ?? []).map((e) => [e.path, e]));
  const done: Entry[] = [];
  const ctx: Ctx = { prev, io, parents };
  try {
    const put = (
      file: string,
      content: string | Buffer,
      mode: number,
      check?: (tmp: string) => void,
    ) => {
      const { entry } = safeWrite(file, content, mode, ctx, check);
      done.push(entry);
    };
    put(at('lib', 'blockodile.mjs'), readFileSync(realpathSync(process.argv[1]!)), 0o644);
    // Copied, not referenced: a node under nvm or Homebrew can be user-writable or upgraded away.
    // A node that links a shared lib (Homebrew) crashes when copied, and an agent reads a crash as
    // an allow: the copy is run first, and only one that runs replaces the working runtime.
    put(at('node'), readFileSync(realpathSync(process.execPath)), 0o755, (tmp) => {
      try {
        execFileSync(tmp, ['-e', 'process.exit(0)'], { timeout: 10_000, stdio: 'ignore' });
      } catch (e) {
        throw new Error(
          `this node can't run from ${d} (${(e as Error).message}); install the official Node binary`,
          { cause: e },
        );
      }
    });
    const wrapper = at('bin', 'blockodile');
    put(wrapper, wrapperScript(d), 0o755);
    linkOnPath(root, wrapper, done, io, parents);

    const engine = engineFiles(realpathSync(process.argv[1]!));
    if (!engine.length) io.write("no Autopilot engine beside the CLI: the agent isn't installed\n");
    for (const f of engine)
      put(join(engineDir(), f.rel), readFileSync(f.abs), f.rel.endsWith('.sh') ? 0o755 : 0o644);

    const found = Object.values(adapters).filter((a) => a.detect(root));
    if (!found.length) io.write('no agents found\n');
    for (const a of found)
      for (const f of a.managedFiles(DEFAULT_POLICY, `${d}/bin/blockodile`, root))
        put(f.path, f.content, 0o644);

    // Last, and skipped rather than refused: a Chrome folder others could swap costs the browser
    // extension, never the hooks.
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
              path: `${d}/bin/blockodile`,
              type: 'stdio',
              allowed_origins: [EXTENSION_ORIGIN],
            },
            null,
            2,
          ) + '\n',
          0o644,
        );
    }
  } finally {
    // Always record what was written: a file left out would be taken for someone else's next time.
    const written = new Set(done.map((e) => e.path));
    const record: Applied = {
      files: [...done, ...(previous?.files ?? []).filter((e) => !written.has(e.path))],
    };
    const self = {
      path: appliedPath(),
      sha256: previous ? sha(readFileSync(appliedPath())) : undefined,
    };
    safeWrite(appliedPath(), JSON.stringify(record, null, 2) + '\n', 0o644, {
      prev: new Map([[appliedPath(), self]]),
      io: { write: () => {} },
      parents,
    });
    io.write(`wrote ${appliedPath()}\n`);
  }
  return 0;
}

/** A PATH entry for the wrapper, only where nobody but root could replace it; never over another install. */
function linkOnPath(root: string, wrapper: string, done: Entry[], io: Io, parents: ParentCheck) {
  const link = join(root, PATH_LINK);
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
}

export function applyCommand(argv: string[]): Promise<number> {
  // `--policy` is gone: taken silently, the default would be applied where a file was named.
  const unknown = argv.find((a) => a !== '--off');
  if (unknown !== undefined) {
    process.stderr.write(
      `blockodile apply: unknown option "${unknown}": it applies the default policy, and the hook adds this Mac's rules\n`,
    );
    return Promise.resolve(1);
  }
  return apply({ off: argv.includes('--off') });
}

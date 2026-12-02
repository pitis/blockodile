import { chmodSync, mkdirSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';
import { join } from 'node:path';

/** The user's home from the passwd entry: `$HOME` is env an agent can set through project settings. */
export const passwdHome = () => userInfo().homedir;

/** Where the CLI keeps its state. `BLOCKODILE_HOME` exists for tests (the installed wrapper unsets it for the hook). */
export function paths() {
  const dir = process.env.BLOCKODILE_HOME ?? join(passwdHome(), '.blockodile');
  return { dir, rules: join(dir, 'rules.json'), decisions: join(dir, 'decisions.jsonl') };
}

export function ensureDir(): string {
  const { dir } = paths();
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  chmodSync(dir, 0o700);
  return dir;
}

/** The filesystem root `apply` writes under. `BLOCKODILE_ROOT` exists for tests. */
export const rootDir = () => process.env.BLOCKODILE_ROOT ?? '/';

/** The invoking user's home: under sudo, the user who ran it (root's own home holds nothing of theirs). */
export function userHome(): string {
  const u = process.env.SUDO_USER;
  if (u && /^[\w.-]+$/.test(u)) return process.platform === 'darwin' ? `/Users/${u}` : `/home/${u}`;
  return homedir();
}

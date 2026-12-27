import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach } from 'vitest';
import { DEFAULT_POLICY, type Policy } from './rust.js';

/** A fresh BLOCKODILE_HOME per test. */
export function useFakeCli(): void {
  let home: string;
  beforeEach(() => {
    home = mkdtempSync(join(tmpdir(), 'blockodile-cli-'));
    process.env.BLOCKODILE_HOME = home;
  });
  afterEach(() => {
    rmSync(home, { recursive: true, force: true });
    delete process.env.BLOCKODILE_HOME;
  });
}

/** The default policy, without its secret scan. */
export const POLICY: Policy = { ...DEFAULT_POLICY, secrets: { action: 'off' } };

// Where the CLI keeps its files, written out here a second time: a path that moves by accident fails.
const mac = process.platform === 'darwin';
/** This test's `~/.blockodile`. */
export const paths = () => {
  const dir = process.env.BLOCKODILE_HOME!;
  return { dir, rules: join(dir, 'rules.json'), decisions: join(dir, 'decisions.jsonl') };
};
/** Your own install. */
export const userDir = () =>
  join(
    process.env.HOME!,
    mac ? 'Library/Application Support/Blockodile' : '.local/share/blockodile',
  );
export const engineDir = () => join(userDir(), 'lib/agent');
/** The Lock's folder, as the real system names it. */
export const lockDir = () => (mac ? '/Library/Application Support/Blockodile' : '/opt/blockodile');
/** Claude Code's managed settings, under a test's root. */
export const claudeManaged = (root: string) =>
  join(
    root,
    mac
      ? 'Library/Application Support/ClaudeCode/managed-settings.json'
      : 'etc/claude-code/managed-settings.json',
  );

export const git = (dir: string, args: string[]): string =>
  execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8' });

/**
 * The fastest of up to three runs, in ms. One slow run under load (a GC pause, a busy CPU while
 * turbo builds in parallel) is noise; a quadratic regression is slow every time.
 */
export function fastestMs(run: () => void): number {
  let best = Infinity;
  for (let i = 0; i < 3 && best >= 250; i++) {
    const started = performance.now();
    run();
    best = Math.min(best, performance.now() - started);
  }
  return best;
}

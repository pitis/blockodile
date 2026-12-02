import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach } from 'vitest';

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

export const POLICY = {
  version: 1,
  sites: { approved: [], blockOtherAi: false },
  agents: {
    models: [],
    mcp: { allow: [], block: [] },
    commands: { block: [], ask: [] },
    noBypass: false,
    lockHooks: false,
    protectedFiles: [],
    unattended: { ask: 'block' },
  },
  secrets: { action: 'off' },
};

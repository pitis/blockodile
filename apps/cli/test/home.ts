import { mkdtempSync, rmSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll } from 'vitest';

// corepack keeps pnpm under HOME: kept at the real cache, moving HOME doesn't fetch pnpm again for each test file.
process.env.COREPACK_HOME ??= join(homedir(), '.cache', 'node', 'corepack');
// Your install, your agents' settings and Chrome's host live under HOME: no test may reach the real one.
const home = mkdtempSync(join(tmpdir(), 'blockodile-home-'));
process.env.HOME = home;
afterAll(() => rmSync(home, { recursive: true, force: true }));

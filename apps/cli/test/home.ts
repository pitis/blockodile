import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// Your install, your agents' settings and Chrome's host live under HOME: no test may reach the real one.
process.env.HOME = mkdtempSync(join(tmpdir(), 'blockodile-home-'));

import { join, resolve } from 'node:path';
import { expect, it } from 'vitest';
import { run } from './rust.js';
import { paths, useFakeCli } from './setup.js';

useFakeCli();

// Readiness reads what Git tracks, and the ticket sandbox hides the repository. Its draft PR lists this line.
const sandboxed = !!process.env.CODEX_SANDBOX_NETWORK_DISABLED;
if (sandboxed) console.log('SKIPPED IN SANDBOX: the readiness score of this repository');

it.skipIf(sandboxed)(
  'scores this checkout at Level 3 or higher and saves the report for later reads',
  () => {
    const env = { AUTOPILOT_STATE: join(paths().dir, 'state') };
    const args = ['readiness', resolve(import.meta.dirname, '../../..'), '--json'];
    const { code, out } = run(args, { env });
    expect(code).toBe(0);
    const report = JSON.parse(out);
    expect(JSON.parse(run([...args, '--last'], { env }).out)).toEqual(report);
    expect(report.level, JSON.stringify(report.next)).toBeGreaterThanOrEqual(3);
  },
);

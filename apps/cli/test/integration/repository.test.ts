import { join, resolve } from 'node:path';
import { expect, it, vi } from 'vitest';
import { paths } from '../../src/home.js';
import { main } from '../../src/main.js';
import { useFakeCli } from '../setup.js';

useFakeCli();

// Readiness reads what Git tracks, and the ticket sandbox hides the repository. Its draft PR lists this line.
const sandboxed = !!process.env.CODEX_SANDBOX_NETWORK_DISABLED;
if (sandboxed) console.log('SKIPPED IN SANDBOX: the readiness score of this repository');

it.skipIf(sandboxed)('scores this checkout at Level 4 or higher and saves the report for later reads', async () => {
  vi.stubEnv('AUTOPILOT_STATE', join(paths().dir, 'state'));
  const stdout = vi.spyOn(process.stdout, 'write').mockImplementation(() => true);
  try {
    const args = ['readiness', resolve(import.meta.dirname, '../../../..'), '--json'];
    expect(await main(args)).toBe(0);
    const report = JSON.parse(stdout.mock.calls.join(''));
    stdout.mockClear();
    expect(await main([...args, '--last'])).toBe(0);
    expect(JSON.parse(stdout.mock.calls.join(''))).toEqual(report);
    expect(report.level, JSON.stringify(report.next)).toBeGreaterThanOrEqual(4);
  } finally {
    stdout.mockRestore();
    vi.unstubAllEnvs();
  }
});

import { join, resolve } from 'node:path';
import { expect, it, vi } from 'vitest';
import { paths } from '../../src/home.js';
import { main } from '../../src/main.js';
import { useFakeCli } from '../setup.js';

useFakeCli();

it('scores this checkout at Level 4 or higher and saves the report for the desktop', async () => {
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

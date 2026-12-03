import { EXTENSION_ORIGIN } from '@blockodile/core';
import { expect, it, vi } from 'vitest';
import { useFakeCli } from '../test/setup.js';
import { hookCommand } from './commands/hook.js';
import { main } from './main.js';
import { nativeHost } from './native-host.js';

vi.mock('./commands/hook.js', async (real) => ({
  ...(await real<typeof import('./commands/hook.js')>()),
  hookCommand: vi.fn(async () => 0),
}));

vi.mock('./native-host.js', () => ({ nativeHost: vi.fn(async () => 0) }));

useFakeCli();

it('an unknown command is refused with the help, and never runs as a hook', async () => {
  const err = vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  vi.spyOn(process.stdout, 'write').mockImplementation(() => true);
  try {
    expect(await main(['deploy', '--now'])).toBe(1);
    expect(err.mock.calls.join('')).toContain('blockodile: unknown command "deploy"');
    expect(hookCommand).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
  }
});

it("the extension's origin starts the host", async () => {
  expect(await main([EXTENSION_ORIGIN])).toBe(0);
  expect(nativeHost).toHaveBeenCalledWith(EXTENSION_ORIGIN);
});

it('another extension is refused', async () => {
  vi.mocked(nativeHost).mockClear();
  const err = vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  try {
    expect(await main(['chrome-extension://aaaa/'])).toBe(1);
    expect(err.mock.calls.join('')).toContain('unknown caller');
    expect(nativeHost).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
  }
});

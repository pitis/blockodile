import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeBrowser } from 'wxt/testing/fake-browser';
import { host } from './host';

const sends = (impl: () => Promise<unknown>) => {
  const send = vi.fn(impl);
  Object.assign(fakeBrowser.runtime, { sendNativeMessage: send });
  return send;
};

afterEach(() => vi.restoreAllMocks());

describe('host', () => {
  it('sends the request to the native host and returns its reply', async () => {
    const send = sends(async () => ({ ok: true, data: 1 }));
    expect(await host({ type: 'state' })).toEqual({ ok: true, data: 1 });
    expect(send).toHaveBeenCalledWith('app.blockodile.host', { type: 'state' });
  });

  it.each([
    'Specified native messaging host not found.',
    'Access to the specified native messaging host is forbidden.',
  ])('says not-installed when Chrome says: %s', async (message) => {
    sends(() => Promise.reject(new Error(message)));
    expect(await host({ type: 'state' })).toEqual({ ok: false, error: 'not-installed' });
  });

  it('passes any other failure on', async () => {
    sends(() => Promise.reject(new Error('Native host has exited.')));
    expect(await host({ type: 'state' })).toEqual({ ok: false, error: 'Native host has exited.' });
  });
});

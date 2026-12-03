import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeBrowser } from 'wxt/testing/fake-browser';
import background from '../entrypoints/background';

const send = vi.fn();
const action = {
  setBadgeText: vi.fn(),
  setBadgeBackgroundColor: vi.fn(),
  setBadgeTextColor: vi.fn(),
  setTitle: vi.fn(),
};

const state = {
  paused: false,
  nextTick: '10:40',
  items: [{ id: 'a', kind: 'ticket', status: 'failed' }],
  mine: [],
  mineAt: '',
  mineFailed: '',
  guardsWaiting: false,
};

const replies = (map: Record<string, unknown>) =>
  send.mockImplementation(async (_host, req) => map[req.type] ?? { ok: false, error: 'refused' });

const message = (m: unknown) => fakeBrowser.runtime.onMessage.trigger(m, {}, () => {});
const flush = () => new Promise((resolve) => setTimeout(resolve));

beforeEach(() => {
  fakeBrowser.reset();
  vi.clearAllMocks();
  Object.assign(fakeBrowser.runtime, { sendNativeMessage: send });
  Object.assign(fakeBrowser, { action });
  background.main();
});

describe('the background', () => {
  it('at install, polls the badge and keeps polling each minute', async () => {
    replies({ state: { ok: true, data: state } });
    await fakeBrowser.runtime.onInstalled.trigger({ reason: 'install' } as never);
    await flush();
    expect(action.setBadgeText).toHaveBeenCalledWith({ text: '1' });
    expect(action.setBadgeBackgroundColor).toHaveBeenCalledWith({ color: '#ffd60a' });
    expect(action.setBadgeTextColor).toHaveBeenCalledWith({ color: '#000000' });
    expect(action.setTitle).toHaveBeenCalledWith({
      title: 'Idle · next check 10:40 · 1 needs you',
    });
    expect((await fakeBrowser.alarms.get('poll'))?.periodInMinutes).toBe(1);
  });

  it('with no host it shows the failed badge', async () => {
    replies({ state: { ok: false, error: 'not-installed' } });
    await fakeBrowser.runtime.onStartup.trigger();
    await flush();
    expect(action.setBadgeText).toHaveBeenCalledWith({ text: '!' });
    expect(action.setTitle).toHaveBeenCalledWith({ title: 'Status unknown' });
  });

  it('refreshes on refresh-badge, and relays nothing', async () => {
    replies({ state: { ok: true, data: state } });
    await message({ type: 'refresh-badge' });
    await flush();
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0]?.[1]).toEqual({ type: 'state' });

    send.mockClear();
    for (const other of [{ type: 'act', action: 'stop' }, { type: 'log' }, 'refresh-badge', null])
      await message(other);
    expect(send).not.toHaveBeenCalled();
  });
});

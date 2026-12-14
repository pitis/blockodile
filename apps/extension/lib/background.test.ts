import { DateTime } from 'luxon';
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

  describe('the board read', () => {
    const board = {
      projects: [{ repo: 'acme/shop', tracker: 'github', own: true }],
      tickets: [],
      failed: ['jira: 401 Unauthorized'],
    };
    // A native port: what it was sent, and a way to answer or to drop it.
    let ports: { sent: unknown[]; answer: (m: unknown) => void; drop: (why?: string) => void }[];
    beforeEach(() => {
      ports = [];
      const connectNative = vi.fn(() => {
        const onMessage: ((m: unknown) => void)[] = [];
        const onDisconnect: (() => void)[] = [];
        const port = {
          sent: [] as unknown[],
          answer: (m: unknown) => onMessage.forEach((f) => f(m)),
        } as (typeof ports)[number];
        port.drop = (why) => {
          Object.assign(fakeBrowser.runtime, { lastError: why ? { message: why } : undefined });
          onDisconnect.forEach((f) => f());
        };
        ports.push(port);
        return {
          postMessage: (m: unknown) => port.sent.push(m),
          disconnect: vi.fn(),
          onMessage: { addListener: (f: (m: unknown) => void) => onMessage.push(f) },
          onDisconnect: { addListener: (f: () => void) => onDisconnect.push(f) },
        };
      });
      Object.assign(fakeBrowser.runtime, { connectNative });
    });
    // What storage holds, without the keys it doesn't.
    const kept = async () =>
      JSON.parse(
        JSON.stringify(
          await fakeBrowser.storage.local.get(['board', 'boardError', 'boardReading']),
        ),
      ) as Record<string, unknown>;

    it('reads over a port and keeps the read, though no popup is open to take it', async () => {
      const set = vi.spyOn(fakeBrowser.storage.local, 'set');
      await message({ type: 'read-board' });
      await flush();
      expect(ports).toHaveLength(1);
      expect(ports[0]!.sent).toEqual([{ type: 'board' }]);
      expect((await kept()).boardReading).toEqual(expect.any(String));
      // A second ask while it reads starts nothing.
      await message({ type: 'read-board' });
      await flush();
      expect(ports).toHaveLength(1);

      ports[0]!.answer({ ok: true, data: board });
      await flush();
      const after = await kept();
      expect(after.board).toMatchObject({ data: board, at: expect.any(String) });
      expect(Object.keys(after)).toEqual(['board']);
      // What goes to storage survives a structured clone at any depth.
      for (const [v] of set.mock.calls) expect(() => structuredClone(v)).not.toThrow();
    });

    it('a failed read keeps its reason and the last read', async () => {
      await fakeBrowser.storage.local.set({ board: { data: board, at: 'then' } });
      await message({ type: 'read-board' });
      await flush();
      ports[0]!.drop('Specified native messaging host not found.');
      await flush();
      expect(await kept()).toEqual({
        board: { data: board, at: 'then' },
        boardError: 'not-installed',
      });
    });

    it("an answer that isn't a board is a failed read, never a blank one", async () => {
      await message({ type: 'read-board' });
      await flush();
      ports[0]!.answer({ ok: true, data: {} });
      await flush();
      expect(await kept()).toEqual({
        boardError: "Couldn't read your boards: not a board",
      });
    });

    it('two asks at once start one read', async () => {
      await Promise.all([message({ type: 'read-board' }), message({ type: 'read-board' })]);
      await flush();
      expect(ports).toHaveLength(1);
      ports[0]!.answer({ ok: true, data: board });
      await flush();
    });

    it('a read the worker lost ends, and the next ask reads again', async () => {
      await fakeBrowser.storage.local.set({
        boardReading: DateTime.now().minus({ minutes: 7 }).toISO(),
      });
      await message({ type: 'read-board' });
      await flush();
      expect(ports).toHaveLength(1);
    });
  });
});

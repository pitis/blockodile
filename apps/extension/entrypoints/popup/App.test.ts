// @vitest-environment happy-dom
import {
  type HostReply,
  type HostRequest,
  type PanelBoard,
  type PanelItem,
  type PanelState,
} from '@blockodile/core';
import { flushPromises, mount } from '@vue/test-utils';
import { DateTime } from 'luxon';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { isProxy } from 'vue';
import { fakeBrowser } from 'wxt/testing/fake-browser';
import { host } from '../../lib/host';
import App from './App.vue';

vi.mock('../../lib/host', () => ({ host: vi.fn() }));

const state = (over: Partial<PanelState> = {}): PanelState => ({
  paused: false,
  nextTick: '10:40',
  items: [],
  mine: [],
  mineAt: '',
  mineFailed: '',
  guardsWaiting: false,
  ...over,
});

const ticket = (over: Partial<PanelItem>): PanelItem => ({
  id: 'BLK-7',
  key: 'BLK-7',
  kind: 'ticket',
  status: 'queued',
  ...over,
});

const serve = (s: PanelState) =>
  vi
    .mocked(host)
    .mockImplementation(async (req: HostRequest) =>
      req.type === 'state' ? { ok: true, data: s } : { ok: true, data: null },
    );

const acts = () =>
  vi
    .mocked(host)
    .mock.calls.map(([req]) => req)
    .filter((req) => req.type === 'act');

const sendMessage = vi.fn(async () => undefined);
const createTab = vi.fn(async () => ({}));

async function open() {
  const popup = mount(App);
  await flushPromises();
  return popup;
}

const button = (popup: Awaited<ReturnType<typeof open>>, text: string) =>
  popup.findAll('button').find((b) => b.text() === text);

beforeEach(() => {
  fakeBrowser.reset();
  vi.clearAllMocks();
  Object.assign(fakeBrowser.runtime, { sendMessage });
  Object.assign(fakeBrowser.tabs, { create: createTab });
});

describe('the popup', () => {
  it('shows what needs you, with its actions', async () => {
    const s = state({ items: [ticket({ status: 'flagged', title: 'Rate-limit checkout' })] });
    let finish = (_: HostReply<unknown>) => {};
    vi.mocked(host).mockImplementation((req: HostRequest) =>
      req.type === 'state'
        ? Promise.resolve({ ok: true, data: s })
        : new Promise((resolve) => (finish = resolve)),
    );
    const popup = await open();
    expect(popup.text()).toContain('Needs you');
    expect(popup.text()).toContain('Rate-limit checkout');
    for (const name of ['Approve', 'Retry', 'Skip']) expect(button(popup, name)).toBeDefined();

    // A double click while the command runs runs it once.
    await button(popup, 'Approve')!.trigger('click');
    await button(popup, 'Approve')!.trigger('click');
    expect(acts()).toEqual([{ type: 'act', action: 'approve', id: 'BLK-7' }]);
    expect(button(popup, 'Approve')!.attributes()).toHaveProperty('disabled');

    finish({ ok: true, data: null });
    await flushPromises();
    expect(sendMessage).toHaveBeenCalledWith({ type: 'refresh-badge' });
    expect(button(popup, 'Approve')!.attributes()).not.toHaveProperty('disabled');
  });

  it('the switch stops and starts Autopilot', async () => {
    serve(state({ paused: false }));
    let popup = await open();
    expect(popup.text()).toContain('Picking up work');
    await popup.find('[role="switch"]').trigger('click');
    await flushPromises();
    expect(acts()).toEqual([{ type: 'act', action: 'stop' }]);
    popup.unmount();

    vi.clearAllMocks();
    serve(state({ paused: true }));
    popup = await open();
    expect(popup.text()).toContain('Stopped');
    await popup.find('[role="switch"]').trigger('click');
    await flushPromises();
    expect(acts()).toEqual([{ type: 'act', action: 'start' }]);
  });

  it('approval for Autopilot itself goes to the window', async () => {
    vi.spyOn(window, 'close').mockImplementation(() => {});
    serve(state({ guardsWaiting: true, items: [ticket({ status: 'failed' })] }));
    const popup = await open();
    expect(popup.text()).toContain('Autopilot needs your approval');
    await button(popup, 'Open the window to approve')!.trigger('click');
    await flushPromises();
    expect(acts()).toContainEqual({ type: 'act', action: 'window' });

    for (const b of popup.findAll('button')) await b.trigger('click');
    await flushPromises();
    for (const req of acts()) {
      expect(req.action).not.toBe('trust-guards');
      if (req.action === 'approve') expect(req).toHaveProperty('id');
    }
  });

  it("says when Blockodile isn't installed", async () => {
    vi.mocked(host).mockResolvedValue({ ok: false, error: 'not-installed' });
    const popup = await open();
    expect(popup.text()).toContain(
      "Blockodile isn't installed on this Mac yet. Open Blockodile from Applications and click Install.",
    );
  });

  it('shows why an action failed, until the next one', async () => {
    vi.mocked(host).mockImplementation(async (req: HostRequest) =>
      req.type === 'state'
        ? { ok: true, data: state({ items: [ticket({ status: 'failed' })] }) }
        : { ok: false, error: 'BLK-7 is not held' },
    );
    const popup = await open();
    await button(popup, 'Retry')!.trigger('click');
    await flushPromises();
    expect(popup.find('[role="alert"], [data-slot="alert-root"]').text()).toContain(
      'BLK-7 is not held',
    );
  });

  it("Done says today's count and cost, even with nothing finished to list", async () => {
    // A failed run is no Done item, but what it cost today still counts, as in the window.
    serve(
      state({ items: [ticket({ status: 'failed', finished: DateTime.local().toISO(), cost: 2 })] }),
    );
    await fakeBrowser.storage.local.set({ tab: 'done' });
    const popup = await open();
    expect(popup.text()).toContain('Nothing finished yet');
    expect(popup.text()).toContain('Today: 0 done, $2.00');
  });

  it('Check GitHub says it is checking until the refresh lands', async () => {
    let finish = (_: HostReply<unknown>) => {};
    vi.mocked(host).mockImplementation((req: HostRequest) =>
      req.type === 'state'
        ? Promise.resolve({ ok: true, data: state() })
        : new Promise((resolve) => (finish = resolve)),
    );
    const popup = await open();
    await button(popup, 'Check GitHub')!.trigger('click');
    await flushPromises();
    expect(acts()).toEqual([{ type: 'act', action: 'refresh' }]);
    expect(button(popup, 'Checking…')!.attributes()).toHaveProperty('data-pending');

    finish({ ok: true, data: null });
    await flushPromises();
    expect(button(popup, 'Check GitHub')!.attributes()).not.toHaveProperty('data-pending');
  });

  it('Reviews lists my PRs', async () => {
    const url = 'https://github.com/acme/shop/pull/55';
    serve(
      state({
        mine: [
          {
            repo: 'acme/shop',
            number: 55,
            url,
            title: 'Cache the cart',
            isDraft: false,
            decision: 'REVIEW_REQUIRED',
            ci: 'FAILURE',
          },
        ],
      }),
    );
    const popup = await open();
    await popup.findAll('[role="tab"]')[1]!.trigger('mousedown', { button: 0 });
    await flushPromises();
    expect(await fakeBrowser.storage.local.get('tab')).toEqual({ tab: 'reviews' });

    const link = popup.findAll('a').find((a) => a.text() === 'Cache the cart')!;
    expect(link.attributes('href')).toBe(url);
    expect(popup.text()).toContain('Waiting for review');
    expect(popup.text()).toContain('CI failing');
    await link.trigger('click');
    expect(createTab).toHaveBeenCalledWith({ url });
  });

  describe('the Projects tab', () => {
    const board: PanelBoard = {
      projects: [
        { repo: 'acme/shop', tracker: 'github', own: true },
        { repo: 'acme/api', tracker: 'jira:API', own: true },
      ],
      tickets: [
        {
          key: 'acme/shop#16',
          title: 'Checkout keeps the cart',
          url: 'https://github.com/acme/shop/issues/16',
          status: 'Todo',
          ready: true,
          mine: true,
          repo: null,
          held: null,
        },
        {
          key: 'acme/shop#4',
          title: 'Prices show the wrong currency',
          url: 'https://github.com/acme/shop/issues/4',
          status: 'Todo',
          ready: true,
          mine: false,
          repo: null,
          held: null,
        },
        {
          key: 'acme/shop#5',
          title: 'Done once, its PR not merged',
          url: 'https://github.com/acme/shop/issues/5',
          status: 'Todo',
          ready: true,
          mine: false,
          repo: null,
          held: 'done',
        },
        {
          key: 'API-9',
          title: 'Rates',
          url: 'https://acme.atlassian.net/browse/API-9',
          status: 'In Progress',
          ready: false,
          mine: true,
          repo: 'acme/api',
          held: null,
        },
      ],
    };
    const serveBoard = (s: PanelState, reply: HostReply<PanelBoard>) =>
      vi
        .mocked(host)
        .mockImplementation(async (req: HostRequest) =>
          req.type === 'state'
            ? { ok: true, data: s }
            : req.type === 'board'
              ? reply
              : { ok: true, data: null },
        );
    const projects = async () => {
      await fakeBrowser.storage.local.set({ tab: 'projects', openProjects: ['acme/shop'] });
      const popup = await open();
      await flushPromises();
      return popup;
    };

    it('reads the boards and queues a ticket by its link', async () => {
      serveBoard(state({ items: [ticket({ key: 'acme/shop#4', status: 'running' })] }), {
        ok: true,
        data: board,
      });
      const popup = await projects();
      expect(vi.mocked(host).mock.calls.some(([r]) => r.type === 'board')).toBe(true);
      expect(popup.text()).toContain('Can start');
      expect(popup.text()).toContain('GitHub');
      expect(popup.text()).toContain('Jira API');
      expect(popup.text()).toContain('Yours');
      expect(popup.text()).toContain('#16');
      // The agent holds #4: its state where Queue would be.
      expect(popup.text()).toContain('Running');
      // The agent finished #5: its state, never Queue.
      expect(popup.text()).toContain('Done once, its PR not merged');
      expect(popup.findAll('button').filter((b) => b.text() === 'Queue')).toHaveLength(1);

      await button(popup, 'Queue')!.trigger('click');
      await flushPromises();
      expect(acts()).toEqual([
        { type: 'act', action: 'queue', url: 'https://github.com/acme/shop/issues/16' },
      ]);
      expect(await fakeBrowser.storage.local.get('board')).toMatchObject({
        board: { data: board },
      });
    });

    it('a failed read says why and keeps the last one', async () => {
      await fakeBrowser.storage.local.set({
        board: { data: board, at: DateTime.now().minus({ hours: 1 }).toISO() },
      });
      serveBoard(state(), { ok: false, error: "Couldn't read your boards: no ticket tracker" });
      const popup = await projects();
      expect(popup.text()).toContain("Couldn't read your boards: no ticket tracker");
      expect(popup.text()).toContain('Checkout keeps the cart');
    });

    it('keeps plain data, real arrays, never a reactive proxy', async () => {
      const set = vi.spyOn(fakeBrowser.storage.local, 'set');
      serveBoard(state(), { ok: true, data: board });
      await projects();
      const kept = set.mock.calls.map(([v]) => v as Record<string, unknown>).find((v) => v.board);
      const b = kept!.board as { data: PanelBoard };
      expect(isProxy(b) || isProxy(b.data) || isProxy(b.data.tickets)).toBe(false);
      expect(Array.isArray(b.data.projects) && Array.isArray(b.data.tickets)).toBe(true);
    });

    it("drops a kept read it can't use, and reads again", async () => {
      const asObject = <T>(list: T[]) => Object.fromEntries(list.map((v, n) => [n, v]));
      await fakeBrowser.storage.local.set({
        board: {
          data: { projects: asObject(board.projects), tickets: asObject(board.tickets) },
          at: DateTime.now().toISO(),
        },
      });
      serveBoard(state(), { ok: true, data: board });
      const popup = await projects();
      expect(vi.mocked(host).mock.calls.some(([r]) => r.type === 'board')).toBe(true);
      expect(popup.text()).toContain('Checkout keeps the cart');
    });

    it("a fresh read isn't read again; the search keeps what matches", async () => {
      await fakeBrowser.storage.local.set({ board: { data: board, at: DateTime.now().toISO() } });
      serveBoard(state(), { ok: true, data: board });
      const popup = await projects();
      expect(vi.mocked(host).mock.calls.some(([r]) => r.type === 'board')).toBe(false);
      await popup.find('input[type="search"], input').setValue('rates');
      await flushPromises();
      expect(popup.text()).not.toContain('shop');
      await popup.find('input').setValue('zzz');
      await flushPromises();
      expect(popup.text()).toContain('No ticket matches.');
    });
  });
});

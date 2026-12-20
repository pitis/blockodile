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
import { host, hostKeptAlive } from '../../lib/host';
import { readBoard } from '../background';
import App from './App.vue';

vi.mock('../../lib/host', () => ({ host: vi.fn(), hostKeptAlive: vi.fn() }));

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

// The background as it is: `read-board` reads into storage.local.
const sendMessage = vi.fn(async (m: { type?: string }) => {
  if (m?.type === 'read-board') await readBoard();
});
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
    expect(popup.text()).toContain('Now');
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

  it('guard approval stays in the CLI', async () => {
    vi.spyOn(window, 'close').mockImplementation(() => {});
    serve(state({ guardsWaiting: true, items: [ticket({ status: 'failed' })] }));
    const popup = await open();
    expect(popup.text()).toContain('Autopilot needs your approval');
    expect(popup.text()).toContain('blockodile herdr guards');
    await button(popup, 'Open in Herdr')!.trigger('click');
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
      "Blockodile isn't installed on this Mac yet. Run make terminal in the Blockodile checkout.",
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

  it("Earlier says today's count and cost, even with nothing finished to list", async () => {
    // A failed run is no Done item, but what it cost today still counts, as in the window.
    serve(
      state({ items: [ticket({ status: 'failed', finished: DateTime.local().toISO(), cost: 2 })] }),
    );
    // A tab kept from before (Tickets, Reviews, Done are gone) opens Queue.
    await fakeBrowser.storage.local.set({ tab: 'done' });
    const popup = await open();
    expect(popup.text()).toContain('Nothing finished yet');
    expect(popup.text()).toContain('Today: 0 done, $2.00');
  });

  it('Queue runs down one line: Earlier oldest first, Now, then Up next in start order', async () => {
    const at = (h: number) => DateTime.local().set({ hour: h, minute: 0 }).toUTC().toISO()!;
    serve(
      state({
        items: [
          ...[8, 9, 10, 11].map((h) =>
            ticket({ id: `D-${h}`, key: `D-${h}`, status: 'done', finished: at(h) }),
          ),
          ticket({ id: 'R-1', key: 'R-1', status: 'running', started: at(11), limit: 30 }),
          ticket({ id: 'Q-2', key: 'Q-2', queued: '2026-11-09T00:00:02Z' }),
          ticket({ id: 'P-1', key: 'P-1', status: 'paused', queued: '2026-11-09T00:00:01Z' }),
          ticket({ id: 'Q-1', key: 'Q-1', queued: '2026-11-09T00:00:00Z' }),
        ],
      }),
    );
    const popup = await open();
    const text = popup.text();
    // The last three of Earlier, oldest at the top; the fourth behind its button.
    expect(text).not.toContain('D-8');
    expect(text.indexOf('D-9')).toBeLessThan(text.indexOf('D-11'));
    await button(popup, 'Show 1 earlier today')!.trigger('click');
    expect(popup.text().indexOf('D-8')).toBeLessThan(popup.text().indexOf('D-9'));
    expect(text.indexOf('D-11')).toBeLessThan(text.indexOf('R-1'));
    expect(text).toContain('of 30 min');
    // Up next, numbered, a paused one in its place with Unpause.
    const rows = popup.findAll('li');
    expect(rows.map((r) => r.text().replace(/^(\d+)\D*([QP]-\d).*$/s, '$1 $2'))).toEqual([
      '1 Q-1',
      '2 P-1',
      '3 Q-2',
    ]);
    expect(rows[1]!.text()).toContain('Unpause');
    expect(rows[1]!.find('[aria-label="Move up"]').exists()).toBe(false);
  });

  it('moving an Up next row asks the engine to reorder: arrows, Alt+Up/Down and a drag', async () => {
    serve(
      state({
        items: [
          ticket({ id: 'Q-1', key: 'Q-1', queued: '2026-11-09T00:00:00Z' }),
          ticket({ id: 'P-1', key: 'P-1', status: 'paused', queued: '2026-11-09T00:00:01Z' }),
          ticket({ id: 'Q-2', key: 'Q-2', queued: '2026-11-09T00:00:02Z' }),
          ticket({ id: 'Q-3', key: 'Q-3', queued: '2026-11-09T00:00:03Z' }),
        ],
      }),
    );
    const popup = await open();
    const row = (id: string) => popup.findAll('li').find((r) => r.text().includes(id))!;
    expect(row('Q-1').find('[aria-label="Move up"]').attributes()).toHaveProperty('disabled');
    await row('Q-2').find('[aria-label="Move up"]').trigger('click');
    await flushPromises();
    expect(acts()).toEqual([{ type: 'act', action: 'order', id: 'Q-2', to: 'up' }]);

    vi.mocked(host).mockClear();
    await row('Q-1').trigger('keydown', { key: 'ArrowDown', altKey: true });
    await flushPromises();
    expect(acts()).toEqual([{ type: 'act', action: 'order', id: 'Q-1', to: 'down' }]);

    vi.mocked(host).mockClear();
    await row('Q-3').trigger('dragstart');
    await row('Q-1').trigger('drop');
    await flushPromises();
    expect(acts()).toEqual([{ type: 'act', action: 'order', id: 'Q-3', to: 'up', places: 2 }]);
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

  it('Queue lists my PRs', async () => {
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
      failed: [],
    };
    const serveBoard = (s: PanelState, reply: HostReply<PanelBoard>) => {
      serve(s);
      vi.mocked(hostKeptAlive).mockResolvedValue(reply);
    };
    const boardReads = () => vi.mocked(hostKeptAlive).mock.calls.length;
    // The projects' headers: each one's name, tracker and count, and whether it's open.
    const headers = (popup: Awaited<ReturnType<typeof open>>) =>
      popup.findAll('button[aria-expanded]').map((b) => [b.text(), b.attributes('aria-expanded')]);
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
      expect(boardReads()).toBe(1);
      expect(popup.text()).toContain('Can start');
      // The open projects come back as they were left.
      expect(headers(popup)).toEqual([
        ['shopGitHub3', 'true'],
        ['apiJira API0', 'false'],
      ]);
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
      const popup = await projects();
      await popup.findAll('button[aria-expanded]')[1]!.trigger('click');
      await popup
        .findAll('[role="tab"]')
        .find((t) => t.text().startsWith('Mine'))!
        .trigger('click');
      await flushPromises();
      const kept = set.mock.calls.map(([v]) => v as Record<string, unknown>).find((v) => v.board);
      const b = kept!.board as { data: PanelBoard };
      expect(isProxy(b) || isProxy(b.data) || isProxy(b.data.tickets)).toBe(false);
      expect(Array.isArray(b.data.projects) && Array.isArray(b.data.tickets)).toBe(true);
      // Chrome clones what it stores: a proxy at any depth throws.
      expect(set.mock.calls.some(([v]) => 'openProjects' in v)).toBe(true);
      for (const [v] of set.mock.calls) expect(() => structuredClone(v)).not.toThrow();
    });

    it('a read the popup closed on lands, and the next open shows it at once', async () => {
      serve(state());
      let answer!: (r: HostReply<PanelBoard>) => void;
      vi.mocked(hostKeptAlive).mockReturnValue(new Promise((r) => (answer = r)));
      const first = await projects();
      expect(first.text()).toContain('reading');
      first.unmount();
      // Reopened mid-read: still reading, and no second read.
      const again = await open();
      expect(again.text()).toContain('reading');
      again.unmount();
      answer({ ok: true, data: board });
      await flushPromises();
      const last = await open();
      expect(last.text()).toContain('Checkout keeps the cart');
      expect(last.text()).not.toContain('reading');
      expect(boardReads()).toBe(1);
    });

    it("says why a tracker couldn't be read, above the others' tickets", async () => {
      serveBoard(state(), { ok: true, data: { ...board, failed: ['jira: 401 Unauthorized'] } });
      const popup = await projects();
      expect(popup.text()).toContain('jira: 401 Unauthorized');
      expect(popup.text()).toContain('Checkout keeps the cart');
    });

    it('puts the bare codes in words, and leaves a missing host to the top alert', async () => {
      serveBoard(state(), { ok: false, error: 'refused' });
      const popup = await projects();
      expect(popup.text()).not.toContain('refused');
      expect(popup.text()).toContain('older than this extension');

      serveBoard(state(), { ok: false, error: 'not-installed' });
      await fakeBrowser.storage.local.remove(['boardError', 'board']);
      const none = await projects();
      expect(none.text()).not.toContain('not-installed');
      expect(none.text()).not.toContain("isn't installed");
    });

    it('queues two tickets at once: each its own link', async () => {
      serve(state());
      vi.mocked(hostKeptAlive).mockResolvedValue({
        ok: true,
        data: { ...board, tickets: board.tickets.map((t) => ({ ...t, held: null })) },
      });
      vi.mocked(host).mockImplementation(async (req: HostRequest) =>
        req.type === 'state' ? { ok: true, data: state() } : new Promise(() => {}),
      );
      const popup = await projects();
      const queues = popup.findAll('button').filter((b) => b.text() === 'Queue');
      expect(queues).toHaveLength(3);
      await queues[0]!.trigger('click');
      await queues[1]!.trigger('click');
      await flushPromises();
      expect(acts().map((a) => 'url' in a && a.url)).toEqual([
        'https://github.com/acme/shop/issues/16',
        'https://github.com/acme/shop/issues/4',
      ]);
    });

    it("mine: the tracker's status, and no Queue on a ticket not ready or without a link", async () => {
      await fakeBrowser.storage.local.set({ projectsView: 'mine', openProjects: ['acme/api'] });
      const mine = {
        ...board,
        // Only the API project's: a closed project's tickets stay in the page.
        tickets: [
          board.tickets[3]!,
          { ...board.tickets[0]!, key: 'API-11', url: '', repo: 'acme/api', title: 'No link' },
        ],
      };
      serveBoard(state(), { ok: true, data: mine });
      await fakeBrowser.storage.local.set({ tab: 'projects' });
      const popup = await open();
      await flushPromises();
      expect(popup.text()).toContain('In Progress');
      expect(popup.text()).toContain('No link');
      expect(popup.findAll('button').filter((b) => b.text() === 'Queue')).toHaveLength(0);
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
      expect(boardReads()).toBe(1);
      expect(popup.text()).toContain('Checkout keeps the cart');
    });

    it("a fresh read isn't read again; the search keeps what matches", async () => {
      await fakeBrowser.storage.local.set({ board: { data: board, at: DateTime.now().toISO() } });
      serveBoard(state(), { ok: true, data: board });
      const popup = await projects();
      expect(boardReads()).toBe(0);
      // A word only in a title: the match stays, the rest of its project and the other go.
      await popup.find('input[type="search"], input').setValue('currency');
      await flushPromises();
      expect(popup.text()).toContain('Prices show the wrong currency');
      expect(popup.text()).not.toContain('Checkout keeps the cart');
      expect(headers(popup).map(([h]) => h)).toEqual(['shopGitHub1']);
      await popup.find('input').setValue('zzz');
      await flushPromises();
      expect(popup.text()).toContain('No ticket matches.');
    });
  });
});

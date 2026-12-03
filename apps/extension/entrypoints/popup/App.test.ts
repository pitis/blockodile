// @vitest-environment happy-dom
import {
  DEFAULT_POLICY,
  type HostReply,
  type HostRequest,
  type PanelItem,
  type PanelState,
} from '@blockodile/core';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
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
      "Blockodile isn't installed on this Mac yet. Open the window and click Install.",
    );
  });

  it("says when this Mac's rules can't be read", async () => {
    serve(state());
    const clean = await open();
    expect(clean.text()).not.toContain("rules can't be read");
    clean.unmount();
    await fakeBrowser.storage.local.set({
      policy: { policy: DEFAULT_POLICY, error: 'rules.json is not valid JSON' },
    });
    expect((await open()).text()).toContain(
      "This Mac's rules can't be read (rules.json is not valid JSON). The guard uses the default rules until they're fixed.",
    );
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
});

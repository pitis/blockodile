import { panelBoardSchema, type HostReply, type PanelState } from '@blockodile/core';
import { DateTime } from 'luxon';
import { browser } from 'wxt/browser';
import { defineBackground } from 'wxt/utils/define-background';
import { host, hostKeptAlive } from '../lib/host';
import { badge, READ_LIMIT, stateText } from '../lib/panel';

const POLL = 'poll';

async function refreshBadge() {
  const reply = await host<PanelState>({ type: 'state' });
  const state = reply.ok ? reply.data : null;
  const { text, color, textColor } = badge(state, !reply.ok);
  await Promise.all([
    browser.action.setBadgeText({ text }),
    browser.action.setBadgeBackgroundColor({ color }),
    browser.action.setBadgeTextColor({ color: textColor }),
    browser.action.setTitle({ title: stateText(state, !reply.ok) }),
  ]);
}

/**
 * Reads the boards and keeps the answer in `storage.local`, which the popup shows: the popup may
 * close in the read's 17 s, the worker lives on. `boardReading` (when it started) and `boardError`
 * stay there too, so a popup opened mid-read shows it.
 */
let reading = false;
export async function readBoard() {
  // In this worker, and across a worker that stopped mid-read, until the read's time is up.
  if (reading) return;
  reading = true;
  try {
    const { boardReading } = await browser.storage.local.get('boardReading');
    const since = DateTime.fromISO(String(boardReading ?? ''));
    if (since.isValid && since.plus(READ_LIMIT) > DateTime.now()) return;
    await browser.storage.local.set({ boardReading: DateTime.now().toISO() });
    await keep(await hostKeptAlive({ type: 'board' }));
  } finally {
    reading = false;
  }
}

async function keep(reply: HostReply<unknown> | undefined) {
  const board = reply?.ok ? panelBoardSchema.safeParse(reply.data) : null;
  if (board?.success) {
    await browser.storage.local.set({ board: { data: board.data, at: DateTime.now().toISO() } });
    await browser.storage.local.remove(['boardError', 'boardReading']);
  } else {
    await browser.storage.local.set({
      boardError: reply?.ok
        ? "Couldn't read your boards: not a board"
        : (reply?.error ?? "Blockodile's helper sent no answer"),
    });
    await browser.storage.local.remove('boardReading');
  }
}

export default defineBackground(() => {
  // Browsers may drop alarms on restart, so both events set it again.
  const start = () => {
    void browser.alarms.create(POLL, { periodInMinutes: 1 });
    void refreshBadge();
  };
  browser.runtime.onInstalled.addListener(start);
  browser.runtime.onStartup.addListener(start);
  browser.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === POLL) void refreshBadge();
  });
  // The popup's asks; it reads the answers from storage.local, so none is sent back.
  browser.runtime.onMessage.addListener((message: { type?: string }) => {
    if (message?.type === 'refresh-badge') void refreshBadge();
    if (message?.type === 'read-board') void readBoard();
  });
});

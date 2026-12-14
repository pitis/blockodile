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
 * stay there too, so a popup opened mid-read shows it. The read is this worker's: a worker that
 * stopped took its port with it, and Chrome's start clears what it left.
 */
let reading = false;
export async function readBoard() {
  if (reading) return;
  reading = true;
  try {
    await browser.storage.local.set({ boardReading: DateTime.now().toISO() });
    const reply = await hostKeptAlive(
      { type: 'board' },
      READ_LIMIT,
      `Your boards didn't answer in ${READ_LIMIT.as('minutes')} minutes`,
    );
    await keep(reply);
  } catch (e) {
    await browser.storage.local
      .set({ boardError: `Couldn't keep your boards: ${e instanceof Error ? e.message : e}` })
      .catch(() => {});
  } finally {
    reading = false;
    await browser.storage.local.remove('boardReading').catch(() => {});
  }
}

async function keep(reply: HostReply<unknown>) {
  const board = reply.ok ? panelBoardSchema.safeParse(reply.data) : null;
  if (board?.success) {
    await browser.storage.local.set({ board: { data: board.data, at: DateTime.now().toISO() } });
    await browser.storage.local.remove('boardError');
    return;
  }
  if (board) console.error('not a board', board.error);
  await browser.storage.local.set({
    boardError: reply.ok ? "Couldn't read your boards: not a board" : reply.error,
  });
}

export default defineBackground(() => {
  // Browsers may drop alarms on restart, so both events set it again.
  const start = () => {
    // No read runs yet: one a stopped worker left would show "reading" and nothing would end it.
    void browser.storage.local.remove('boardReading');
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

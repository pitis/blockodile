import type { PanelState } from '@blockodile/core';
import { browser } from 'wxt/browser';
import { defineBackground } from 'wxt/utils/define-background';
import { host } from '../lib/host';
import { badge, stateText } from '../lib/panel';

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
  // The popup's refresh, and nothing else.
  browser.runtime.onMessage.addListener((message: { type?: string }) => {
    if (message?.type === 'refresh-badge') void refreshBadge();
  });
});

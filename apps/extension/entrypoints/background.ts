import type { HostRequest, PanelState, PolicyReply } from '@blockodile/core';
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

// Without a host nothing is stored, so the guard keeps to its default policy.
async function refreshPolicy() {
  const reply = await host<PolicyReply>({ type: 'policy' });
  if (reply.ok) await browser.storage.local.set({ policy: reply.data });
}

const poll = () => Promise.all([refreshBadge(), refreshPolicy()]);

export default defineBackground(() => {
  // Browsers may drop alarms on restart, so both events set it again.
  const start = () => {
    void browser.alarms.create(POLL, { periodInMinutes: 1 });
    void poll();
  };
  browser.runtime.onInstalled.addListener(start);
  browser.runtime.onStartup.addListener(start);
  browser.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === POLL) void poll();
  });
  browser.runtime.onMessage.addListener((message: { type?: string }) => {
    // Only the guard's log and the popup's refresh pass; anything else is dropped here, and the
    // host checks what it gets again.
    if (message?.type === 'log') void host(message as HostRequest);
    else if (message?.type === 'refresh-badge') void refreshBadge();
  });
});

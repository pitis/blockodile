import { KNOWN_AI_HOSTS } from '@blockodile/core';
import { browser } from 'wxt/browser';
import { defineContentScript } from 'wxt/utils/define-content-script';
import { installGuard } from '../lib/install';
import type { GuardMessage } from '../lib/messages';

/**
 * To the background. False once the extension was updated or reloaded: this page's copy is
 * orphaned (no runtime id, or a throw at once), and nothing it sends arrives.
 */
function send(message: GuardMessage): boolean {
  if (!browser.runtime?.id) return false;
  try {
    void browser.runtime.sendMessage(message).catch(() => {});
    return true;
  } catch {
    return false;
  }
}

/** On the known AI sites only (`*.host` matches the host itself too), in the top frame. */
export default defineContentScript({
  matches: KNOWN_AI_HOSTS.map((host) => `*://*.${host}/*`),
  runAt: 'document_start',
  main() {
    installGuard(window, send);
  },
});

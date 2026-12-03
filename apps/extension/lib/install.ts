import { DEFAULT_POLICY, type Policy, type PolicyReply } from '@blockodile/core';
import { browser } from 'wxt/browser';
import { guardPaste, guardUpload } from './guard';
import type { GuardMessage } from './messages';

/**
 * The stored policy can only add to the default: a same-name host in the user's own Chrome folder,
 * which Chrome reads before the system one `apply` writes, can't switch secret blocking off.
 */
const floored = (stored: Policy): Policy => ({
  ...stored,
  agents: {
    ...stored.agents,
    protectedFiles: [...DEFAULT_POLICY.agents.protectedFiles, ...stored.agents.protectedFiles],
  },
  secrets: DEFAULT_POLICY.secrets,
});

/**
 * Starts the guard on `target`. The listeners go first: whatever storage does after, the page is
 * guarded, by the default policy (secrets blocked) until the stored one is read, or for good.
 */
export function installGuard(target: EventTarget, send: (message: GuardMessage) => boolean): void {
  let policy: Policy = DEFAULT_POLICY;
  // Capture on window: before the page's own handlers, which take the paste or the files themselves.
  target.addEventListener(
    'paste',
    (event) => guardPaste(policy, event as ClipboardEvent, send),
    true,
  );
  for (const type of ['input', 'change', 'drop']) {
    target.addEventListener(type, (event) => guardUpload(policy, event, send), true);
  }

  const apply = (reply: PolicyReply | undefined) => {
    policy = reply?.policy ? floored(reply.policy) : DEFAULT_POLICY;
  };
  void browser.storage.local.get('policy').then(
    (stored) => apply(stored.policy as PolicyReply | undefined),
    () => {},
  );
  browser.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes.policy)
      apply(changes.policy.newValue as PolicyReply | undefined);
  });
}

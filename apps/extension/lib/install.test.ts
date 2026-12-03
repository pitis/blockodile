// @vitest-environment happy-dom
import { DEFAULT_POLICY, type PolicyReply } from '@blockodile/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeBrowser } from 'wxt/testing/fake-browser';
import { installGuard } from './install';
import type { GuardMessage } from './messages';
import { showNotice } from './notice';

vi.mock('./notice', () => ({ showNotice: vi.fn() }));

const ANTHROPIC = `sk-ant-api03-${'a'.repeat(95)}`;
let page: EventTarget;
const send = vi.fn<(m: GuardMessage) => boolean>();

/** A trusted paste on the page, as the browser delivers it. */
function paste(page: EventTarget, text: string, files: File[] = []) {
  const event = new Event('paste', { bubbles: true, cancelable: true });
  Object.defineProperty(event, 'isTrusted', { value: true });
  Object.defineProperty(event, 'clipboardData', {
    value: {
      files,
      types: ['text/plain'],
      getData: (type: string) => (type === 'text/plain' ? text : ''),
    },
  });
  page.dispatchEvent(event);
  return event;
}

const withProtected = (...protectedFiles: string[]): PolicyReply['policy'] => ({
  ...DEFAULT_POLICY,
  agents: { ...DEFAULT_POLICY.agents, protectedFiles },
});

beforeEach(() => {
  page = new EventTarget();
  fakeBrowser.reset();
  vi.mocked(showNotice).mockReset();
  send.mockReset().mockReturnValue(true);
});

describe('installGuard', () => {
  it('the default policy blocks a secret when no policy is stored', () => {
    installGuard(page, send);
    const event = paste(page, `key ${ANTHROPIC}`);
    expect(event.defaultPrevented).toBe(true);
    expect(send).toHaveBeenCalledWith({
      type: 'log',
      kind: 'secret',
      decision: 'block',
      rule: 'secrets:anthropic-key',
    });
  });

  it('a stored protected file rule applies once it is loaded, and a change replaces it', async () => {
    await fakeBrowser.storage.local.set({ policy: { policy: withProtected('.env') } });
    installGuard(page, send);
    await vi.waitFor(() => {
      paste(page, '', [new File(['A=1'], '.env')]);
      expect(send).toHaveBeenCalledWith(expect.objectContaining({ rule: 'files:.env' }));
    });

    send.mockClear();
    await fakeBrowser.storage.local.set({ policy: { policy: withProtected('.npmrc') } });
    await vi.waitFor(() => {
      paste(page, '', [new File(['x'], '.npmrc')]);
      expect(send).toHaveBeenCalledWith(expect.objectContaining({ rule: 'files:.npmrc' }));
    });
  });

  it('a stored policy with an error and no policy keeps the default', async () => {
    await fakeBrowser.storage.local.set({ policy: { error: 'no helper' } });
    installGuard(page, send);
    await new Promise((r) => setTimeout(r, 10));
    paste(page, ANTHROPIC);
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ rule: 'secrets:anthropic-key' }));
  });

  it('a stored policy that turns secrets off still blocks a secret paste', async () => {
    const off = { ...withProtected('.npmrc'), secrets: { action: 'off' as const } };
    await fakeBrowser.storage.local.set({ policy: { policy: off } });
    installGuard(page, send);
    await vi.waitFor(() => {
      paste(page, '', [new File(['x'], '.npmrc')]);
      expect(send).toHaveBeenCalledWith(expect.objectContaining({ rule: 'files:.npmrc' }));
    });
    expect(paste(page, `key ${ANTHROPIC}`).defaultPrevented).toBe(true);
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ rule: 'secrets:anthropic-key' }));
  });

  it('guards the page even when storage throws', () => {
    vi.spyOn(fakeBrowser.storage.local, 'get').mockImplementation(() => {
      throw new Error('storage');
    });
    expect(() => installGuard(page, send)).toThrow('storage');
    expect(paste(page, ANTHROPIC).defaultPrevented).toBe(true);
  });
});

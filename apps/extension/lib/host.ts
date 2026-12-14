import { NATIVE_HOST, type HostReply, type HostRequest } from '@blockodile/core';
import type { Duration } from 'luxon';
import { browser } from 'wxt/browser';

// Chrome's own wording when `blockodile apply` hasn't registered the host (or its origin isn't allowed).
const NO_HOST = [
  'Specified native messaging host not found.',
  'Access to the specified native messaging host is forbidden.',
];

const NO_ANSWER = "Blockodile's helper sent no answer";
const failed = (error: string) =>
  ({ ok: false, error: NO_HOST.includes(error) ? 'not-installed' : error }) as const;

/** Asks the Mac, through the native-messaging host. `not-installed`: Chrome has no host to ask. */
export async function host<T>(req: HostRequest): Promise<HostReply<T>> {
  try {
    return await browser.runtime.sendNativeMessage(NATIVE_HOST, req);
  } catch (e) {
    return failed(e instanceof Error ? e.message : String(e));
  }
}

/**
 * `host` over a port, for the service worker: an open native-messaging port keeps it alive (Chrome
 * 105+), where a `sendNativeMessage` longer than its 30 s idle timeout may be cut off. Past `limit`
 * the port is closed (Chrome then stops the helper): a helper that hangs would keep it open for good.
 */
export function hostKeptAlive(
  req: HostRequest,
  limit: Duration,
  late: string,
): Promise<HostReply<unknown>> {
  return new Promise((resolve) => {
    let port: ReturnType<typeof browser.runtime.connectNative>;
    try {
      port = browser.runtime.connectNative(NATIVE_HOST);
    } catch (e) {
      return resolve(failed(e instanceof Error ? e.message : String(e)));
    }
    // A promise settles once: whichever comes first wins.
    const end = (reply: HostReply<unknown>) => {
      clearTimeout(timer);
      resolve(reply);
      port.disconnect();
    };
    const timer = setTimeout(() => end({ ok: false, error: late }), limit.toMillis());
    port.onMessage.addListener(end);
    port.onDisconnect.addListener(() => {
      const why = browser.runtime.lastError?.message;
      // Chrome's words for a helper that exited without a reply.
      end(failed(!why || why === 'Native host has exited.' ? NO_ANSWER : why));
    });
    port.postMessage(req);
  });
}

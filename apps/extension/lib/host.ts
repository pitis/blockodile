import { NATIVE_HOST, type HostReply, type HostRequest } from '@blockodile/core';
import { browser } from 'wxt/browser';

// Chrome's own wording when `blockodile apply` hasn't registered the host (or its origin isn't allowed).
const NO_HOST = [
  'Specified native messaging host not found.',
  'Access to the specified native messaging host is forbidden.',
];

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
 * 105+), where a `sendNativeMessage` longer than its 30 s idle timeout may be cut off.
 */
export function hostKeptAlive(req: HostRequest): Promise<HostReply<unknown>> {
  return new Promise((resolve) => {
    let port: ReturnType<typeof browser.runtime.connectNative>;
    try {
      port = browser.runtime.connectNative(NATIVE_HOST);
    } catch (e) {
      return resolve(failed(e instanceof Error ? e.message : String(e)));
    }
    port.onMessage.addListener((reply: HostReply<unknown>) => {
      resolve(reply);
      port.disconnect();
    });
    // After a reply this changes nothing: a promise settles once.
    port.onDisconnect.addListener(() =>
      resolve(failed(browser.runtime.lastError?.message ?? "Blockodile's helper sent no answer")),
    );
    port.postMessage(req);
  });
}

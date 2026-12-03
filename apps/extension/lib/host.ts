import { NATIVE_HOST, type HostReply, type HostRequest } from '@blockodile/core';
import { browser } from 'wxt/browser';

// Chrome's own wording when `blockodile apply` hasn't registered the host (or its origin isn't allowed).
const NO_HOST = [
  'Specified native messaging host not found.',
  'Access to the specified native messaging host is forbidden.',
];

/** Asks the Mac, through the native-messaging host. `not-installed`: Chrome has no host to ask. */
export async function host<T>(req: HostRequest): Promise<HostReply<T>> {
  try {
    return await browser.runtime.sendNativeMessage(NATIVE_HOST, req);
  } catch (e) {
    const error = e instanceof Error ? e.message : String(e);
    return { ok: false, error: NO_HOST.includes(error) ? 'not-installed' : error };
  }
}

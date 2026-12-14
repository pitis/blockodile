import { describe, expect, it } from 'vitest';
import { EXTENSION_ID, EXTENSION_KEY, hostRequestSchema, isItemId } from './extension.js';

describe('EXTENSION_ID', () => {
  it('is the one Chrome derives from the key', async () => {
    const der = Uint8Array.from(atob(EXTENSION_KEY), (c) => c.charCodeAt(0));
    const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', der));
    // Each hex digit of the first 16 bytes, 0-f, becomes a-p.
    const derived = [...hash.slice(0, 16)]
      .flatMap((b) => [b >> 4, b & 15])
      .map((n) => String.fromCharCode(97 + n))
      .join('');
    expect(derived).toBe(EXTENSION_ID);
  });
});

describe('hostRequestSchema', () => {
  it('accepts each request the host answers', () => {
    for (const request of [
      { type: 'state' },
      { type: 'act', action: 'continue', id: 'ABC-12' },
      { type: 'act', action: 'refresh' },
      { type: 'board' },
      { type: 'act', action: 'order', id: 'ABC-12', to: 'up' },
      { type: 'act', action: 'order', id: 'ABC-12', to: 'down', places: 3 },
      { type: 'act', action: 'queue', url: 'https://github.com/acme/shop/issues/16' },
      { type: 'act', action: 'queue', url: 'https://acme.atlassian.net/browse/API-9' },
    ]) {
      expect(hostRequestSchema.parse(request)).toEqual(request);
    }
  });

  it('refuses anything else', () => {
    for (const request of [
      { type: 'act', action: 'trust-guards' },
      { type: 'act', action: 'continue' },
      { type: 'act', action: 'refresh', id: 'x' },
      { type: 'act', action: 'skip', id: '../x' },
      { type: 'act', action: 'skip', id: '-rf' },
      { type: 'act', action: 'skip', id: '..' },
      { type: 'state', extra: 1 },
      { type: 'act', action: 'order', id: 'ABC-12' },
      { type: 'act', action: 'order', id: 'ABC-12', to: 'top' },
      { type: 'act', action: 'order', id: 'ABC-12', to: 'up', places: 0 },
      { type: 'act', action: 'order', id: 'ABC-12', to: 'up', places: 1.5 },
      { type: 'act', action: 'order', id: '-rf', to: 'up' },
      { type: 'policy' },
      { type: 'log', kind: 'secret', decision: 'block', rule: 'secrets:x' },
      { type: 'shell', cmd: 'ls' },
      { type: 'board', extra: 1 },
      { type: 'act', action: 'queue' },
      { type: 'act', action: 'queue', url: 'https://github.com/a/b/issues/1', id: 'x' },
      { type: 'act', action: 'queue', url: 'http://github.com/a/b/issues/1' },
      { type: 'act', action: 'queue', url: 'file:///etc/passwd' },
      { type: 'act', action: 'queue', url: '--help' },
      { type: 'act', action: 'queue', url: '--from=https://github.com/a/b/issues/1' },
      { type: 'act', action: 'queue', url: 'https://' },
      { type: 'act', action: 'queue', url: 'https://a.b/x y' },
      { type: 'act', action: 'queue', url: 'https://a.b/x\ny' },
      { type: 'act', action: 'queue', url: 'https://a.b/x\u0000' },
      { type: 'act', action: 'queue', url: 'https://a.b/x\u0085' },
      { type: 'act', action: 'queue', url: `https://a.b/${'x'.repeat(2000)}` },
      { type: 'act', action: 'run', url: 'https://github.com/a/b/issues/1' },
    ]) {
      expect(hostRequestSchema.safeParse(request).success, JSON.stringify(request)).toBe(false);
    }
  });
});

describe('isItemId', () => {
  it('starts with a letter or digit and holds only id characters', () => {
    expect(['ABC-12', 'a.b_c', '7'].every(isItemId)).toBe(true);
    expect(['', '-rf', '..', '../x', 'a b', 'a'.repeat(201), 5, null].some(isItemId)).toBe(false);
  });
});

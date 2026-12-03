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
      { type: 'policy' },
      { type: 'log', kind: 'secret', decision: 'block', rule: 'secrets:x' },
      { type: 'shell', cmd: 'ls' },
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

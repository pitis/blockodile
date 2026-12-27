import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { buildSpace, lineArgs, rows } from './herdr.js';
const snapshot = {
  paused: true,
  guards: { fresh: false, changed: [] },
  items: [
    { id: 'b', status: 'queued', rank: 2 },
    { id: 'a', status: 'queued', rank: 1 },
    { id: 'r', kind: 'findings', status: 'running' },
  ],
  mine: [{ repo: 'owner/name', number: 8, isDraft: true }],
};
it('keeps actionable queue order and separates PR targets from review runs', () => {
  expect(rows('Queue', snapshot).map((r) => r.target)).toEqual(['r', 'a', 'b']);
  expect(rows('Reviews', snapshot).map((r) => r.target)).toEqual(['owner/name#8', 'r']);
});
it('uses the displayed target verbatim, rejects missing rows and keeps multiword statuses', () => {
  const url = 'https://github.com/acme/demo/issues/42?a=1&b=2';
  const targets = rows('Board', snapshot, [{ key: 'ABC-4', title: 'ignored ; command', url }]).map(
    (r) => r.target,
  );
  expect(lineArgs('add @1', targets)).toEqual(['add', url]);
  expect(() => lineArgs('start @1', targets)).toThrow('Use add');
  expect(lineArgs('move @1 In Review', targets)).toEqual(['move', 'ABC-4', 'In Review']);
  expect(() => lineArgs('add @2', targets)).toThrow();
  expect(() => lineArgs('start @1', ['bad\nvalue'])).toThrow();
});

it('targets only the local ticket when removing a Board row', () => {
  const local = { ...snapshot, items: [{ id: 'one-app-4', kind: 'ticket', key: 'one/app#4' }] };
  const targets = rows('Board', local, [{ key: 'one/app#4' }, { key: 'one/app#5' }]).map(
    (r) => r.target,
  );
  expect(lineArgs('remove @1', targets)).toEqual(['remove', 'one-app-4']);
  expect(() => lineArgs('remove @2', targets)).toThrow();
});

it('estimates build demand from local outputs and distinguishes missing measurements', () => {
  const dir = mkdtempSync(join(tmpdir(), 'build-space-'));
  try {
    expect(buildSpace(dir).estimated).toBeNull();
    mkdirSync(join(dir, 'apps/terminal-pr/target'), { recursive: true });
    writeFileSync(join(dir, 'apps/terminal-pr/target/data'), Buffer.alloc(65536, 1));
    expect(buildSpace(dir).estimated).toBeGreaterThan(0);
    expect(buildSpace(dir, true).available).toBeGreaterThan(0);
    expect(buildSpace(join(dir, 'missing')).available).toBeNull();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

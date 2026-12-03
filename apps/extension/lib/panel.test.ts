import type { PanelItem, PanelState } from '@blockodile/core';
import { DateTime } from 'luxon';
import { describe, expect, it } from 'vitest';
import {
  done,
  inLane,
  label,
  needsYou,
  needsYouActions,
  queueActions,
  stateText,
  summary,
  todayDone,
  upNext,
} from './panel';

const item = (status: string, more: Partial<PanelItem> = {}): PanelItem => ({
  id: 'BLK-1',
  kind: 'ticket',
  status,
  ...more,
});

const state = (items: PanelItem[], more: Partial<PanelState> = {}): PanelState => ({
  paused: false,
  nextTick: '10:40',
  items,
  mine: [],
  mineAt: '',
  mineFailed: '',
  guardsWaiting: false,
  ...more,
});

const ids = (items: PanelItem[]) => items.map((i) => i.id);

describe('needs you and its actions', () => {
  it('lists behind, blocked, failed and flagged', () => {
    const items = ['behind', 'blocked', 'failed', 'flagged', 'running', 'done'].map((s) =>
      item(s, { id: s }),
    );
    expect(ids(needsYou(items))).toEqual(['behind', 'blocked', 'failed', 'flagged']);
  });

  it('offers what each status allows', () => {
    expect(needsYouActions(item('flagged'))).toEqual(['approve', 'retry', 'skip']);
    expect(needsYouActions(item('failed', { session: 's1' }))).toEqual([
      'continue',
      'retry',
      'skip',
    ]);
    expect(needsYouActions(item('failed'))).toEqual(['retry', 'skip']);
    expect(needsYouActions(item('behind'))).toEqual(['continue', 'skip']);
    // A blocked run waits for an answer on the ticket: Continue would resume without it.
    expect(needsYouActions(item('blocked', { session: 's1' }))).toEqual(['retry', 'skip']);
  });

  it('offers the queue run, unpause and skip', () => {
    expect(queueActions(item('queued'))).toEqual(['run', 'skip']);
    expect(queueActions(item('paused'))).toEqual(['unpause', 'skip']);
    expect(queueActions(item('done'))).toEqual([]);
  });
});

describe('the lists', () => {
  it('puts tickets in lane 0 and reviews, fixes, mentions and findings in lane 1', () => {
    expect(inLane(item('queued'), 0)).toBe(true);
    for (const kind of ['review', 'fix', 'mention', 'findings'])
      expect(inLane(item('queued', { kind }), 1)).toBe(true);
    expect(inLane(item('queued', { kind: 'review' }), 0)).toBe(false);
  });

  it('upNext sorts queued by queued time then rank, with paused after', () => {
    const items = [
      item('paused', { id: 'p' }),
      item('queued', { id: 'late', queued: '2026-11-02T10:00:00Z' }),
      item('queued', { id: 'rank2', queued: '2026-11-01T10:00:00Z', rank: 2 }),
      item('queued', { id: 'rank1', queued: '2026-11-01T10:00:00Z', rank: 1 }),
      item('queued', { id: 'unrecorded' }),
      item('running', { id: 'r' }),
    ];
    expect(ids(upNext(items))).toEqual(['unrecorded', 'rank1', 'rank2', 'late', 'p']);
  });

  it('done puts the newest first and items with no finish time last', () => {
    const items = [
      item('done', { id: 'old', finished: '2026-11-01T10:00:00Z' }),
      item('skipped', { id: 'none' }),
      item('cancelled', { id: 'new', finished: '2026-11-03T10:00:00Z' }),
      item('queued', { id: 'q' }),
    ];
    expect(ids(done(items))).toEqual(['new', 'old', 'none']);
  });
});

describe('a row', () => {
  it('labels a review with the repo name and number, anything else with its key or id', () => {
    expect(label(item('queued', { kind: 'review', repo: 'acme/shop', number: 55 }))).toBe(
      'shop #55',
    );
    expect(label(item('queued', { key: 'BLK-9' }))).toBe('BLK-9');
    expect(label(item('queued', { id: 'pr-1', kind: 'review' }))).toBe('pr-1');
  });

  it('summary drops the marker and links', () => {
    expect(
      summary(item('done', { note: 'DONE https://x.y/1 — cursor pagination, tests green' })),
    ).toBe('cursor pagination, tests green');
    expect(summary(item('done', { note: 'DONE https://x.y/1' }))).toBeNull();
    expect(summary(item('behind', { note: 'BEHIND https://x.y/1 — main moved 3 commits' }))).toBe(
      'main moved 3 commits',
    );
    expect(summary(item('done'))).toBeNull();
  });
});

describe('stateText', () => {
  it('says what the panel is doing', () => {
    expect(stateText(state([], { paused: true }), false)).toBe('Stopped');
    expect(stateText(state([]), false)).toBe('Idle · next check 10:40');
    expect(stateText(state([item('running'), item('running'), item('failed')]), false)).toBe(
      'Working on 2 · 1 needs you',
    );
    expect(stateText(state([item('failed'), item('blocked')]), false)).toBe(
      'Idle · next check 10:40 · 2 need you',
    );
    expect(stateText(state([], { guardsWaiting: true }), false)).toBe(
      'Idle · next check 10:40 · needs your approval',
    );
  });

  it('says so while loading or when the read failed', () => {
    expect(stateText(null, false)).toBe('Loading…');
    expect(stateText(null, true)).toBe('Status unknown');
  });
});

describe('todayDone', () => {
  it('counts done and cancelled finished today and sums every run that finished today', () => {
    const noon = '2026-10-29T12:00:00Z';
    const today = DateTime.fromISO(noon).toISODate()!;
    const at = (status: string, finished: string, cost: number) => item(status, { finished, cost });
    const items = [
      at('done', noon, 1.5),
      at('cancelled', '2026-10-29T12:30:00Z', 0.25),
      at('failed', '2026-10-29T12:10:00Z', 2),
      at('done', '2026-10-26T12:00:00Z', 9),
      item('done'),
    ];
    expect(todayDone(items, today)).toEqual({ n: 2, cost: 3.75 });
  });
});

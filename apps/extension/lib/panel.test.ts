import type { BoardTicket, PanelBoard, PanelItem, PanelState } from '@blockodile/core';
import { DateTime } from 'luxon';
import { describe, expect, it } from 'vitest';
import {
  done,
  heldStatus,
  inLane,
  inProject,
  inWords,
  keptBoard,
  label,
  needsYou,
  needsYouActions,
  placesTo,
  projectRows,
  queueActions,
  readAt,
  runDetail,
  stateText,
  summary,
  ticketShort,
  todayDone,
  trackerLabel,
  upNext,
  viewCount,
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

  it('upNext sorts by queued time then rank, a paused one in its place', () => {
    const items = [
      item('paused', { id: 'p', queued: '2026-11-01T12:00:00Z' }),
      item('queued', { id: 'late', queued: '2026-11-02T10:00:00Z' }),
      item('queued', { id: 'rank2', queued: '2026-11-01T10:00:00Z', rank: 2 }),
      item('queued', { id: 'rank1', queued: '2026-11-01T10:00:00Z', rank: 1 }),
      item('queued', { id: 'unrecorded' }),
      item('running', { id: 'r' }),
    ];
    expect(ids(upNext(items))).toEqual(['unrecorded', 'rank1', 'rank2', 'p', 'late']);
  });

  it('placesTo: how far a dragged row moves, paused rows not counted', () => {
    const rows = ['a', 'b', 'p', 'c', 'd'].map((id) =>
      item(id === 'p' ? 'paused' : 'queued', { id }),
    );
    expect(placesTo(rows, 'd', 'a')).toBe(-3);
    expect(placesTo(rows, 'a', 'c')).toBe(2);
    // Dropped on a paused row: beside it, on the side it came from.
    expect(placesTo(rows, 'a', 'p')).toBe(1);
    expect(placesTo(rows, 'd', 'p')).toBe(-1);
    expect(placesTo(rows, 'p', 'a')).toBe(0);
  });

  it('runDetail: start, step, what it does and the time used of its limit', () => {
    const now = DateTime.fromISO('2026-11-01T10:12:30Z');
    const run = item('running', {
      started: '2026-11-01T10:00:00Z',
      steps: ['a', 'b', 'c'],
      step: 2,
      doing: 'tests',
      limit: 30,
    });
    expect(runDetail(run, now)).toBe(
      `started ${DateTime.fromISO('2026-11-01T10:00:00Z').toFormat('HH:mm')} · 2/3 · tests · 12 of 30 min`,
    );
    expect(runDetail({ ...run, limit: 0 }, now)).toContain('· 12 min');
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

describe('the Projects tab', () => {
  const t = (key: string, more: Partial<BoardTicket> = {}): BoardTicket => ({
    key,
    title: `Title of ${key}`,
    url: `https://example.com/${key}`,
    status: 'Todo',
    ready: true,
    mine: false,
    repo: null,
    held: null,
    ...more,
  });
  const board: PanelBoard = {
    projects: [
      { repo: 'acme/shop', tracker: 'github', own: true },
      { repo: 'acme/api', tracker: 'jira:API', own: true },
      { repo: 'acme/docs-site', tracker: 'jira WEB', own: false },
    ],
    tickets: [
      t('acme/shop#4', { title: 'Prices show the wrong currency' }),
      t('acme/shop#16', { mine: true, title: 'Checkout keeps the cart' }),
      t('acme/shop#20', { ready: false, mine: true, status: 'In Review' }),
      // The engine couldn't tell who you are: yours, as the window's `yours` says.
      t('acme/shop#21', { ready: false, mine: null, status: 'Needs decision' }),
      t('API-9', { repo: 'acme/api', mine: true, ready: false, status: 'In Progress' }),
      t('API-10', { repo: 'acme/api' }),
      t('WEB-1'),
    ],
    failed: [],
  };
  const keys = (rows: ReturnType<typeof projectRows>) =>
    rows.map((r) => [r.project.repo, r.tickets.map((x) => x.key)]);

  it("can start: each project's ready tickets, yours first, every project shown", () => {
    expect(keys(projectRows(board, 'start'))).toEqual([
      ['acme/shop', ['acme/shop#16', 'acme/shop#4']],
      ['acme/api', ['API-10']],
      // The Mac's Jira tickets belong to a project without its own tracker.
      ['acme/docs-site', ['WEB-1']],
    ]);
    expect(viewCount(board, 'start')).toBe(4);
  });

  it("mine: assigned to you, or the engine can't say, whatever the status", () => {
    expect(keys(projectRows(board, 'mine'))).toEqual([
      ['acme/shop', ['acme/shop#16', 'acme/shop#20', 'acme/shop#21']],
      ['acme/api', ['API-9']],
      ['acme/docs-site', []],
    ]);
    expect(viewCount(board, 'mine')).toBe(4);
  });

  it("mine: a ticket the agent holds is yours, though it isn't assigned to you", () => {
    const held = {
      ...board,
      tickets: [t('acme/shop#4', { held: 'done' }), t('API-10', { repo: 'acme/api' })],
    };
    expect(keys(projectRows(held, 'mine')).flatMap(([, k]) => k)).toEqual(['acme/shop#4']);
    // A live item counts as well, before a read of the board sees it.
    const live = [item('queued', { id: 'q', key: 'API-10' })];
    expect(keys(projectRows(held, 'mine', '', live)).flatMap(([, k]) => k)).toEqual([
      'acme/shop#4',
      'API-10',
    ]);
    expect(viewCount(held, 'mine', live)).toBe(2);
  });

  it('counts a ticket once though it shows in each project without its own tracker', () => {
    const two = {
      ...board,
      projects: [
        { repo: 'acme/web', tracker: 'jira WEB', own: false },
        { repo: 'acme/site', tracker: 'jira WEB', own: false },
      ],
      tickets: [t('WEB-1')],
    };
    expect(keys(projectRows(two, 'start'))).toEqual([
      ['acme/web', ['WEB-1']],
      ['acme/site', ['WEB-1']],
    ]);
    expect(viewCount(two, 'start')).toBe(1);
  });

  it("a ticket's repo matches its project whatever the letter case", () => {
    expect(inProject(t('API-9', { repo: 'Acme/API' }), board.projects[1]!)).toBe(true);
    expect(inProject(t('Acme/Shop#4'), board.projects[0]!)).toBe(true);
    expect(inProject(t('API-9', { repo: 'acme/apis' }), board.projects[1]!)).toBe(false);
  });

  it('keeps a stored read only whole: each malformed shape on its own is dropped', () => {
    const at = DateTime.now().toISO()!;
    expect(keptBoard({ data: board, at })).toEqual({ data: board, at });
    // A read kept by the popup before `failed` existed, or sent by an older CLI.
    const older = { projects: board.projects, tickets: board.tickets };
    expect(keptBoard({ data: older, at })).toEqual({ data: { ...older, failed: [] }, at });
    const ticket = board.tickets[0]!;
    for (const bad of [
      null,
      'board',
      { data: board },
      { data: board, at: 'yesterday' },
      { data: board, at: 7 },
      { at },
      { data: { ...board, projects: { 0: board.projects[0] } }, at },
      { data: { ...board, tickets: { 0: ticket } }, at },
      { data: { projects: board.projects }, at },
      { data: { ...board, tickets: [{ ...ticket, key: '' }] }, at },
      { data: { ...board, tickets: [{ ...ticket, ready: 'yes' }] }, at },
      { data: { ...board, tickets: [{ ...ticket, held: undefined }] }, at },
      { data: { ...board, projects: [{ repo: 'acme/shop', tracker: 'github' }] }, at },
    ])
      expect(keptBoard(bad), JSON.stringify(bad)).toBeNull();
  });

  it("says the read's day when it isn't today's", () => {
    const now = DateTime.now().set({ hour: 14, minute: 2 });
    expect(readAt(now.toISO()!)).toBe('read 14:02');
    expect(readAt(now.minus({ days: 3 }).toISO()!)).toBe(
      `read ${now.minus({ days: 3 }).toFormat('d LLL')} 14:02`,
    );
  });

  it("puts the host's codes in words", () => {
    expect(inWords('not-installed')).toContain("isn't installed on this Mac");
    expect(inWords('refused')).toBe(
      'Blockodile on this Mac is older than this extension. Open Blockodile from Applications and click Install.',
    );
    expect(inWords('Autopilot refused (exit 1)')).toBe('Autopilot refused (exit 1)');
  });

  it('the search keeps the projects with a match, over keys and titles', () => {
    expect(keys(projectRows(board, 'start', ' CURRENCY '))).toEqual([
      ['acme/shop', ['acme/shop#4']],
    ]);
    expect(keys(projectRows(board, 'start', 'api-1'))).toEqual([['acme/api', ['API-10']]]);
    expect(projectRows(board, 'start', 'nothing like it')).toEqual([]);
  });

  it('the state of any item the agent has for a ticket, finished too: no Queue for it', () => {
    const items = [
      item('done', { id: 'a', key: 'acme/shop#4' }),
      item('done', { id: 'b', key: 'acme/shop#16' }),
      item('running', { id: 'c', key: 'acme/shop#16' }),
    ];
    expect(heldStatus(items, t('acme/shop#16'))).toBe('running');
    expect(heldStatus(items, t('acme/shop#4'))).toBe('done');
    // Past what the state keeps, or before it's read: the board's own mark.
    expect(heldStatus([], t('acme/shop#9', { held: 'done' }))).toBe('done');
    expect(heldStatus(items, t('acme/shop#9'))).toBeUndefined();
    // The live item beats the board's mark, which is as old as the read.
    expect(heldStatus(items, t('acme/shop#16', { held: 'done' }))).toBe('running');
  });

  it('names trackers and keys as the window does', () => {
    expect(['github', 'jira:API', 'linear:ENG', 'jira WEB', 'off', ''].map(trackerLabel)).toEqual([
      'GitHub',
      'Jira API',
      'Linear ENG',
      'Jira WEB',
      'No tickets',
      'No tickets',
    ]);
    expect(ticketShort('acme/shop#16')).toBe('#16');
    expect(ticketShort('API-9')).toBe('API-9');
  });
});

import { EXTENSION_ORIGIN } from '@blockodile/core';
import { DateTime } from 'luxon';
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { built, call, run } from './rust.js';
import { engineDir, useFakeCli } from './setup.js';

useFakeCli();

// engineDir() is under your home: a scratch one, whatever this Mac has installed.
const home = process.env.HOME;
beforeEach(() => void (process.env.HOME = process.env.BLOCKODILE_HOME));
afterEach(() => void (process.env.HOME = home));

/** What the engine says to a command, by its name; `*`: to any other. */
type Engine = Record<string, { code: number; stdout: string; stderr: string }>;
type Reply = { ok: boolean; error?: string; data?: any }; // eslint-disable-line @typescript-eslint/no-explicit-any -- each test knows its request's
/** The host's reply to a request, and what it asked of the engine (null: none is installed). */
const handle = (request: unknown, engine: Engine | null) =>
  call('host', request, engine) as { reply: Reply; calls: [string[], number][]; opened: boolean };
const reply = (request: unknown, engine: Engine | null) => handle(request, engine).reply;
const answer = (stdout: string, code = 0, stderr = ''): Engine => ({
  '*': { code, stdout, stderr },
});
const state = (snapshot: object) => reply({ type: 'state' }, answer(JSON.stringify(snapshot)));

const item = (over: Record<string, unknown>) => ({
  id: 'A-1',
  kind: 'ticket',
  status: 'queued',
  ...over,
});
const snapshot = (items: unknown[]) => ({
  paused: false,
  nextTick: '10:05',
  items,
  mine: [],
  mineAt: '',
  mineFailed: '',
  guards: { fresh: false, changed: [], sum: 'x', dropped: false },
});

describe('state', () => {
  it("runs the engine's json and slims it", () => {
    const running = { status: 'running', log: '/x.log', pid: 7, recent: ['a'], doing: 'Testing' };
    const engine = answer(JSON.stringify(snapshot([item(running)])));
    const { reply, calls } = handle({ type: 'state' }, engine);
    expect(calls).toEqual([[['json'], 15]]);
    expect(reply).toMatchObject({ ok: true, data: { nextTick: '10:05', guardsWaiting: false } });
    expect(reply.data.items).toEqual([
      { id: 'A-1', kind: 'ticket', status: 'running', doing: 'Testing' },
    ]);
  });

  it("keeps every unfinished item, today's finished ones and the 50 newest others", () => {
    const at = (day: number) => `2026-01-${String(day).padStart(2, '0')}T10:00:00+00:00`;
    const old = Array.from({ length: 60 }, (_, n) =>
      item({ id: `old-${n}`, status: 'done', finished: at((n % 28) + 1) }),
    );
    const slim = state(
      snapshot([
        ...old,
        item({ id: 'run', status: 'running' }),
        item({ id: 'now', status: 'skipped', finished: DateTime.now().toISO() }),
        item({ id: 'bad-date', status: 'cancelled', finished: 'soon' }),
      ]),
    );
    const ids: string[] = slim.data.items.map((i: { id: string }) => i.id);
    expect(ids).toContain('run');
    expect(ids).toContain('now');
    expect(ids.filter((id) => id.startsWith('old-'))).toHaveLength(50);
    expect(ids).not.toContain('bad-date');
  });

  it('a 5,000-item history still fits', () => {
    const items = Array.from({ length: 5000 }, (_, n) =>
      item({
        id: `D-${n}`,
        status: 'done',
        note: 'n'.repeat(2000),
        finished: `2026-01-01T00:${String(n % 60).padStart(2, '0')}:00Z`,
      }),
    );
    const slim = state(snapshot(items));
    expect(slim.ok).toBe(true);
    expect(slim.data.items.length).toBeLessThanOrEqual(50);
    expect(slim.data.items[0].note).toHaveLength(500);
  });

  it('answers with a too-large error when unfinished items alone are too many', () => {
    const items = Array.from({ length: 5000 }, (_, n) =>
      item({ id: `Q-${n}`, note: 'n'.repeat(2000) }),
    );
    expect(state(snapshot(items))).toEqual({
      ok: false,
      error: "Autopilot's state is too large to show here",
    });
  });

  it('waits on guards that are fresh or changed', () => {
    const guards = (g: object) => state({ ...snapshot([]), guards: g }).data.guardsWaiting;
    expect(guards({ fresh: true, changed: [] })).toBe(true);
    expect(guards({ fresh: false, changed: ['hooks/x'] })).toBe(true);
    expect(guards({ fresh: false, changed: [] })).toBe(false);
  });

  it.each([
    ['is missing', null, 'not-installed'],
    ['fails', answer('', 1, 'bad id\nmore\n'), "Autopilot didn't answer: bad id"],
    ['says why on stdout', answer('oops\n', 1, 'ignored'), "Autopilot didn't answer: oops"],
    ['answers no JSON', answer('not json'), "Autopilot didn't answer: not json"],
    ['says nothing', answer('', 3), "Autopilot didn't answer (exit 3)"],
    ['hangs', {}, "Autopilot didn't answer in 15 s"],
  ])('says why when Autopilot %s', (_, engine, error) => {
    expect(reply({ type: 'state' }, engine)).toEqual({ ok: false, error });
  });
});

describe('act', () => {
  const act = (action: string, more: object = {}, engine = answer('')) =>
    handle({ type: 'act', action, ...more }, engine);

  it('each action reaches the engine as its command, with the time that needs', () => {
    const id = { id: 'ABC-1' };
    for (const [action, more, argv, seconds] of [
      ['approve', id, ['approve', 'ABC-1'], 130],
      ['retry', id, ['retry', 'ABC-1'], 130],
      ...['skip', 'continue', 'run', 'unpause', 'pause'].map(
        (action) => [action, id, [action, 'ABC-1'], 30] as const,
      ),
      ['order', { ...id, to: 'down' }, ['order', 'ABC-1', 'down', '1'], 30],
      ['order', { ...id, to: 'up', places: 3 }, ['order', 'ABC-1', 'up', '3'], 30],
      ['stop', {}, ['pause'], 30],
      ['start', {}, ['resume'], 300],
      ['refresh', {}, ['refresh'], 300],
    ] as const)
      expect(act(action, more), action).toEqual({
        reply: { ok: true, data: null },
        calls: [[argv, seconds]],
        opened: false,
      });
    expect(act('window')).toEqual({ reply: { ok: true, data: null }, calls: [], opened: true });
  });

  it("gives the engine's first line when it says no, on stderr when stdout is empty", () => {
    const no = (engine: Engine) => act('approve', { id: 'A-1' }, engine).reply;
    expect(no(answer('not approved\n', 1))).toEqual({ ok: false, error: 'not approved' });
    const why = "couldn't read my PRs, see autopilot.log";
    expect(no(answer('', 1, `${why}\n`))).toEqual({ ok: false, error: why });
  });
});

describe('board', () => {
  const json = {
    // The agent finished #16 once, and runs it again; it finished #3 too.
    ...snapshot([
      item({ id: 'S-16', key: 'acme/shop#16', status: 'done' }),
      item({ id: 'S-16b', key: 'acme/shop#16', status: 'running' }),
      item({ id: 'S-3', key: 'acme/shop#3', status: 'done' }),
    ]),
    repos: 'acme/shop acme/api acme/docs-site',
    tracker: 'github',
    trackerByRepo: 'acme/API=jira:API',
  };
  const tickets = [
    {
      key: 'acme/shop#16',
      title: 'Checkout keeps the cart',
      url: 'https://github.com/acme/shop/issues/16',
      status: 'Todo',
      assignee: 'me',
      type: 'bug',
      ready: true,
      done: false,
      mine: true,
      prs: [],
    },
    {
      key: 'acme/shop#3',
      title: 'Old',
      url: 'https://github.com/acme/shop/issues/3',
      status: 'Done',
      assignee: '',
      ready: false,
      done: true,
      mine: false,
    },
    {
      key: 'API-9',
      title: 'Rates',
      url: 'https://acme.atlassian.net/browse/API-9',
      status: 'In Progress',
      assignee: '',
      ready: false,
      done: false,
      repo: 'acme/api',
    },
  ];
  const engine = (board = JSON.stringify(tickets), code = 0, stderr = ''): Engine => ({
    board: { code, stdout: board, stderr },
    json: { code: 0, stdout: JSON.stringify(json), stderr: '' },
  });
  const read = (e: Engine) => reply({ type: 'board' }, e);

  it("reads board all and json, slimmed to the open tickets and the projects in the engine's order", () => {
    const { reply, calls } = handle({ type: 'board' }, engine());
    expect(calls).toHaveLength(2);
    expect(calls).toContainEqual([['board', 'all'], 300]);
    expect(calls).toContainEqual([['json'], 300]);
    expect(reply).toEqual({
      ok: true,
      data: {
        projects: [
          { repo: 'acme/shop', tracker: 'github', own: false },
          { repo: 'acme/api', tracker: 'jira:API', own: true },
          { repo: 'acme/docs-site', tracker: 'github', own: false },
        ],
        tickets: [
          {
            key: 'acme/shop#16',
            title: 'Checkout keeps the cart',
            url: 'https://github.com/acme/shop/issues/16',
            status: 'Todo',
            ready: true,
            mine: true,
            repo: null,
            held: 'running',
          },
          {
            key: 'API-9',
            title: 'Rates',
            url: 'https://acme.atlassian.net/browse/API-9',
            status: 'In Progress',
            ready: false,
            mine: null,
            repo: 'acme/api',
            held: null,
          },
        ],
        failed: [],
      },
    });
  });

  it("passes on a tracker's reason while the others answered", () => {
    const said = 'jira: 401 Unauthorized\n\nlinear: timed out\n';
    expect(read(engine(JSON.stringify(tickets), 0, said)).data.failed).toEqual([
      'jira: 401 Unauthorized',
      'linear: timed out',
    ]);
  });

  it('keeps the held status of the item for a ticket, an unfinished one first', () => {
    const t = { ...tickets[0], mine: false };
    const held = (...statuses: string[]) => {
      const items = statuses.map((status, n) => item({ id: `K${n}`, key: t.key, status }));
      const stdout = JSON.stringify({ ...json, ...snapshot(items) });
      const e = { ...engine(JSON.stringify([t])), json: { code: 0, stdout, stderr: '' } };
      return read(e).data.tickets[0];
    };
    expect(held('done')).toMatchObject({ held: 'done', mine: false });
    expect(held('running', 'done').held).toBe('running');
  });

  it('cuts titles and stays under the cap, too large being an answer', () => {
    const long = { ...tickets[0], title: 'x'.repeat(5000) };
    expect(read(engine(JSON.stringify([long]))).data.tickets[0].title).toHaveLength(200);
    const many = Array.from({ length: 6000 }, (_, n) => ({ ...long, key: `acme/shop#${n}` }));
    expect(read(engine(JSON.stringify(many)))).toEqual({
      ok: false,
      error: 'Your boards are too large to show here',
    });
  });

  it.each([
    ['its reason', engine('', 1, 'no ticket tracker\n'), 'no ticket tracker'],
    [
      "each tracker's reason when none answered",
      engine('', 1, 'github.sh: not logged in\njira.sh: 401\n'),
      'github.sh: not logged in\njira.sh: 401',
    ],
    ['no JSON', engine('nope'), '`board all` sent no JSON'],
    ['nothing', engine(''), '`board all` sent nothing'],
    ['no list', engine('{}'), '`board all` sent no list of tickets'],
    [
      "a state that isn't the agent's, never a blank board",
      { ...engine('[]'), json: { code: 0, stdout: '{}', stderr: '' } },
      "`json` sent no state of Autopilot's",
    ],
  ])("says why a board can't be read: %s", (_, e, why) => {
    expect(read(e)).toEqual({ ok: false, error: `Couldn't read your boards: ${why}` });
  });
});

describe('queue', () => {
  const queue = (url: string, engine: Engine) =>
    handle({ type: 'act', action: 'queue', url }, engine);

  it("runs the engine's run with the link as one argument, as long as refresh may take", () => {
    const url = 'https://github.com/acme/shop/issues/16?a=1&b=$(touch_x);';
    expect(queue(url, answer('BLK-16\n'))).toMatchObject({
      reply: { ok: true, data: null },
      calls: [[['run', url], 300]],
    });
  });

  it("gives every tracker's line, so the link's own tracker's reason shows", () => {
    const url = 'https://acme.atlassian.net/browse/API-9';
    const engine = answer('', 1, 'not a GitHub issue link\nAPI-9: no such issue\n');
    expect(queue(url, engine).reply).toEqual({
      ok: false,
      error: 'not a GitHub issue link\nAPI-9: no such issue',
    });
  });
});

it('refuses a crafted request before anything runs', () => {
  for (const request of [
    { type: 'act', action: 'trust-guards' },
    { type: 'act', action: 'continue' },
    { type: 'act', action: 'refresh', id: 'x' },
    { type: 'act', action: 'skip', id: '../x' },
    { type: 'act', action: 'skip', id: '-rf' },
    { type: 'state', extra: 1 },
    { type: 'policy' },
    { type: 'log', kind: 'secret', decision: 'block', rule: 'secrets:x' },
    { type: 'shell', cmd: 'ls' },
    null,
    'state',
  ])
    expect(handle(request, answer('')), JSON.stringify(request)).toEqual({
      reply: { ok: false, error: 'refused' },
      calls: [],
      opened: false,
    });
});

describe('as Chrome starts it', () => {
  const frame = (json: string, claimed = Buffer.byteLength(json)) => {
    const head = Buffer.alloc(4);
    head.writeUInt32LE(claimed);
    return Buffer.concat([head, Buffer.from(json)]);
  };
  /** Its one reply to `message`, read as Chrome reads it. */
  const send = (message: Buffer): Reply => {
    const { status, stdout: sent } = spawnSync(built('blockodile'), [EXTENSION_ORIGIN], {
      input: message,
    });
    expect(status).toBe(0);
    expect(sent.readUInt32LE(0)).toBe(sent.length - 4);
    return JSON.parse(sent.subarray(4).toString()) as Reply;
  };

  it('a foreign origin runs nothing', () => {
    const input = frame('{"type":"state"}');
    expect(run(['chrome-extension://aaaa/'], { input })).toMatchObject({ code: 1, out: '' });
  });

  it('answers one message on stdout', () => {
    expect(send(frame('{"type":"state"}'))).toEqual({ ok: false, error: 'not-installed' });
  });

  it('runs the real engine with the link as its one argument', () => {
    mkdirSync(engineDir(), { recursive: true });
    const script = '#!/bin/sh\necho "$# $2"\nexit 1\n';
    writeFileSync(join(engineDir(), 'autopilot.sh'), script, { mode: 0o755 });
    const url = 'https://github.com/acme/shop/issues/16?a=1&b=$(id)';
    expect(send(frame(JSON.stringify({ type: 'act', action: 'queue', url })))).toEqual({
      ok: false,
      error: `2 ${url}`,
    });
  });

  it.each([
    ['no JSON', frame('{not json')],
    ['over the limit', frame('', 70_000)],
    ['cut short', frame('{"a":1}', 99)],
  ])("a message it can't read is the helper's failure, not an older CLI: %s", (_, message) => {
    expect(send(message).error).toMatch(/^Blockodile's helper failed: /);
  });
});

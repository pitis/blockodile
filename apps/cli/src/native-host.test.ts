import { EXTENSION_ORIGIN } from '@blockodile/core';
import { DateTime } from 'luxon';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { Readable } from 'node:stream';
import { describe, expect, it, vi } from 'vitest';
import { useFakeCli } from '../test/setup.js';
import { engineDir } from './commands/apply.js';
import {
  encodeMessage,
  handle,
  hostDeps,
  nativeHost,
  readMessage,
  slimBoard,
  slimState,
  type Engine,
  type HostDeps,
} from './native-host.js';

useFakeCli();

const frame = (json: string, claimed = Buffer.byteLength(json)) => {
  const head = Buffer.alloc(4);
  head.writeUInt32LE(claimed);
  return Buffer.concat([head, Buffer.from(json)]);
};
const today = DateTime.now().toFormat('yyyy-MM-dd');

function deps(
  engine: Engine | null = null,
): HostDeps & { spies: Record<string, ReturnType<typeof vi.fn>> } {
  const spies = { openWindow: vi.fn(async () => {}) };
  return { engine, ...spies, spies };
}
const answer = (stdout: string, code = 0, stderr = '') =>
  vi.fn<Engine>(async () => ({ code, stdout, stderr }));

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

describe('the framing', () => {
  it('reads a framed message and refuses one over the limit', async () => {
    expect(await readMessage(Readable.from([frame('{"type":"state"}')]))).toEqual({
      type: 'state',
    });
    await expect(readMessage(Readable.from([frame('', 70_000)]))).rejects.toThrow(/over 65536/);
    await expect(readMessage(Readable.from([Buffer.from([1, 0])]))).rejects.toThrow(/ended early/);
    await expect(readMessage(Readable.from([frame('{"a":1}', 99)]))).rejects.toThrow(/ended early/);
  });

  it('encodes as Chrome reads it, and never over 1 MiB', () => {
    expect(encodeMessage({ a: 1 }).readUInt32LE(0)).toBe(7);
    // {"a":"…"} is 8 bytes around the text
    expect(() => encodeMessage({ a: 'x'.repeat(1_048_576 - 8) })).not.toThrow();
    expect(() => encodeMessage({ a: 'x'.repeat(1_048_576 - 7) })).toThrow(RangeError);
  });
});

describe('state', () => {
  it("runs the engine's json and slims it", async () => {
    const engine = answer(
      JSON.stringify(
        snapshot([
          item({ status: 'running', log: '/x.log', pid: 7, recent: ['a'], doing: 'Testing' }),
        ]),
      ),
    );
    const reply = await handle({ type: 'state' }, deps(engine));
    expect(engine).toHaveBeenCalledWith(['json'], 15_000);
    expect(reply).toMatchObject({ ok: true, data: { nextTick: '10:05', guardsWaiting: false } });
    const [slim] = (reply as { data: { items: Record<string, unknown>[] } }).data.items;
    expect(slim).toEqual({ id: 'A-1', kind: 'ticket', status: 'running', doing: 'Testing' });
  });

  it("keeps every unfinished item, today's finished ones and the 50 newest others", () => {
    const at = (day: number) => `2026-01-${String(day).padStart(2, '0')}T10:00:00+00:00`;
    const old = Array.from({ length: 60 }, (_, n) =>
      item({ id: `old-${n}`, status: 'done', finished: at((n % 28) + 1) }),
    );
    const slim = slimState(
      snapshot([
        ...old,
        item({ id: 'run', status: 'running' }),
        item({ id: 'now', status: 'skipped', finished: DateTime.now().toISO() }),
        item({ id: 'bad-date', status: 'cancelled', finished: 'soon' }),
      ]),
      today,
    );
    const ids = slim.items.map((i) => i.id);
    expect(ids).toContain('run');
    expect(ids).toContain('now');
    expect(ids.filter((id) => id.startsWith('old-'))).toHaveLength(50);
    expect(ids).not.toContain('bad-date');
  });

  it('a 5,000-item history still fits', () => {
    const note = 'n'.repeat(2000);
    const items = Array.from({ length: 5000 }, (_, n) =>
      item({
        id: `D-${n}`,
        status: 'done',
        note,
        finished: `2026-01-01T00:${String(n % 60).padStart(2, '0')}:00Z`,
      }),
    );
    const slim = slimState(snapshot(items), today);
    expect(slim.items.length).toBeLessThanOrEqual(50);
    expect(slim.items[0]!.note).toHaveLength(500);
    expect(() => encodeMessage({ ok: true, data: slim })).not.toThrow();
  });

  it('answers with a too-large error when unfinished items alone are too many', async () => {
    const items = Array.from({ length: 5000 }, (_, n) =>
      item({ id: `Q-${n}`, note: 'n'.repeat(2000) }),
    );
    const reply = await handle({ type: 'state' }, deps(answer(JSON.stringify(snapshot(items)))));
    expect(reply).toEqual({ ok: false, error: "Autopilot's state is too large to show here" });
  });

  it('waits on guards that are fresh or changed', () => {
    const guards = (g: object) => slimState({ ...snapshot([]), guards: g }, today).guardsWaiting;
    expect(guards({ fresh: true, changed: [] })).toBe(true);
    expect(guards({ fresh: false, changed: ['hooks/x'] })).toBe(true);
    expect(guards({ fresh: false, changed: [] })).toBe(false);
  });

  it('says why when Autopilot is missing, fails or hangs', async () => {
    expect(await handle({ type: 'state' }, deps(null))).toEqual({
      ok: false,
      error: 'not-installed',
    });
    const failed = await handle({ type: 'state' }, deps(answer('', 1, 'bad id\nmore\n')));
    expect(failed).toEqual({ ok: false, error: "Autopilot didn't answer: bad id" });
    const onStdout = await handle({ type: 'state' }, deps(answer('oops\n', 1, 'ignored')));
    expect(onStdout).toEqual({ ok: false, error: "Autopilot didn't answer: oops" });
    const garbled = await handle({ type: 'state' }, deps(answer('not json')));
    expect(garbled).toEqual({ ok: false, error: "Autopilot didn't answer: not json" });
    const silent = await handle({ type: 'state' }, deps(answer('', 3)));
    expect(silent).toEqual({ ok: false, error: "Autopilot didn't answer (exit 3)" });
    const hung = vi.fn<Engine>(async () => {
      throw { killed: true };
    });
    expect(await handle({ type: 'state' }, deps(hung))).toEqual({
      ok: false,
      error: "Autopilot didn't answer in 15 s",
    });
  });
});

describe('act', () => {
  it('item actions reach the engine with the id as its own argument', async () => {
    const engine = answer('');
    expect(await handle({ type: 'act', action: 'skip', id: 'ABC-1' }, deps(engine))).toEqual({
      ok: true,
      data: null,
    });
    expect(engine).toHaveBeenCalledWith(['skip', 'ABC-1'], 30_000);
    await handle({ type: 'act', action: 'approve', id: 'ABC-1' }, deps(engine));
    expect(engine).toHaveBeenLastCalledWith(['approve', 'ABC-1'], 130_000);
  });

  it('a moved row reaches the engine as order <id> up|down', async () => {
    const engine = answer('');
    await handle({ type: 'act', action: 'order', id: 'ABC-1', to: 'down' }, deps(engine));
    expect(engine).toHaveBeenCalledWith(['order', 'ABC-1', 'down', '1'], 30_000);
    await handle({ type: 'act', action: 'order', id: 'ABC-1', to: 'up', places: 3 }, deps(engine));
    expect(engine).toHaveBeenLastCalledWith(['order', 'ABC-1', 'up', '3'], 30_000);
  });

  it("gives the engine's first line when it says no", async () => {
    const reply = await handle(
      { type: 'act', action: 'approve', id: 'A-1' },
      deps(answer('not approved\n', 1)),
    );
    expect(reply).toEqual({ ok: false, error: 'not approved' });
  });

  it('gives the reason the engine printed on stderr when stdout is empty', async () => {
    const reply = await handle(
      { type: 'act', action: 'refresh' },
      deps(answer('', 1, "couldn't read my PRs, see autopilot.log\n")),
    );
    expect(reply).toEqual({ ok: false, error: "couldn't read my PRs, see autopilot.log" });
  });

  it('gives each action the time its engine command needs', async () => {
    const engine = answer('');
    const d = deps(engine);
    const seconds = async (request: object) => {
      await handle(request, d);
      return engine.mock.lastCall![1] / 1000;
    };
    for (const action of ['approve', 'retry']) {
      expect(await seconds({ type: 'act', action, id: 'A-1' }), action).toBe(130);
    }
    for (const action of ['skip', 'continue', 'run', 'unpause', 'pause']) {
      expect(await seconds({ type: 'act', action, id: 'A-1' }), action).toBe(30);
    }
    expect(await seconds({ type: 'act', action: 'stop' })).toBe(30);
    expect(await seconds({ type: 'act', action: 'start' })).toBe(300);
    expect(await seconds({ type: 'act', action: 'refresh' })).toBe(300);
  });

  it('engine-wide actions map to its commands', async () => {
    const d = deps(answer(''));
    for (const [action, command] of [
      ['stop', 'pause'],
      ['start', 'resume'],
      ['refresh', 'refresh'],
    ]) {
      await handle({ type: 'act', action }, d);
      expect(d.engine).toHaveBeenLastCalledWith([command], expect.any(Number));
    }
    await handle({ type: 'act', action: 'window' }, d);
    expect(d.spies.openWindow).toHaveBeenCalledOnce();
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
  const engine = (board = JSON.stringify(tickets), code = 0, stderr = '') =>
    vi.fn<Engine>(async (argv) =>
      argv[0] === 'board'
        ? { code, stdout: board, stderr }
        : { code: 0, stdout: JSON.stringify(json), stderr: '' },
    );

  it("reads board all and json, slimmed to the open tickets and the projects in the engine's order", async () => {
    const e = engine();
    const reply = await handle({ type: 'board' }, deps(e));
    expect(e).toHaveBeenCalledWith(['board', 'all'], 300_000);
    expect(e).toHaveBeenCalledWith(['json'], 300_000);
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

  it("passes on a tracker's reason while the others answered", async () => {
    const reply = await handle(
      { type: 'board' },
      deps(engine(JSON.stringify(tickets), 0, 'jira: 401 Unauthorized\n\nlinear: timed out\n')),
    );
    expect(reply.ok && (reply.data as { failed: string[] }).failed).toEqual([
      'jira: 401 Unauthorized',
      'linear: timed out',
    ]);
  });

  it('keeps the held status of the item for a ticket, an unfinished one first', () => {
    const t = { ...tickets[0], mine: false };
    const held = (...statuses: string[]) =>
      slimBoard(
        {
          ...json,
          ...snapshot(statuses.map((status, n) => item({ id: `K${n}`, key: t.key, status }))),
        },
        [t],
      ).tickets[0];
    expect(held('done')).toMatchObject({ held: 'done', mine: false });
    expect(held('running', 'done')!.held).toBe('running');
  });

  it("refuses a state that isn't the agent's, never a blank board", () => {
    expect(() => slimBoard({}, tickets)).toThrow('Not a board');
  });

  it('cuts titles and stays under the cap, too large being an answer', async () => {
    const long = { ...tickets[0], title: 'x'.repeat(5000) };
    expect(slimBoard(json, [long]).tickets[0]!.title).toHaveLength(200);
    const many = Array.from({ length: 6000 }, (_, n) => ({ ...long, key: `acme/shop#${n}` }));
    expect(await handle({ type: 'board' }, deps(engine(JSON.stringify(many))))).toEqual({
      ok: false,
      error: 'Your boards are too large to show here',
    });
  });

  it("gives the engine's reason when a board can't be read", async () => {
    expect(await handle({ type: 'board' }, deps(engine('', 1, 'no ticket tracker\n')))).toEqual({
      ok: false,
      error: "Couldn't read your boards: no ticket tracker",
    });
    // None answered: each one's reason, not only the first.
    expect(
      await handle(
        { type: 'board' },
        deps(engine('', 1, 'github.sh: not logged in\njira.sh: 401\n')),
      ),
    ).toEqual({
      ok: false,
      error: "Couldn't read your boards: github.sh: not logged in\njira.sh: 401",
    });
    const says = async (e: Engine) =>
      ((await handle({ type: 'board' }, deps(e))) as { error: string }).error;
    expect(await says(engine('nope'))).toBe("Couldn't read your boards: `board all` sent no JSON");
    expect(await says(engine(''))).toBe("Couldn't read your boards: `board all` sent nothing");
    expect(await says(engine('{}'))).toBe(
      "Couldn't read your boards: `board all` sent no list of tickets",
    );
    const noState = vi.fn<Engine>(async (argv) => ({
      code: 0,
      stdout: argv[0] === 'board' ? '[]' : '{}',
      stderr: '',
    }));
    expect(await says(noState)).toBe(
      "Couldn't read your boards: `json` sent no state of Autopilot's",
    );
  });
});

describe('queue', () => {
  it("runs the engine's run with the link as one argument, as long as refresh may take", async () => {
    const engine = answer('BLK-16\n');
    const url = 'https://github.com/acme/shop/issues/16?a=1&b=$(touch_x);';
    expect(await handle({ type: 'act', action: 'queue', url }, deps(engine))).toEqual({
      ok: true,
      data: null,
    });
    expect(engine).toHaveBeenCalledWith(['run', url], 300_000);
  });

  it("gives the engine's refusal", async () => {
    const reply = await handle(
      { type: 'act', action: 'queue', url: 'https://example.com/x' },
      deps(answer('', 1, 'no tracker reads https://example.com/x\n')),
    );
    expect(reply).toEqual({ ok: false, error: 'no tracker reads https://example.com/x' });
  });

  it("gives every tracker's line, so the link's own tracker's reason shows", async () => {
    const reply = await handle(
      { type: 'act', action: 'queue', url: 'https://acme.atlassian.net/browse/API-9' },
      deps(answer('', 1, 'not a GitHub issue link\nAPI-9: no such issue\n')),
    );
    expect(reply).toEqual({ ok: false, error: 'not a GitHub issue link\nAPI-9: no such issue' });
  });

  it('runs the real engine with the link as its one argument', async () => {
    // engineDir() is under the user's home, not BLOCKODILE_ROOT: a scratch HOME keeps the real one untouched.
    const home = process.env.HOME;
    process.env.HOME = process.env.BLOCKODILE_HOME;
    try {
      expect(engineDir().startsWith(process.env.BLOCKODILE_HOME!)).toBe(true);
      const dir = engineDir();
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, 'autopilot.sh'), '#!/bin/sh\necho "$# $2"\nexit 1\n', {
        mode: 0o755,
      });
      const url = 'https://github.com/acme/shop/issues/16?a=1&b=$(id)';
      expect(await handle({ type: 'act', action: 'queue', url }, hostDeps())).toEqual({
        ok: false,
        error: `2 ${url}`,
      });
    } finally {
      process.env.HOME = home;
    }
  });
});

describe('a crafted request', () => {
  it('refuses a crafted request before anything runs', async () => {
    const engine = answer('');
    const d = deps(engine);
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
    ]) {
      expect(await handle(request, d), JSON.stringify(request)).toEqual({
        ok: false,
        error: 'refused',
      });
    }
    expect(engine).not.toHaveBeenCalled();
    expect(d.spies.openWindow).not.toHaveBeenCalled();
  });
});

describe('nativeHost', () => {
  it('a foreign origin runs nothing', async () => {
    const stdout = vi.spyOn(process.stdout, 'write');
    expect(await nativeHost('chrome-extension://aaaa/')).toBe(1);
    expect(stdout).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });

  it('answers one message on stdout', async () => {
    // No engine under a scratch home, whatever this Mac has installed: engineDir() is the user's.
    const home = process.env.HOME;
    process.env.HOME = process.env.BLOCKODILE_HOME;
    const stdin = vi
      .spyOn(process, 'stdin', 'get')
      .mockReturnValue(
        Readable.from([frame('{"type":"state"}')]) as unknown as typeof process.stdin,
      );
    const out = vi
      .spyOn(process.stdout, 'write')
      .mockImplementation(((_: Buffer, cb: () => void) => (cb(), true)) as never);
    try {
      expect(engineDir().startsWith(process.env.BLOCKODILE_HOME!)).toBe(true);
      expect(await nativeHost(EXTENSION_ORIGIN)).toBe(0);
      const sent = out.mock.calls[0]![0] as unknown as Buffer;
      expect(JSON.parse(sent.subarray(4).toString())).toEqual({
        ok: false,
        error: 'not-installed',
      });
      expect(sent.readUInt32LE(0)).toBe(sent.length - 4);
    } finally {
      stdin.mockRestore();
      out.mockRestore();
      process.env.HOME = home;
    }
  });

  it("a message it can't read is the helper's failure, not an older CLI", async () => {
    const stdin = vi
      .spyOn(process, 'stdin', 'get')
      .mockReturnValue(Readable.from([frame('{not json')]) as unknown as typeof process.stdin);
    const out = vi
      .spyOn(process.stdout, 'write')
      .mockImplementation(((_: Buffer, cb: () => void) => (cb(), true)) as never);
    try {
      expect(await nativeHost(EXTENSION_ORIGIN)).toBe(0);
      const sent = out.mock.calls[0]![0] as unknown as Buffer;
      const reply = JSON.parse(sent.subarray(4).toString()) as { ok: boolean; error: string };
      expect(reply.ok).toBe(false);
      expect(reply.error).toMatch(/^Blockodile's helper failed: /);
    } finally {
      stdin.mockRestore();
      out.mockRestore();
    }
  });
});

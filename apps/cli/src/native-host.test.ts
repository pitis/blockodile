import { DEFAULT_POLICY, EXTENSION_ORIGIN } from '@blockodile/core';
import { DateTime } from 'luxon';
import { writeFileSync } from 'node:fs';
import { Readable } from 'node:stream';
import { describe, expect, it, vi } from 'vitest';
import { useFakeCli } from '../test/setup.js';
import { logDecision } from './decision-log.js';
import { paths } from './home.js';
import {
  encodeMessage,
  handle,
  hostDeps,
  nativeHost,
  readMessage,
  slimState,
  type Engine,
  type HostDeps,
} from './native-host.js';

vi.mock('./decision-log.js', () => ({ logDecision: vi.fn() }));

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
  const spies = {
    openWindow: vi.fn(async () => {}),
    policy: vi.fn(() => ({ policy: DEFAULT_POLICY })),
    log: vi.fn(),
  };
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

describe('policy and log', () => {
  it('refuses a crafted request before anything runs', async () => {
    const engine = answer('');
    const d = deps(engine);
    const log = { type: 'log', kind: 'secret', decision: 'block', rule: 'secrets:x' };
    for (const request of [
      { type: 'act', action: 'trust-guards' },
      { type: 'act', action: 'continue' },
      { type: 'act', action: 'refresh', id: 'x' },
      { type: 'act', action: 'skip', id: '../x' },
      { type: 'act', action: 'skip', id: '-rf' },
      { type: 'state', extra: 1 },
      { ...log, kind: 'site' },
      { ...log, rule: 'paste: sk-ant-…' },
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
    expect(d.spies.log).not.toHaveBeenCalled();
    expect(d.spies.openWindow).not.toHaveBeenCalled();
  });

  it('a broken rules file still blocks secrets', async () => {
    writeFileSync(paths().rules, '{');
    const reply = await handle({ type: 'policy' }, hostDeps());
    expect(reply).toEqual({
      ok: true,
      data: { policy: DEFAULT_POLICY, error: expect.stringContaining(paths().rules) },
    });
  });

  it("adds this Mac's rules to the policy", async () => {
    writeFileSync(paths().rules, '{"protectedFiles": ["~/.zshrc"]}');
    const reply = await handle({ type: 'policy' }, hostDeps());
    expect(reply).toMatchObject({
      ok: true,
      data: { policy: { agents: { protectedFiles: expect.arrayContaining(['~/.zshrc']) } } },
    });
  });

  it('a guard block is logged with nothing but its rule', async () => {
    const request = {
      type: 'log',
      kind: 'secret',
      decision: 'block',
      rule: 'secrets:anthropic-key',
    };
    expect(await handle(request, hostDeps())).toEqual({ ok: true, data: null });
    expect(logDecision).toHaveBeenCalledWith({
      agent: 'browser',
      kind: 'secret',
      decision: 'block',
      rule: 'secrets:anthropic-key',
    });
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
    const stdin = vi
      .spyOn(process, 'stdin', 'get')
      .mockReturnValue(
        Readable.from([frame('{"type":"policy"}')]) as unknown as typeof process.stdin,
      );
    const out = vi
      .spyOn(process.stdout, 'write')
      .mockImplementation(((_: Buffer, cb: () => void) => (cb(), true)) as never);
    try {
      expect(await nativeHost(EXTENSION_ORIGIN)).toBe(0);
      const sent = out.mock.calls[0]![0] as unknown as Buffer;
      expect(JSON.parse(sent.subarray(4).toString())).toMatchObject({ ok: true });
      expect(sent.readUInt32LE(0)).toBe(sent.length - 4);
    } finally {
      stdin.mockRestore();
      out.mockRestore();
    }
  });
});

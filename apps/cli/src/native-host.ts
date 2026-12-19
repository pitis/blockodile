import {
  EXTENSION_ORIGIN,
  hostRequestSchema,
  panelBoardSchema,
  type BoardTicket,
  type HostReply,
  type PanelBoard,
  type PanelItem,
  type PanelState,
} from '@blockodile/core';
import { DateTime } from 'luxon';
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';
import { engineDir } from './commands/apply.js';

/** What the extension may send: a request is a few hundred bytes. */
const MAX_IN = 64 * 1024;
/** Chrome drops a native host's message over 1 MiB. */
const MAX_OUT = 1024 * 1024;
const STATE_TIMEOUT = 15_000;
const ACT_TIMEOUT = 30_000;
/** `approve` and `retry` on a flagged item wait on a dialog that gives up after 120 s. */
const DIALOG_TIMEOUT = 130_000;
/**
 * What reads the trackers: `refresh` (before it detaches the rest), `board`'s `board all` and its
 * `json`, and Queue's `run <link>`; and `resume`, which hands off to Herdr.
 */
const SLOW_TIMEOUT = 300_000;
const KEEP_FINISHED = 50;
const MAX_FINISHED = 200;
const MAX_NOTE = 500;
const MAX_TITLE = 200;
const TOO_LARGE = "Autopilot's state is too large to show here";
const BOARD_TOO_LARGE = 'Your boards are too large to show here';

/** Chrome's framing: a 4-byte little-endian length, then that many bytes of UTF-8 JSON. */
export async function readMessage(input: NodeJS.ReadableStream, max = MAX_IN): Promise<unknown> {
  let buf = Buffer.alloc(0);
  let length = -1;
  for await (const chunk of input) {
    buf = Buffer.concat([buf, chunk as Buffer]);
    if (length < 0 && buf.length >= 4) {
      length = buf.readUInt32LE(0);
      if (length > max) throw new RangeError(`Message of ${length} bytes is over ${max}`);
    }
    if (length >= 0 && buf.length >= 4 + length) {
      return JSON.parse(buf.subarray(4, 4 + length).toString('utf8'));
    }
  }
  throw new Error('The message ended early');
}

export function encodeMessage(value: unknown): Buffer {
  const body = Buffer.from(JSON.stringify(value), 'utf8');
  if (body.length > MAX_OUT) throw new RangeError(`Message of ${body.length} bytes is over 1 MiB`);
  const head = Buffer.alloc(4);
  head.writeUInt32LE(body.length);
  return Buffer.concat([head, body]);
}

export type Engine = (
  argv: string[],
  timeoutMs: number,
) => Promise<{ code: number; stdout: string; stderr: string }>;

export type HostDeps = {
  engine: Engine | null;
  openHerdr: () => Promise<void>;
};

const ITEM_KEYS = [
  'id',
  'kind',
  'status',
  'key',
  'title',
  'url',
  'note',
  'wait',
  'queued',
  'manual',
  'finished',
  'repo',
  'number',
  'rank',
  'prs',
  'session',
  'cost',
  'doing',
  'steps',
  'step',
  'started',
  'limit',
] as const satisfies readonly (keyof PanelItem)[];

const FINISHED = new Set(['done', 'cancelled', 'skipped']);

const finishedAt = (i: PanelItem): DateTime => DateTime.fromISO(i.finished ?? '');

/**
 * What the panel needs from the engine's snapshot, small enough for one message: every unfinished
 * item, and of the finished ones (newest first) every one finished today plus the 50 newest, 200 at most.
 */
export function slimState(snapshot: unknown, today: string): PanelState {
  const s = snapshot as Record<string, unknown> | null;
  if (typeof s !== 'object' || s === null || !Array.isArray(s.items)) {
    throw new Error('Not a snapshot');
  }
  const items = s.items as PanelItem[];
  const ms = (i: PanelItem) => (finishedAt(i).isValid ? finishedAt(i).toMillis() : 0);
  const finished = items.filter((i) => FINISHED.has(i.status)).sort((a, b) => ms(b) - ms(a));
  const isToday = (i: PanelItem) =>
    finishedAt(i).isValid && finishedAt(i).toFormat('yyyy-MM-dd') === today;
  const kept = new Set(
    [
      ...finished.filter(isToday),
      ...finished.filter((i) => !isToday(i)).slice(0, KEEP_FINISHED),
    ].slice(0, MAX_FINISHED),
  );
  const guards = (s.guards ?? {}) as { fresh?: boolean; changed?: string[] };
  return {
    paused: s.paused === true,
    nextTick: String(s.nextTick ?? ''),
    items: items
      .filter((i) => !FINISHED.has(i.status) || kept.has(i))
      .map((i) => {
        const out: Record<string, unknown> = {};
        for (const k of ITEM_KEYS) if (i[k] !== undefined) out[k] = i[k];
        if (typeof i.note === 'string') out.note = i.note.slice(0, MAX_NOTE);
        return out as PanelItem;
      }),
    mine: (s.mine ?? []) as PanelState['mine'],
    mineAt: String(s.mineAt ?? ''),
    mineFailed: String(s.mineFailed ?? ''),
    guardsWaiting: guards.fresh === true || (guards.changed?.length ?? 0) > 0,
  };
}

const text = (v: unknown) => (typeof v === 'string' ? v : '');

// What the Projects tab needs of `json`: without its repos and items it isn't the agent's state.
const boardStateSchema = z.looseObject({
  repos: z.string(),
  tracker: z.string().optional(),
  trackerByRepo: z.string().optional(),
  items: z.array(z.looseObject({ key: z.string().nullish(), status: z.string() })),
});

/** `out` as JSON that `schema` takes, else why not, naming the engine command that sent it. */
function parseOut<T>(out: string, schema: z.ZodType<T>, name: string, what: string): T {
  if (!out.trim()) throw new Error(`${name} sent nothing`);
  let v: unknown;
  try {
    v = JSON.parse(out);
  } catch {
    throw new Error(`${name} sent no JSON`);
  }
  const parsed = schema.safeParse(v);
  if (!parsed.success) throw new Error(`${name} sent ${what}`);
  return parsed.data;
}

/**
 * What the Projects tab needs: the repos the agent works in (`json`'s, in its order) with where
 * their tickets come from, `board all`'s open tickets with the fields the popup shows, and why a
 * tracker couldn't be read (`failed`) while the others answered.
 */
export function slimBoard(snapshot: unknown, board: unknown, failed: string[] = []): PanelBoard {
  const s = boardStateSchema.safeParse(snapshot);
  if (!s.success || !Array.isArray(board)) throw new Error('Not a board');
  return boardFrom(s.data, board as unknown[], failed);
}

function boardFrom(
  s: z.infer<typeof boardStateSchema>,
  board: unknown[],
  failed: string[],
): PanelBoard {
  const own = text(s.trackerByRepo)
    .split(/\s+/)
    .filter((p) => p.includes('='))
    .map((p) => [p.slice(0, p.indexOf('=')), p.slice(p.indexOf('=') + 1)] as const);
  const repos = [...new Set(s.repos.split(/\s+/).filter(Boolean))];
  // Every item the agent has, finished ones too (the popup keeps only the newest): a ticket it ran
  // gets no Queue, as the window's `board_waiting`. An unfinished item's status wins.
  const held = new Map<string, string>();
  for (const i of s.items) {
    const was = held.get(i.key ?? '');
    if (i.key && (was === undefined || (FINISHED.has(was) && !FINISHED.has(i.status))))
      held.set(i.key, i.status);
  }
  return panelBoardSchema.parse({
    projects: repos.map((repo) => {
      // Autopilot goes by a repo's first entry, whatever its letter case.
      const mine = own.find(([r]) => r.toLowerCase() === repo.toLowerCase());
      return { repo, tracker: mine ? mine[1] : text(s.tracker), own: !!mine };
    }),
    tickets: (board as Record<string, unknown>[])
      .filter((t) => typeof t === 'object' && t !== null && t.done !== true && text(t.key))
      .map((t): BoardTicket => ({
        key: text(t.key),
        title: text(t.title).slice(0, MAX_TITLE),
        url: text(t.url),
        status: text(t.status),
        ready: t.ready === true,
        mine: typeof t.mine === 'boolean' ? t.mine : null,
        repo: text(t.repo) || null,
        held: held.get(text(t.key)) ?? null,
      })),
    failed,
  });
}

const firstLine = (s: string) => s.split('\n')[0]!.trim().slice(0, 200);
/** Each line that says something, a few at most: one per tracker that `run` or `board all` asked. */
const lines = (s: string) =>
  s
    .split('\n')
    .map((l) => l.trim().slice(0, 200))
    .filter(Boolean)
    .slice(0, 5);
/** The engine's reason: it prints a refusal on stdout or stderr. */
const reason = (o: { stdout: string; stderr: string }) =>
  firstLine(o.stdout) || firstLine(o.stderr);
const refused = { ok: false, error: 'refused' } as const;

const ENGINE_COMMANDS = { stop: 'pause', start: 'resume', refresh: 'refresh' } as const;

const failed = (e: unknown, timeout: number) =>
  (e as { killed?: boolean }).killed
    ? `Autopilot didn't answer in ${timeout / 1000} s`
    : `Autopilot didn't answer: ${firstLine(String((e as Error).message ?? e))}`;

/** `board all` and `json` at once: the board reads every tracker, as `refresh` does. */
async function readBoard(engine: Engine): Promise<HostReply<PanelBoard>> {
  let board: Awaited<ReturnType<Engine>>;
  let state: Awaited<ReturnType<Engine>>;
  try {
    [board, state] = await Promise.all([
      engine(['board', 'all'], SLOW_TIMEOUT),
      engine(['json'], SLOW_TIMEOUT),
    ]);
  } catch (e) {
    return { ok: false, error: failed(e, SLOW_TIMEOUT) };
  }
  for (const out of [board, state]) {
    if (out.code !== 0) {
      // None answered: every tracker's reason (one line each), not only the first.
      const why = (out === board && lines(out.stderr).join('\n')) || reason(out);
      return {
        ok: false,
        error: why
          ? `Couldn't read your boards: ${why}`
          : `Couldn't read your boards (exit ${out.code})`,
      };
    }
  }
  try {
    const data = boardFrom(
      parseOut(state.stdout, boardStateSchema, '`json`', "no state of Autopilot's"),
      parseOut(board.stdout, z.array(z.unknown()), '`board all`', 'no list of tickets'),
      // `board all` answers when one tracker did; the others' reasons are on its stderr. A tracker
      // that answered may print there too: shown rather than risk hiding one that failed, as not
      // every failure is a provider's `<name>.sh:` line (`gh api user || exit 1`).
      lines(board.stderr),
    );
    encodeMessage({ ok: true, data }); // too large to send is an answer, not a failure
    return { ok: true, data };
  } catch (e) {
    return {
      ok: false,
      error:
        e instanceof RangeError
          ? BOARD_TOO_LARGE
          : `Couldn't read your boards: ${(e as Error).message}`,
    };
  }
}

export async function handle(
  raw: unknown,
  deps: HostDeps,
): Promise<HostReply<PanelState | PanelBoard | null>> {
  const parsed = hostRequestSchema.safeParse(raw);
  if (!parsed.success) return refused;
  const req = parsed.data;
  if (req.type === 'act' && req.action === 'window') {
    try {
      await deps.openHerdr();
      return { ok: true, data: null };
    } catch {
      return {
        ok: false,
        error: "Couldn't open the Herdr workspace. Run blockodile herdr in a terminal.",
      };
    }
  }
  if (!deps.engine) return { ok: false, error: 'not-installed' };
  if (req.type === 'board') return readBoard(deps.engine);
  let argv: string[];
  let timeout = ACT_TIMEOUT;
  if (req.type === 'state') {
    argv = ['json'];
    timeout = STATE_TIMEOUT;
  } else if ('url' in req) {
    // The link is one argument of an argv, never a shell's; `run` reads the tracker to know it.
    argv = ['run', req.url];
    timeout = SLOW_TIMEOUT;
  } else if ('to' in req) {
    argv = ['order', req.id, req.to, String(req.places ?? 1)];
  } else if ('id' in req) {
    argv = [req.action, req.id];
    if (req.action === 'approve' || req.action === 'retry') timeout = DIALOG_TIMEOUT;
  } else {
    argv = [ENGINE_COMMANDS[req.action as keyof typeof ENGINE_COMMANDS]];
    if (req.action !== 'stop') timeout = SLOW_TIMEOUT;
  }
  let out: Awaited<ReturnType<Engine>>;
  try {
    out = await deps.engine(argv, timeout);
  } catch (e) {
    return { ok: false, error: failed(e, timeout) };
  }
  if (req.type !== 'state') {
    // `run <link>` asks each tracker in turn, a line each: the one the link is of may be any of them.
    const why =
      'url' in req ? [...lines(out.stdout), ...lines(out.stderr)].join('\n') : reason(out);
    return out.code === 0
      ? { ok: true, data: null }
      : { ok: false, error: why || `Autopilot refused (exit ${out.code})` };
  }
  try {
    if (out.code !== 0) throw new Error('exit');
    const data = slimState(JSON.parse(out.stdout), DateTime.now().toFormat('yyyy-MM-dd'));
    encodeMessage({ ok: true, data }); // too large to send is an answer, not a failure
    return { ok: true, data };
  } catch (e) {
    if (e instanceof RangeError) return { ok: false, error: TOO_LARGE };
    const why = reason(out);
    return {
      ok: false,
      error: why ? `Autopilot didn't answer: ${why}` : `Autopilot didn't answer (exit ${out.code})`,
    };
  }
}

const realEngine =
  (file: string): Engine =>
  (argv, timeout) =>
    new Promise((resolve, reject) => {
      execFile(file, argv, { timeout, maxBuffer: 32 * 1024 * 1024 }, (err, stdout, stderr) => {
        // A timeout or a spawn failure rejects; an exit code is the engine's answer.
        if (err && (err.killed || typeof err.code !== 'number')) reject(err);
        else resolve({ code: err ? (err.code as number) : 0, stdout, stderr });
      });
    });

export function hostDeps(): HostDeps {
  const autopilot = join(engineDir(), 'autopilot.sh');
  return {
    engine: existsSync(autopilot) ? realEngine(autopilot) : null,
    openHerdr: () =>
      new Promise((resolve, reject) =>
        execFile(
          join(engineDir(), '../../bin/blockodile'),
          ['herdr'],
          { timeout: SLOW_TIMEOUT },
          (err) => (err ? reject(err) : resolve()),
        ),
      ),
  };
}

/** Chrome's one request in, one reply out. Another origin runs nothing. */
export async function nativeHost(origin: string): Promise<number> {
  if (origin !== EXTENSION_ORIGIN) return 1;
  let reply: Awaited<ReturnType<typeof handle>>;
  try {
    reply = await handle(await readMessage(process.stdin), hostDeps());
  } catch (e) {
    // Not `refused`: the popup says that one is an older CLI, and this is not.
    reply = {
      ok: false,
      error: `Blockodile's helper failed: ${firstLine(String((e as Error).message ?? e))}`,
    };
  }
  await new Promise<void>((resolve) => process.stdout.write(encodeMessage(reply), () => resolve()));
  return 0;
}

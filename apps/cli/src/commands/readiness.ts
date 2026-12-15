import { DateTime } from 'luxon';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { z } from 'zod';
import { ensureDir, paths } from '../home.js';
import { Score, scoreRepository } from '../readiness.js';
import { agentPaths } from './agent.js';

const Report = Score.extend({ repo: z.string(), at: z.string() });
type Report = z.infer<typeof Report>;

/** One file per repository: its last report whole, and each run's level and progress. */
const Kept = z.object({
  last: Report,
  history: z.array(
    z.object({ at: z.string(), level: z.number(), passed: z.number(), total: z.number() }),
  ),
});
type Kept = z.infer<typeof Kept>;

const KEEP = 200;
const USAGE = 'usage: blockodile readiness [<folder>] [--json] [--last]\n';

type Io = { write: (s: string) => void };

function read(file: string): Kept | undefined {
  try {
    return Kept.parse(JSON.parse(readFileSync(file, 'utf8')));
  } catch {
    return undefined; // none yet, or one an older build wrote: the next run starts it again
  }
}

function text({ last, history }: Kept, stale: boolean): string {
  const failing = last.criteria.filter((c) => c.result === 'failed');
  const na = last.criteria.length - last.total;
  const { next } = last;
  const name = (id: string) => last.criteria.find((c) => c.id === id)!.name;
  return [
    `Readiness of ${last.repo}: Level ${last.level}, ${last.name}`,
    `${last.passed} of ${last.total} criteria pass (${Math.round((last.passed / last.total) * 100)}%)${na ? `, ${na} not applicable` : ''}`,
    ...(stale
      ? [
          `This report is over 30 days old: blockodile readiness reads the files again (${last.at.slice(0, 10)})`,
        ]
      : []),
    '',
    'Pillars',
    ...last.pillars.map((p) => `  ${p.pillar.padEnd(30)}${p.passed} / ${p.total}`),
    '',
    ...(failing.length ? ['Failing'] : []),
    ...failing.map(
      (c) => `  L${c.level}  ${c.name} (${c.count?.join(' / ')}): ${c.reason}\n      Fix: ${c.fix}`,
    ),
    '',
    ...(next
      ? [
          `To reach Level ${next.level}, ${next.name}, pass ${next.need} more of Level ${last.level}'s criteria, such as:`,
          ...next.criteria.map((id) => `  ${name(id)}`),
        ]
      : ['Level 5 is the top.']),
    '',
    `Level over time: ${history
      .slice(-5)
      .map((h) => `${h.at.slice(0, 10)} L${h.level}`)
      .join(', ')}`,
    '',
  ].join('\n');
}

/**
 * `readiness [<folder>] [--json] [--last]`: the folder's repository scored from its files
 * (`readiness.ts`), and the run kept in `<state>/readiness/`, so its level has a history. `--last`
 * prints the kept report instead (the window's Board opens on it), reading the files only when
 * none is kept.
 */
export function readinessCommand(
  argv: string[],
  io: Io = { write: (s) => void process.stdout.write(s) },
): number {
  const fail = (why: string) => {
    process.stderr.write(why);
    return 1;
  };
  let args;
  try {
    args = parseArgs({
      args: argv,
      options: { json: { type: 'boolean' }, last: { type: 'boolean' } },
      allowPositionals: true,
    });
  } catch {
    return fail(USAGE);
  }
  if (args.positionals.length > 1) return fail(USAGE);
  const asked = resolve(args.positionals[0] ?? process.cwd());
  let repo: string;
  try {
    repo = realpathSync(asked);
  } catch {
    return fail(`blockodile: no folder at ${asked}\n`);
  }
  // By the folder's real path: a project opened through a link is the same repository.
  const name = createHash('sha256').update(repo).digest('hex').slice(0, 16);
  const file = join(paths().dir, 'readiness', `${name}.json`);
  let kept = read(file);
  if (!kept || !args.values.last) {
    let score;
    try {
      // The installed engine's record of its runs, as autopilot.sh finds its state.
      const state = process.env.AUTOPILOT_STATE || agentPaths().state;
      score = scoreRepository(repo, { ledger: join(state, 'usage.jsonl') });
    } catch (e) {
      return fail(`blockodile: ${e instanceof Error ? e.message : String(e)}\n`);
    }
    // This Mac's time, with its offset, as the decision log writes it.
    const last = { ...score, repo, at: DateTime.now().toISO()! };
    const { at, level, passed, total } = last;
    kept = { last, history: [...(kept?.history ?? []), { at, level, passed, total }].slice(-KEEP) };
    ensureDir();
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(`${file}.${process.pid}`, JSON.stringify(kept));
    renameSync(`${file}.${process.pid}`, file);
  }
  const stale = DateTime.fromISO(kept.last.at) < DateTime.now().minus({ days: 30 });
  io.write(
    args.values.json
      ? JSON.stringify({ ...kept.last, stale, history: kept.history }) + '\n'
      : text(kept, stale),
  );
  return 0;
}

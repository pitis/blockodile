import { DateTime } from 'luxon';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { z } from 'zod';
import { ensureDir, paths } from '../home.js';
import { Level, printable, Rate, repositoryTop, Score, scoreRepository } from '../readiness.js';
import { agentPaths } from './agent.js';

const Report = Score.extend({ repo: z.string(), at: z.string() });
type Report = z.infer<typeof Report>;
/** One run of a repository's history: when, its level and its progress. */
const Run = Rate.extend({ at: z.string(), level: Level });
type Run = z.infer<typeof Run>;
/** One file per repository: `last`, its last report whole, and `history`, each run. */
const KeptFile = z.object({ last: z.unknown(), history: z.array(z.unknown()) });

const KEEP = 200;
const USAGE = 'usage: blockodile readiness [<folder>] [--json] [--last]';

type Io = { write: (s: string) => void };

/**
 * What is kept of `repo`: its last report when this build can read it (else it is scored again),
 * each run of its history that it can, and a note of what was lost. Only a file that isn't there
 * is silently nothing: a history never starts again without a word.
 */
function read(file: string, repo: string): { last?: Report; history: Run[]; note?: string } {
  const lost = (why: string) => ({
    history: [],
    note: `blockodile: the kept readiness of ${repo} couldn't be read (${why}): its history starts again`,
  });
  let kept;
  try {
    kept = KeptFile.safeParse(JSON.parse(readFileSync(file, 'utf8')));
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    if (code === 'ENOENT') return { history: [] }; // none yet
    return lost(e instanceof SyntaxError ? 'not JSON' : (code ?? String(e)));
  }
  if (!kept.success) return lost('no history in it');
  const history = kept.data.history.flatMap((run) => Run.safeParse(run).data ?? []);
  const dropped = kept.data.history.length - history.length;
  return {
    last: Report.safeParse(kept.data.last).data,
    history,
    note: dropped
      ? `blockodile: ${dropped} of the kept runs of ${repo} couldn't be read: its history has a gap`
      : undefined,
  };
}

function text(last: Report, history: Run[], stale: boolean): string {
  const failing = last.criteria.filter((c) => c.result === 'failed');
  const na = last.criteria.length - last.total;
  const { next } = last;
  // A kept report may name a criterion this build no longer has.
  const name = (id: string) => last.criteria.find((c) => c.id === id)?.name ?? id;
  return [
    `Readiness of ${printable(last.repo)}: Level ${last.level}, ${last.name}`,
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
    ...(!next
      ? ['Level 5 is the top.']
      : next.why
        ? [`To reach Level ${next.level}, ${next.name}, ${next.why}`]
        : [
            `To reach Level ${next.level}, ${next.name}, pass ${next.need} more of Level ${last.level}'s criteria, such as:`,
            ...next.criteria.map((id) => `  ${name(id)}`),
          ]),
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
 * (`readiness.ts`), and the run kept in `~/.blockodile/readiness/` (`BLOCKODILE_HOME`), so its
 * level has a history. `--last` prints the kept report instead (the window's Readiness tab opens
 * on it), reading the files only when none is kept. What couldn't be read back or kept is said on
 * stderr and in the JSON's `note`: the report is printed either way.
 */
export function readinessCommand(
  argv: string[],
  io: Io = { write: (s) => void process.stdout.write(s) },
): number {
  // Every line for stderr, and so for the JSON's note, goes through here: a path, the repository's
  // folder and git's last line are the repository's to choose (`printable`), and no thrower has to
  // remember it.
  const say = (line: string) => {
    process.stderr.write(printable(line) + '\n');
    return printable(line);
  };
  const fail = (why: string) => {
    say(why);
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
  if (!existsSync(asked)) return fail(`blockodile: no folder at ${asked}`);
  const error = (e: unknown) => fail(`blockodile: ${e instanceof Error ? e.message : String(e)}`);
  let repo: string;
  try {
    // The repository's top, by its real path: a folder inside it, a link to it and another letter
    // case are the same repository, with one history.
    repo = repositoryTop(asked);
  } catch (e) {
    return error(e);
  }
  const name = createHash('sha256').update(repo).digest('hex').slice(0, 16);
  const file = join(paths().dir, 'readiness', `${name}.json`);
  const kept = read(file, repo);
  const notes = kept.note ? [kept.note] : [];
  let { last, history } = kept;
  if (!last || !args.values.last) {
    try {
      // The installed engine's record of its runs, as autopilot.sh finds its state.
      const state = process.env.AUTOPILOT_STATE || agentPaths().state;
      // This Mac's time, with its offset, as the decision log writes it.
      last = {
        ...scoreRepository(repo, { ledger: join(state, 'usage.jsonl') }),
        repo,
        at: DateTime.now().toISO()!,
      };
    } catch (e) {
      return error(e);
    }
    const { at, level, passed, total } = last;
    history = [...history, { at, level, passed, total }].slice(-KEEP);
    // shortcut: two runs of one repository at once each write the history they read, so one of the two
    // runs is lost from it; lock the file if the history ever has to be complete.
    const half = `${file}.${process.pid}`;
    try {
      ensureDir();
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(half, JSON.stringify({ last, history }));
      renameSync(half, file);
    } catch (e) {
      try {
        rmSync(half, { force: true });
      } catch {
        // no folder to have written it in
      }
      notes.push(
        `blockodile: this run wasn't kept (${e instanceof Error ? e.message : String(e)}): its history has a gap`,
      );
    }
  }
  const note = notes.map(say).join('\n') || undefined;
  const stale = DateTime.fromISO(last.at) < DateTime.now().minus({ days: 30 });
  io.write(
    args.values.json
      ? JSON.stringify({ ...last, stale, history, note }) + '\n'
      : text(last, history, stale),
  );
  return 0;
}

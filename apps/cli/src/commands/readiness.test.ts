import { DateTime, Settings } from 'luxon';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useFakeCli } from '../../test/setup.js';
import { paths } from '../home.js';
import { main } from '../main.js';
import { git } from '../readiness.js';
import { readinessCommand } from './readiness.js';

useFakeCli();

const realNow = Settings.now;
const START = DateTime.fromISO('2026-12-15T09:00:00Z');
let dir: string;
beforeEach(() => {
  Settings.now = () => START.toMillis();
  dir = realpathSync(mkdtempSync(join(tmpdir(), 'blockodile-readiness-cmd-')));
  writeFileSync(join(dir, 'package.json'), '{"name":"x"}');
  writeFileSync(join(dir, 'README.md'), '# x');
  git(dir, ['init', '-q']);
});
afterEach(() => {
  Settings.now = realNow;
  delete process.env.AUTOPILOT_STATE;
  rmSync(dir, { recursive: true, force: true });
  vi.restoreAllMocks();
});

function run(...argv: string[]) {
  const out: string[] = [];
  const err = vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  const code = readinessCommand(argv, { write: (s) => void out.push(s) });
  const said = { code, out: out.join(''), err: err.mock.calls.join('') };
  err.mockRestore();
  return said;
}
const json = (...argv: string[]) => JSON.parse(run(...argv, '--json').out);
const days = (n: number) => (Settings.now = () => START.plus({ days: n }).toMillis());
/** The one file kept so far, and it rewritten. */
function keptFile(): string {
  const folder = join(paths().dir, 'readiness');
  return join(folder, readdirSync(folder)[0]!);
}
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- a kept file, changed by hand as an older build's would be
function rewrite(change: (kept: any) => void): void {
  const kept = JSON.parse(readFileSync(keptFile(), 'utf8'));
  change(kept);
  writeFileSync(keptFile(), JSON.stringify(kept));
}

it('prints the level, the progress, each pillar, what fails with its fix, and what reaches the next level', () => {
  const { code, out } = run(dir);
  expect(code).toBe(0);
  expect(out).toContain(`Readiness of ${dir}: Level 1, Functional`);
  expect(out).toContain('1 of 26 criteria pass (4%), 1 not applicable');
  expect(out).toMatch(/Documentation +1 \/ 3/);
  expect(out).toMatch(/Style and validation +0 \/ 4/);
  expect(out).toContain(
    '  L1  Linter (0 / 1): Not found\n      Fix: Add ESLint: the package and an eslint.config.js',
  );
  expect(out).not.toContain('README (');
  expect(out).toContain(
    "To reach Level 2, Documented, pass 4 more of Level 1's criteria, such as:\n  Linter\n  Type checker\n  Unit tests\n",
  );
  expect(out).not.toContain('30 days');
});

it('the folder is the current one when none is named', () => {
  vi.spyOn(process, 'cwd').mockReturnValue(dir);
  expect(json().repo).toBe(dir);
});

it('--json holds the whole report, and each run is kept: the level has a history', () => {
  const first = json(dir);
  expect(first).toMatchObject({
    repo: dir,
    at: START.toISO(),
    stale: false,
    level: 1,
    name: 'Functional',
    passed: 1,
    total: 26,
    apps: ['.'],
    history: [{ at: START.toISO(), level: 1, passed: 1, total: 26 }],
  });
  expect(first.criteria).toHaveLength(27);
  expect(first.pillars).toHaveLength(9);
  expect(first.levels).toHaveLength(5);

  for (const f of ['eslint.config.js', 'tsconfig.json', 'pnpm-lock.yaml', '.gitignore'])
    writeFileSync(join(dir, f), '');
  days(2);
  const second = json(dir);
  expect(second.level).toBe(2);
  expect(second.history.map((h: { level: number }) => h.level)).toEqual([1, 2]);
  // One small file per repository, in the CLI's own folder, and nothing in the repository.
  expect(readdirSync(join(paths().dir, 'readiness'))).toHaveLength(1);
  expect(git(dir, ['status', '--porcelain'])).not.toContain('readiness');
});

it('--last prints the kept report without reading the files again, and says when it is over 30 days old', () => {
  const first = json(dir);
  writeFileSync(join(dir, 'eslint.config.js'), '');
  days(30);
  const kept = json(dir, '--last');
  expect(kept).toEqual(first);
  days(31);
  expect(json(dir, '--last')).toEqual({ ...first, stale: true });
  expect(run(dir, '--last').out).toContain(
    'This report is over 30 days old: blockodile readiness reads the files again',
  );
  // Read again, it is today's and a run more.
  const again = json(dir);
  expect([again.stale, again.passed, again.history.length]).toEqual([false, 2, 2]);
});

it('--last with nothing kept reads the files', () => {
  expect(json(dir, '--last').history).toHaveLength(1);
});

it("a kept file whose history can't be read starts again, and says so on stderr and in the report", () => {
  json(dir);
  for (const [body, why] of [
    ['{"last":{"level":"two"}}', 'no history in it'],
    ['{"last":', 'not JSON'],
  ]) {
    writeFileSync(keptFile(), body!);
    const note = `blockodile: the kept readiness of ${dir} couldn't be read (${why}): its history starts again`;
    const { code, out, err } = run(dir, '--last', '--json');
    expect([code, err]).toEqual([0, note + '\n']);
    expect(JSON.parse(out)).toMatchObject({ level: 1, note });
    expect(JSON.parse(out).history).toHaveLength(1);
  }
  // Kept again since: nothing to say.
  const { out, err } = run(dir, '--last', '--json');
  expect([err, 'note' in JSON.parse(out)]).toEqual(['', false]);
});

it('a kept report that no longer fits is scored again, and its history stays', () => {
  json(dir);
  rewrite((kept) => (kept.last.pillars[0].pillar = 'A pillar since renamed'));
  days(1);
  const { out, err } = run(dir, '--last', '--json');
  expect(err).toBe('');
  expect(JSON.parse(out).history.map((h: { at: string }) => h.at)).toEqual([
    START.toISO(),
    START.plus({ days: 1 }).toISO(),
  ]);
});

it("numbers the window couldn't read aren't kept: the report is scored again, the bad runs dropped", () => {
  json(dir);
  rewrite((kept) => {
    kept.last.level = 50;
    kept.history.push(
      { at: 'a', level: 2.5, passed: 1, total: 26 },
      { at: 'b', level: 1, passed: -1, total: 26 },
      { at: 'c', level: 2, passed: 9, total: 26 },
    );
  });
  const { out, err } = run(dir, '--last', '--json');
  const note = `blockodile: 2 of the kept runs of ${dir} couldn't be read: its history has a gap`;
  expect(err).toBe(note + '\n');
  const report = JSON.parse(out);
  expect([report.level, report.note]).toEqual([1, note]);
  expect(report.history.map((h: { level: number }) => h.level)).toEqual([1, 2, 1]);
  [2.5, -1].forEach((bad, i) => {
    rewrite((kept) => (kept.last.passed = bad));
    days(i + 1);
    expect(json(dir, '--last').at).toBe(START.plus({ days: i + 1 }).toISO());
  });
});

it("a run that can't be kept is still printed, with what happened", () => {
  // The CLI's folder is a file: nothing can be written under it.
  rmSync(paths().dir, { recursive: true, force: true });
  writeFileSync(paths().dir, '');
  const { code, out, err } = run(dir, '--json');
  expect(code).toBe(0);
  const { level, note } = JSON.parse(out);
  expect(level).toBe(1);
  expect(note).toMatch(/blockodile: this run wasn't kept \(.+\): its history has a gap$/);
  expect(err).toContain(note + '\n');
  expect(run(dir).out).toContain('Level 1, Functional');
});

it("a run whose file can't be put in place leaves no half-written one behind", () => {
  json(dir);
  const file = keptFile();
  rmSync(file);
  mkdirSync(file); // a folder where the file goes: it can be neither read nor replaced
  const { code, out, err } = run(dir, '--json');
  expect(code).toBe(0);
  expect(JSON.parse(out).history).toHaveLength(1);
  expect(err).toContain("couldn't be read (EISDIR): its history starts again");
  expect(err).toContain("this run wasn't kept (");
  expect(readdirSync(dirname(file))).toEqual([basename(file)]);
});

it('a folder inside the repository, and its name in another letter case, are the one repository', () => {
  mkdirSync(join(dir, 'apps', 'api'), { recursive: true });
  json(dir);
  const inside = json(join(dir, 'apps', 'api'));
  expect([inside.repo, inside.history.length]).toEqual([dir, 2]);
  // A Mac's disk doesn't tell letter cases apart: there the same folder, and one history.
  const upper = join(dirname(dir), basename(dir).toUpperCase());
  if (existsSync(upper)) {
    const again = json(upper);
    expect([again.repo, again.history.length]).toEqual([dir, 3]);
  }
  expect(readdirSync(join(paths().dir, 'readiness'))).toHaveLength(1);
});

it('what reaches the next level: a criterion this build no longer has is named by its id', () => {
  json(dir);
  rewrite((kept) => (kept.last.next.criteria = ['lint', 'since-removed']));
  expect(run(dir, '--last').out).toContain('such as:\n  Linter\n  since-removed\n');
});

it('at Level 4 with its criteria passed, it says what Level 5 needs; at Level 5, that it is the top', () => {
  json(dir);
  const why = "the agent has to have run here: No record of the agent's runs on this Mac";
  rewrite(
    (kept) =>
      (kept.last.next = { level: 5, name: 'Autonomous', need: 1, criteria: ['agent-runs'], why }),
  );
  const held = run(dir, '--last').out;
  expect(held).toContain(`To reach Level 5, Autonomous, ${why}\n`);
  expect(held).not.toContain('such as');
  rewrite((kept) => (kept.last.next = null));
  const top = run(dir, '--last').out;
  expect(top.split('Level 5 is the top.')).toHaveLength(2);
  expect(top).not.toContain('To reach');
});

it('the level over time is its last five runs, by their dates', () => {
  for (let day = 0; day < 6; day++) {
    days(day);
    json(dir);
  }
  const dates = [1, 2, 3, 4, 5].map((day) => `${START.plus({ days: day }).toISODate()} L1`);
  expect(run(dir, '--last').out).toContain(`Level over time: ${dates.join(', ')}\n`);
});

it('the stale line names the day the report is from', () => {
  json(dir);
  days(31);
  expect(run(dir, '--last').out).toContain(
    `This report is over 30 days old: blockodile readiness reads the files again (${START.toISODate()})\n`,
  );
});

it("without AUTOPILOT_STATE the agent's runs are the installed engine's, under your home", () => {
  const state = join(process.env.HOME!, '.local', 'state', 'blockodile');
  mkdirSync(state, { recursive: true });
  writeFileSync(join(state, 'usage.jsonl'), '{"project":"acme/shop","status":"blocked"}\n');
  git(dir, ['remote', 'add', 'origin', 'git@github.com:acme/shop.git']);
  try {
    const runs = json(dir).criteria.find((c: { id: string }) => c.id === 'agent-runs');
    expect(runs).toMatchObject({ result: 'failed', reason: '0 of its last 1 runs ended done' });
  } finally {
    rmSync(state, { recursive: true, force: true });
  }
});

it("--json is what the window reads: the report both its parser's test and this one hold", () => {
  const files = {
    'package.json': '{"name":"shop","workspaces":["apps/*"]}',
    'README.md': '# shop\n',
    '.gitignore': 'node_modules\n',
    'apps/web/package.json': '{"name":"web"}',
    'apps/web/tsconfig.json': '{}',
    'apps/api/package.json': '{"name":"api"}',
  };
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), body);
  }
  json(dir);
  writeFileSync(keptFile(), '{"last":'); // a kept file cut short: the report carries a note
  const said = run(dir, '--json')
    .out.replaceAll(dir, '/repo')
    .replaceAll(START.toISO()!, '2026-12-15T09:00:00.000Z');
  // apps/desktop/src/readiness.rs parses the same file. When the report changes on purpose:
  // UPDATE_FIXTURE=1 pnpm vitest run src/commands/readiness.test.ts, then pnpm format.
  const fixture = new URL('../../test/fixtures/readiness-report.json', import.meta.url);
  if (process.env.UPDATE_FIXTURE)
    writeFileSync(fixture, JSON.stringify(JSON.parse(said), null, 2) + '\n');
  expect(JSON.parse(said)).toEqual(JSON.parse(readFileSync(fixture, 'utf8')));
});

it('the history keeps the last 200 runs', () => {
  json(dir);
  const file = join(paths().dir, 'readiness', readdirSync(join(paths().dir, 'readiness'))[0]!);
  const kept = JSON.parse(readFileSync(file, 'utf8'));
  kept.history = Array.from({ length: 200 }, () => ({ at: 'old', level: 1, passed: 0, total: 26 }));
  writeFileSync(file, JSON.stringify(kept));
  const { history } = json(dir);
  expect(history).toHaveLength(200);
  expect(history.at(-1).at).toBe(START.toISO());
});

it("the agent's runs are read from the engine's state", () => {
  const state = join(dir, '..', `${dir.split('/').pop()}-state`);
  mkdirSync(state);
  process.env.AUTOPILOT_STATE = state;
  writeFileSync(join(state, 'usage.jsonl'), '{"project":"acme/shop","status":"done"}\n');
  git(dir, ['remote', 'add', 'origin', 'git@github.com:acme/shop.git']);
  try {
    const runs = json(dir).criteria.find((c: { id: string }) => c.id === 'agent-runs');
    expect(runs).toMatchObject({ result: 'passed', reason: '1 of its last 1 runs ended done' });
  } finally {
    rmSync(state, { recursive: true, force: true });
  }
});

it("a folder that isn't there, or isn't a repository, is refused and nothing is kept", () => {
  const missing = run(join(dir, 'nope'));
  expect([missing.code, missing.out]).toEqual([1, '']);
  expect(missing.err).toContain(`blockodile: no folder at ${join(dir, 'nope')}`);
  const plain = realpathSync(mkdtempSync(join(tmpdir(), 'blockodile-readiness-plain-')));
  try {
    const refused = run(plain);
    expect(refused.code).toBe(1);
    expect(refused.err).toContain(`blockodile: ${plain} isn't a git repository`);
  } finally {
    rmSync(plain, { recursive: true, force: true });
  }
  expect(existsSync(join(paths().dir, 'readiness'))).toBe(false);
});

it('an option it does not know, or a second folder, is refused with its usage', () => {
  for (const argv of [
    [dir, '--fix'],
    [dir, dir],
  ]) {
    const { code, out, err } = run(...argv);
    expect([code, out]).toEqual([1, '']);
    expect(err).toContain('usage: blockodile readiness [<folder>] [--json] [--last]');
  }
});

it('blockodile readiness runs it', async () => {
  const out = vi.spyOn(process.stdout, 'write').mockImplementation(() => true);
  expect(await main(['readiness', dir, '--json'])).toBe(0);
  expect(JSON.parse(out.mock.calls.join('')).repo).toBe(dir);
});

it("a name can't write to your terminal from an error or a note either", () => {
  const esc = String.fromCharCode(27);
  // The repository's folder, and a file in it that is there and can't be read.
  const named = join(dir, `shop${esc}[31m`);
  const workflow = `.github/workflows/${esc}[31mci.yml`;
  mkdirSync(dirname(join(named, workflow)), { recursive: true });
  writeFileSync(join(named, 'package.json'), '{}');
  git(named, ['init', '-q']);
  const shown = `${dir}/shop?[31m`;

  expect(run(named).out).toContain(`Readiness of ${shown}: Level 1`);
  rmSync(paths().dir, { recursive: true, force: true });
  writeFileSync(paths().dir, ''); // nothing can be kept: a note names the repository
  const { out, err } = run(named, '--json');
  expect(err).not.toContain(esc);
  expect(err).toContain(`blockodile: the kept readiness of ${shown} couldn't be read`);
  expect(JSON.parse(out).note).not.toContain(esc);

  writeFileSync(join(named, workflow), 'steps: []\n');
  chmodSync(join(named, workflow), 0);
  const refused = run(named);
  expect([refused.code, refused.out, refused.err]).toEqual([
    1,
    '',
    "blockodile: can't read .github/workflows/?[31mci.yml: EACCES\n",
  ]);
});

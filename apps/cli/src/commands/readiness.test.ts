import { DateTime, Settings } from 'luxon';
import {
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
import { join } from 'node:path';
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

it("a kept file that can't be read starts again instead of failing", () => {
  json(dir);
  const folder = join(paths().dir, 'readiness');
  writeFileSync(join(folder, readdirSync(folder)[0]!), '{"last":{"level":"two"}}');
  expect(json(dir, '--last')).toMatchObject({ level: 1, history: [{ level: 1 }] });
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

it('an option it does not know is refused with its usage', () => {
  const { code, err } = run(dir, '--fix');
  expect(code).toBe(1);
  expect(err).toContain('usage: blockodile readiness [<folder>] [--json] [--last]');
});

it('blockodile readiness runs it', async () => {
  const out = vi.spyOn(process.stdout, 'write').mockImplementation(() => true);
  expect(await main(['readiness', dir, '--json'])).toBe(0);
  expect(JSON.parse(out.mock.calls.join('')).repo).toBe(dir);
});

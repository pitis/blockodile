import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { call } from './rust.js';
import { git } from './setup.js';

type Rate = { passed: number; total: number };
type Criterion = {
  id: string;
  name: string;
  level: number;
  pillar: string;
  result: 'passed' | 'failed' | 'n/a';
  reason: string;
  fix?: string;
  count?: [number, number];
};
type Next = { level: number; name: string; need: number; criteria: string[]; why?: string };
type Score = Rate & {
  level: number;
  name: string;
  apps: string[];
  levels: (Rate & { level: number; name: string })[];
  pillars: (Rate & { pillar: string })[];
  criteria: Criterion[];
  next: Next | null;
};
/** `ledger`: the engine's record of its runs. */
const scoreRepository = (dir: string, { ledger = '' }: { ledger?: string } = {}): Score =>
  call('scoreRepository', dir, ledger);
const repositoryTop = (dir: string): string => call('repositoryTop', dir);
const LEVELS = ['Functional', 'Documented', 'Standardized', 'Optimized', 'Autonomous'];
const PILLARS = [
  'Style and validation',
  'Build system',
  'Testing',
  'Documentation',
  'Development environment',
  'Debugging and observability',
  'Security',
  'Task discovery',
  'Product and experimentation',
];
/** The most of a file that is read. */
const READ_CAP = 1024 * 1024;
const processPaths = [
  'development',
  'pull-request',
  'review',
  'testing',
  'release',
  'documentation',
].map((name) => `processes/${name}.md`);

const made: string[] = [];
afterEach(() => {
  for (const dir of made.splice(0)) rmSync(dir, { recursive: true, force: true });
});

type Files = Record<string, string>;

/** A scratch repository holding `files`. */
function repo(files: Files): string {
  const dir = mkdtempSync(join(tmpdir(), 'blockodile-readiness-'));
  made.push(dir);
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), body);
  }
  git(dir, ['init', '-q']);
  return dir;
}

const one = (files: Files, id: string, ledger?: string) =>
  scoreRepository(repo(files), { ledger }).criteria.find((c) => c.id === id)!;

const JS = { 'package.json': '{"name":"x"}' };
const CI = { '.github/workflows/ci.yml': 'steps:\n  - run: pnpm test\n' };

/** Each criterion's item, in a JavaScript repository that has nothing else. */
const ITEMS: [id: string, item: Files][] = [
  ['readme', { 'README.md': '# x' }],
  ['lint', { 'eslint.config.js': '' }],
  ['types', { 'tsconfig.json': '{}' }],
  ['unit-tests', { 'src/sum.test.ts': '' }],
  ['lockfile', { 'pnpm-lock.yaml': '' }],
  ['gitignore', { '.gitignore': 'dist\n' }],
  ['agent-instructions', { 'AGENTS.md': 'Run pnpm test.' }],
  ['readme-commands', { 'README.md': '# x\n\n```sh\npnpm test\n```\n' }],
  ['pre-commit', { '.husky/pre-commit': 'pnpm lint\n' }],
  ['format', { 'prettier.config.mjs': '' }],
  ['runtime-pinned', { '.nvmrc': '24\n' }],
  ['issue-templates', { '.github/ISSUE_TEMPLATE/bug.yml': 'name: Bug\n' }],
  ['ci', CI],
  ['integration-tests', { 'e2e/login.spec.ts': '' }],
  ['secret-scanning', { '.gitleaks.toml': '' }],
  ['dependency-updates', { '.github/dependabot.yml': 'version: 2\n' }],
  ['pr-template', { '.github/pull_request_template.md': '## What\n' }],
  ['codeowners', { '.github/CODEOWNERS': '* @someone\n' }],
  ['dev-environment', { '.devcontainer/devcontainer.json': '{}' }],
  ['logging', { 'package.json': '{"dependencies":{"pino":"^9"}}' }],
  ['ci-cache', { '.github/workflows/ci.yml': 'steps:\n  - uses: actions/cache@v4\n' }],
  ['flaky-tests', { 'vitest.config.ts': 'export default { test: { retry: 2 } }' }],
  ['coverage', { 'codecov.yml': '' }],
  ['error-tracking', { 'package.json': '{"dependencies":{"@sentry/node":"^9"}}' }],
  ['feature-flags', { 'package.json': '{"dependencies":{"@openfeature/server-sdk":"^1"}}' }],
  [
    'project-processes',
    {
      '.blockodile/config.json': '{}',
      ...Object.fromEntries(processPaths.map((p) => ['.blockodile/' + p, 'Check it'])),
    },
  ],
  ['analytics', { 'package.json': '{"dependencies":{"posthog-node":"^5"}}' }],
];

const passing = (score: Score) =>
  score.criteria.filter((c) => c.result === 'passed').map((c) => c.id);
const result = (score: Score, id: string) => score.criteria.find((c) => c.id === id)!.result;
/** The criteria an item passes beside its own: a README with commands is a README, a CI that caches is a CI. */
const ALSO: Record<string, string[]> = { 'readme-commands': ['readme'], 'ci-cache': ['ci'] };

describe('each criterion, without its item and with it', () => {
  it.each(ITEMS)('%s', (id, item) => {
    const without = one(JS, id);
    expect([without.result, without.count]).toEqual(['failed', [0, 1]]);
    expect(without.reason).not.toBe('');
    expect(without.fix).toBeTruthy();
    const score = scoreRepository(repo({ ...JS, ...item }));
    const withIt = score.criteria.find((c) => c.id === id)!;
    expect([withIt.result, withIt.count, withIt.fix]).toEqual(['passed', [1, 1], undefined]);
    expect(withIt.reason).not.toBe('');
    // No criterion passes on another's evidence, but the two that need the other's file.
    expect(passing(score)).toEqual([...(ALSO[id] ?? []), id]);
  });

  it('every criterion but the runs one is in that list, on a level and a pillar', () => {
    const { criteria } = scoreRepository(repo(JS));
    expect(criteria.map((c) => c.id).sort()).toEqual(
      [...ITEMS.map(([id]) => id), 'agent-runs'].sort(),
    );
    for (const c of criteria) {
      expect(c.level).toBeGreaterThanOrEqual(1);
      expect(c.level).toBeLessThanOrEqual(5);
      expect(PILLARS).toContain(c.pillar);
    }
    // Nine pillars, each with something to check; five levels, each with something to pass.
    expect(new Set(criteria.map((c) => c.pillar)).size).toBe(9);
    expect(new Set(criteria.map((c) => c.level)).size).toBe(5);
  });
});

/** Per language: the bare project, then one with every per-app item. */
const LANGUAGES: [name: string, bare: Files, full: Files][] = [
  [
    'JavaScript/TypeScript',
    JS,
    {
      'package.json':
        '{"engines":{"node":">=24"},"devDependencies":{"eslint":"^10","typescript":"~6","prettier":"^3","pino":"^9"}}',
      'pnpm-lock.yaml': '',
      'src/a.test.ts': '',
    },
  ],
  [
    'Python',
    { 'pyproject.toml': '[project]\nname = "x"\n' },
    {
      'pyproject.toml': '[project]\nrequires-python = ">=3.12"\n[tool.ruff]\n[tool.mypy]\n',
      'uv.lock': '',
      'tests/test_a.py': '',
      'x/a.py': 'import logging\n',
    },
  ],
  [
    'Rust',
    { 'Cargo.toml': '[package]\nname = "x"\n', 'src/main.rs': 'fn main() {}\n' },
    {
      'Cargo.toml':
        '[package]\nname = "x"\nrust-version = "1.90"\n[dependencies]\ntracing = "0.1"\n',
      'Cargo.lock': '',
      'rustfmt.toml': '',
      'clippy.toml': '',
      'src/main.rs': 'fn main() {}\n#[cfg(test)]\nmod tests {}\n',
    },
  ],
  [
    'Go',
    { 'go.mod': 'module x\n', 'main.go': 'package main\n' },
    {
      'go.mod': 'module x\n\ngo 1.25\n',
      '.golangci.yml': '',
      'main.go': 'package main\nimport "log/slog"\n',
      'main_test.go': '',
    },
  ],
  [
    'Java',
    { 'pom.xml': '<project></project>' },
    {
      'pom.xml':
        '<project><maven.compiler.release>21</maven.compiler.release>checkstyle spotless slf4j</project>',
      mvnw: '',
      'src/test/java/ATest.java': '',
    },
  ],
  [
    'Ruby',
    { Gemfile: 'source "https://rubygems.org"\n' },
    {
      Gemfile: 'ruby "3.4.0"\ngem "rubocop"\ngem "sorbet"\ngem "lograge"\n',
      'Gemfile.lock': '',
      'spec/a_spec.rb': '',
    },
  ],
];
const PER_APP = ['lint', 'types', 'unit-tests', 'lockfile', 'format', 'runtime-pinned', 'logging'];
/** What the language itself brings: a compiler that checks types, a module file that pins versions. */
const BUILT_IN: Record<string, string[]> = {
  Rust: ['types'],
  Go: ['types', 'lockfile'],
  Java: ['types'],
};

describe('each language', () => {
  it.each(LANGUAGES)('%s: bare, then with every item', (name, bare, full) => {
    const results = (files: Files) => {
      const { criteria } = scoreRepository(repo(files));
      return PER_APP.filter((id) => criteria.find((c) => c.id === id)!.result === 'passed');
    };
    expect(results(bare)).toEqual(BUILT_IN[name] ?? []);
    expect(results(full)).toEqual(PER_APP);
  });

  it('a repository in none of them: its per-app criteria are not applicable, never a guess', () => {
    const { criteria, apps } = scoreRepository(repo({ 'notes.txt': 'hello' }));
    expect(apps).toEqual([]);
    for (const id of PER_APP) {
      const c = criteria.find((x) => x.id === id)!;
      expect([c.result, c.count, c.fix]).toEqual(['n/a', undefined, undefined]);
      expect(c.reason).toMatch(/JavaScript\/TypeScript, Python, Rust, Go, Java or Ruby/);
    }
  });
});

describe('a monorepo', () => {
  const files = {
    'package.json': '{"workspaces":["apps/*"]}',
    'eslint.config.js': '',
    'apps/web/package.json': '{}',
    'apps/web/src/a.test.ts': '',
    'apps/api/package.json': '{}',
    'apps/desktop/Cargo.toml': '[package]\nname = "d"\n',
    'apps/desktop/src/main.rs': '#[test]\nfn t() {}\n',
  };

  it('its apps are the folders with a manifest, not the workspace root', () => {
    expect(scoreRepository(repo(files)).apps).toEqual(['apps/api', 'apps/desktop', 'apps/web']);
  });

  it('a criterion checked per app shows its count and names the apps that fail', () => {
    const tests = one(files, 'unit-tests');
    expect([tests.result, tests.count]).toEqual(['failed', [2, 3]]);
    expect(tests.reason).toBe('Missing in apps/api');
    expect(tests.fix).toMatch(/test/i);
  });

  it("the root's config covers its apps, and each language has its own fix", () => {
    const lint = one(files, 'lint');
    expect([lint.result, lint.count]).toEqual(['failed', [2, 3]]);
    expect(lint.reason).toBe('Missing in apps/desktop');
    expect(lint.fix).toMatch(/clippy/i);
  });

  it('a root with code of its own beside other folders is an app too', () => {
    const { apps } = scoreRepository(
      repo({ 'pyproject.toml': '[project]\n', 'frontend/package.json': '{}' }),
    );
    expect(apps).toEqual(['.', 'frontend']);
  });

  it("fixtures, examples and what git ignores aren't apps", () => {
    const { apps } = scoreRepository(
      repo({
        ...JS,
        '.gitignore': 'node_modules\n',
        'node_modules/dep/package.json': '{}',
        'test/fixtures/package.json': '{}',
        'examples/package.json': '{}',
      }),
    );
    expect(apps).toEqual(['.']);
  });
});

/** A repository passing `n` of level 1's six criteria, in their order. */
function levelOne(n: number): Files {
  const items = ITEMS.slice(0, 6).map(([, item]) => item);
  return Object.assign({}, JS, ...items.slice(0, n));
}

it("a library that retries requests, or a debugging tool, isn't flaky-test detection or feature flags", () => {
  const files = {
    'package.json': '{"dependencies":{"p-retry":"^6","react-native-flipper":"^0.2"}}',
  };
  expect(one(files, 'flaky-tests').result).toBe('failed');
  expect(one(files, 'feature-flags').result).toBe('failed');
  expect(one({ Gemfile: 'gem "flipper"\n' }, 'feature-flags').result).toBe('passed');
});

describe('the level', () => {
  it('everyone starts at 1', () => {
    const s = scoreRepository(repo(JS));
    expect([s.level, s.name, s.passed, s.total]).toEqual([1, 'Functional', 0, 27]);
    expect(s.levels.map((l) => l.name)).toEqual([...LEVELS]);
  });

  it("the next is reached at 80% of a level's criteria, not under", () => {
    // 4 of 6 is 67%, 5 of 6 is 83%.
    expect(scoreRepository(repo(levelOne(4))).level).toBe(1);
    expect(scoreRepository(repo(levelOne(5))).level).toBe(2);
  });

  it("a level isn't skipped: level 3's items don't count while level 2's are missing", () => {
    const three = Object.assign({}, ...ITEMS.slice(12, 20).map(([, item]) => item));
    const s = scoreRepository(repo({ ...levelOne(6), ...three }));
    expect(s.level).toBe(2);
    expect(s.levels[2]).toEqual({ level: 3, name: 'Standardized', passed: 8, total: 8 });
  });

  it('the progress is the share of all criteria passing, and each pillar has its own', () => {
    const s = scoreRepository(repo(levelOne(6)));
    expect([s.passed, s.total]).toEqual([6, 27]);
    expect(s.pillars.find((p) => p.pillar === 'Style and validation')).toEqual({
      pillar: 'Style and validation',
      passed: 2,
      total: 4,
    });
    expect(s.pillars.map((p) => p.pillar)).toEqual([...PILLARS]);
  });

  it("what would reach the next level: the current level's failing criteria, three at most", () => {
    const s = scoreRepository(repo(levelOne(2)));
    expect(s.next).toEqual({
      level: 2,
      name: 'Documented',
      need: 3,
      criteria: ['types', 'unit-tests', 'lockfile'],
    });
  });

  it('the same repository always gets the same score', () => {
    const dir = repo(levelOne(5));
    expect(scoreRepository(dir)).toEqual(scoreRepository(dir));
  });

  it("a file deleted but not committed isn't counted", () => {
    const dir = repo({ ...JS, 'README.md': '# x' });
    git(dir, ['add', '.']);
    rmSync(join(dir, 'README.md'));
    expect(scoreRepository(dir).criteria.find((c) => c.id === 'readme')!.result).toBe('failed');
  });

  it("a folder that isn't a repository is refused", () => {
    const dir = mkdtempSync(join(tmpdir(), 'blockodile-readiness-'));
    made.push(dir);
    expect(() => scoreRepository(dir)).toThrow(/isn't a git repository/);
  });
});

describe("the agent's own runs", () => {
  const run = (project: string, status: string) =>
    JSON.stringify({ id: 'a', project, kind: 'ticket', status });
  function ledger(lines: string[]): string {
    const dir = mkdtempSync(join(tmpdir(), 'blockodile-readiness-state-'));
    made.push(dir);
    writeFileSync(join(dir, 'usage.jsonl'), lines.join('\n') + '\n');
    return join(dir, 'usage.jsonl');
  }
  function withOrigin(url: string): string {
    const dir = repo(JS);
    git(dir, ['remote', 'add', 'origin', url]);
    return dir;
  }
  const runs = (dir: string, file?: string) =>
    scoreRepository(dir, { ledger: file }).criteria.find((c) => c.id === 'agent-runs')!;

  it('not applicable with no record, no origin, or no run there yet', () => {
    expect(runs(withOrigin('git@github.com:acme/shop.git')).result).toBe('n/a');
    const file = ledger([run('acme/other', 'done')]);
    expect(runs(repo(JS), file).result).toBe('n/a');
    const none = runs(withOrigin('git@github.com:acme/shop.git'), file);
    expect([none.result, none.reason]).toEqual([
      'n/a',
      'No run recorded for acme/shop (1 recorded, for other projects)',
    ]);
    expect(scoreRepository(repo(JS), { ledger: file }).total).toBe(27);
  });

  it('passes when 80% of its last 10 there ended done', () => {
    const lines = [
      ...Array.from({ length: 5 }, () => run('acme/shop', 'blocked')), // older than the last 10
      ...Array.from({ length: 8 }, () => run('acme/shop', 'done')),
      run('acme/shop', 'blocked'),
      'not json',
      run('acme/shop', 'cancelled'), // your own choice, and an API error, aren't the run's
      run('acme/shop', 'api-error'),
      run('acme/other', 'failed'),
      run('acme/shop', 'failed'),
    ];
    const c = runs(withOrigin('https://github.com/Acme/Shop.git'), ledger(lines));
    expect([c.result, c.reason]).toEqual(['passed', '8 of its last 10 runs ended done']);
  });

  it('fails under that, with what to do', () => {
    const lines = [run('acme/shop', 'done'), run('acme/shop', 'blocked')];
    const c = runs(withOrigin('ssh://git@github.com/acme/shop'), ledger(lines));
    expect([c.result, c.reason]).toEqual(['failed', '1 of its last 2 runs ended done']);
    expect(c.fix).toMatch(/blockodile tail/);
  });
});

// The repository is someone else's content: a cloned project.
describe('a repository that reaches outside itself, or is too big', () => {
  it('a link to a file outside it is never read: its criterion fails and its text is nowhere', () => {
    const outside = mkdtempSync(join(tmpdir(), 'blockodile-readiness-outside-'));
    made.push(outside);
    writeFileSync(join(outside, 'notes.md'), 'OUTSIDE-TEXT\n```sh\nmake\n```\n[tool.ruff]\n');
    const dir = repo(JS);
    symlinkSync(join(outside, 'notes.md'), join(dir, 'README.md'));
    symlinkSync(join(outside, 'notes.md'), join(dir, 'AGENTS.md'));
    const score = scoreRepository(dir);
    const result = (id: string) => score.criteria.find((c) => c.id === id)!.result;
    expect(['readme', 'readme-commands', 'agent-instructions'].map(result)).toEqual([
      'failed',
      'failed',
      'failed',
    ]);
    const reason = (id: string) => score.criteria.find((c) => c.id === id)!.reason;
    expect(['readme', 'readme-commands', 'agent-instructions'].map(reason)).toEqual([
      'README.md is a link: not read',
      'README.md is a link: not read',
      'AGENTS.md is a link: not read',
    ]);
    expect(JSON.stringify(score)).not.toContain('OUTSIDE-TEXT');
  });

  it("a linked manifest or config isn't read either, nor a folder", () => {
    const outside = mkdtempSync(join(tmpdir(), 'blockodile-readiness-outside-'));
    made.push(outside);
    writeFileSync(join(outside, 'package.json'), '{"devDependencies":{"eslint":"^10"}}');
    writeFileSync(join(outside, 'a.test.ts'), '');
    const dir = repo({ 'src/a.ts': '' });
    symlinkSync(join(outside, 'package.json'), join(dir, 'package.json'));
    symlinkSync(outside, join(dir, 'tests'));
    mkdirSync(join(dir, 'README.md')); // a folder where a file is expected
    const score = scoreRepository(dir);
    const result = (id: string) => score.criteria.find((c) => c.id === id)!.result;
    expect(score.apps).toEqual([]);
    expect(['lint', 'unit-tests', 'readme'].map(result)).toEqual(['n/a', 'n/a', 'failed']);
  });

  it('a link to something endless returns at once', () => {
    const dir = repo(JS);
    symlinkSync('/dev/zero', join(dir, 'README.md'));
    symlinkSync('/dev/zero', join(dir, 'vitest.config.ts'));
    const score = scoreRepository(dir);
    expect(score.criteria.find((c) => c.id === 'readme')!.result).toBe('failed');
    expect(score.criteria.find((c) => c.id === 'flaky-tests')!.result).toBe('failed');
  });

  it('no more of a file is read than the cap', () => {
    const fence = '\n```sh\nmake\n```\n';
    const commands = (readme: string) =>
      one({ ...JS, 'README.md': readme }, 'readme-commands').result;
    expect(commands('# x\n' + 'a'.repeat(READ_CAP - 100) + fence)).toBe('passed');
    expect(commands('# x\n' + 'a'.repeat(READ_CAP) + fence)).toBe('failed');
  });

  it("node_modules and build output aren't looked into, even where git doesn't ignore them", () => {
    const score = scoreRepository(
      repo({
        ...JS,
        'node_modules/dep/package.json': '{}',
        'node_modules/dep/vitest.config.ts': 'export default { test: { retry: 2 } }',
        'dist/e2e/a.spec.ts': '',
        'target/debug/Cargo.toml': '[package]\n',
      }),
    );
    expect(score.apps).toEqual(['.']);
    const result = (id: string) => score.criteria.find((c) => c.id === id)!.result;
    expect(['flaky-tests', 'integration-tests'].map(result)).toEqual(['failed', 'failed']);
  });

  it("a file's name can't write to your terminal: control characters are taken out of a reason", () => {
    const esc = String.fromCharCode(27);
    const c = one({ ...JS, [`e2e/${esc}[31mred.spec.ts`]: '' }, 'integration-tests');
    expect(c.result).toBe('passed');
    expect(c.reason).toBe('e2e/?[31mred.spec.ts');
  });
});

/** Every criterion's item at once: all of levels 1 to 4. */
const FULL: Files = Object.assign({}, JS, ...ITEMS.map(([, item]) => item), {
  'package.json':
    '{"dependencies":{"pino":"^9","@sentry/node":"^9","@openfeature/server-sdk":"^1","posthog-node":"^5"}}',
});
/** `files` as acme/shop's repository, and a record of its runs ending as `statuses`. */
function shop(files: Files, statuses?: string[]): Score {
  const dir = repo(files);
  git(dir, ['remote', 'add', 'origin', 'git@github.com:acme/shop.git']);
  if (!statuses) return scoreRepository(dir);
  const state = mkdtempSync(join(tmpdir(), 'blockodile-readiness-state-'));
  made.push(state);
  const lines = statuses.map((status) => JSON.stringify({ project: 'acme/shop', status }));
  writeFileSync(join(state, 'usage.jsonl'), lines.join('\n') + '\n');
  return scoreRepository(dir, { ledger: join(state, 'usage.jsonl') });
}
const times = (n: number, status: string) => Array.from({ length: n }, () => status);

describe('the levels above 2', () => {
  it('levels 1 and 2 full and level 3 partly is Level 3, and what is next is level 3 failing', () => {
    const files = Object.assign({}, JS, ...ITEMS.slice(0, 14).map(([, item]) => item));
    const s = scoreRepository(repo(files));
    expect([s.level, s.name]).toEqual([3, 'Standardized']);
    expect(s.next).toEqual({
      level: 4,
      name: 'Optimized',
      need: 5,
      criteria: ['secret-scanning', 'dependency-updates', 'pr-template'],
    });
  });

  it("Level 5 needs the agent's own runs: every item, and its runs not applicable, is Level 4", () => {
    const s = shop(FULL);
    expect(s.levels.slice(0, 4).map((l) => [l.passed, l.total])).toEqual([
      [6, 6],
      [6, 6],
      [8, 8],
      [7, 7],
    ]);
    expect([s.level, s.name]).toEqual([4, 'Optimized']);
    expect(s.next).toEqual({
      level: 5,
      name: 'Autonomous',
      need: 1,
      criteria: ['agent-runs'],
      why: "the agent has to have run here: No record of the agent's runs on this Mac",
    });
  });

  it('every item and 8 of its last 10 runs done is Level 5, with nothing next', () => {
    const s = shop(FULL, [...times(8, 'done'), ...times(2, 'blocked')]);
    expect([s.level, s.name, s.next]).toEqual([5, 'Autonomous', null]);
    expect([s.passed, s.total]).toEqual([28, 28]);
  });

  it('7 of 10 is under 80%: the criterion fails and the repository stays at Level 4', () => {
    const s = shop(FULL, [...times(7, 'done'), ...times(3, 'blocked')]);
    expect(result(s, 'agent-runs')).toBe('failed');
    expect(s.level).toBe(4);
    expect(s.next).toMatchObject({
      level: 5,
      criteria: ['agent-runs'],
      why: "the agent's runs here have to end done: 7 of its last 10 runs ended done",
    });
  });

  it("runs that end done don't lift a repository whose level 4 is missing", () => {
    const files = Object.assign({}, JS, ...ITEMS.slice(0, 20).map(([, item]) => item));
    const s = shop(files, times(10, 'done'));
    expect(s.level).toBe(4);
    expect(s.next).toMatchObject({ level: 5, need: 6 });
    expect(s.next).not.toHaveProperty('why');
  });

  it("what doesn't apply at a level isn't counted in it", () => {
    const s = scoreRepository(repo({ 'notes.txt': 'hello', 'README.md': '# x', '.gitignore': '' }));
    expect(s.level).toBe(2);
    expect(s.levels[0]).toEqual({ level: 1, name: 'Functional', passed: 2, total: 2 });
    expect(s.levels[4]!.total).toBe(0);
  });
});

describe('the folder asked for', () => {
  it('a folder inside a repository is scored as the repository', () => {
    const dir = repo({
      ...JS,
      'README.md': '# x',
      '.gitignore': '',
      'apps/api/package.json': '{}',
    });
    const inside = scoreRepository(join(dir, 'apps/api'));
    expect(result(inside, 'readme')).toBe('passed');
    expect(inside).toEqual(scoreRepository(dir));
    expect(repositoryTop(join(dir, 'apps/api'))).toBe(realpathSync.native(dir));
  });

  it("GIT_DIR naming another folder, as in a git hook, doesn't change the score", () => {
    const dir = repo({ ...JS, 'README.md': '# x' });
    const score = scoreRepository(dir);
    const other = mkdtempSync(join(tmpdir(), 'blockodile-readiness-other-'));
    made.push(other);
    process.env.GIT_DIR = other;
    try {
      expect(scoreRepository(dir)).toEqual(score);
    } finally {
      delete process.env.GIT_DIR;
    }
  });

  it("the repository's own config can't make git run a program of its own", () => {
    const dir = repo(JS);
    const marker = `${dir}-ran`;
    made.push(marker);
    const program = join(dir, '.git', 'run-me.sh');
    writeFileSync(program, `#!/bin/sh\ntouch '${marker}'\n`, { mode: 0o755 });
    git(dir, ['config', 'core.fsmonitor', program]);
    scoreRepository(dir);
    expect(existsSync(marker)).toBe(false);
  });

  it('what git ignores is not looked into', () => {
    const s = scoreRepository(
      repo({
        ...JS,
        '.gitignore': 'generated/\n',
        'generated/package.json': '{}',
        'generated/e2e/a.spec.ts': '',
      }),
    );
    expect(s.apps).toEqual(['.']);
    expect(result(s, 'integration-tests')).toBe('failed');
  });

  it('without git on the PATH it says so', () => {
    const dir = repo(JS);
    const path = process.env.PATH;
    process.env.PATH = join(dir, 'nowhere');
    try {
      expect(() => scoreRepository(dir)).toThrow("git isn't on your PATH");
    } finally {
      process.env.PATH = path;
    }
  });

  it("a broken index is git's own error, not a count of files or a folder that isn't a repository", () => {
    const dir = repo(JS);
    git(dir, ['add', '.']);
    writeFileSync(join(dir, '.git', 'index'), 'not an index');
    let said = '';
    try {
      scoreRepository(dir);
    } catch (e) {
      said = (e as Error).message;
    }
    expect(said).toMatch(/index/i);
    expect(said).not.toMatch(/has over|isn't a git repository/);
  });

  it('a file it may not read is a refusal, not a missing item', () => {
    const dir = repo({ ...JS, 'README.md': '# x' });
    chmodSync(join(dir, 'README.md'), 0);
    expect(() => scoreRepository(dir)).toThrow("can't read README.md: EACCES");
  });
});

describe('apps and their languages', () => {
  const apps = (files: Files) => scoreRepository(repo(files)).apps;

  it('the first language wins a folder: a Gemfile beside a package.json is Ruby', () => {
    expect(one({ Gemfile: '', 'package.json': '{}' }, 'lint').fix).toMatch(/RuboCop/);
  });

  it("a workspace's root isn't an app when it has apps, and is when it has none", () => {
    const web = { 'apps/web/package.json': '{}' };
    expect(apps({ ...JS, 'pnpm-workspace.yaml': 'packages:\n  - apps/*\n', ...web })).toEqual([
      'apps/web',
    ]);
    expect(
      apps({ 'Cargo.toml': '[workspace]\nmembers = ["crates/a"]\n', 'crates/a/Cargo.toml': '' }),
    ).toEqual(['crates/a']);
    // A Cargo package that is also a workspace has code of its own.
    expect(apps({ 'Cargo.toml': '[package]\n[workspace]\n', 'crates/a/Cargo.toml': '' })).toEqual([
      '.',
      'crates/a',
    ]);
    expect(apps({ 'package.json': '{"workspaces":["apps/*"]}' })).toEqual(['.']);
  });

  it('a manifest two folders down is an app, one three folders down is not', () => {
    expect(
      apps({ ...JS, 'apps/web/package.json': '{}', 'apps/web/demo/package.json': '{}' }),
    ).toEqual(['.', 'apps/web']);
  });

  it("a requirements.txt makes a Python app only beside Python: a Go repository's docs aren't one", () => {
    const go = { 'go.mod': 'module x\n', 'main.go': 'package main\n' };
    expect(apps({ ...go, 'docs/requirements.txt': 'sphinx\n' })).toEqual(['.']);
    expect(apps({ ...go, 'tools/requirements.txt': 'click\n', 'tools/run.py': '' })).toEqual([
      '.',
      'tools',
    ]);
  });

  it('a requirements.txt is a lockfile only when every line of it pins', () => {
    const lock = (requirements: string) =>
      one({ 'app.py': '', 'requirements.txt': requirements }, 'lockfile').result;
    expect(lock('flask\nrequests>=2\n')).toBe('failed');
    expect(lock('flask==3.1.0\nrequests\n')).toBe('failed');
    expect(lock('# nothing yet\n')).toBe('failed');
    expect(
      lock('# web\n-r base.txt\nflask==3.1.0\nrequests==2.32.0 \\\n    --hash=sha256:abc\n'),
    ).toBe('passed');
  });

  it("Django's tests.py is unit tests", () => {
    const files = { 'manage.py': '', 'requirements.txt': '', 'shop/tests.py': '' };
    expect(one(files, 'unit-tests').result).toBe('passed');
  });

  it('a spec under an end-to-end folder is an integration test, not a unit test', () => {
    const s = scoreRepository(repo({ ...JS, 'e2e/login.spec.ts': '', 'playwright.config.ts': '' }));
    expect([result(s, 'integration-tests'), result(s, 'unit-tests')]).toEqual(['passed', 'failed']);
    const rust = { 'Cargo.toml': '[package]\n', 'src/main.rs': 'fn main() {}\n' };
    const r = scoreRepository(repo({ ...rust, 'tests/api.rs': '#[test]\nfn t() {}\n' }));
    expect([result(r, 'integration-tests'), result(r, 'unit-tests')]).toEqual(['passed', 'failed']);
  });

  it('the fix as written, applied, passes: a CI step, a hook', () => {
    const ci = (run: string) => ({ '.github/workflows/ci.yml': `steps:\n${run}` });
    const rust = scoreRepository(
      repo({
        'Cargo.toml': '[package]\n',
        'src/main.rs': 'fn main() {}\n',
        ...ci('  - run: cargo clippy -- -D warnings\n  - run: cargo fmt --check\n'),
      }),
    );
    expect([result(rust, 'lint'), result(rust, 'format')]).toEqual(['passed', 'passed']);
    const go = { 'go.mod': 'module x\n', 'main.go': 'package main\n' };
    expect(one({ ...go, ...ci('  - run: test -z "$(gofmt -l .)"\n') }, 'format').result).toBe(
      'passed',
    );
    const hook = {
      '.pre-commit-config.yaml': 'repos:\n  - repo: https://github.com/gitleaks/gitleaks\n',
    };
    expect(one({ ...JS, ...hook }, 'secret-scanning').result).toBe('passed');
    expect(
      one({ ...JS, ...ci('  - uses: trufflesecurity/trufflehog@main\n') }, 'secret-scanning')
        .result,
    ).toBe('passed');
  });

  it('an empty README is no README', () => {
    expect(one({ ...JS, 'README.md': ' \n' }, 'readme').result).toBe('failed');
  });

  it('the word flaky in a CI file is not flaky-test detection', () => {
    const files = { ...JS, '.github/workflows/ci.yml': '# skip the flaky e2e job\nsteps: []\n' };
    expect(one(files, 'flaky-tests').result).toBe('failed');
  });

  it("past an app's first 300 source files, not found says how far it looked", () => {
    const sources = Object.fromEntries(
      Array.from({ length: 301 }, (_, i) => [`pkg/m${String(i).padStart(3, '0')}.py`, '']),
    );
    const files = {
      'pyproject.toml': '[project]\n',
      ...sources,
      'pkg/m300.py': 'import logging\n',
    };
    expect(one(files, 'logging').reason).toBe('Not found in its first 300 source files');
    expect(one(files, 'lint').reason).toBe('Not found');
    const two = one({ ...files, 'web/package.json': '{}' }, 'logging');
    expect(two.reason).toBe('Missing in . (its first 300 source files), web');
  });

  it("a record of runs it can't read says so, instead of that there is none", () => {
    const dir = repo(JS);
    git(dir, ['remote', 'add', 'origin', 'git@github.com:acme/shop.git']);
    const runs = (ledger: string) =>
      scoreRepository(dir, { ledger }).criteria.find((c) => c.id === 'agent-runs')!;
    expect(runs(join(dir, 'none.jsonl')).reason).toBe("No record of the agent's runs on this Mac");
    expect([runs(dir).result, runs(dir).reason]).toEqual(['n/a', `Can't read ${dir}: EISDIR`]);
  });
});

describe('round 2 of the review', () => {
  const pass = (s: Score, ...ids: string[]) => ids.map((id) => result(s, id));
  const go = { 'go.mod': 'module x\n\ngo 1.24\n', 'main.go': 'package main\n' };

  it('a requirements.txt at the root with its code in a folder is a Python project', () => {
    const s = scoreRepository(
      repo({
        'requirements.txt': 'fastapi==0.110\n',
        'app/main.py': 'from fastapi import FastAPI\n',
        'app/test_main.py': 'def test_it(): pass\n',
      }),
    );
    expect(s.apps).toEqual(['.']);
    expect(pass(s, 'unit-tests', 'lockfile', 'lint')).toEqual(['passed', 'passed', 'failed']);
    expect(s.criteria.find((c) => c.id === 'lint')!.fix).toMatch(/Ruff/);
  });

  it("a Go repository's Read the Docs folder, with its conf.py, is not an app", () => {
    const s = scoreRepository(
      repo({
        ...go,
        'main_test.go': 'package main\n',
        'docs/conf.py': "project = 'x'\n",
        'docs/requirements.txt': 'sphinx\n',
      }),
    );
    expect(s.apps).toEqual(['.']);
    expect(pass(s, 'unit-tests', 'types')).toEqual(['passed', 'passed']);
  });

  it('an end-to-end package of a monorepo is left out of Unit tests: not counted, not failed', () => {
    const s = scoreRepository(
      repo({
        'package.json': '{}',
        'pnpm-workspace.yaml': 'packages:\n  - apps/*\n  - packages/*\n',
        'apps/web/package.json': '{}',
        'apps/web/src/a.test.ts': '',
        'packages/e2e/package.json': '{}',
        'packages/e2e/tests/login.spec.ts': '',
        'apps/web-e2e/package.json': '{}', // named after the app it tests
        'apps/web-e2e/src/login.spec.ts': '',
      }),
    );
    expect(s.apps).toEqual(['apps/web', 'apps/web-e2e', 'packages/e2e']);
    const unit = s.criteria.find((c) => c.id === 'unit-tests')!;
    expect([unit.result, unit.count, unit.reason]).toEqual([
      'passed',
      [1, 1],
      'apps/web/src/a.test.ts',
    ]);
    expect(result(s, 'integration-tests')).toBe('passed');
    // Every other per-app criterion still counts it.
    expect(s.criteria.find((c) => c.id === 'lint')!.count).toEqual([0, 3]);
  });

  it('with nothing but an end-to-end package, Unit tests is not applicable', () => {
    const unit = one({ 'e2e/package.json': '{}', 'e2e/login.spec.ts': '' }, 'unit-tests');
    expect([unit.result, unit.reason]).toEqual(['n/a', 'Only end-to-end tests found']);
  });

  it("Playwright's own layout is end-to-end: the specs beside its config, or under its testDir", () => {
    const beside = scoreRepository(
      repo({ ...JS, 'playwright.config.ts': 'export default {}', 'tests/example.spec.ts': '' }),
    );
    expect(pass(beside, 'unit-tests', 'integration-tests')).toEqual(['failed', 'passed']);
    const config = "export default defineConfig({ testDir: './browser/' })";
    const named = { ...JS, 'playwright.config.ts': config, 'browser/login.test.ts': '' };
    expect(pass(scoreRepository(repo(named)), 'unit-tests')).toEqual(['failed']);
    // A unit test beside them is still one: a spec outside testDir, a test beside the config.
    expect(one({ ...named, 'src/a.spec.ts': '' }, 'unit-tests').reason).toBe('src/a.spec.ts');
    const mixed = { ...JS, 'playwright.config.ts': '', 'tests/a.spec.ts': '', 'src/a.test.ts': '' };
    expect(one(mixed, 'unit-tests').reason).toBe('src/a.test.ts');
  });

  it('product code in a folder named integration is not a test folder', () => {
    const s = scoreRepository(
      repo({ ...JS, 'src/integration/slack.ts': '', 'src/integration/slack.test.ts': '' }),
    );
    expect(pass(s, 'unit-tests', 'integration-tests')).toEqual(['passed', 'failed']);
    // In a tests folder, or at an app's top, it is one.
    const workspace = {
      'package.json': '{"workspaces":["apps/*"]}',
      'apps/api/package.json': '{}',
    };
    for (const files of [
      { ...JS, 'tests/integration/api.test.ts': '' },
      { ...workspace, 'apps/api/integration/api.test.ts': '' },
    ])
      expect(pass(scoreRepository(repo(files)), 'unit-tests', 'integration-tests')).toEqual([
        'failed',
        'passed',
      ]);
  });

  it("git's error is its fatal line, not the hint that follows it", () => {
    const dir = repo(JS);
    const bin = mkdtempSync(join(tmpdir(), 'blockodile-readiness-bin-'));
    made.push(bin);
    const said = [
      "fatal: detected dubious ownership in repository at '/p/shop'",
      '',
      '\tgit config --global --add safe.directory /p/shop',
    ];
    const script = `#!/bin/sh\ncat >&2 <<'END'\n${said.join('\n')}\nEND\nexit 128\n`;
    writeFileSync(join(bin, 'git'), script, { mode: 0o755 });
    const path = process.env.PATH;
    process.env.PATH = `${bin}:/bin:/usr/bin`;
    try {
      expect(() => scoreRepository(dir)).toThrow(
        /^fatal: detected dubious ownership in repository at '\/p\/shop'$/,
      );
    } finally {
      process.env.PATH = path;
    }
  });
});

it('reports missing project processes and recognises the dedicated instructions', () => {
  const files = { ...JS, '.blockodile/instructions.md': 'Build with pnpm.' };
  expect(one(files, 'agent-instructions').result).toBe('passed');
  expect(one(files, 'project-processes').reason).toContain('review.md');
});

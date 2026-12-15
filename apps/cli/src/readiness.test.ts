import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { git, LEVELS, PILLARS, READ_CAP, scoreRepository } from './readiness.js';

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
  ['analytics', { 'package.json': '{"dependencies":{"posthog-node":"^5"}}' }],
];

describe('each criterion, without its item and with it', () => {
  it.each(ITEMS)('%s', (id, item) => {
    const without = one(JS, id);
    expect([without.result, without.count]).toEqual(['failed', [0, 1]]);
    expect(without.reason).not.toBe('');
    expect(without.fix).toBeTruthy();
    const withIt = one({ ...JS, ...item }, id);
    expect([withIt.result, withIt.count, withIt.fix]).toEqual(['passed', [1, 1], undefined]);
    expect(withIt.reason).not.toBe('');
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
    expect([s.level, s.name, s.passed, s.total]).toEqual([1, 'Functional', 0, 26]);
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
    expect([s.passed, s.total]).toEqual([6, 26]);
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
    expect([none.result, none.reason]).toEqual(['n/a', "The agent hasn't run in acme/shop yet"]);
    expect(scoreRepository(repo(JS), { ledger: file }).total).toBe(26);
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
    expect(READ_CAP).toBe(1024 * 1024);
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

  it('a repository with more files than it will list is refused, not half read', () => {
    const dir = repo({ ...JS, 'a.ts': '', 'b.ts': '' });
    expect(() => scoreRepository(dir, { maxFiles: 2 })).toThrow(/has over 2 files/);
    expect(scoreRepository(dir, { maxFiles: 3 }).apps).toEqual(['.']);
  });

  it('a repository with more to read than it will read is refused too', () => {
    const dir = repo({ ...JS, 'README.md': '# a readme\n', 'AGENTS.md': 'Run the tests.\n' });
    expect(() => scoreRepository(dir, { maxBytes: 5 })).toThrow(/has more than 5 bytes to read/);
    expect(scoreRepository(dir, { maxBytes: 1000 }).passed).toBe(2);
  });

  it("a file's name can't write to your terminal: control characters are taken out of a reason", () => {
    const esc = String.fromCharCode(27);
    const c = one({ ...JS, [`e2e/${esc}[31mred.spec.ts`]: '' }, 'integration-tests');
    expect(c.result).toBe('passed');
    expect(c.reason).toBe('e2e/?[31mred.spec.ts');
  });
});

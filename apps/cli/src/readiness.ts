import { spawnSync } from 'node:child_process';
import {
  closeSync,
  constants,
  fstatSync,
  lstatSync,
  openSync,
  readFileSync,
  readSync,
} from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';

/**
 * How ready a repository is for an agent (#36), read from its files alone: no model and no network,
 * so the same repository always gets the same score. Five levels, everyone at 1; the next is reached
 * by passing 80% of the current one's criteria. What the files can't answer is not applicable.
 */
export const LEVELS = [
  'Functional',
  'Documented',
  'Standardized',
  'Optimized',
  'Autonomous',
] as const;

export const PILLARS = [
  'Style and validation',
  'Build system',
  'Testing',
  'Documentation',
  'Development environment',
  'Debugging and observability',
  'Security',
  'Task discovery',
  'Product and experimentation',
] as const;
const Rate = z.object({ passed: z.number(), total: z.number() });
type Rate = z.infer<typeof Rate>;

const Criterion = z.object({
  id: z.string(),
  name: z.string(),
  level: z.number(),
  pillar: z.enum(PILLARS),
  result: z.enum(['passed', 'failed', 'n/a']),
  /** Why, in one line: what was found, or what is missing. */
  reason: z.string(),
  /** How to fix it, when it failed. */
  fix: z.string().optional(),
  /** How many of what it checks pass (a monorepo's apps, else 1), unless not applicable. */
  count: z.tuple([z.number(), z.number()]).optional(),
});
export type Criterion = z.infer<typeof Criterion>;

/** A schema, since a kept report is read back from a file (`commands/readiness.ts`). */
export const Score = Rate.extend({
  level: z.number(),
  name: z.string(),
  /** The folders checked one by one: each with a manifest, `.` the root. */
  apps: z.array(z.string()),
  levels: z.array(Rate.extend({ level: z.number(), name: z.string() })),
  pillars: z.array(Rate.extend({ pillar: z.enum(PILLARS) })),
  criteria: z.array(Criterion),
  /** What reaches the next level: how many more of this level's criteria, and up to three of them. */
  next: z
    .object({
      level: z.number(),
      name: z.string(),
      need: z.number(),
      criteria: z.array(z.string()),
    })
    .nullable(),
});
export type Score = z.infer<typeof Score>;

/**
 * `git -C dir`, whatever repository a git hook's environment names; undefined when it fails, takes
 * over a minute or says more than 64 MiB. The repository may be someone else's: its own config
 * can't name a program for git to run while it lists files (`core.fsmonitor`).
 */
export function git(dir: string, args: string[]): string | undefined {
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')),
  );
  const r = spawnSync('git', ['-C', dir, '-c', 'core.fsmonitor=false', ...args], {
    encoding: 'utf8',
    env,
    maxBuffer: 64 * 1024 * 1024,
    timeout: 60_000,
  });
  return r.status === 0 ? r.stdout : undefined;
}

/** Where to look for one item of an app. Any hit passes. */
type Probe = {
  /** A file at the top of the app's folder or of the repository. */
  file?: RegExp;
  /** A file anywhere in the app's folder, by its path from there. */
  own?: RegExp;
  /** Text in the language's manifest and config files (`conf`), the app's or the root's. */
  text?: RegExp;
  /** Text in what runs by itself: the Makefile, the root's scripts, the git hooks, the CI. */
  auto?: RegExp;
  /** Text in the app's source files. */
  src?: RegExp;
  /** The language brings it: why. */
  always?: string;
};

type Item = 'lint' | 'types' | 'tests' | 'lock' | 'format' | 'runtime' | 'log';

type Language = {
  manifest: RegExp;
  source: RegExp;
  conf: string[];
} & Record<Item, [probe: Probe, fix: string]>;

const COMPILED = { always: 'The compiler checks types' };

// The first whose manifest a folder holds is its language: a Rails app's package.json doesn't make it JavaScript.
const LANGUAGES: Record<string, Language> = {
  Rust: {
    manifest: /^Cargo\.toml$/,
    source: /\.rs$/,
    conf: ['Cargo.toml'],
    lint: [
      { file: /^\.?clippy\.toml$/, text: /^\[(workspace\.)?lints/m, auto: /clippy/ },
      'Run cargo clippy -- -D warnings in a hook or in CI',
    ],
    types: [COMPILED, ''],
    tests: [
      { own: /(^|\/)tests\/[^/]+\.rs$/, src: /#\[(cfg\(test\)|test|tokio::test)\]/ },
      'Add #[test] functions, run by cargo test',
    ],
    lock: [{ file: /^Cargo\.lock$/ }, 'Commit Cargo.lock'],
    format: [
      { file: /^\.?rustfmt\.toml$/, auto: /cargo fmt|rustfmt/ },
      'Run cargo fmt --check in a hook or in CI',
    ],
    runtime: [
      { file: /^rust-toolchain(\.toml)?$/, text: /^rust-version\s*=/m },
      'Add rust-toolchain.toml, or rust-version in Cargo.toml',
    ],
    log: [
      { text: /^(log|tracing|slog|env_logger)\b/m },
      'Log through the log or tracing crate, not println!',
    ],
  },
  Go: {
    manifest: /^go\.mod$/,
    source: /\.go$/,
    conf: ['go.mod'],
    lint: [
      { file: /^\.golangci\.(ya?ml|toml|json)$/, auto: /golangci-lint|go vet|staticcheck/ },
      'Add .golangci.yml, or run go vet in a hook or in CI',
    ],
    types: [COMPILED, ''],
    tests: [{ own: /_test\.go$/ }, 'Add _test.go files, run by go test ./...'],
    lock: [{ always: 'go.mod pins each version' }, ''],
    format: [
      { file: /^\.golangci\.(ya?ml|toml|json)$/, auto: /gofmt|gofumpt|goimports|go fmt/ },
      'Run gofmt -l in a hook or in CI',
    ],
    runtime: [{ text: /^(go|toolchain) \S+/m }, 'Add the go directive to go.mod'],
    log: [
      { src: /"log(\/slog)?"|go\.uber\.org\/zap|zerolog|logrus/ },
      'Log through log/slog, not fmt.Println',
    ],
  },
  Java: {
    manifest: /^(pom\.xml|build\.gradle(\.kts)?)$/,
    source: /\.(java|kt)$/,
    conf: ['pom.xml', 'build.gradle', 'build.gradle.kts'],
    lint: [
      {
        file: /^(checkstyle|pmd|detekt)\.(xml|yml)$/,
        text: /checkstyle|pmd|spotbugs|errorprone|detekt|ktlint/i,
      },
      'Add Checkstyle or SpotBugs to the build',
    ],
    types: [COMPILED, ''],
    tests: [{ own: /(^|\/)src\/test\/.+\.(java|kt)$/ }, 'Add tests under src/test'],
    lock: [
      { file: /^(gradle\.lockfile|gradlew|mvnw)$/ },
      'Commit the build wrapper (mvnw or gradlew), or gradle.lockfile',
    ],
    format: [
      { text: /spotless|google-java-format|ktlint|ktfmt/i },
      'Add Spotless to the build, with its check in a hook or in CI',
    ],
    runtime: [
      {
        file: /^(\.java-version|\.sdkmanrc|\.tool-versions)$/,
        text: /maven\.compiler\.(source|release)|<release>|sourceCompatibility|[tT]oolchain/,
      },
      'Name the Java version in the build (maven.compiler.release, or a Gradle toolchain)',
    ],
    log: [
      { text: /slf4j|log4j|logback/i, src: /java\.util\.logging|org\.slf4j/ },
      'Log through SLF4J, not System.out',
    ],
  },
  Ruby: {
    manifest: /^Gemfile$/,
    source: /\.rb$/,
    conf: ['Gemfile'],
    lint: [
      { file: /^\.(rubocop|standard)\.yml$/, text: /rubocop|standard/ },
      'Add RuboCop: the gem and a .rubocop.yml',
    ],
    types: [
      {
        file: /^(Steepfile|rbs_collection\.yaml)$/,
        own: /^sorbet\//,
        text: /sorbet|steep|\brbs\b/,
      },
      'Add Sorbet or Steep',
    ],
    tests: [
      { own: /(^|\/)(spec|test)\/.*_(spec|test)\.rb$/ },
      'Add specs under spec/ or tests under test/',
    ],
    lock: [{ file: /^Gemfile\.lock$/ }, 'Commit Gemfile.lock'],
    format: [
      { file: /^\.(rubocop|standard)\.yml$/, text: /rubocop|standard|rufo|syntax_tree/ },
      'Add RuboCop or Standard, which format too',
    ],
    runtime: [
      { file: /^(\.ruby-version|\.tool-versions)$/, text: /^ruby ['"]/m },
      'Add .ruby-version',
    ],
    log: [
      { text: /lograge|semantic_logger/, src: /Logger\.new|Rails\.logger|SemanticLogger/ },
      'Log through Logger, not puts',
    ],
  },
  Python: {
    manifest: /^(pyproject\.toml|setup\.py|requirements\.txt|Pipfile)$/,
    source: /\.py$/,
    conf: [
      'pyproject.toml',
      'setup.cfg',
      'tox.ini',
      'setup.py',
      'requirements.txt',
      'requirements-dev.txt',
      'Pipfile',
    ],
    lint: [
      {
        file: /^(\.?ruff\.toml|\.flake8|\.?pylintrc)$/,
        text: /\[tool\.(ruff|pylint|flake8)|\[flake8\]|^(ruff|flake8|pylint)\b/m,
      },
      'Add Ruff: [tool.ruff] in pyproject.toml',
    ],
    types: [
      {
        file: /^(\.?mypy\.ini|pyrightconfig\.json)$/,
        text: /\[tool\.(mypy|pyright|ty)\b|\[mypy\]|^(mypy|pyright)\b/m,
      },
      'Add mypy or Pyright: [tool.mypy] in pyproject.toml',
    ],
    tests: [
      { own: /(^|\/)(test_[^/]*|[^/]*_test)\.py$|(^|\/)tests?\/[^/]+\.py$/ },
      'Add tests/test_*.py, run by pytest',
    ],
    lock: [
      { file: /^(uv\.lock|poetry\.lock|Pipfile\.lock|pdm\.lock|requirements\.txt)$/ },
      'Commit a lockfile (uv.lock, poetry.lock) or a pinned requirements.txt',
    ],
    format: [
      {
        file: /^(\.?ruff\.toml|\.style\.yapf)$/,
        text: /\[tool\.(ruff|black|yapf)|^(ruff|black|yapf)\b/m,
      },
      'Add Ruff or Black: [tool.ruff] in pyproject.toml',
    ],
    runtime: [
      {
        file: /^(\.python-version|\.tool-versions|runtime\.txt)$/,
        text: /requires-python|python_requires/,
      },
      'Add requires-python to pyproject.toml, or .python-version',
    ],
    log: [
      { src: /^[ \t]*(import|from)[ \t]+(logging|structlog|loguru)\b/m },
      'Log through logging, not print',
    ],
  },
  'JavaScript/TypeScript': {
    manifest: /^package\.json$/,
    source: /\.[cm]?[jt]sx?$/,
    conf: ['package.json'],
    lint: [
      {
        file: /^(eslint\.config\.\w+|\.eslintrc(\.\w+)?|biome\.jsonc?|\.oxlintrc\.json)$/,
        text: /"(eslint|@biomejs\/biome|oxlint|standard|xo)"\s*:|"eslintConfig"/,
      },
      'Add ESLint: the package and an eslint.config.js',
    ],
    types: [
      { file: /^(tsconfig(\.\w+)?|jsconfig)\.json$/, text: /"(typescript|flow-bin)"\s*:/ },
      'Add TypeScript: the package and a tsconfig.json',
    ],
    tests: [
      {
        own: /(\.|\/)(test|spec)\.[cm]?[jt]sx?$|(^|\/)(__tests__|tests?)\/.+\.[cm]?[jt]sx?$/,
      },
      'Add *.test.ts files and a test script that runs them',
    ],
    lock: [
      {
        file: /^(pnpm-lock\.yaml|package-lock\.json|npm-shrinkwrap\.json|yarn\.lock|bun\.lockb?)$/,
      },
      'Commit the lockfile (pnpm-lock.yaml, package-lock.json or yarn.lock)',
    ],
    format: [
      {
        file: /^(\.prettierrc(\.\w+)?|prettier\.config\.\w+|biome\.jsonc?|dprint\.json)$/,
        text: /"(prettier|@biomejs\/biome|dprint)"\s*:/,
      },
      'Add Prettier: the package and a prettier.config.mjs',
    ],
    runtime: [
      {
        file: /^(\.nvmrc|\.node-version|\.tool-versions)$/,
        text: /"(engines|volta|packageManager)"\s*:/,
      },
      'Add .nvmrc, or engines in package.json',
    ],
    log: [
      { text: /"(pino|winston|bunyan|loglevel|consola|log4js|tslog)"\s*:/ },
      'Log through a logging library (pino), not console.log',
    ],
  },
};
const LANGUAGE_NAMES = 'JavaScript/TypeScript, Python, Rust, Go, Java or Ruby';

/** Folders that hold other projects' manifests: fixtures and examples, not this repository's apps. */
const NOT_AN_APP = /(^|\/)(tests?|fixtures|testdata|examples?|vendor|third_party)\//;
// shortcut: an app is a manifest at most two folders down (apps/web), not a workspace's own list; read
// pnpm-workspace.yaml, Cargo's members and go.work when a project nests them deeper.
const APP_DEPTH = 3;
// shortcut: an app's first 300 source files are read, in path order; index them if a criterion ever
// needs every file of a large app.
const SOURCES_READ = 300;
/** The most of any file that is read: a config file, a README or a workflow is far smaller. */
export const READ_CAP = 1024 * 1024;
const buffer = Buffer.alloc(READ_CAP);
/** The most files a repository may list, and the most bytes read of them all: past either, it is
 * refused instead of half read. Many files at the cap would otherwise take minutes and the memory. */
const MAX_FILES = 100_000;
const MAX_BYTES = 256 * READ_CAP;
/** Never looked into, even where git doesn't ignore them: dependencies and build output. */
const SKIPPED = /(^|\/)(node_modules|\.git|dist|build|target|\.next|\.venv|venv|__pycache__)\//;

/** A plain file: not a link (it may point outside the repository, or at /dev/zero), a folder or a pipe. */
function plain(path: string): boolean {
  try {
    return lstatSync(path).isFile();
  } catch {
    return false; // deleted, not committed yet
  }
}

type App = { dir: string; language: Language; files: string[] };

const CI =
  /^(\.github\/workflows\/[^/]+\.ya?ml|\.gitlab-ci\.yml|\.circleci\/config\.yml|Jenkinsfile|azure-pipelines\.yml|bitbucket-pipelines\.yml|\.buildkite\/pipeline\.ya?ml|\.travis\.yml)$/;
const HOOKS =
  /^(\.husky\/[^/_][^/]*|\.pre-commit-config\.ya?ml|\.?lefthook\.ya?ml|\.githooks\/[^/]+|\.overcommit\.yml)$/;
const SCRIPTS = /^([Mm]akefile|[Jj]ustfile|Taskfile\.ya?ml|package\.json)$/;
/** Where a test runner's options live, at any depth. */
const TEST_CONFIG =
  /(^|\/)((vitest|jest|playwright|cypress)\.config\.\w+|pytest\.ini|pyproject\.toml|setup\.cfg|tox\.ini|nextest\.toml|pom\.xml|build\.gradle(\.kts)?|Gemfile|package\.json|\.rspec)$/;

const basename = (path: string) => path.slice(path.lastIndexOf('/') + 1);
const dirname = (path: string) => path.slice(0, Math.max(path.lastIndexOf('/'), 0));

class Repo {
  readonly files: string[];
  readonly apps: App[];
  private texts = new Map<string, string>();
  private readonly listed: Set<string>;
  private used = 0;

  constructor(
    readonly dir: string,
    readonly ledger?: string,
    maxFiles = MAX_FILES,
    private readonly maxBytes = MAX_BYTES,
  ) {
    if (git(dir, ['rev-parse', '--is-inside-work-tree'])?.trim() !== 'true')
      throw new Error(`${dir} isn't a git repository`);
    // What git tracks or would: never what it ignores, and never through a linked folder (git
    // lists the link, not what is behind it).
    const listed = git(dir, ['ls-files', '-z', '--cached', '--others', '--exclude-standard'])
      ?.split('\0')
      .filter((f) => f && !SKIPPED.test(f));
    if (!listed || listed.length > maxFiles)
      throw new Error(`${dir} has over ${maxFiles} files: name a folder inside it`);
    this.files = [...new Set(listed)].filter((f) => plain(join(dir, f))).sort();
    this.listed = new Set(this.files);
    this.apps = this.findApps();
  }

  /** A listed file's text, its first `READ_CAP` bytes; empty for any other path. */
  read(path: string): string {
    let text = this.texts.get(path);
    if (text === undefined) {
      text = '';
      if (this.listed.has(path)) {
        if (this.used >= this.maxBytes)
          throw new Error(
            `${this.dir} has more than ${this.maxBytes} bytes to read: name a folder inside it`,
          );
        try {
          // Not through a link put there since it was listed, and never waiting on a pipe.
          const flags = constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK;
          const fd = openSync(join(this.dir, path), flags);
          try {
            if (fstatSync(fd).isFile())
              text = buffer.toString('utf8', 0, readSync(fd, buffer, 0, READ_CAP, 0));
            this.used += Buffer.byteLength(text);
          } finally {
            closeSync(fd);
          }
        } catch {
          // gone since it was listed: as if it weren't there
        }
      }
      this.texts.set(path, text);
    }
    return text;
  }

  /** The first file matching `re` whose text matches `text`. */
  says(re: RegExp, text: RegExp): string | undefined {
    return this.files.find((f) => re.test(f) && text.test(this.read(f)));
  }

  private findApps(): App[] {
    const dirs = new Map<string, Language>();
    for (const language of Object.values(LANGUAGES))
      for (const f of this.files)
        if (
          language.manifest.test(basename(f)) &&
          f.split('/').length <= APP_DEPTH &&
          !NOT_AN_APP.test(f) &&
          !dirs.has(dirname(f))
        )
          dirs.set(dirname(f), language);
    // A workspace's root only holds its apps together.
    const workspace =
      this.files.includes('pnpm-workspace.yaml') ||
      /"workspaces"\s*:/.test(this.read('package.json')) ||
      (/^\[workspace\]/m.test(this.read('Cargo.toml')) &&
        !/^\[package\]/m.test(this.read('Cargo.toml')));
    if (workspace && dirs.size > 1) dirs.delete('');
    return [...dirs]
      .sort(([a], [b]) => (a < b ? -1 : 1))
      .map(([dir, language]) => ({
        dir,
        language,
        files: dir
          ? this.files.filter((f) => f.startsWith(dir + '/')).map((f) => f.slice(dir.length + 1))
          : this.files,
      }));
  }

  /** Where `probe` finds its item for `app`, or undefined. */
  find(app: App, probe: Probe): string | undefined {
    if (probe.always) return probe.always;
    const at = (path: string) => (app.dir ? `${app.dir}/${path}` : path);
    const top = (files: string[], re: RegExp) => files.find((f) => !f.includes('/') && re.test(f));
    if (probe.file) {
      const own = top(app.files, probe.file);
      const hit = own ? at(own) : top(this.files, probe.file);
      if (hit) return hit;
    }
    if (probe.own) {
      const hit = app.files.find((f) => probe.own!.test(f));
      if (hit) return at(hit);
    }
    if (probe.text) {
      const confs = app.language.conf.flatMap((c) => (app.dir ? [at(c), c] : [c]));
      const hit = confs.find((c) => probe.text!.test(this.read(c)));
      if (hit) return hit;
    }
    if (probe.auto) {
      const hit = this.files.find(
        (f) => (CI.test(f) || HOOKS.test(f) || SCRIPTS.test(f)) && probe.auto!.test(this.read(f)),
      );
      if (hit) return hit;
    }
    if (probe.src) {
      const sources = app.files.filter((f) => app.language.source.test(f)).slice(0, SOURCES_READ);
      const hit = sources.find((f) => probe.src!.test(this.read(at(f))));
      if (hit) return at(hit);
    }
    return undefined;
  }
}

type Outcome = Pick<Criterion, 'result' | 'reason' | 'fix' | 'count'>;
type Check = (repo: Repo) => Outcome;

/** Passes where `find` says where it is; else fails as `missing`, with `fix`. */
const has =
  (find: (repo: Repo) => string | undefined, missing: string, fix: string): Check =>
  (repo) => {
    const at = find(repo);
    return at
      ? { result: 'passed', reason: at, count: [1, 1] }
      : { result: 'failed', reason: missing, fix, count: [0, 1] };
  };

const file = (re: RegExp) => (repo: Repo) => repo.files.find((f) => re.test(f));

/** Checked in each app: passes when every one has it, and counts those that do. */
const perApp =
  (item: Item): Check =>
  (repo) => {
    const { apps } = repo;
    if (apps.length === 0) return { result: 'n/a', reason: `No ${LANGUAGE_NAMES} project found` };
    const found = apps.map((app) => repo.find(app, app.language[item][0]));
    const missing = apps.filter((_, i) => !found[i]);
    const count: [number, number] = [apps.length - missing.length, apps.length];
    if (missing.length === 0)
      return {
        result: 'passed',
        reason: apps.length === 1 ? found[0]! : `In all ${apps.length} apps`,
        count,
      };
    return {
      result: 'failed',
      reason:
        apps.length === 1
          ? 'Not found'
          : `Missing in ${missing.map((a) => a.dir || '.').join(', ')}`,
      fix: [...new Set(missing.map((app) => app.language[item][1]))].join('; '),
      count,
    };
  };

const README = /^readme(\.(md|rst|txt|adoc))?$/i;
const NO_CI = 'No CI configuration';

const RunLine = z.object({ project: z.string(), status: z.string() });

/** The engine's record of ended runs (`usage.jsonl`): this repository's last 10, 80% of them done. */
const agentRuns: Check = (repo) => {
  const na = (reason: string): Outcome => ({ result: 'n/a', reason });
  let lines: string[];
  try {
    lines = readFileSync(repo.ledger ?? '', 'utf8').split('\n');
  } catch {
    return na("No record of the agent's runs on this Mac");
  }
  const url = git(repo.dir, ['config', '--get', 'remote.origin.url'])?.trim() ?? '';
  const project = /[:/]([^/:]+\/[^/]+?)(?:\.git)?\/?$/.exec(url)?.[1];
  if (!project) return na('No origin remote to find its runs by');
  const runs = lines
    .flatMap((line) => {
      try {
        const run = RunLine.safeParse(JSON.parse(line));
        return run.success ? [run.data] : [];
      } catch {
        return []; // a line cut short
      }
    })
    // A run you cancelled and one an API error cut off say nothing of the repository.
    .filter(
      (run) =>
        run.project.toLowerCase() === project.toLowerCase() &&
        !['cancelled', 'api-error'].includes(run.status),
    )
    .slice(-10);
  if (runs.length === 0) return na(`The agent hasn't run in ${project} yet`);
  const done = runs.filter((run) => run.status === 'done').length;
  const reason = `${done} of its last ${runs.length} runs ended done`;
  return done * 5 >= runs.length * 4
    ? { result: 'passed', reason, count: [1, 1] }
    : {
        result: 'failed',
        reason,
        fix: 'Read why a run stopped (blockodile tail <id>) and put what it lacked in CLAUDE.md',
        count: [0, 1],
      };
};

/** Every criterion, in the order it is listed. */
const CRITERIA: (Pick<Criterion, 'id' | 'name' | 'level' | 'pillar'> & { check: Check })[] = [
  {
    id: 'readme',
    name: 'README',
    level: 1,
    pillar: 'Documentation',
    check: has(
      (repo) => repo.files.find((f) => README.test(f) && repo.read(f).trim() !== ''),
      'No README at the root',
      'Add a README.md: what the project is and how to run it',
    ),
  },
  { id: 'lint', name: 'Linter', level: 1, pillar: 'Style and validation', check: perApp('lint') },
  {
    id: 'types',
    name: 'Type checker',
    level: 1,
    pillar: 'Style and validation',
    check: perApp('types'),
  },
  { id: 'unit-tests', name: 'Unit tests', level: 1, pillar: 'Testing', check: perApp('tests') },
  { id: 'lockfile', name: 'Lockfile', level: 1, pillar: 'Build system', check: perApp('lock') },
  {
    id: 'gitignore',
    name: '.gitignore',
    level: 1,
    pillar: 'Development environment',
    check: has(
      file(/^\.gitignore$/),
      'No .gitignore at the root',
      'Add a .gitignore for build output, dependencies and local env files',
    ),
  },
  {
    id: 'agent-instructions',
    name: 'Agent instructions',
    level: 2,
    pillar: 'Documentation',
    check: has(
      (repo) =>
        repo.files.find(
          (f) => /^(\.claude\/)?(CLAUDE|AGENTS)\.md$/.test(f) && repo.read(f).trim() !== '',
        ),
      'No CLAUDE.md or AGENTS.md at the root',
      "Add a CLAUDE.md or AGENTS.md: how to build, test and check, and the project's rules",
    ),
  },
  {
    id: 'readme-commands',
    name: 'README shows its commands',
    level: 2,
    pillar: 'Documentation',
    check: has(
      (repo) => repo.says(README, /^[ \t]*(```|~~~|\$ |\.\. code)|::[ \t]*$/m),
      'The README has no command in a code block',
      'Put the install, test and run commands in the README, in a code block',
    ),
  },
  {
    id: 'pre-commit',
    name: 'Pre-commit hooks',
    level: 2,
    pillar: 'Style and validation',
    check: has(
      (repo) =>
        file(HOOKS)(repo) ??
        repo.says(/^package\.json$/, /"(simple-git-hooks|pre-commit|lint-staged)"\s*:/),
      'No git hook in the repository',
      'Add a pre-commit hook that runs the linter and the formatter (husky, pre-commit or lefthook)',
    ),
  },
  {
    id: 'format',
    name: 'Formatter',
    level: 2,
    pillar: 'Style and validation',
    check: perApp('format'),
  },
  {
    id: 'runtime-pinned',
    name: 'Runtime version pinned',
    level: 2,
    pillar: 'Development environment',
    check: perApp('runtime'),
  },
  {
    id: 'issue-templates',
    name: 'Issue templates',
    level: 2,
    pillar: 'Task discovery',
    check: has(
      file(/^\.github\/ISSUE_TEMPLATE(\/.+|\.md)$|^\.gitlab\/issue_templates\/.+/i),
      'No issue template',
      'Add .github/ISSUE_TEMPLATE/ with a form for a bug and one for a feature',
    ),
  },
  {
    id: 'ci',
    name: 'CI checks',
    level: 3,
    pillar: 'Build system',
    check: has(
      file(CI),
      NO_CI,
      'Add a CI workflow that runs the linter, the type checker and the tests on every pull request',
    ),
  },
  {
    id: 'integration-tests',
    name: 'Integration tests',
    level: 3,
    pillar: 'Testing',
    check: has(
      file(
        /(^|\/)(e2e|integration|integration[-_]tests?|acceptance|cypress|playwright)\/.|[._](e2e|integration)[._-](test|spec)\.|_integration_test\.|(^|\/)(playwright|cypress)\.config\.|(^|\/)tests\/[^/]+\.rs$/,
      ),
      'No integration or end-to-end tests',
      'Add tests that run the parts together, in an e2e or integration folder',
    ),
  },
  {
    id: 'secret-scanning',
    name: 'Secret scanning',
    level: 3,
    pillar: 'Security',
    check: has(
      (repo) =>
        file(/^(\.gitleaks\.toml|\.gitleaksignore|\.secrets\.baseline|\.gitguardian\.ya?ml)$/)(
          repo,
        ) ??
        repo.files.find(
          (f) =>
            (CI.test(f) || HOOKS.test(f) || SCRIPTS.test(f)) &&
            /gitleaks|trufflehog|detect-secrets|git-secrets|ggshield|secretlint/i.test(
              repo.read(f),
            ),
        ),
      'No secret scanner in a hook or in CI',
      'Scan for secrets before each commit or in CI (gitleaks or detect-secrets in a pre-commit hook)',
    ),
  },
  {
    id: 'dependency-updates',
    name: 'Dependency updates',
    level: 3,
    pillar: 'Security',
    check: has(
      file(/^(\.github\/dependabot\.ya?ml|(\.github\/)?renovate\.json5?|\.renovaterc(\.json5?)?)$/),
      'Nothing opens pull requests for outdated dependencies',
      'Add .github/dependabot.yml or renovate.json',
    ),
  },
  {
    id: 'pr-template',
    name: 'Pull request template',
    level: 3,
    pillar: 'Task discovery',
    check: has(
      file(
        /^(\.github\/|docs\/)?pull_request_template(\.md|\/.+)$|^\.gitlab\/merge_request_templates\/.+/i,
      ),
      'No pull request template',
      'Add .github/pull_request_template.md: what changed, why, how it was tested',
    ),
  },
  {
    id: 'codeowners',
    name: 'Code owners',
    level: 3,
    pillar: 'Task discovery',
    check: has(
      file(/^(\.github\/|\.gitlab\/|docs\/)?CODEOWNERS$/),
      'No CODEOWNERS file',
      'Add .github/CODEOWNERS naming who reviews each part',
    ),
  },
  {
    id: 'dev-environment',
    name: 'Reproducible environment',
    level: 3,
    pillar: 'Development environment',
    check: has(
      file(
        /^(\.devcontainer\/devcontainer\.json|\.devcontainer\.json|(docker-)?compose(\.\w+)?\.ya?ml|Dockerfile|flake\.nix|shell\.nix|devbox\.json)$/,
      ),
      'Nothing sets the project up from nothing',
      'Add a dev container, a compose file or a Nix shell that sets the project up',
    ),
  },
  {
    id: 'logging',
    name: 'Logging',
    level: 3,
    pillar: 'Debugging and observability',
    check: perApp('log'),
  },
  {
    id: 'ci-cache',
    name: 'CI caches its work',
    level: 4,
    pillar: 'Build system',
    check: (repo) =>
      has(
        () => repo.says(CI, /cache|turbo|sccache|bazel/i),
        file(CI)(repo) ? 'CI caches nothing between runs' : NO_CI,
        "Cache dependencies and build output in CI (the setup action's cache option, or a build cache)",
      )(repo),
  },
  {
    id: 'flaky-tests',
    name: 'Flaky-test detection',
    level: 4,
    pillar: 'Testing',
    check: has(
      (repo) =>
        repo.files.find(
          (f) =>
            // Not package.json: a dependency named p-retry retries requests, not tests.
            ((TEST_CONFIG.test(f) && !f.endsWith('package.json')) || CI.test(f)) &&
            /\bretr(y|ies)\b["']?\s*[:=(]|retryTimes|rerunfailures|--reruns|test-retry|rerunFailingTestsCount|rspec-retry|--rerun-fails|flaky/i.test(
              repo.read(f),
            ),
        ),
      'No test is retried or reported as flaky',
      "Retry a failed test and report it as flaky (the test runner's retry option)",
    ),
  },
  {
    id: 'coverage',
    name: 'Test coverage measured',
    level: 4,
    pillar: 'Testing',
    check: has(
      (repo) =>
        file(
          /^(\.?codecov\.ya?ml|\.coveragerc|\.nycrc(\.json)?|\.c8rc(\.json)?|\.simplecov|tarpaulin\.toml)$/,
        )(repo) ??
        repo.files.find(
          (f) =>
            (TEST_CONFIG.test(f) || CI.test(f) || SCRIPTS.test(f)) &&
            /coverage|jacoco|simplecov|tarpaulin|llvm-cov|-coverprofile|pytest-cov|--cov\b/i.test(
              repo.read(f),
            ),
        ),
      'Test coverage is not measured',
      "Measure test coverage (the test runner's coverage option) and fail under a threshold",
    ),
  },
  {
    id: 'error-tracking',
    name: 'Error tracking',
    level: 4,
    pillar: 'Debugging and observability',
    check: has(
      manifestNames(/sentry|bugsnag|rollbar|honeybadger|airbrake|opentelemetry|dd-trace|newrelic/i),
      'No error tracking or tracing library in a manifest',
      'Report errors from the running app to an error tracker, or trace it with OpenTelemetry',
    ),
  },
  {
    id: 'feature-flags',
    name: 'Feature flags',
    level: 4,
    pillar: 'Product and experimentation',
    check: has(
      manifestNames(
        /openfeature|launchdarkly|unleash|growthbook|flagsmith|flipt|statsig|gem ["']flipper/i,
      ),
      'No feature flag library in a manifest',
      'Put risky changes behind feature flags (an OpenFeature provider)',
    ),
  },
  {
    id: 'analytics',
    name: 'Product analytics',
    level: 4,
    pillar: 'Product and experimentation',
    check: has(
      manifestNames(/posthog|amplitude|mixpanel|@segment\/|plausible|umami|matomo|ahoy_matey/i),
      'No analytics library in a manifest',
      "Measure how the product is used (an analytics library), so a change's effect shows",
    ),
  },
  {
    id: 'agent-runs',
    name: "The agent's runs end done",
    level: 5,
    pillar: 'Testing',
    check: agentRuns,
  },
];

/** A manifest of any app that names a library matching `re`. */
function manifestNames(re: RegExp) {
  return (repo: Repo) =>
    repo.apps
      .flatMap((app) => app.language.conf.map((c) => (app.dir ? `${app.dir}/${c}` : c)))
      .find((path) => re.test(repo.read(path)));
}

const rate = (criteria: Criterion[]): Rate => ({
  passed: criteria.filter((c) => c.result === 'passed').length,
  total: criteria.filter((c) => c.result !== 'n/a').length,
});

/** A file's name is the repository's to choose: without the characters a terminal would obey. */
const printable = (s: string) => s.replace(/\p{Cc}/gu, '?');

/**
 * `ledger`: the engine's `usage.jsonl`, for the one criterion about the agent's own runs.
 * `maxFiles`, `maxBytes`: how many files it may list and bytes it may read (the tests' way to
 * small limits).
 * A reason holds names and counts, never a file's text.
 */
export function scoreRepository(
  dir: string,
  { ledger, maxFiles, maxBytes }: { ledger?: string; maxFiles?: number; maxBytes?: number } = {},
): Score {
  const repo = new Repo(dir, ledger, maxFiles, maxBytes);
  const criteria = CRITERIA.map(({ check, ...c }): Criterion => {
    const outcome = check(repo);
    return { ...c, ...outcome, reason: printable(outcome.reason) };
  });
  const levels = LEVELS.map((name, i) => ({
    level: i + 1,
    name,
    ...rate(criteria.filter((c) => c.level === i + 1)),
  }));
  // 80% of a level's criteria reach the next: one at a time, so a level is never skipped.
  let level = 1;
  while (level < 5 && levels[level - 1]!.passed * 5 >= levels[level - 1]!.total * 4) level++;
  const now = levels[level - 1]!;
  return {
    level,
    name: now.name,
    ...rate(criteria),
    apps: repo.apps.map((app) => printable(app.dir || '.')),
    levels,
    pillars: PILLARS.map((pillar) => ({
      pillar,
      ...rate(criteria.filter((c) => c.pillar === pillar)),
    })),
    criteria,
    next:
      level < 5
        ? {
            level: level + 1,
            name: LEVELS[level]!,
            need: Math.ceil((now.total * 4) / 5) - now.passed,
            criteria: criteria
              .filter((c) => c.level === level && c.result === 'failed')
              .slice(0, 3)
              .map((c) => c.id),
          }
        : null,
  };
}

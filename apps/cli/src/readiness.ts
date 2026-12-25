import { spawnSync } from 'node:child_process';
import {
  closeSync,
  constants,
  fstatSync,
  lstatSync,
  openSync,
  readFileSync,
  readSync,
  realpathSync,
} from 'node:fs';
import { join, posix } from 'node:path';
import { z } from 'zod';
import { config, processPaths } from './project.js';

/**
 * How ready a repository is for an agent (#36), read from its files: no model and no network, so the
 * same files get the same levels 1 to 4 on any Mac. Level 5's one criterion is the agent's own runs,
 * read from this Mac's record of them. Five levels, everyone at 1; the next is reached by passing 80%
 * of the current one's criteria (and Level 5 by 80% of its own too). What can't be answered is not
 * applicable.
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
// Whole numbers in their ranges: the window reads a kept report into unsigned integers.
const Count = z.int().min(0);
export const Level = z.int().min(1).max(5);
export const Rate = z.object({ passed: Count, total: Count });
type Rate = z.infer<typeof Rate>;

const Criterion = z.object({
  id: z.string(),
  name: z.string(),
  level: Level,
  pillar: z.enum(PILLARS),
  result: z.enum(['passed', 'failed', 'n/a']),
  /** Why, in one line: what was found, or what is missing. */
  reason: z.string(),
  /** How to fix it, when it failed. */
  fix: z.string().optional(),
  /** How many of what it checks pass (a monorepo's apps, else 1), unless not applicable. */
  count: z.tuple([Count, Count]).optional(),
});
export type Criterion = z.infer<typeof Criterion>;

/** A schema, since a kept report is read back from a file (`commands/readiness.ts`). */
export const Score = Rate.extend({
  level: Level,
  name: z.string(),
  /** The folders checked one by one: each with a manifest, `.` the root. */
  apps: z.array(z.string()),
  levels: z.array(Rate.extend({ level: Level, name: z.string() })),
  pillars: z.array(Rate.extend({ pillar: z.enum(PILLARS) })),
  criteria: z.array(Criterion),
  /**
   * What reaches the next level: how many more of this level's criteria, and up to three of them.
   * With `why`, this level's are passed and Level 5's own are what is missing.
   */
  next: z
    .object({
      level: Level,
      name: z.string(),
      need: Count,
      criteria: z.array(z.string()),
      why: z.string().optional(),
    })
    .nullable(),
});
export type Score = z.infer<typeof Score>;

/** Why git didn't answer: its exit status, or the code of what stopped it (`ENOBUFS`: over 64 MiB). */
class GitError extends Error {
  constructor(
    message: string,
    readonly status: number | null,
    readonly code?: string,
  ) {
    super(message);
  }
}

/**
 * `git -C dir`, whatever repository a git hook's environment names. Anything but a clean exit
 * throws what went wrong: no git, over a minute, more than 64 MiB said, or git's own last line.
 * The repository may be someone else's: its own config can't name a program for git to run while
 * it lists files (`core.fsmonitor`).
 */
export function git(dir: string, args: string[]): string {
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')),
  );
  const r = spawnSync('git', ['-C', dir, '-c', 'core.fsmonitor=false', ...args], {
    encoding: 'utf8',
    env: { ...env, LC_ALL: 'C' }, // its messages in English: one of them is matched below
    maxBuffer: 64 * 1024 * 1024,
    timeout: 60_000,
  });
  if (r.status === 0) return r.stdout;
  const code = (r.error as NodeJS.ErrnoException | undefined)?.code;
  const said = (r.stderr ?? '')
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);
  const why =
    code === 'ENOENT'
      ? "git isn't on your PATH"
      : code === 'ETIMEDOUT'
        ? `git took over a minute in ${dir}`
        : // Its error, not the hint it prints after one (a blank line, then an indented command).
          (said.find((line) => /^(fatal|error):/.test(line)) ?? said.at(-1)) ||
          r.error?.message ||
          `git ${args[0]} ended ${r.status ?? r.signal}`;
  throw new GitError(why, r.status, code);
}

/**
 * The top of the repository `dir` is in, by its real path: a folder inside it, a link to it and
 * its name in another letter case are all the same repository.
 */
export function repositoryTop(dir: string): string {
  try {
    return realpathSync.native(git(dir, ['rev-parse', '--show-toplevel']).replace(/\n$/, ''));
  } catch (e) {
    if (e instanceof GitError && /not a git repository/.test(e.message))
      throw new Error(`${dir} isn't a git repository`, { cause: e });
    throw e;
  }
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
  /** A requirements file at the top of the app's folder whose every requirement names its version. */
  pinned?: string;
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
      { src: /#\[(cfg\(test\)|test|tokio::test)\]/ },
      'Add #[test] functions beside the code, run by cargo test',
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
      { own: /(^|\/)(test_[^/]*|[^/]*_test|tests)\.py$|(^|\/)tests?\/[^/]+\.py$/ },
      'Add tests/test_*.py, run by pytest',
    ],
    lock: [
      { file: /^(uv\.lock|poetry\.lock|Pipfile\.lock|pdm\.lock)$/, pinned: 'requirements.txt' },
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
const NOT_AN_APP = /(^|\/)(tests?|fixtures|testdata|examples?|docs?|vendor|third_party)\//;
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

/** Gone since it was listed (deleted, not committed yet), or a link put in its place: as if absent. */
const GONE = ['ENOENT', 'ENOTDIR', 'ELOOP'];
/** A file that is there and can't be read is not a missing item: the repository is refused. */
function unlessGone(e: unknown, path: string): void {
  const code = (e as NodeJS.ErrnoException).code;
  if (!GONE.includes(code ?? '')) throw new Error(`can't read ${path}: ${code ?? String(e)}`);
}

/**
 * A plain file, or a link (never read: it may point outside the repository, or at /dev/zero);
 * undefined for a folder, a pipe and what is gone.
 */
function kind(dir: string, path: string): 'file' | 'link' | undefined {
  try {
    const stat = lstatSync(join(dir, path));
    return stat.isFile() ? 'file' : stat.isSymbolicLink() ? 'link' : undefined;
  } catch (e) {
    unlessGone(e, path);
    return undefined;
  }
}

/** Every requirement of a requirements file names one version (`==`) or its hash, and there is one. */
function pinned(text: string): boolean {
  const requirements = text
    .replace(/\\\n/g, ' ')
    .split('\n')
    .map((line) => line.replace(/(^|\s)#.*$/, '').trim())
    // shortcut: an option line (-r other.txt, -e a folder) is not looked into; follow -r when a project splits its pins.
    .filter((line) => line && !line.startsWith('-'));
  return requirements.length > 0 && requirements.every((line) => /==|--hash=/.test(line));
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
  readonly dir: string;
  readonly files: string[];
  /** The listed paths that are links: named in a reason, never read. */
  readonly links: string[];
  readonly apps: App[];
  /**
   * Where a Playwright or Cypress config's tests are, and what names them: its `testDir` when that
   * is a plain string, else the specs under its own folder (a `.test.` file there may be a unit test).
   */
  private readonly specs: [dir: string, re: RegExp][];
  private texts = new Map<string, string>();
  private readonly listed: Set<string>;
  private used = 0;

  constructor(
    dir: string,
    readonly ledger?: string,
    maxFiles = MAX_FILES,
    private readonly maxBytes = MAX_BYTES,
  ) {
    this.dir = repositoryTop(dir);
    const over = new Error(
      `${this.dir} has over ${maxFiles} files, more than readiness lists: it is refused`,
    );
    // What git tracks or would: never what it ignores, and never through a linked folder (git
    // lists the link, not what is behind it).
    let said: string;
    try {
      said = git(this.dir, ['ls-files', '-z', '--cached', '--others', '--exclude-standard']);
    } catch (e) {
      throw e instanceof GitError && e.code === 'ENOBUFS' ? over : e;
    }
    const listed = [...new Set(said.split('\0').filter((f) => f && !SKIPPED.test(f)))].sort();
    if (listed.length > maxFiles) throw over;
    const kinds = new Map(listed.map((f) => [f, kind(this.dir, f)]));
    this.files = listed.filter((f) => kinds.get(f) === 'file');
    this.links = listed.filter((f) => kinds.get(f) === 'link');
    this.listed = new Set(this.files);
    this.apps = this.findApps();
    this.specs = this.files
      .filter((f) => E2E_CONFIG.test(f))
      .map((config) => {
        const testDir = /testDir\s*:\s*['"`]([^'"`$]+)['"`]/.exec(this.read(config))?.[1];
        const dir = posix.join(dirname(config) || '.', testDir ?? '.').replace(/\/$/, '');
        return [
          dir === '.' ? '' : dir,
          testDir ? /\.(test|spec)\.[cm]?[jt]sx?$/ : /\.(spec|cy)\.[cm]?[jt]sx?$/,
        ];
      });
  }

  /** A listed file's text, its first `READ_CAP` bytes; empty for any other path. */
  read(path: string): string {
    let text = this.texts.get(path);
    if (text === undefined) {
      text = '';
      if (this.listed.has(path)) {
        if (this.used >= this.maxBytes)
          throw new Error(
            `${this.dir} has more than ${this.maxBytes} bytes to read, more than readiness reads: it is refused`,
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
        } catch (e) {
          unlessGone(e, path);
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
          // Any project may list Python tools in a requirements.txt: Python's only with a .py file
          // under it (app/main.py). A folder Rust, Go, Java or Ruby holds stays theirs (asked first).
          (basename(f) !== 'requirements.txt' ||
            this.files.some(
              (py) => py.endsWith('.py') && py.startsWith(dirname(f) && `${dirname(f)}/`),
            )) &&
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

  /**
   * A file of the end-to-end or integration tests: what Integration tests passes on, and Unit
   * tests never does. Judged by its path inside its own app, so `packages/e2e` is one whole and
   * `apps/api/integration/` is its app's.
   */
  endToEnd(path: string): boolean {
    // The apps a path is in are each other's prefixes, and sorted: the last is its own.
    const app = this.apps.findLast((a) => !a.dir || path.startsWith(`${a.dir}/`));
    return (
      E2E_FOLDER.test(app?.dir ?? '') ||
      E2E_FILE.test(app?.dir ? path.slice(app.dir.length + 1) : path) ||
      this.specs.some(([dir, re]) => (!dir || path.startsWith(`${dir}/`)) && re.test(path))
    );
  }

  /** Where `probe` finds its item for `app`, or undefined: never in an end-to-end file when `unit`. */
  find(app: App, probe: Probe, unit = false): string | undefined {
    if (probe.always) return probe.always;
    const at = (path: string) => (app.dir ? `${app.dir}/${path}` : path);
    const mine = (f: string) => !unit || !this.endToEnd(at(f));
    const top = (files: string[], re: RegExp) => files.find((f) => !f.includes('/') && re.test(f));
    if (probe.file) {
      const own = top(app.files, probe.file);
      const hit = own ? at(own) : top(this.files, probe.file);
      if (hit) return hit;
    }
    if (probe.own) {
      const hit = app.files.find((f) => probe.own!.test(f) && mine(f));
      if (hit) return at(hit);
    }
    if (probe.pinned && pinned(this.read(at(probe.pinned)))) return at(probe.pinned);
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
      const hit = sources(app)
        .slice(0, SOURCES_READ)
        .find((f) => mine(f) && probe.src!.test(this.read(at(f))));
      if (hit) return at(hit);
    }
    return undefined;
  }
}

const sources = (app: App) => app.files.filter((f) => app.language.source.test(f));

type Outcome = Pick<Criterion, 'result' | 'reason' | 'fix' | 'count'>;
type Check = (repo: Repo) => Outcome;

/** Passes where `find` says where it is; else fails as `missing`, with `fix`. */
const has =
  (
    find: (repo: Repo) => string | undefined,
    missing: string | ((repo: Repo) => string),
    fix: string,
  ): Check =>
  (repo) => {
    const at = find(repo);
    if (at) return { result: 'passed', reason: at, count: [1, 1] };
    const reason = typeof missing === 'string' ? missing : missing(repo);
    return { result: 'failed', reason, fix, count: [0, 1] };
  };

/** `missing`, unless a link has the name: it is never read, and "no such file" would be false. */
const orLink = (re: RegExp, missing: string) => (repo: Repo) => {
  const link = repo.links.find((f) => re.test(f));
  return link ? `${link} is a link: not read` : missing;
};

const file = (re: RegExp) => (repo: Repo) => repo.files.find((f) => re.test(f));

/**
 * Checked in each app: passes when every one has it, and counts those that do. `unit`: for unit
 * tests, an end-to-end package isn't one of the apps and an end-to-end file isn't a test.
 */
const perApp =
  (item: Item, unit = false): Check =>
  (repo) => {
    if (repo.apps.length === 0)
      return { result: 'n/a', reason: `No ${LANGUAGE_NAMES} project found` };
    const apps = unit ? repo.apps.filter((app) => !E2E_FOLDER.test(app.dir)) : repo.apps;
    if (apps.length === 0) return { result: 'n/a', reason: 'Only end-to-end tests found' };
    const found = apps.map((app) => repo.find(app, app.language[item][0], unit));
    const missing = apps.filter((_, i) => !found[i]);
    // Not found in an app whose sources weren't all read says how far it looked.
    const cut = (app: App) =>
      app.language[item][0].src && sources(app).length > SOURCES_READ
        ? `its first ${SOURCES_READ} source files`
        : '';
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
          ? `Not found${cut(apps[0]!) && ` in ${cut(apps[0]!)}`}`
          : `Missing in ${missing.map((a) => (a.dir || '.') + (cut(a) && ` (${cut(a)})`)).join(', ')}`,
      fix: [...new Set(missing.map((app) => app.language[item][1]))].join('; '),
      count,
    };
  };

const README = /^readme(\.(md|rst|txt|adoc))?$/i;
const AGENT_FILE = /^(?:\.blockodile\/instructions\.md|(\.claude\/)?(CLAUDE|AGENTS)\.md)$/;
/** An app that is end-to-end or integration tests as a whole, by its folder's own name (e2e, web-e2e). */
const E2E_FOLDER =
  /(^|\/)(([^/]+[-_])?e2e|integration|integration[-_]tests?|acceptance|cypress|playwright)$/;
/**
 * An end-to-end or integration test, by its path inside its app: a folder or a file named as one,
 * Cargo's tests/. A folder named just `integration` counts at the app's top or in its tests
 * folder only: under src it is product code (src/integration/slack.ts).
 */
const E2E_FILE =
  /(^|\/)(e2e|integration[-_]tests?|acceptance|cypress|playwright)\/.|^((tests?|__tests__|specs?)\/)?integration\/.|[._](e2e|integration)[._-](test|spec)\.|_integration_test\.|(^|\/)tests\/[^/]+\.rs$/;
const E2E_CONFIG = /(^|\/)(playwright|cypress)\.config\.\w+$/;
const NO_CI = 'No CI configuration';

const RunLine = z.object({ project: z.string(), status: z.string() });

/** The engine's record of ended runs (`usage.jsonl`): this repository's last 10, 80% of them done. */
const agentRuns: Check = (repo) => {
  const na = (reason: string): Outcome => ({ result: 'n/a', reason });
  let lines: string[];
  try {
    lines = readFileSync(repo.ledger ?? '', 'utf8').split('\n');
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    return na(
      code === 'ENOENT'
        ? "No record of the agent's runs on this Mac"
        : `Can't read ${repo.ledger}: ${code}`,
    );
  }
  let url = '';
  try {
    url = git(repo.dir, ['config', '--get', 'remote.origin.url']).trim();
  } catch (e) {
    // Exit 1 is git's "no such key"; anything else is why the origin couldn't be asked for.
    if (!(e instanceof GitError) || e.status !== 1) return na((e as Error).message);
  }
  const project = /[:/]([^/:]+\/[^/]+?)(?:\.git)?\/?$/.exec(url)?.[1];
  if (!project) return na('No origin remote to find its runs by');
  const recorded = lines.flatMap((line) => {
    try {
      const run = RunLine.safeParse(JSON.parse(line));
      return run.success ? [run.data] : [];
    } catch {
      return []; // a line cut short
    }
  });
  const here = recorded.filter((run) => run.project.toLowerCase() === project.toLowerCase());
  // A run you cancelled and one an API error cut off say nothing of the repository.
  const runs = here.filter((run) => !['cancelled', 'api-error'].includes(run.status)).slice(-10);
  // Not "the agent hasn't run here": the engine records a run of a ticket that names no repository
  // under its key's prefix (ABC-12 under ABC), so a run here can be under another name.
  if (here.length === 0)
    return na(
      `No run recorded for ${project} (${recorded.length ? `${recorded.length} recorded, for other projects` : 'none recorded yet'})`,
    );
  if (runs.length === 0) return na(`Every run recorded for ${project} was cancelled or cut off`);
  const done = runs.filter((run) => run.status === 'done').length;
  const reason = `${done} of its last ${runs.length} runs ended done`;
  return done * 5 >= runs.length * 4
    ? { result: 'passed', reason, count: [1, 1] }
    : {
        result: 'failed',
        reason,
        fix: 'Read why a run stopped (blockodile tail <id>) and put what it lacked in .blockodile/instructions.md',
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
      orLink(README, 'No README at the root'),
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
  {
    id: 'unit-tests',
    name: 'Unit tests',
    level: 1,
    pillar: 'Testing',
    check: perApp('tests', true),
  },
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
      (repo) => repo.files.find((f) => AGENT_FILE.test(f) && repo.read(f).trim() !== ''),
      orLink(
        AGENT_FILE,
        'No project instructions in .blockodile/instructions.md, CLAUDE.md or AGENTS.md',
      ),
      'Describe how to build and test in .blockodile/instructions.md',
    ),
  },
  {
    id: 'readme-commands',
    name: 'README shows its commands',
    level: 2,
    pillar: 'Documentation',
    check: has(
      (repo) => repo.says(README, /^[ \t]*(```|~~~|\$ |\.\. code)|::[ \t]*$/m),
      orLink(README, 'The README has no command in a code block'),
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
      (repo) => repo.files.find((f) => E2E_CONFIG.test(f) || repo.endToEnd(f)),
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
    check: has(
      (repo) => repo.says(CI, /cache|turbo|sccache|bazel/i),
      (repo) => (file(CI)(repo) ? 'CI caches nothing between runs' : NO_CI),
      "Cache dependencies and build output in CI (the setup action's cache option, or a build cache)",
    ),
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
            /\bretr(y|ies)\b["']?\s*[:=(]|retryTimes|rerunfailures|--reruns|test-retry|rerunFailingTestsCount|rspec-retry|--rerun-fails/i.test(
              repo.read(f),
            ),
        ),
      'No test is retried when it fails',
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
    id: 'project-processes',
    name: 'Project processes',
    level: 4,
    pillar: 'Documentation',
    check: (repo) => {
      const missing = processPaths.filter((path) => !repo.read('.blockodile/' + path).trim());
      const settings = repo.read('.blockodile/config.json');
      try {
        if (!config.safeParse(JSON.parse(settings)).success) missing.push('config.json');
      } catch {
        missing.push('config.json');
      }
      return missing.length
        ? {
            result: 'failed',
            reason: 'Missing or incomplete in .blockodile: ' + missing.join(', '),
            fix: 'Open Processes and set up or complete the listed files.',
            count: [0, 1],
          }
        : {
            result: 'passed',
            reason: 'Six processes and valid .blockodile/config.json',
            count: [1, 1],
          };
    },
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

/**
 * A file's name, a folder's and git's own words are the repository's to choose: without the
 * characters a terminal would obey. One line in, one line out (a line break is one of them).
 */
export const printable = (s: string) => s.replace(/\p{Cc}/gu, '?');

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
  return score(repo);
}

/** Reuse the report's bounded local inventory. Only suggest fixed commands, never script bodies. */
export function setupEvidence(dir: string) {
  const repo = new Repo(dir);
  const { level, name } = score(repo);
  const sources = ['Readiness · Level ' + level + ' · ' + name];
  const files = new Set(repo.files);
  for (const [language, rule] of Object.entries(LANGUAGES)) {
    const source =
      repo.files.find((f) => rule.source.test(f)) ??
      repo.files.find((f) => rule.manifest.test(basename(f)));
    if (source) sources.push(language + ' · ' + printable(source));
  }
  const ci = repo.files.find((f) => CI.test(f));
  sources.push(ci ? 'CI · ' + printable(ci) : 'No CI detected');
  const docs = repo.files
    .filter(
      (f) =>
        /^(README(?:\.\w+)?|CONTRIBUTING\.md|docs\/.+\.md)$/i.test(f) &&
        /^[\w./-]+$/.test(f) &&
        f.length <= 160,
    )
    .slice(0, 10);
  for (const file of docs) sources.push('Documentation · ' + file);
  const commands: { command: string; install?: string }[] = [];
  const test = (command: string, file: string, install?: string) => {
    sources.push(command + ' · ' + file);
    commands.push({ command, install });
  };
  const managers = {
    'pnpm-lock.yaml': 'pnpm',
    'yarn.lock': 'yarn',
    'bun.lock': 'bun',
    'bun.lockb': 'bun',
    'package-lock.json': 'npm',
    'Cargo.toml': 'cargo',
    'go.mod': 'go',
    'uv.lock': 'uv',
    'poetry.lock': 'poetry',
    'requirements.txt': 'pip',
    'pom.xml': 'maven',
    Gemfile: 'bundler',
  };
  for (const [file, tool] of Object.entries(managers)) {
    const hit = repo.files.find((f) => basename(f) === file);
    if (hit) sources.push(tool + ' · ' + printable(hit));
  }
  if (files.has('package.json')) {
    try {
      const pkg = JSON.parse(repo.read('package.json'));
      const declared = /^(pnpm|npm|yarn|bun)(?:@|$)/.exec(pkg?.packageManager)?.[1];
      const manager =
        declared ??
        Object.entries(managers).find(
          ([file, tool]) => files.has(file) && ['pnpm', 'npm', 'yarn', 'bun'].includes(tool),
        )?.[1] ??
        'npm';
      sources.push(manager + (declared ? '' : ' (inferred)') + ' · package.json');
      const script = pkg?.scripts?.test;
      // `npm init` writes a placeholder that always fails.
      if (typeof script === 'string' && script.trim() && !script.includes('no test specified'))
        test(
          // `bun test` is Bun's own runner, not the script.
          manager + (manager === 'bun' ? ' run test' : ' test'),
          'package.json',
          manager === 'npm' && files.has('package-lock.json') ? 'npm ci' : manager + ' install',
        );
    } catch {
      sources.push('Cannot parse package.json');
    }
  }
  for (const target of ['test', 'check'])
    if (new RegExp('^' + target + '[ \\t]*:(?!:?=)', 'm').test(repo.read('Makefile')))
      test('make ' + target, 'Makefile');
  if (files.has('Cargo.toml')) test('cargo test', 'Cargo.toml');
  if (files.has('go.mod')) test('go test ./...', 'go.mod');
  if (files.has('pom.xml')) test('mvn test', 'pom.xml');
  if (
    files.has('pytest.ini') ||
    /\bpytest\b/.test(repo.read('pyproject.toml') + repo.read('requirements.txt'))
  )
    test(
      'pytest',
      files.has('pytest.ini')
        ? 'pytest.ini'
        : /\bpytest\b/.test(repo.read('pyproject.toml'))
          ? 'pyproject.toml'
          : 'requirements.txt',
    );
  if (!commands.length) sources.push('No root test command detected');
  return { sources, files: new Set([...repo.files, ...repo.links]), docs, commands };
}

function score(repo: Repo): Score {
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
  const reached = (l: Rate) => l.passed * 5 >= l.total * 4;
  let level = 1;
  while (level < 5 && reached(levels[level - 1]!)) level++;
  // Level 5 is the agent working alone: it also takes 80% of Level 5's own criteria, and they
  // have to apply (a ruling on #36: files alone never say an agent's runs end done).
  const top = levels[4]!;
  const held = level === 5 && !(top.total > 0 && reached(top));
  if (held) level = 4;
  const now = levels[level - 1]!;
  const own = criteria.filter((c) => c.level === 5 && c.result !== 'passed');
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
    next: held
      ? {
          level: 5,
          name: LEVELS[4],
          need: Math.max(1, Math.ceil((top.total * 4) / 5) - top.passed),
          criteria: own.slice(0, 3).map((c) => c.id),
          why: `${own[0]!.result === 'n/a' ? 'the agent has to have run here' : "the agent's runs here have to end done"}: ${own[0]!.reason}`,
        }
      : level < 5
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

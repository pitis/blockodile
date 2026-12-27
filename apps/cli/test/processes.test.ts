import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { run, type Env } from './rust.js';
import { git } from './setup.js';

let dir: string;
/** What `blockodile processes` answers. Its refusal is thrown. */
function processes(args: string[], input = '', env: Env = {}) {
  const { code, out, err } = run(['processes', ...args], { input, env });
  if (code !== 0) throw new Error(err);
  return out;
}
type File = { path: string; text: string | null; issue?: string };
const inspect = (folder: string, action = 'show'): File[] =>
  JSON.parse(processes([action, folder]));
type Plan = { sources: string[]; files: { path: string; after: string }[]; version: string };
const setupPreview = (folder: string, wiki?: string): Plan =>
  JSON.parse(processes(['preview', folder, JSON.stringify({ wiki })]));
/** Does `.blockodile/config.json` take these settings? */
function accepts(settings: object): boolean {
  mkdirSync(join(dir, '.blockodile'), { recursive: true });
  writeFileSync(join(dir, '.blockodile/config.json'), JSON.stringify(settings));
  return !inspect(dir).find((f) => f.path === 'config.json')!.issue;
}
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'bd-process-'));
  git(dir, ['init', '-q']);
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));
it('previews a local repository without an origin', () => {
  expect(processes(['preview', dir])).toContain('instructions.md');
});
it('reads without creating files and sets up only missing processes', () => {
  expect(inspect(dir).every((f) => f.text === null)).toBe(true);
  expect(existsSync(join(dir, '.blockodile'))).toBe(false);
  expect(inspect(dir, 'init').filter((f) => f.text && !f.issue)).toHaveLength(8);
  writeFileSync(join(dir, '.blockodile/processes/review.md'), 'Owner rules');
  expect(inspect(dir, 'init').find((f) => f.path === 'processes/review.md')?.text).toBe(
    'Owner rules',
  );
});
it('imports guidance explicitly and preserves the source and an existing destination', () => {
  writeFileSync(join(dir, 'AGENTS.md'), 'Use make');
  expect(inspect(dir, 'import')[0]!.text).toContain('Use make');
  expect(existsSync(join(dir, 'AGENTS.md'))).toBe(true);
  expect(() => inspect(dir, 'import')).toThrow('preserved');
});
it.each([
  ['AGENTS.md', 'CLAUDE.md', 'CLAUDE.md'],
  ['CLAUDE.md', 'AGENTS.md', './AGENTS.md'],
])('imports %s through its regular peer exactly once', (alias, source, target) => {
  writeFileSync(join(dir, source), 'Use make');
  symlinkSync(target, join(dir, alias));
  expect(inspect(dir, 'import')[0]!.text).toBe(
    '# Project instructions\n\n## From ' + source + '\n\nUse make\n',
  );
});
it.each(['CLAUDE.md', '../CLAUDE.md', 'other.md'])(
  'rejects a dangling or unrelated alias to %s',
  (target) => {
    writeFileSync(join(dir, 'other.md'), 'Private');
    symlinkSync(target, join(dir, 'AGENTS.md'));
    expect(() => inspect(dir, 'import')).toThrow('regular file');
  },
);
it('rejects an instruction link cycle', () => {
  symlinkSync('AGENTS.md', join(dir, 'CLAUDE.md'));
  symlinkSync('CLAUDE.md', join(dir, 'AGENTS.md'));
  expect(() => inspect(dir, 'import')).toThrow('regular file');
});
it('does not follow a linked project folder', () => {
  symlinkSync(tmpdir(), join(dir, '.blockodile'));
  expect(() => inspect(dir, 'init')).toThrow('link');
});
it('accepts one reviewer, both or the machine default', () => {
  for (const provider of ['codex', 'claude', 'both', undefined])
    expect(accepts({ review: { provider } })).toBe(true);
  rmSync(join(dir, '.blockodile'), { recursive: true });
  expect(JSON.parse(inspect(dir, 'init')[1]!.text!).review.provider).toBeUndefined();
  expect(accepts({ providers: { fixing: 'codex', chat: 'claude' } })).toBe(true);
  expect(accepts({ providers: { chat: 'both' } })).toBe(false);
  expect(accepts({ providerFallback: true })).toBe(true);
});
it('accepts independent native review tools and rejects arbitrary commands', () => {
  const review = {
    provider: 'both',
    claude: { command: '/pr-review-toolkit:review-pr' },
    codex: { command: '/review' },
  };
  expect(accepts({ review })).toBe(true);
  for (const invalid of [
    { codex: review.claude },
    { claude: review.codex },
    { codex: { command: '/review', args: 'extra' } },
    { claude: { command: 'other' } },
  ])
    expect(accepts({ review: invalid })).toBe(false);
});
it('rejects invalid overrides', () => {
  const required = { review: true, screenshots: ['apps/web'], wiki: ['src/*.ts'] };
  expect(accepts({ pullRequest: { required } })).toBe(true);
  for (const settings of [
    { review: { maxFixRounds: 11 } },
    { review: { provider: 'other' } },
    { review: { skills: ['bad name'] } },
    { pullRequest: { requireHumanMerge: false } },
    { pullRequest: { required: { tests: true } } },
    ...[':!src', '/src', '../src', 'a/../b', 'a,b', ' '].map((path) => ({
      pullRequest: { required: { wiki: [path] } },
    })),
    { wiki: { enabled: 0 } },
    { typo: 1 },
  ])
    expect(accepts(settings)).toBe(false);
});

/** The GitHub `fixtures/gh.mjs` plays, first on the PATH as `gh`. */
function fakeGitHub() {
  const bin = mkdtempSync(join(tmpdir(), 'bd-gh-'));
  const file = join(bin, 'hub.json');
  const script = fileURLToPath(new URL('./fixtures/gh.mjs', import.meta.url));
  const gh = `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`;
  writeFileSync(join(bin, 'gh'), gh, { mode: 0o755 });
  type Hub = {
    head: string;
    config: boolean;
    pullFails: boolean;
    refs: { ref: string; sha: string }[];
    pulls: Record<string, string>;
    commits: Record<string, string>;
    trees: object[];
    drafts: object[];
  };
  const lists = { refs: [], pulls: {}, commits: {}, trees: [], drafts: [] };
  const start: Hub = { head: 'head', config: false, pullFails: false, ...lists };
  writeFileSync(file, JSON.stringify(start));
  const now = (): Hub => JSON.parse(readFileSync(file, 'utf8'));
  return {
    now,
    set: (change: Partial<Hub>) => writeFileSync(file, JSON.stringify({ ...now(), ...change })),
    env: { FAKE_HUB: file, PATH: `${bin}${delimiter}${process.env.PATH}` },
    remove: () => rmSync(bin, { recursive: true, force: true }),
  };
}
let hub: ReturnType<typeof fakeGitHub>;
beforeEach(() => {
  hub = fakeGitHub();
  git(dir, ['remote', 'add', 'origin', 'https://github.com/acme/web.git']);
});
afterEach(() => hub.remove());
it('compares the base before publishing and opens only a draft for the selected file', () => {
  const file = '.blockodile/instructions.md';
  const propose = (path: string, before: string) =>
    processes(
      ['propose', dir],
      JSON.stringify({ repo: 'acme/web', path, before, after: 'new' }),
      hub.env,
    );
  mkdirSync(join(dir, '.blockodile'));
  writeFileSync(join(dir, file), 'mine');
  expect(() => propose('instructions.md', 'mine')).toThrow('differs');
  expect(() => propose('instructions.md', 'old')).toThrow('File changed');
  expect(() => propose('../file', 'old')).toThrow('File changed');
  expect(hub.now().trees).toEqual([]);
  writeFileSync(join(dir, file), 'old');
  expect(propose('instructions.md', 'old')).toContain('/pull/42');
  expect(hub.now().trees).toMatchObject([
    { base_tree: 'root', tree: [{ path: file, content: 'new' }] },
  ]);
  expect(hub.now().drafts).toMatchObject([{ base: 'main', draft: true }]);
});

describe('setup PR', () => {
  let version: string;
  beforeEach(() => {
    ({ version } = setupPreview(dir));
  });
  const publish = (...paths: string[]) =>
    processes(['setup', dir, JSON.stringify({ repo: 'acme/web', version, paths })], '', hub.env);

  it('proposes the selected files in one draft', () => {
    expect(publish('config.json', 'wiki/index.md')).toContain('/pull/42');
    expect(hub.now().trees).toMatchObject([
      { tree: [{ path: '.blockodile/config.json' }, { path: '.blockodile/wiki/index.md' }] },
    ]);
    expect(hub.now().drafts).toMatchObject([{ base: 'main', draft: true }]);
  });
  it('publishes nothing over existing files, an unknown path or a stale preview', () => {
    expect(() => publish('config.json', 'instructions.md')).toThrow(
      'differs from the preview at .blockodile/instructions.md',
    );
    expect(() => publish('../bad')).toThrow('Reload');
    hub.set({ config: true });
    expect(() => publish('wiki/index.md')).toThrow('differs');
    writeFileSync(join(dir, 'AGENTS.md'), 'New guidance');
    expect(() => publish('processes/review.md')).toThrow('Reload');
    expect([...hub.now().trees, ...hub.now().refs, ...hub.now().drafts]).toEqual([]);
  });
  it('names the open setup PR instead of opening a second one', () => {
    publish('config.json');
    expect(() => publish('config.json')).toThrow('already open');
    hub.set({ head: 'moved' });
    expect(() => publish('wiki/index.md')).toThrow('/pull/42');
    expect(hub.now().drafts).toHaveLength(1);
    expect(hub.now().refs).toHaveLength(1);
  });
  it('sets up again on the new base once the first PR closed', () => {
    publish('config.json');
    hub.set({ pulls: {} });
    hub.set({ head: 'moved' });
    expect(publish('config.json')).toContain('/pull/43');
    expect(hub.now().refs).toHaveLength(2);
  });
  it('retries on the branch a failed PR left, unless someone changed it', () => {
    hub.set({ pullFails: true });
    expect(() => publish('config.json')).toThrow('Check branch blockodile/setup-');
    hub.set({ pullFails: false });
    expect(publish('config.json')).toContain('/pull/42');
    expect(hub.now().refs).toHaveLength(1);
    hub.set({ pulls: {} });
    hub.set({ commits: { [hub.now().refs[0]!.sha]: 'edited' } });
    expect(() => publish('config.json')).toThrow('was changed');
    expect(hub.now().drafts).toHaveLength(1);
  });
  it('refuses a checkout of another repository', () => {
    git(dir, ['remote', 'set-url', 'origin', 'https://github.com/acme/other.git']);
    expect(() => publish('config.json')).toThrow('matching github.com origin');
  });
});

describe('setup preview', () => {
  const file = (path: string) => setupPreview(dir).files.find((f) => f.path === path)?.after;
  const sources = () => setupPreview(dir).sources.join('\n');

  it('never offers ignored guidance for publishing', () => {
    writeFileSync(join(dir, '.gitignore'), 'CLAUDE.md\n.blockodile/review.md\n');
    writeFileSync(join(dir, 'CLAUDE.md'), 'Private notes');
    mkdirSync(join(dir, '.blockodile'));
    writeFileSync(join(dir, '.blockodile/review.md'), 'Private rules');
    expect(JSON.stringify(setupPreview(dir).files)).not.toContain('Private');
    expect(sources()).toContain('Not imported · CLAUDE.md is not in the files Git lists');
  });
  it('points at guidance it cannot copy instead of failing', () => {
    mkdirSync(join(dir, 'docs'));
    writeFileSync(join(dir, 'docs/agents.md'), 'Use make');
    symlinkSync('docs/agents.md', join(dir, 'AGENTS.md'));
    writeFileSync(join(dir, 'CLAUDE.md'), Buffer.from([0xff, 0xfe]));
    writeFileSync(join(dir, 'CONTRIBUTING.md'), 'x'.repeat(70000));
    expect(file('instructions.md')).toContain('AGENTS.md, CLAUDE.md, CONTRIBUTING.md');
    expect(sources()).toContain('CLAUDE.md is not UTF-8 text');
  });
  it('points at guidance too long to copy', () => {
    writeFileSync(join(dir, 'AGENTS.md'), 'x'.repeat(9000));
    expect(file('instructions.md')).toContain('repository guidance in AGENTS.md');
  });
  it('previews a configured project whose AGENTS.md links to its instructions', () => {
    inspect(dir, 'init');
    symlinkSync('.blockodile/instructions.md', join(dir, 'AGENTS.md'));
    expect(setupPreview(dir).files.map((f) => f.path)).toEqual(['wiki/index.md', 'wiki/log.md']);
  });
  it('carries the old review guidance over', () => {
    mkdirSync(join(dir, '.blockodile'));
    writeFileSync(join(dir, '.blockodile/review.md'), 'Owner rules');
    expect(file('processes/review.md')).toBe('Owner rules');
  });
  it('points at old review guidance it cannot copy instead of replacing it', () => {
    mkdirSync(join(dir, '.blockodile'));
    writeFileSync(join(dir, 'review.md'), 'Owner rules');
    symlinkSync('../review.md', join(dir, '.blockodile/review.md'));
    expect(file('processes/review.md')).toContain('Follow .blockodile/review.md');
  });
  it('leaves a disabled Wiki off and names a broken config', () => {
    mkdirSync(join(dir, '.blockodile'));
    const settings = join(dir, '.blockodile/config.json');
    writeFileSync(settings, '{"wiki":{"enabled":false}}');
    expect(file('wiki/index.md')).toBeUndefined();
    writeFileSync(settings, '{ nope');
    expect(() => setupPreview(dir)).toThrow('.blockodile/config.json');
  });
  it('does not propose a second Wiki beside an existing one', () => {
    mkdirSync(join(dir, 'docs/wiki'), { recursive: true });
    writeFileSync(join(dir, 'docs/wiki/index.md'), '# Wiki');
    writeFileSync(join(dir, 'docs/wiki/log.md'), '# Log');
    expect(file('wiki/index.md')).toBeUndefined();
    expect(sources()).toContain('Existing Wiki · docs/wiki');
  });
  it.each([
    ['package-lock.json', 'npm ci && npm test'],
    ['other.lock', 'npm install && npm test'],
    ['pnpm-lock.yaml', 'pnpm install && pnpm test'],
    ['yarn.lock', 'yarn install && yarn test'],
    ['bun.lock', 'bun install && bun run test'],
  ])('installs before testing, as QA starts from a fresh checkout (%s)', (lock, run) => {
    writeFileSync(join(dir, lock), '');
    writeFileSync(join(dir, 'package.json'), '{"scripts":{"test":"vitest"}}');
    const [check] = JSON.parse(file('qa.json')!).checks;
    expect(check).toMatchObject({ run, name: run.split(' ')[0] + '-test' });
    expect(file('processes/testing.md')).toContain('`' + run.split('&& ')[1] + '`');
  });
  it('suggests no check for a placeholder script or a Makefile variable', () => {
    writeFileSync(
      join(dir, 'package.json'),
      JSON.stringify({ scripts: { test: 'echo "Error: no test specified" && exit 1' } }),
    );
    writeFileSync(join(dir, 'Makefile'), 'test := foo\n');
    expect(file('qa.json')).toBeUndefined();
  });
});

it('previews local evidence without writing and fills only gaps on repeated setup', () => {
  writeFileSync(join(dir, 'AGENTS.md'), 'Use make');
  writeFileSync(join(dir, 'README.md'), 'Start here');
  writeFileSync(join(dir, '.gitlab-ci.yml'), 'test: pnpm test');
  writeFileSync(join(dir, 'pnpm-lock.yaml'), '');
  writeFileSync(join(dir, 'src.ts'), '');
  writeFileSync(join(dir, 'package.json'), '{"scripts":{"test":"exit 1"}}');
  const plan = setupPreview(dir);
  expect(plan.sources.join(' ')).toMatch(/TypeScript/);
  expect(plan.sources.join(' ')).toContain('.gitlab-ci.yml');
  expect(plan.files.find((f) => f.path === 'instructions.md')?.after).toContain('Use make');
  expect(plan.files.find((f) => f.path === 'qa.json')?.after).toContain('pnpm test');
  expect(plan.files.find((f) => f.path === 'wiki/index.md')?.after).toContain('README.md');
  expect(existsSync(join(dir, '.blockodile'))).toBe(false);
  expect(setupPreview(dir)).toEqual(plan);
  inspect(dir, 'init');
  expect(setupPreview(dir, 'docs/manual').files.map((f) => f.path)).toEqual(['qa.json']);
  writeFileSync(join(dir, '.blockodile/qa.json'), '{}');
  expect(setupPreview(dir, 'docs/manual').files).toEqual([]);
  symlinkSync(tmpdir(), join(dir, '.blockodile/wiki'));
  expect(() => setupPreview(dir)).toThrow('link');
});

it('lists shared skill and automation Markdown without running or importing it', () => {
  inspect(dir, 'init');
  writeFileSync(join(dir, '.blockodile/skills/test.md'), 'Review');
  writeFileSync(join(dir, '.blockodile/automations/report.md'), 'Every Friday');
  writeFileSync(join(dir, '.blockodile/skills/ignore.sh'), 'exit 1');
  expect(
    inspect(dir)
      .slice(8)
      .map((f) => f.path),
  ).toEqual(['skills/test.md', 'automations/report.md']);
});

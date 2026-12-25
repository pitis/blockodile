import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { config } from '../project.js';
import { git } from '../readiness.js';
import { inspect, processesCommand, propose, proposeSetup, setupPreview } from './processes.js';
let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'bd-process-'));
  git(dir, ['init', '-q']);
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));
it('previews a local repository without an origin', () => {
  const stdout = vi.spyOn(process.stdout, 'write').mockReturnValue(true);
  try {
    expect(processesCommand(['preview', dir])).toBe(0);
    expect(stdout).toHaveBeenCalledWith(expect.stringContaining('instructions.md'));
  } finally {
    stdout.mockRestore();
  }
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
  expect(inspect(dir, 'import')[0].text).toContain('Use make');
  expect(existsSync(join(dir, 'AGENTS.md'))).toBe(true);
  expect(() => inspect(dir, 'import')).toThrow('preserved');
});
it.each([
  ['AGENTS.md', 'CLAUDE.md', 'CLAUDE.md'],
  ['CLAUDE.md', 'AGENTS.md', './AGENTS.md'],
])('imports %s through its regular peer exactly once', (alias, source, target) => {
  writeFileSync(join(dir, source), 'Use make');
  symlinkSync(target, join(dir, alias));
  expect(inspect(dir, 'import')[0].text).toBe(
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
    expect(config.safeParse({ review: { provider } }).success).toBe(true);
  expect(JSON.parse(inspect(dir, 'init')[1].text!).review.provider).toBeUndefined();
  expect(config.safeParse({ providers: { fixing: 'codex', chat: 'claude' } }).success).toBe(true);
  expect(config.safeParse({ providers: { chat: 'both' } }).success).toBe(false);
  expect(config.safeParse({ providerFallback: true }).success).toBe(true);
});
it('accepts independent native review tools and rejects arbitrary commands', () => {
  const review = {
    provider: 'both',
    claude: { command: '/pr-review-toolkit:review-pr' },
    codex: { command: '/review' },
  };
  expect(config.parse({ review })).toEqual({ review });
  for (const invalid of [
    { codex: review.claude },
    { claude: review.codex },
    { codex: { command: '/review', args: 'extra' } },
    { claude: { command: 'other' } },
  ])
    expect(config.safeParse({ review: invalid }).success).toBe(false);
});
it('rejects invalid overrides', () => {
  const required = { review: true, screenshots: ['apps/web'], wiki: ['src/*.ts'] };
  expect(config.safeParse({ pullRequest: { required } }).success).toBe(true);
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
    expect(config.safeParse(settings).success).toBe(false);
});
const sha = (value: unknown) => createHash('sha1').update(JSON.stringify(value)).digest('hex');
/** A GitHub whose default branch holds only `.blockodile/instructions.md`, saying "old". */
function fakeGitHub() {
  type Ref = { ref: string; sha: string };
  const hub = {
    head: 'head',
    config: false,
    pullFails: false,
    refs: [] as Ref[],
    pulls: new Map<string, string>(),
    commits: new Map<string, string>(),
    trees: [] as { base_tree: string; tree: { path: string; content: string }[] }[],
    drafts: [] as object[],
    api(endpoint: string, body?: object): unknown {
      const path = endpoint.replace('repos/acme/web', '');
      if (path === '/git/trees') {
        hub.trees.push(body as (typeof hub.trees)[0]);
        return { sha: sha(body) };
      }
      if (path === '/git/commits') {
        const commit = sha([body, hub.commits.size]);
        hub.commits.set(commit, (body as { tree: string }).tree);
        return { sha: commit };
      }
      if (path === '/git/refs') {
        hub.refs.push(body as Ref);
        return { sha: 'ref' };
      }
      if (path === '/pulls') {
        if (hub.pullFails) throw new Error('HTTP 502');
        const { head } = body as { head: string };
        hub.pulls.set(head, 'https://github.com/acme/web/pull/' + (42 + hub.drafts.length));
        hub.drafts.push(body!);
        return { html_url: hub.pulls.get(head) };
      }
      if (path === '') return { default_branch: 'main' };
      if (path === '/git/ref/heads/main') return { object: { sha: hub.head } };
      if (path === '/git/commits/' + hub.head) return { sha: hub.head, tree: { sha: 'root' } };
      if (path.startsWith('/git/commits/'))
        return { tree: { sha: hub.commits.get(path.slice(13)) } };
      if (path === '/git/trees/root')
        return { truncated: false, tree: [{ path: '.blockodile', mode: '040000', sha: 'bd' }] };
      if (path === '/git/trees/bd')
        return {
          truncated: false,
          tree: [
            ...(hub.config ? [{ path: 'config.json', mode: '100644', sha: 'config' }] : []),
            {
              path: 'instructions.md',
              mode: '100644',
              sha: createHash('sha1').update('blob 3\0old').digest('hex'),
            },
          ],
        };
      if (path.startsWith('/git/matching-refs/heads/blockodile/setup-'))
        return hub.refs
          .filter((r) => r.ref.startsWith('refs/heads/blockodile/setup-'))
          .map((r) => ({ ref: r.ref, object: { sha: r.sha } }));
      if (path.startsWith('/pulls?')) {
        const url = hub.pulls.get(
          new URLSearchParams(path.slice(7)).get('head')!.replace('acme:', ''),
        );
        return url ? [{ html_url: url }] : [];
      }
      throw new Error('Unexpected ' + endpoint);
    },
  };
  return hub;
}
it('compares the base before publishing and opens only a draft for the selected file', () => {
  const hub = fakeGitHub();
  expect(() => propose('acme/web', 'instructions.md', 'stale', 'new', hub.api)).toThrow('differs');
  expect(() => propose('acme/web', '../file', 'old', 'new', hub.api)).toThrow('Unknown');
  expect(hub.trees).toEqual([]);
  expect(propose('acme/web', 'instructions.md', 'old', 'new', hub.api)).toContain('/pull/42');
  expect(hub.trees).toMatchObject([
    { base_tree: 'root', tree: [{ path: '.blockodile/instructions.md', content: 'new' }] },
  ]);
  expect(hub.drafts).toMatchObject([{ base: 'main', draft: true }]);
});

describe('setup PR', () => {
  let hub: ReturnType<typeof fakeGitHub>;
  let version: string;
  beforeEach(() => {
    hub = fakeGitHub();
    ({ version } = setupPreview(dir));
  });
  const publish = (...paths: string[]) =>
    proposeSetup(dir, { repo: 'acme/web', version, paths }, hub.api);

  it('proposes the selected files in one draft', () => {
    expect(publish('config.json', 'wiki/index.md')).toContain('/pull/42');
    expect(hub.trees).toMatchObject([
      { tree: [{ path: '.blockodile/config.json' }, { path: '.blockodile/wiki/index.md' }] },
    ]);
    expect(hub.drafts).toMatchObject([{ base: 'main', draft: true }]);
  });
  it('publishes nothing over existing files, an unknown path or a stale preview', () => {
    expect(() => publish('config.json', 'instructions.md')).toThrow(
      'differs from the preview at .blockodile/instructions.md',
    );
    expect(() => publish('../bad')).toThrow('Reload');
    hub.config = true;
    expect(() => publish('wiki/index.md')).toThrow('differs');
    writeFileSync(join(dir, 'AGENTS.md'), 'New guidance');
    expect(() => publish('processes/review.md')).toThrow('Reload');
    expect([...hub.trees, ...hub.refs, ...hub.drafts]).toEqual([]);
  });
  it('names the open setup PR instead of opening a second one', () => {
    publish('config.json');
    expect(() => publish('config.json')).toThrow('already open');
    hub.head = 'moved';
    expect(() => publish('wiki/index.md')).toThrow('/pull/42');
    expect(hub.drafts).toHaveLength(1);
    expect(hub.refs).toHaveLength(1);
  });
  it('sets up again on the new base once the first PR closed', () => {
    publish('config.json');
    hub.pulls.clear();
    hub.head = 'moved';
    expect(publish('config.json')).toContain('/pull/43');
    expect(hub.refs).toHaveLength(2);
  });
  it('retries on the branch a failed PR left, unless someone changed it', () => {
    hub.pullFails = true;
    expect(() => publish('config.json')).toThrow('Check branch blockodile/setup-');
    hub.pullFails = false;
    expect(publish('config.json')).toContain('/pull/42');
    expect(hub.refs).toHaveLength(1);
    hub.pulls.clear();
    hub.commits.set(hub.refs[0].sha, 'edited');
    expect(() => publish('config.json')).toThrow('was changed');
    expect(hub.drafts).toHaveLength(1);
  });
  it('refuses a checkout of another repository', () => {
    git(dir, ['remote', 'add', 'origin', 'https://github.com/acme/other.git']);
    const stderr = vi.spyOn(process.stderr, 'write').mockReturnValue(true);
    try {
      const request = JSON.stringify({ repo: 'acme/web', version, paths: ['config.json'] });
      expect(processesCommand(['setup', dir, request])).toBe(1);
      expect(stderr).toHaveBeenCalledWith(expect.stringContaining('matching github.com origin'));
    } finally {
      stderr.mockRestore();
    }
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

import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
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
it('compares the base before publishing and opens only a draft for the selected file', () => {
  const requests: object[] = [];
  let branch = '';
  let open = false;
  let disabled = false;
  const api = (endpoint: string, body?: object) => {
    if (endpoint.includes('/git/matching-refs/'))
      return branch ? [{ ref: 'refs/heads/' + branch, object: { sha: 'prior' } }] : [];
    if (endpoint.endsWith('/git/commits/prior'))
      return { tree: { sha: 'new' }, parents: [{ sha: 'head' }] };
    if (endpoint.includes('/pulls?'))
      return open
        ? [{ html_url: 'https://github.com/acme/web/pull/42', head: { sha: 'prior' } }]
        : [];
    if (endpoint.endsWith('/git/refs') && body && 'ref' in body)
      branch = String(body.ref).slice('refs/heads/'.length);
    if (body) requests.push(body);
    if (endpoint.endsWith('pulls')) return { html_url: 'https://github.com/acme/web/pull/42' };
    if (endpoint.endsWith('/web')) return { default_branch: 'main' };
    if (endpoint.endsWith('heads/main')) return { object: { sha: 'head' } };
    if (endpoint.endsWith('commits/head')) return { sha: 'head', tree: { sha: 'root' } };
    if (endpoint.endsWith('/root'))
      return { truncated: false, tree: [{ path: '.blockodile', mode: '040000', sha: 'bd' }] };
    if (endpoint.endsWith('/bd'))
      return {
        truncated: false,
        tree: [
          ...(disabled ? [{ path: 'config.json', mode: '100644', sha: 'disabled' }] : []),
          {
            path: 'instructions.md',
            mode: '100644',
            sha: createHash('sha1').update('blob 3\0old').digest('hex'),
          },
        ],
      };
    return { sha: 'new' };
  };
  expect(() => propose('acme/web', 'instructions.md', 'stale', 'new', api)).toThrow('differs');
  expect(() => propose('acme/web', '../file', 'old', 'new', api)).toThrow('Unknown');
  expect(requests).toEqual([]);
  expect(propose('acme/web', 'instructions.md', 'old', 'new', api)).toContain('/pull/42');
  expect(requests[0]).toMatchObject({
    base_tree: 'root',
    tree: [{ path: '.blockodile/instructions.md', content: 'new' }],
  });
  expect(requests.at(-1)).toMatchObject({ base: 'main', draft: true });
  requests.length = 0;
  const plan = setupPreview(dir);
  const publish = (paths: string[]) =>
    proposeSetup(dir, { repo: 'acme/web', version: plan.version, paths }, api);
  expect(() => publish(['config.json', 'instructions.md'])).toThrow('differs');
  expect(() => publish(['../bad'])).toThrow();
  expect(requests).toEqual([]);
  disabled = true;
  expect(() => publish(['wiki/index.md'])).toThrow('differs');
  disabled = false;
  expect(requests).toEqual([]);
  publish(['config.json', 'wiki/index.md']);
  expect(requests[0]).toMatchObject({
    tree: [{ path: '.blockodile/config.json' }, { path: '.blockodile/wiki/index.md' }],
  });
  expect(requests).toHaveLength(4);
  open = true;
  expect(publish(['config.json', 'wiki/index.md'])).toContain('/pull/42');
  expect(requests).toHaveLength(5);
  open = false;
  expect(publish(['config.json', 'wiki/index.md'])).toContain('/pull/42');
  expect(requests.slice(5)).toHaveLength(2);
  requests.splice(4);
  expect(requests.at(-1)).toMatchObject({ draft: true });
  writeFileSync(join(dir, 'AGENTS.md'), 'New guidance');
  expect(() => publish(['instructions.md'])).toThrow('Reload');
  expect(requests).toHaveLength(4);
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

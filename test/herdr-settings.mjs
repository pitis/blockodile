import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { settings } from '../integrations/herdr-app/blockodile/settings-store.mjs';

const home = mkdtempSync(join(tmpdir(), 'herdr-settings-'));
try {
  const folder = join(home, 'shop'),
    repo = 'example/shop';
  const request = (section, opts = {}) => settings({ repo, folder, section, ...opts }, home);
  const save = (section, version, change) => request(section, { version, change });
  const file = join(home, '.config/blockodile/settings.json');
  mkdirSync(join(home, '.config/blockodile'), { recursive: true });
  writeFileSync(
    file,
    JSON.stringify({
      theme: 'dark',
      autopilot: { runModel: 'opus', ticketModelByRepo: 'example/shop2=codex Example/Shop=claude' },
    }),
  );
  const models = request('models');
  assert.equal(models.ticket, 'claude');
  assert.throws(() => save('models', models.version, { model: '--bad', ticket: 'codex' }));
  save('models', models.version, { model: 'sonnet', ticket: 'gpt-6.3-astra' });
  assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')), {
    theme: 'dark',
    autopilot: {
      runModel: 'sonnet',
      ticketModelByRepo: 'example/shop2=codex example/shop=gpt-6.3-astra',
    },
  });
  assert.throws(() => save('models', models.version, { model: 'opus', ticket: '' }), /changed/);
  const local = (section, opts = {}) => request(section, { scope: 'local', ...opts });
  const update = (section, change) => local(section, { version: local(section).version, change });
  assert.throws(() => update('models', { model: 'opus', ticket: '', effort: 'unknown' }), /effort/);
  update('models', { model: 'opus', ticket: 'codex', effort: 'high' });
  assert.equal(local('models').effort, 'high');
  update('review', { provider: 'both', rules: 'Check migrations' });
  assert.equal(local('review', { repo: 'example/other' }).rules, '');
  const other = { repo: 'example/other' };
  local('review', {
    ...other,
    version: local('review', other).version,
    change: { provider: '', rules: 'Keep me' },
  });
  update('review', { provider: 'both' });
  assert.equal(local('review').rules, 'Check migrations');
  assert.throws(
    () => update('review', { provider: '', rules: 'foo | example/other: test' }),
    /one line/,
  );
  update('review', { provider: 'both', rules: '' });
  assert.equal(local('review', other).rules, 'Keep me');
  assert.equal(local('review').rules, '');
  assert.equal(local('review', { repo: 'example/other' }).provider, '');
  const extra = { name: 'smoke', run: 'echo local', required: true, needs: [], timeoutMinutes: 10 };
  update('qa', { checks: [extra] });
  assert.deepEqual(local('qa', { repo: 'Example/Shop' }).checks, [extra]);
  assert.equal(local('review').provider, 'both');
  assert.throws(() => update('qa', { checks: [extra, extra] }), /unique/);
  const paired = { provider: 'claude', flow: 'paired', reviewers: 'sam, pat' };
  update('review', paired);
  assert.equal(local('review').reviewers, 'sam, pat');
  assert.equal(local('review', other).flow, '');
  assert.throws(() => update('review', { ...paired, provider: 'codex' }), /Claude/);
  assert.throws(() => update('review', { ...paired, reviewers: '--bad' }), /GitHub/);
  update('review', { provider: '', flow: '' });
  assert.equal(local('review').provider, '');
  assert.deepEqual(local('qa').checks, [extra]);
  update('qa', { checks: [] });
  assert.equal(JSON.parse(readFileSync(file, 'utf8')).autopilot.localWorkflows, undefined);
  execFileSync('/usr/bin/git', ['init', '-q', folder]);
  execFileSync('/usr/bin/git', [
    '-C',
    folder,
    'remote',
    'add',
    'origin',
    'git@github.com:example/shop.git',
  ]);
  assert.throws(() => request('review', { repo: 'example/other' }), /Origin/);
  const dir = join(folder, '.blockodile');
  mkdirSync(dir);
  const wiki = join(dir, 'wiki');
  assert.deepEqual(request('wiki').pages, []);
  mkdirSync(join(wiki, 'guides'), {recursive:true});
  writeFileSync(join(wiki, 'index.md'), '# Index');
  writeFileSync(join(wiki, 'guides/start.md'), '# Start');
  symlinkSync(file, join(wiki, 'private.md'));
  symlinkSync(home, join(wiki, 'outside'));
  assert.deepEqual(request('wiki'), {pages:['guides/start.md','index.md'],page:'index.md',body:'# Index'});
  assert.equal(request('wiki', {page:'guides/start.md'}).body, '# Start');
  for(const page of ['../other.md','private.md','outside/test.md'])
    assert.throws(()=>request('wiki',{page}),/unavailable/);
  assert.throws(()=>request('wiki',{repo:'example/other'}),/Origin/);
  const config = join(dir, 'config.json');
  writeFileSync(config, '{"review":{"enabled":false},"pullRequest":{"requireHumanMerge":true}}');
  assert.throws(() => request('readiness', { repo: 'example/other' }), /checkout/);
  assert.equal(request('readiness').folder, realpathSync(folder));
  writeFileSync(config, '{"wiki":{"enabled":false}}');
  assert.equal(request('readiness').wiki.enabled, false);
  writeFileSync(config, '{"wiki":{"updateOnPullRequest":false}}');
  assert.equal(request('readiness').wiki.updateOnPullRequest, false);
  writeFileSync(config, '{"review":{"enabled":false},"pullRequest":{"requireHumanMerge":true}}');
  const review = request('review');
  assert.equal(review.enabled, false);
  assert.throws(() => save('review', review.version, { provider: 'bogus' }));
  save('review', review.version, { provider: 'both' });
  assert.deepEqual(JSON.parse(readFileSync(config, 'utf8')), {
    review: { enabled: false, provider: 'both' },
    pullRequest: { requireHumanMerge: true },
  });
  const check = {
    name: 'lint',
    run: 'echo "hello" && false',
    required: true,
    needs: ['node'],
    timeoutMinutes: 10,
  };
  const { version } = request('qa');
  for (const checks of [
    [],
    [check, { ...check, name: 'Lint' }],
    [{ ...check, timeoutMinutes: 121 }],
    [{ ...check, run: ' ' }],
    [{ ...check, name: '../bad' }],
  ])
    assert.throws(() => save('qa', version, { checks }));
  save('qa', version, { checks: [check] });
  assert.deepEqual(request('qa').checks, [check]);
  const linked = join(dir, 'qa.json');
  rmSync(linked);
  symlinkSync(config, linked);
  assert.throws(() => request('qa'), /regular/);
} finally {
  rmSync(home, { recursive: true, force: true });
}

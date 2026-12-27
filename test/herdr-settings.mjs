import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { execFileSync } from 'node:child_process';
import childProcess from 'node:child_process';
import {
  existsSync,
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
const previousConfig = process.env.CLAUDE_CONFIG_DIR;
try {
  delete process.env.CLAUDE_CONFIG_DIR;
  const skills = (change) => settings({ section: 'skills', scope: 'local', change }, home);
  const claude = join(home, '.claude/skills/blockodile/SKILL.md');
  const codex = join(home, '.agents/skills/blockodile/SKILL.md');
  mkdirSync(join(home, '.local/bin'), { recursive: true });
  for (const name of ['claude', 'codex'])
    writeFileSync(join(home, '.local/bin', name), '', { mode: 0o700 });
  const preview = skills();
  assert.deepEqual(preview.map(s => s.path), [claude, codex]);
  assert.ok(preview.every(s => s.available && s.actions.join() === 'Install'));
  assert.ok(!existsSync(join(home, '.claude')) && !existsSync(join(home, '.agents')));
  const act = ({ provider, version, path }, action) => skills({ provider, version, path, action });
  process.env.CLAUDE_CONFIG_DIR = join(home, 'custom Claude');
  const [redirected] = skills();
  assert.equal(redirected.path, join(home, 'custom Claude/skills/blockodile/SKILL.md'));
  assert.throws(() => act(preview[0], 'Install'), /changed/);
  const [customInstall] = act(redirected, 'Install');
  assert.ok(existsSync(redirected.path) && !existsSync(claude));
  act(customInstall, 'Remove');
  assert.ok(!existsSync(redirected.path));
  delete process.env.CLAUDE_CONFIG_DIR;
  assert.throws(() => act({ ...preview[0], provider: '../other' }, 'Install'));
  const [installed] = act(preview[0], 'Install');
  assert.deepEqual(installed.actions, ['Remove']);
  const original = readFileSync(claude, 'utf8');
  assert.match(original, /^---\nname: blockodile\n/);
  assert.throws(() => act(preview[0], 'Install'), /changed/);
  assert.equal(readFileSync(claude, 'utf8'), original);
  assert.ok(!existsSync(codex));
  const sibling = join(home, '.claude/skills/blockodile/notes');
  writeFileSync(sibling, 'keep');
  const old = '---\nname: blockodile\n---\nEarlier instructions\n';
  writeFileSync(claude, old + '<!-- Blockodile ' + createHash('sha256').update(old).digest('hex') + ' -->\n');
  assert.deepEqual(skills()[0].actions, ['Update', 'Remove']);
  const [updated] = act(skills()[0], 'Update');
  assert.equal(readFileSync(claude, 'utf8'), original);
  writeFileSync(claude, original + 'my edits');
  assert.throws(() => act(updated, 'Remove'));
  assert.deepEqual(skills()[0].actions, []);
  writeFileSync(claude, original);
  // Simulate an editor replacing the file after the first read during removal.
  const read = fs.readFileSync;
  try {
    fs.readFileSync = (path, ...args) => {
      const contents = read(path, ...args);
      if (path === claude) writeFileSync(claude, 'replacement');
      return contents;
    };
    syncBuiltinESMExports();
    assert.throws(() => act(updated, 'Remove'), /changed/);
  } finally {
    fs.readFileSync = read;
    syncBuiltinESMExports();
  }
  assert.equal(readFileSync(claude, 'utf8'), 'replacement');
  writeFileSync(claude, original);
  act(updated, 'Remove');
  assert.ok(!existsSync(claude));
  assert.equal(readFileSync(sibling, 'utf8'), 'keep');
  mkdirSync(join(home, '.agents/skills/blockodile'), { recursive: true });
  writeFileSync(codex, 'custom');
  assert.match(skills()[1].status, /Conflict/);
  assert.throws(() => act(preview[1], 'Install'));
  assert.equal(readFileSync(codex, 'utf8'), 'custom');
  symlinkSync(codex, claude);
  assert.deepEqual(skills()[0].actions, []);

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
  for (const name of ['', '-flag', 'two words', '../x', 'x\n', 'x'.repeat(65), 42])
    assert.throws(() => update('session', { name }), /session name/);
  assert.throws(() => request('session', { scope: 'project' }));
  const before = local('session');
  update('session', { name: 'Work_2.dev-a' });
  assert.equal(local('session').name, 'Work_2.dev-a');
  assert.equal(JSON.parse(readFileSync(file, 'utf8')).autopilot.runModel, 'sonnet');
  assert.throws(() => local('session', { version: before.version, change: { name: 'old' } }), /changed/);
  assert.throws(() => update('models', { model: 'opus', ticket: '', effort: 'unknown' }), /effort/);
  update('models', { model: 'opus', ticket: 'codex', effort: 'high' });
  assert.equal(local('models').effort, 'high');
  const current=JSON.parse(readFileSync(file,'utf8'));
  const minimal={name:'lint',run:'make lint'};
  const custom={provider:'both',reviewFlow:'paired',reviewers:['sam']};
  current.autopilot.localWorkflows={[repo]:{...custom,qa:{checks:[minimal]}}};
  writeFileSync(file, JSON.stringify(current));
  assert.deepEqual(local('qa').checks,[{...minimal,needs:[],timeoutMinutes:20,required:false}]);
  assert.equal(local('cleanup').automatic, false);
  assert.throws(() => update('cleanup', { automatic: 'yes' }));
  update('cleanup', { automatic: true });
  assert.equal(local('cleanup', {repo:'Example/Shop'}).automatic, true);
  assert.equal(local('cleanup', {repo:'example/other'}).automatic, false);
  update('cleanup', { automatic: false });
  update('review', { rules: 'Check migrations' });
  assert.equal(local('review', { repo: 'example/other' }).rules, '');
  const other = { repo: 'example/other' };
  local('review', {
    ...other,
    version: local('review', other).version,
    change: { rules: 'Keep me' },
  });

  assert.equal(local('review').rules, 'Check migrations');
  assert.throws(
    () => update('review', { rules: 'foo | example/other: test' }),
    /one line/,
  );
  update('review', { rules: '' });
  assert.equal(local('review', other).rules, 'Keep me');
  assert.equal(local('review').rules, '');
  assert.throws(()=>update('review',{provider:'codex'}),/rules/);
  const extra = { name: 'smoke', run: 'echo local', required: true, needs: [], timeoutMinutes: 10 };
  update('qa', { checks: [extra] });
  assert.deepEqual(local('qa', { repo: 'Example/Shop' }).checks, [extra]);
  assert.throws(() => update('qa', { checks: [extra, extra] }), /unique/);
  assert.deepEqual(local('qa').checks, [extra]);
  update('qa', { checks: [] });
  assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')).autopilot.localWorkflows, {[repo]:custom});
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
  assert.deepEqual(request('wiki'), {pages:['guides/start.md','index.md'],page:'index.md',body:'# Index',
    freshness:{state:'unknown',commit:null,changes:[]}});
  assert.equal(request('wiki', {page:'guides/start.md'}).body, '# Start');
  for(const page of ['../other.md','private.md','outside/test.md'])
    assert.throws(()=>request('wiki',{page}),/unavailable/);
  assert.throws(()=>request('wiki',{repo:'example/other'}),/Origin/);
  const override = {wikiDirByRepo:'other/shop=other example/shop=old example/shop=docs/notes'};
  mkdirSync(join(folder,'docs/notes'),{recursive:true});
  writeFileSync(join(folder,'docs/notes/index.md'),'# Custom');
  assert.equal(request('wiki',override).body,'# Custom');
  assert.deepEqual(request('wiki',{...override,listOnly:true}),{pages:['index.md']});
  const git = (...args) => execFileSync('/usr/bin/git', ['-C',folder,'-c','user.name=Test',
    '-c','user.email=test@example.org','-c','commit.gpgsign=false',...args],{encoding:'utf8'}).trim();
  writeFileSync(join(folder,'source.js'),'initial');
  writeFileSync(join(folder,'a,b.js'),'initial');
  git('add','source.js','a,b.js');
  git('commit','-qm','initial');
  const baseline = git('rev-parse','HEAD');
  const index = commit => writeFileSync(join(folder,'docs/notes/index.md'),
    `---\ngeneratedCommit: "${commit}"\n---\n# Index`);
  index(baseline);
  writeFileSync(join(folder,'docs/notes/page.md'),'---\nsources:\n  - source.js\n  - "#12"\n---\n');
  const freshness = () => request('wiki',{...override,page:'page.md'}).freshness;
  git('checkout','-qb','unrelated',baseline);
  writeFileSync(join(folder,'source.jsx'),'other');
  git('add','source.jsx');
  git('commit','-qm','unrelated');
  assert.deepEqual(freshness(),{state:'current',commit:baseline,changes:[]});
  writeFileSync(join(folder,'a,b.js'),'changed');
  git('commit','-qam','quoted source');
  const pageFile = join(folder,'docs/notes/page.md');
  const originalPage = readFileSync(pageFile);
  writeFileSync(pageFile,'---\nsources: ["a,b.js", source.js]\n---\n');
  assert.deepEqual(freshness(),{state:'stale',commit:baseline,changes:['a,b.js']});
  writeFileSync(pageFile,originalPage);
  git('checkout','-qb','changed',baseline);
  writeFileSync(join(folder,'source.js'),'changed');
  git('commit','-qam','source');
  assert.deepEqual(freshness(),{state:'stale',commit:baseline,changes:['source.js']});
  const changed = git('rev-parse','HEAD');
  git('checkout','-q','unrelated');
  assert.equal(freshness().state,'current');
  index(changed);
  assert.equal(freshness().state,'unknown');
  index('f'.repeat(40));
  assert.equal(freshness().state,'unknown');
  index(baseline);
  writeFileSync(join(folder,'docs/notes/page.md'),'---\nsources: ["#12", https://github.com/example/shop/pull/12]\n---\n');
  assert.equal(freshness().state,'unknown');
  // A bracketed path is a file's name, and a comment after an entry is not.
  git('checkout','-qb','routes',baseline);
  mkdirSync(join(folder,'app/[slug]'),{recursive:true});
  writeFileSync(join(folder,'app/[slug]/page.tsx'),'initial');
  git('add','app');
  git('commit','-qm','route');
  const routes = git('rev-parse','HEAD');
  index(routes);
  writeFileSync(join(folder,'app/[slug]/page.tsx'),'changed');
  git('commit','-qam','route changed');
  for(const sources of ['["app/[slug]/page.tsx", source.js]','[app/[slug]/page.tsx, source.js]',
    '\n  - app/[slug]/page.tsx # the route\n  - source.js','\n  - "app/[slug]/page.tsx" # the route\n  - source.js']) {
    writeFileSync(pageFile,`---\nsources: ${sources}\n---\n`);
    assert.deepEqual(freshness(),{state:'stale',commit:routes,changes:['app/[slug]/page.tsx']},sources);
  }
  // A page updated with its sources, after the wiki was generated, is current from that commit on.
  git('add','docs/notes/page.md');
  git('commit','-qm','page updated');
  const pageCommit = git('rev-parse','HEAD');
  assert.deepEqual(freshness(),{state:'current',commit:pageCommit,changes:[]});
  writeFileSync(join(folder,'source.js'),'changed again');
  git('commit','-qam','source again');
  assert.deepEqual(freshness(),{state:'stale',commit:pageCommit,changes:['source.js']});
  // Quotes as YAML reads them, and a comment after the list or beside an apostrophe.
  mkdirSync(join(folder,'docs/names'),{recursive:true});
  writeFileSync(join(folder,"docs/names/owner's.md"),'initial');
  git('add','docs/names');
  git('commit','-qm','names');
  const names = git('rev-parse','HEAD');
  index(names);
  writeFileSync(join(folder,"docs/names/owner's.md"),'changed');
  git('commit','-qam','names changed');
  for(const sources of ["['docs/names/owner''s.md', source.js]",'["docs/names/owner\\u0027s.md", source.js]',
    "[docs/names/owner's.md, source.js] # it's [both]","# all\n  - docs/names/owner's.md # it's one\n  - source.js",
    "\n  - source.js\n\n  - docs/names/owner's.md","\n- source.js\n# both\n- docs/names/owner's.md\ntitle: x"]) {
    writeFileSync(pageFile,`---\nsources: ${sources}\n---\n`);
    assert.deepEqual(freshness(),{state:'stale',commit:names,changes:["docs/names/owner's.md"]},sources);
  }
  // A page changed on a branch from before the wiki was generated, merged after it, counts from the merge.
  git('add','docs/notes/page.md');
  git('commit','-qm','page again');
  git('checkout','-qb','older');
  writeFileSync(pageFile,'---\nsources: [source.js]\n---\n');
  git('commit','-qam','page on a branch');
  git('checkout','-q','routes');
  writeFileSync(join(folder,'source.js'),'before generation');
  git('commit','-qam','source before generation');
  index(git('rev-parse','HEAD'));
  git('merge','-q','--no-ff','-m','merge the branch','older');
  assert.deepEqual(freshness(),{state:'current',commit:git('rev-parse','HEAD'),changes:[]});
  // Any file name Git takes, so only a link or a ticket number is left out.
  writeFileSync(join(folder,'docs/names/guide:a?b*.md'),'initial');
  git('add','docs/names');
  git('commit','-qm','odd name');
  const odd = git('rev-parse','HEAD');
  index(odd);
  writeFileSync(join(folder,'docs/names/guide:a?b*.md'),'changed');
  git('commit','-qam','odd name changed');
  writeFileSync(pageFile,'---\nsources: ["docs/names/guide:a?b*.md", source.js, "https://example.org/a"]\n---\n');
  assert.deepEqual(freshness(),{state:'stale',commit:odd,changes:['docs/names/guide:a?b*.md']});
  // A comment after the commit, and an index that can't be read: the page still opens, by its own record.
  const last = git('rev-parse','HEAD');
  writeFileSync(pageFile,`---\ngeneratedCommit: ${last} # by AutoWiki\nsources: [source.js]\n---\n`);
  fs.chmodSync(join(folder,'docs/notes/index.md'),0);
  assert.deepEqual(freshness(),{state:'current',commit:last,changes:[]});
  writeFileSync(pageFile,'---\nsources: [source.js]\n---\n');
  assert.deepEqual(freshness(),{state:'unknown',commit:null,changes:[]});
  fs.chmodSync(join(folder,'docs/notes/index.md'),0o600);
  symlinkSync(home,join(folder,'linked'));
  assert.throws(()=>request('wiki',{wikiDirByRepo:'example/shop=linked/shop'}),/directory/);
  assert.throws(()=>request('wiki',{wikiDirByRepo:'example/shop=../outside'}),/folder/);
  // Same page name and question, contradictory decisions. Only committed evidence may cross stdin.
  const bin = join(home,'Library/Application Support/Blockodile/bin');
  mkdirSync(bin,{recursive:true});
  writeFileSync(join(bin,'blockodile'), `#!/bin/sh
case "$1" in
providers) case "$2" in
example/blue) echo '{"chat":{"provider":"codex","model":"test-model"}}';;
example/red) echo '{"chat":{"provider":"claude"}}';;
*) exit 1;; esac;;
hook) cat >/dev/null;;
*) exit 1;; esac
`,{mode:0o700});
  const oldPath = process.env.PATH;
  process.env.PATH = join(home,'.local/bin')+':/usr/bin:/bin';
  try {
    for (const [color,other,provider] of [['blue','red','codex'],['red','blue','claude']]) {
      const root = join(home,color);
      mkdirSync(join(root,'notes'),{recursive:true});
      const run = (...args) => execFileSync('/usr/bin/git',['-C',root,'-c','user.name=Test',
        '-c','user.email=test@example.org','-c','commit.gpgsign=false',...args],{encoding:'utf8'}).trim();
      run('init','-q');
      run('remote','add','origin','https://github.com/example/'+color);
      writeFileSync(join(root,'notes/index.md'),'---\nsources: [theme.js, missing.js]\n---\nStatus: PR #42 (ticket #9)\nUse '+color);
      writeFileSync(join(root,'theme.js'),'export default "'+color+'"');
      run('add','notes','theme.js');
      run('commit','-qm','decision');
      const revision = run('rev-parse','HEAD');
      writeFileSync(join(root,'notes/index.md'),'Use '+other);
      const scope = {folder:root,repo:'example/'+color,wikiDirByRepo:'example/'+color+'=notes'};
      assert.equal(request('wiki',scope).revision,revision);
      // Claude finds its login in the macOS keychain by USER.
      writeFileSync(join(home,'.local/bin',provider),`#!/bin/sh
[ "$USER" = "$(id -un)" ] || exit 1
case " $* " in *" --sandbox read-only "*" --model test-model "*|*" --tools  "*) ;; *) exit 1;; esac
input=$(cat)
case "$input" in *"Use ${other}"*) exit 1;; *Uncited*) echo "Use ${color}"; exit;; *Unknown*) echo "Insufficient evidence."; exit;; esac
case "$input" in *"Use ${color}"*"export default"*) echo "Use ${color} [1]";; *) exit 1;; esac
`);
      const ask = {...scope,revision,page:'index.md',question:'Which theme?'};
      const execute = childProcess.execFileSync;
      const listings = [];
      let result;
      try {
        childProcess.execFileSync = (cmd,args,opts) => {
          if (args.includes('ls-tree')) listings.push(args.slice(args.indexOf(revision)+1));
          return execute(cmd,args,opts);
        };
        syncBuiltinESMExports();
        result = request('wiki',ask);
      } finally {
        childProcess.execFileSync = execute;
        syncBuiltinESMExports();
      }
      assert.deepEqual(listings,[['--','notes'],['--','theme.js','missing.js']]);
      assert.throws(()=>request('wiki',{...ask,question:'Uncited'}),/without citations/);
      assert.equal(request('wiki',{...ask,question:'Unknown'}).answer,'Insufficient evidence.');
      assert.equal(result.answer,'Use '+color+' [1]');
      assert.equal(result.provider,provider);
      const base = 'https://github.com/'+scope.repo;
      assert.deepEqual(result.links.map(l=>l.url),[base+'/blob/'+revision+'/notes/index.md#L1',
        base+'/pull/42',base+'/blob/'+revision+'/theme.js#L1']);
      assert.match(result.missing,/missing.js/);
      assert.throws(()=>request('wiki',{...ask,revision:baseline}),/revision/);
      assert.equal(readFileSync(join(root,'notes/index.md'),'utf8'),'Use '+other);
    }
  } finally { process.env.PATH = oldPath; }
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
  // What Merge waits for (#61), beside the settings already there.
  const required = { review: true, screenshots: ['apps/web', 'src/*.vue'], wiki: [] };
  assert.deepEqual(request('review').required, { review: false, screenshots: [], wiki: [] });
  for (const bad of [{ review: 'yes' }, { wiki: [':!src'] }, { wiki: [' '] }, { wiki: ['/src'] }, { wiki: ['a/../b'] }, { wiki: ['a,b'] }, { tests: true }])
    assert.throws(() =>
      save('review', request('review').version, { provider: 'both', required: { ...required, ...bad } }),
    );
  save('review', request('review').version, { provider: 'both', required });
  assert.deepEqual(JSON.parse(readFileSync(config, 'utf8')).pullRequest, {
    requireHumanMerge: true,
    required: { review: true, screenshots: ['apps/web', 'src/*.vue'] },
  });
  assert.deepEqual(request('review').required, required);
  save('review', request('review').version, {
    provider: 'both',
    required: { review: false, screenshots: [], wiki: [] },
  });
  assert.deepEqual(JSON.parse(readFileSync(config, 'utf8')).pullRequest, { requireHumanMerge: true });
  const ops = { planning:'codex', implementation:'codex', fixing:'claude', review:'both', wiki:'codex', processes:'claude', automations:'codex', chat:'codex' };
  const draft = request('providers');
  assert.equal(draft.providers.review,'both');
  assert.throws(()=>save('providers',draft.version,{providers:{fixing:'both'}}));
  assert.throws(()=>save('providers',draft.version,{providers:{chat:'other'}}));
  save('providers',draft.version,{providers:ops});
  const saved=JSON.parse(readFileSync(config,'utf8'));
  assert.equal(saved.review.enabled,false);
  assert.equal(saved.review.provider,'both');
  assert.equal(saved.providers.implementation,'codex');
  assert.equal(saved.providers.review,undefined);
  assert.deepEqual(request('providers').providers,ops);
  update('providers',{providers:{chat:'claude',review:'codex'}});
  assert.equal(local('providers').providers.chat,'claude');
  assert.equal(request('providers').providers.chat,'codex');
  assert.equal(JSON.parse(readFileSync(file,'utf8')).theme,'dark');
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
  if (previousConfig === undefined) delete process.env.CLAUDE_CONFIG_DIR;
  else process.env.CLAUDE_CONFIG_DIR = previousConfig;
  rmSync(home, { recursive: true, force: true });
}

// The example modules' pure parts, run without the SDK (`make desktop-test`). A module is one HTML
// file, so its inline script is read out of the page and run with no `window.blockodile`.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

function page(id, file = `${id}/index.html`) {
  const html = readFileSync(new URL(`./${file}`, import.meta.url), 'utf8');
  // The page's own script is its last: files' first one is the CodeMirror it inlines.
  const script = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].at(-1)[1];
  const ctx = vm.createContext({ window: {}, btoa, TextEncoder });
  vm.runInContext(script, ctx);
  // A function is the context's; a top-level const (SNAPSHOT) is read in it by name.
  const read = (k) => vm.runInContext(`typeof ${k} === 'undefined' ? undefined : ${k}`, ctx);
  return new Proxy(ctx, { get: (t, k) => (k in t ? t[k] : read(String(k))) });
}

test('localhost lists each port once a process, its addresses together', () => {
  const { parseLsof, probed, lsofError } = page('localhost');
  const lsof = `COMMAND     PID  USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME
rapportd   1599 me   11u  IPv4 0x7a23f2d283df55d5      0t0  TCP *:63192 (LISTEN)
rapportd   1599 me   12u  IPv6 0x72db2eb2eab7a664      0t0  TCP *:63192 (LISTEN)
node      55954 me   15u  IPv4 0xb0db99e64d1c0c1e      0t0  TCP 127.0.0.1:5179 (LISTEN)
node      55954 me   16u  IPv6 0xb0db99e64d1c0c1f      0t0  TCP [::1]:5179 (LISTEN)
Google\\x20Ch 777 me   20u  IPv4 0x1      0t0  TCP 127.0.0.1:9222 (LISTEN)
`;
  const rows = JSON.parse(JSON.stringify(parseLsof(lsof)));
  assert.deepEqual(rows, [
    { port: 5179, command: 'node', pid: 55954, addresses: ['127.0.0.1', '[::1]'] },
    { port: 9222, command: 'Google Ch', pid: 777, addresses: ['127.0.0.1'] },
    { port: 63192, command: 'rapportd', pid: 1599, addresses: ['*'] },
  ]);
  assert.deepEqual(
    JSON.parse(JSON.stringify(parseLsof(''))),
    [],
    'nothing listens: lsof prints nothing',
  );
  assert.equal(probed('200 0'), true);
  assert.equal(probed('404 0\n'), true, 'any HTTP answer');
  assert.equal(probed('000 7'), false, 'refused');
  assert.equal(probed('000 1'), false, 'not HTTP');
  assert.equal(probed('000 28'), null, 'timed out: ask again');
  assert.equal(probed(''), false);
  const run = (code, stdout = '', stderr = '') => ({ code, stdout, stderr });
  assert.equal(lsofError(run(0, lsof)), null);
  assert.equal(lsofError(run(1)), null, 'nothing listens');
  assert.equal(
    lsofError(run(127, '', 'zsh: command not found: lsof\n')),
    'zsh: command not found: lsof',
  );
  assert.equal(lsofError(run(-1)), 'lsof exited -1', 'killed: said, not "0 listeners"');
});

test('a command reaches /bin/sh whole, whatever the login shell, and a path stays one word', async () => {
  const { q, viaSh } = page('gitdiff');
  const { execFileSync } = await import('node:child_process');
  const { existsSync } = await import('node:fs');
  for (const path of ["it's $(echo pwned) `id` \\' \\ *.txt", 'plain.md', "''", 'a\nb', 'ünï']) {
    const cmd = viaSh(`printf %s ${q(path)}`);
    // Nothing a shell could read differently: base64, a pipe, plain words (fish included).
    assert.match(cmd, /^printf %s [A-Za-z0-9+/=]+ \| base64 --decode \| \/bin\/sh$/);
    for (const shell of ['/bin/sh', '/bin/zsh', '/bin/bash'].filter(existsSync))
      assert.equal(execFileSync(shell, ['-c', cmd]).toString(), path, shell);
  }
  assert.equal(
    page('localhost').viaSh('echo " $?"'),
    viaSh('echo " $?"'),
    'localhost runs the same way',
  );
});

test("gitdiff's parsers read git's own output", async () => {
  const { parseNumstat, parseFiles, parseLog, patchLines, firstLine, viaSh } = page('gitdiff');
  const plain = (v) => JSON.parse(JSON.stringify(v));
  await repo(async (git, dir, write) => {
    write('a.txt', 'one\ntwo\n');
    write('bin.dat', Buffer.from([0, 1, 2]));
    git('add -A');
    git('commit -qm "first: it\'s here"');
    write('a.txt', 'one\nTWO\nthree\n');
    write('tab\there.txt', 'x\n');
    write('bin.dat', Buffer.from([3, 4]));
    assert.deepEqual(plain(parseNumstat(git('diff --numstat -z --no-renames'))), [
      { path: 'a.txt', add: 2, del: 1 },
      { path: 'bin.dat', add: null, del: null },
    ]);
    assert.deepEqual(plain(parseFiles(git('ls-files -o --exclude-standard -z'))), [
      'tab\there.txt',
    ]);
    const [c] = parseLog(git('log -n 30 --format=%H%x1f%h%x1f%s%x1f%an%x1f%ar%x1e'));
    assert.equal(c.subject, "first: it's here");
    assert.match(c.hash, /^[0-9a-f]{40}$/);
    const { shown, more } = patchLines(git('diff --no-renames -- a.txt'), 6);
    assert.deepEqual(plain(shown.map(([k]) => k)), ['meta', 'meta', 'meta', 'meta', 'meta', '']);
    assert.ok(more > 0, 'a long diff is cut, and says how much more');
  });
  assert.deepEqual(
    plain(parseNumstat('0\t0\tc.txt\x004\t0\tc.txt\x00')),
    [{ path: 'c.txt', add: 4, del: 0 }],
    'a conflict once',
  );
  const usage = {
    code: 129,
    stdout: '',
    stderr: 'warning: Not a git repository. Use --no-index…\nusage: git diff…\n',
  };
  assert.equal(firstLine(usage, 'git'), 'warning: Not a git repository. Use --no-index…');
  assert.equal(firstLine({ code: -1, stderr: '' }, 'git'), 'git exited -1');
});

test('This turn is everything since its snapshot, untracked files too, and the index is left alone', async () => {
  const { SNAPSHOT, viaSh, parseNumstat, turnStarts } = page('gitdiff');
  const plain = (v) => JSON.parse(JSON.stringify(v));
  await repo(async (git, dir, write, sh) => {
    // No commit yet: still a tree.
    write('first.txt', 'x\n');
    assert.match(sh(viaSh(SNAPSHOT)).trim(), /^[0-9a-f]{40}$/);
    git('add first.txt');
    git('commit -qm one');
    write('foo.ts', 'v1\n'); // Untracked, from the turn before.
    write('gone.txt', 'bye\n');
    git('add gone.txt');
    const status = git('status --porcelain');
    const base = sh(viaSh(SNAPSHOT)).trim();
    assert.equal(git('status --porcelain'), status, "the snapshot doesn't move the index");
    assert.equal(git('stash list'), '');
    // The agent works: edits the untracked file, makes one, deletes a staged one.
    write('foo.ts', 'v1\nv2\n');
    write('made.txt', 'new\n');
    git('rm -q --cached gone.txt');
    sh('rm gone.txt');
    const now = sh(viaSh(SNAPSHOT)).trim();
    assert.deepEqual(plain(parseNumstat(git(`diff --numstat -z --no-renames ${base} ${now}`))), [
      { path: 'foo.ts', add: 1, del: 0 },
      { path: 'gone.txt', add: 0, del: 1 },
      { path: 'made.txt', add: 1, del: 0 },
    ]);
  });
  assert.equal(turnStarts('idle', 'working'), true);
  assert.equal(turnStarts('done', 'working'), true);
  assert.equal(
    turnStarts('blocked', 'working'),
    false,
    'back from a permission prompt: the same turn',
  );
  assert.equal(turnStarts('working', 'working'), false);
  assert.equal(turnStarts('working', 'idle'), false);
});

/** A scratch git repository for `f(git, dir, write, sh)`, removed after. */
async function repo(f) {
  const { execSync } = await import('node:child_process');
  const { mkdtempSync, writeFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const dir = mkdtempSync(join(tmpdir(), 'bk-gitdiff-'));
  const sh = (cmd) => execSync(cmd, { cwd: dir, shell: '/bin/sh' }).toString();
  const git = (args) => sh(`git -c user.email=t@t.co -c user.name=t ${args}`);
  try {
    git('init -q');
    await f(git, dir, (name, data) => writeFileSync(join(dir, name), data), sh);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('files finds a path by its letters in order, the file name first', () => {
  const { find, parseList, languageFor, absolute, viaSh } = page('files', 'src/files/page.html');
  const paths = [
    'src/main.rs',
    'src/web.rs',
    'docs/vault/main-notes.md',
    'apps/desktop/src/settings.rs',
    'README.md',
  ];
  assert.deepEqual([...find('main', paths)], ['src/main.rs', 'docs/vault/main-notes.md']);
  assert.equal(find('wrs', paths)[0], 'src/web.rs', 'w…r…s, the shortest');
  assert.deepEqual([...find('zzz', paths)], []);
  assert.deepEqual([...find('  ', paths)], [], 'nothing typed: no list');
  assert.deepEqual([...parseList('a.txt\0src/b.rs\0')], ['a.txt', 'src/b.rs'], "git's");
  assert.deepEqual([...parseList('./a.txt\0./d/b\0')], ['a.txt', 'd/b'], "find's ./ goes");
  assert.equal(parseList('a\0b\0c\0', 2).length, 2);
  const lang = (p) => JSON.parse(JSON.stringify(languageFor(p)));
  assert.deepEqual(lang('a/b.tsx'), ['javascript', { typescript: true, jsx: true }]);
  assert.deepEqual(lang('x.mts'), ['javascript', { typescript: true }]);
  assert.deepEqual(lang('Cargo.RS'), ['rust', {}]);
  assert.deepEqual(lang('tsconfig.jsonc'), ['json', {}]);
  assert.deepEqual(lang('App.vue'), ['html', {}]);
  assert.equal(languageFor('Makefile'), null);
  assert.equal(absolute('/repo/', 'src/a.rs', '/Users/me'), '/repo/src/a.rs');
  assert.equal(absolute('/repo', '/etc/hosts', '/Users/me'), '/etc/hosts');
  assert.equal(
    absolute('/repo', '~/notes.md', '/Users/me'),
    '/Users/me/notes.md',
    '~ is home, not a folder named ~',
  );
  assert.equal(viaSh('ls'), page('gitdiff').viaSh('ls'), 'the same /bin/sh wrapper');
});

test('files never saves over a change on disk unless told to, for that change', () => {
  const { maySave } = page('files', 'src/files/page.html');
  const open = { base: 'mine', made: false };
  assert.equal(maySave(open, 'mine', undefined), true, 'nothing changed');
  assert.equal(maySave(open, 'agent', undefined), false, 'an agent wrote: ask');
  assert.equal(maySave(open, 'agent', 'agent'), true, 'Save over it, for that text');
  assert.equal(maySave(open, 'agent again', 'agent'), false, 'it wrote again since: ask again');
  assert.equal(maySave(open, null, undefined), false, 'deleted is a change too');
  assert.equal(maySave(open, null, null), true, 'Save over it, for the deletion');
  const made = { base: '', made: true };
  assert.equal(maySave(made, null, undefined), true, 'a new file, still not there');
  assert.equal(maySave(made, 'someone', undefined), false, 'made by someone else meanwhile');
});

test("files lists git's files, else plain ones (hidden folders left), and never the home folder", async () => {
  const { LIST, viaSh, parseList } = page('files', 'src/files/page.html');
  const { execSync, spawnSync } = await import('node:child_process');
  const { mkdtempSync, mkdirSync, writeFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { join } = await import('node:path');
  const dir = mkdtempSync(join(tmpdir(), 'bk-files-'));
  const list = (cwd, env = {}) => {
    const r = spawnSync('/bin/sh', ['-c', viaSh(LIST)], { cwd, env: { ...process.env, ...env } });
    return { code: r.status, paths: [...parseList(r.stdout.toString())].sort() };
  };
  try {
    for (const f of ['top.txt', 'a/b/c.txt', '.hidden/x/no.txt', 'a/.cache/no.txt'])
      (mkdirSync(join(dir, f, '..'), { recursive: true }), writeFileSync(join(dir, f), 'x'));
    assert.deepEqual(
      list(dir).paths,
      ['a/b/c.txt', 'top.txt'],
      'not a repo: find, hidden folders not entered',
    );
    assert.equal(list(dir, { HOME: dir }).code, 3, 'the home folder: not walked');
    execSync('git init -q && printf "ignored.txt\\n" > .gitignore && touch ignored.txt', {
      cwd: dir,
      shell: '/bin/sh',
    });
    assert.deepEqual(
      list(dir).paths,
      ['.gitignore', '.hidden/x/no.txt', 'a/.cache/no.txt', 'a/b/c.txt', 'top.txt'],
      "a repo: git's, ignored ones out",
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the committed files page is what build.mjs makes, byte for byte', async () => {
  const { page: built, out } = await import('./src/files/build.mjs');
  const html = await built();
  assert.equal(
    html,
    readFileSync(out, 'utf8'),
    'run `pnpm --filter @blockodile/desktop bundle:files`',
  );
  const bundle = html.slice(html.indexOf('<script>') + 8, html.indexOf('</script>'));
  assert.ok(
    bundle.length > 100000 && !/<\/script/i.test(bundle),
    'CodeMirror, with nothing that ends its tag',
  );
});

test('the files page carries the license of every package it bundles', () => {
  const html = readFileSync(new URL('./files/index.html', import.meta.url), 'utf8');
  const bundle = html.slice(html.indexOf('<script>') + 8, html.indexOf('</script>'));
  for (const name of [
    'codemirror',
    '@codemirror/view',
    '@lezer/common',
    'style-mod',
    'w3c-keyname',
    'crelt',
  ])
    assert.match(
      bundle,
      new RegExp(`(?<![\\w@/-])${name.replace(/[/]/g, '\\/')}[,:]`),
      `${name} is named in the notice`,
    );
  const notice = bundle.slice(bundle.indexOf('/*!'), bundle.indexOf('*/'));
  const blocks = notice.split('\n---\n');
  assert.ok(blocks.length > 1, 'one block a license text');
  for (const block of blocks)
    assert.ok(
      block.includes('Copyright (') &&
        block.includes('Permission is hereby granted, free of charge'),
      `each block keeps its copyright and permission notice: ${block.slice(0, 80)}`,
    );
});

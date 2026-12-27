// A `gh api` for the tests of `blockodile processes`: a GitHub whose default branch holds only
// `.blockodile/instructions.md`, saying "old". What it holds is kept in the file named by FAKE_HUB.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const sha = (value) => createHash('sha1').update(JSON.stringify(value)).digest('hex');
const file = process.env.FAKE_HUB;
const hub = JSON.parse(readFileSync(file, 'utf8'));
const args = process.argv.slice(2);
const endpoint = args[3];
const path = endpoint.replace('repos/acme/web', '');
const body = args.includes('POST') ? JSON.parse(readFileSync(0, 'utf8')) : undefined;

function answer() {
  if (path === '/git/trees') {
    hub.trees.push(body);
    return { sha: sha(body) };
  }
  if (path === '/git/commits') {
    const commit = sha([body, Object.keys(hub.commits).length]);
    hub.commits[commit] = body.tree;
    return { sha: commit };
  }
  if (path === '/git/refs') {
    hub.refs.push(body);
    return { sha: 'ref' };
  }
  if (path === '/pulls') {
    if (hub.pullFails) throw new Error('HTTP 502');
    hub.pulls[body.head] = 'https://github.com/acme/web/pull/' + (42 + hub.drafts.length);
    hub.drafts.push(body);
    return { html_url: hub.pulls[body.head] };
  }
  if (path === '') return { default_branch: 'main' };
  if (path === '/git/ref/heads/main') return { object: { sha: hub.head } };
  if (path === '/git/commits/' + hub.head) return { sha: hub.head, tree: { sha: 'root' } };
  if (path.startsWith('/git/commits/')) {
    const commit = path.slice(13);
    return { sha: commit, tree: { sha: hub.commits[commit] } };
  }
  if (path === '/git/trees/root')
    return { truncated: false, tree: [{ path: '.blockodile', mode: '040000', sha: 'bd' }] };
  if (path === '/git/trees/bd') {
    const old = createHash('sha1').update('blob 3\0old').digest('hex');
    const config = { path: 'config.json', mode: '100644', sha: 'config' };
    const instructions = { path: 'instructions.md', mode: '100644', sha: old };
    return { truncated: false, tree: [...(hub.config ? [config] : []), instructions] };
  }
  if (path.startsWith('/git/matching-refs/heads/blockodile/setup-'))
    return hub.refs
      .filter((r) => r.ref.startsWith('refs/heads/blockodile/setup-'))
      .map((r) => ({ ref: r.ref, object: { sha: r.sha } }));
  if (path.startsWith('/pulls?')) {
    const head = new URLSearchParams(path.slice(7)).get('head').replace('acme:', '');
    return hub.pulls[head] ? [{ html_url: hub.pulls[head] }] : [];
  }
  throw new Error('Unexpected ' + endpoint);
}

try {
  const said = answer();
  writeFileSync(file, JSON.stringify(hub));
  console.log(JSON.stringify(said));
} catch (e) {
  console.error(e.message);
  process.exit(1);
}

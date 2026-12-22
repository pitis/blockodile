import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
const events = [];
globalThis.requirements = JSON.stringify([{ name: 'Wiki', state: 'failed' }]);
globalThis.nativeExec = async (name, args, options) => {
  events.push([name, args, options]);
  return {
    code: 0,
    stdout:
      args[2] === 'qa'
        ? JSON.stringify({
            path: '/home/dev/.local/state/blockodile/herdr-qa/result-check',
            pid: 52,
          })
        : args[2] === 'checks'
          ? globalThis.requirements
          : 'Merged',
  };
};
const hooks = registerHooks({
  resolve(name, context, next) {
    const code = {
      'gpui-base': 'export const h_flex=null,v_flex=null;',
      'gpui-kit': 'export const div=null;',
      herdr:
        'export const home=()=>"/home/dev",readTextFile=async()=>null,exec=globalThis.nativeExec,focused=()=>({pane:1}),props=()=>({pane:1}),settings=()=>({}),spaces=()=>[{active:true,machine:null}];',
    }[name];
    return code
      ? { shortCircuit: true, url: 'data:text/javascript,' + encodeURIComponent(code) }
      : next(name, context);
  },
});
const { diffLines, launch, details, prList, qaCompletion, reviewStatus } =
  await import('../integrations/herdr-app/blockodile/reviews.js');
hooks.deregister();
delete globalThis.nativeExec;
const patch = '@@ -1,2 +1,2 @@\n a\n-b\n+c\n@@ -13 +14 @@\n-x\n+y';
assert.deepEqual(
  diffLines(patch).map((r) => [r.old, r.next]),
  [
    [null, null],
    [1, 1],
    [2, null],
    [null, 2],
    [null, null],
    [13, null],
    [null, 14],
  ],
);
const pr = {
  repo: 'pitis/blockodile',
  number: 92,
  state: 'OPEN',
  headRefOid: 'a'.repeat(40),
  baseRefOid: 'b'.repeat(40),
  isCrossRepository: false,
  isDraft: false,
  changedFiles: 1,
  mergeable: 'MERGEABLE',
};
let current = pr;
const gh = async (args) => {
  if (args[1] === 'view') return current;
  if (args[1] === 'list') return [pr];
  const path = args.at(-1);
  if (path.includes('/files?')) return [[{ filename: 'a.js', patch }]];
  return [[{ body: 'Review', user: { login: 'test' } }], [{ body: 'Second page' }]];
};
const panel = {
  gh,
  cli: async () => JSON.stringify({ head: pr.headRefOid, findings: [{ text: 'Check' }] }),
};
const list = await prList(panel, { repos: pr.repo });
assert.equal(list.rows.length, 1);
const result = await details(panel, pr);
assert.equal(result.comments.length, 6);
assert.equal(result.files.length, 1);
assert.equal(result.report.findings.length, 1);
// What the project requires comes from the helper Merge uses, for the revision shown.
assert.deepEqual(result.rules.required, [{ name: 'Wiki', state: 'failed' }]);
assert.deepEqual(events.pop()[1].slice(1), ['--herdr-app', 'checks', 'pitis/blockodile#92', pr.headRefOid, pr.baseRefOid]);
globalThis.requirements = 'not JSON';
assert.match((await details(panel, pr)).rules.warning, /Requirements unavailable/);
events.length = 0;
current = { ...pr, state: 'MERGED' };
assert.deepEqual((await details(panel, current)).rules, { required: [] });
assert.equal(events.length, 0);
current = pr;
current = { ...pr, headRefOid: 'c'.repeat(40) };
await assert.rejects(launch(panel, pr, 'merge'), /changed/);
for (const invalid of [
  { state: 'MERGED' },
  { isDraft: true },
  { isCrossRepository: true },
  { repo: '../bad repo' },
  { mergeable: 'CONFLICTING' },
]) {
  current = { ...pr, ...invalid };
  await assert.rejects(launch(panel, current, 'merge'));
}
assert.equal(events.length, 0);
current = pr;
assert.equal(await launch(panel, pr, 'merge'), 'Merged');
assert.equal(events[0][0], '/home/dev/Library/Application Support/Blockodile/lib/terminal-pr');
assert.deepEqual(events[0][1], [
  '--terminal-pr',
  '--herdr-app',
  'merge',
  'pitis/blockodile#92',
  pr.headRefOid,
  pr.baseRefOid,
]);
const job = await launch(panel, pr, 'qa');
assert.equal(job.pid, 52);
assert.equal(qaCompletion(''), null);
assert.equal(qaCompletion('{"complete":'), null);
assert.equal(qaCompletion('{"complete":true,"error":"Cancelled"}\n').error, 'Cancelled');
assert.deepEqual(qaCompletion('{"checks":[]}\n{"complete":true,"error":null}\n').checks, []);
current = { ...pr, baseRefOid: 'c'.repeat(40) };
await assert.rejects(launch(panel, pr, 'qa'), /changed/);
assert.equal(events.length, 2);

const tracked = {repo:'pitis/blockodile', number:108, kind:'findings', sha:'abc', baseSha:'base', status:'running', reviewProgress:{stages:[{name:'Claude', at:'2026-12-21T00:01:00Z'}]}};
const snapshot = {repo:tracked.repo, number:108,headRefOid:'abc',baseRefOid:'base'};
assert.match(reviewStatus([tracked], snapshot), /Claude/);
assert.equal(reviewStatus([tracked], {...snapshot, headRefOid:'moved'}), '');
assert.equal(reviewStatus([tracked], {...snapshot, baseRefOid:'moved'}), '');
assert.match(reviewStatus([{...tracked,status:'queued',note:'Waiting for CI'}], snapshot), /Waiting for CI/);
const timed = {...tracked,status:'failed',note:'Provider unavailable',reviewProgress:{queueSeconds:8,ciSeconds:3,retry:true,stages:[
  {name:'Prepare',seconds:0},{name:'Codex',seconds:1},{name:'Codex started',seconds:3},
  {name:'Codex finished',seconds:40},{name:'Publish',seconds:41},{name:'Published',seconds:44,at:'2026-12-21T00:01:44Z'}
]}};
assert.match(reviewStatus([timed],snapshot), /Retry.*CI 3s.*Queue 8s.*Codex startup 2s.*Codex 39s.*Publish 3s.*Provider unavailable.*00:01:44/);
assert.match(reviewStatus([{...tracked,status:'queued',wait:'Waiting for CI'}],snapshot), /Waiting for CI/);
assert.match(reviewStatus([{...tracked,status:'failed',note:'worker died',recovery:{action:'retry',reason:'Retry the review'}}],snapshot), /Interrupted.*Retry the review/);

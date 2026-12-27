// Exercise the native view's input handlers without a window or access to live tickets.
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';

const labels = [];
const mouse = new Map();
const buttons = new Map();
const scrolls = [];
const lists = new Map();
let renderingItem = false;
globalThis.virtualList = (id, count, height, key, render) => {
  const show = (start) => {
    const end = Math.min(count, start + 6);
    renderingItem = true;
    try {
      assert.equal(render({ start, end }).length, end - start);
      return Array.from({ length: end - start }, (_, i) => key(start + i));
    } finally {
      renderingItem = false;
    }
  };
  lists.set(id, show);
  show(0);
  return element().id(id);
};
globalThis.queueScroll = { scroll_to_item: index => scrolls.push(index), release() {} };
function element() {
  let id;
  return new Proxy(
    {},
    {
      get: (_, method) =>
        function (value, handler) {
          if (renderingItem) assert.doesNotMatch(String(method), /^on_/);
          if (method === 'on_item_secondary_click') mouse.set('secondary:' + id, value);
          if (String(method).includes('mouse')) mouse.set(method + ':' + id, handler ?? value);
          if (method === 'on_size_change') mouse.set('size:'+id,value);
          if (method === 'child' && typeof value === 'string') labels.push(value);
          if (method === 'id') id = value;
          if (method === 'on_key_down') mouse.set('key:' + id, value);
          if (method === 'on_item_click') mouse.set('item:' + id, value);
          if (method === 'on_link_click') mouse.set('link', value);
          if (method === 'on_click') buttons.set(id, value);
          return this;
        },
    },
  );
}
const input = {
  on(event, handler) {
    this[event] = handler;
  },
  value() {
    return this.text;
  },
  set_value(text) {
    this.text = text;
    this.change(null, cx);
  },
};
globalThis.makeField = ({ value }) => ({ ...input, text: value, release() {} });
globalThis.element = element;
const mocks = {
  'gpui-base':
    'export const ScrollHandle={new:()=>globalThis.queueScroll};' +
    'export const TextView={markdown:(id,s)=>h_flex().child(s)},VirtualListScrollHandle={new:()=>({offset:()=>({y:304}),release(){},scroll_to_item(){}})}, Scrollbar={vertical:globalThis.element}, v_virtual_list=globalThis.virtualList, h_flex = globalThis.element, v_flex = h_flex, InputState={new:(opts)=>globalThis.makeField(opts)}, Input={new:h_flex}, Textarea=Input, TextareaState=InputState, Popup=Input;',
  'gpui-kit': 'export class View {} export const div = globalThis.element, svg=div;',
  herdr:
    'export const checking=()=>false, theme=()=>({background:"#151515"}), exec=async(cmd,args)=>args[2]==="stamps"&&globalThis.queueTimes?globalThis.queueTimes():cmd.endsWith("/git")?globalThis.git(args):args[0]==="readiness"?globalThis.readiness(args):args[0]==="processes"?globalThis.setup(args):cmd.endsWith("/python3")?globalThis.lab(args):cmd.endsWith("/node")?globalThis.store(JSON.parse(args[1])):args[2]==="checks"?({code:0,stdout:globalThis.required||"[]"}):({code:0,stdout:JSON.stringify({pid:52,path:"/home/dev/.local/state/blockodile/herdr-qa/result-test"})}), readTextFile=async path=>globalThis.qaResult, run=(...a)=>globalThis.commands.push(a),settings=()=>({}),spaces=()=>globalThis.spaces,focused=()=>({pane:1}), home=()=>"/home/dev", panes=()=>globalThis.panes, props=()=>null, window=null;',
};
const hooks = registerHooks({
  resolve(name, context, next) {
    return Object.hasOwn(mocks, name)
      ? { shortCircuit: true, url: 'data:text/javascript,' + encodeURIComponent(mocks[name]) }
      : next(name, context);
  },
});
const { default: Panel } = await import('../integrations/herdr-app/blockodile/main.js');
const { ticketFlows, delivery } = await import('../integrations/herdr-app/blockodile/workflow.js');
function flowFixture(check, state = 'OPEN', head = 'abc') {
  const url = 'https://github.com/one/a/pull/94';
  const items = [
    {id:'ticket',kind:'ticket',key:'one/a#32',prs:[url],status:'done',title:'Example'},
    {id:'fix',kind:'fix',url,status:'done',followup:'findings'},
    {id:'review',kind:'findings',url,status:'done',sha:'abc',since:'prior'},
  ];
  ticketFlows({repos:'one/a',items}, [{url, head:'abc', base:'base', ...check}],
    [{number:94,state,headRefOid:head,baseRefOid:'base'}]);
  return items;
}
const progressing = flowFixture({in_progress:true});
{
  const url = 'https://github.com/one/a/pull/42';
  const row = (state, head = 'abc') => {
    const items = [{kind:'ticket',id:'t',key:'one/a#1',status:'done',prs:[url],
      checkedHead:'abc',screenQA:{[url]:{head:'abc',state}}}];
    ticketFlows({repos:'one/a',items}, [], [{number:42,state:'OPEN',headRefOid:head}]);
    return items[0];
  };
  assert.equal(row('running').status,'running');
  assert.equal(row('unavailable').status,'blocked');
  assert.match(row('unavailable').doing,/couldn.t check/i);
  assert.equal(row('passed').flow.index,5);
  assert.equal(row('skipped').flow.index,5);
  assert.equal(row('passed','def').flow.index,1);
  assert.deepEqual(row(undefined).flow.done,[0,1]);
}
assert.equal(progressing[0].flow.key, 'one/a#32');
assert.equal(progressing[0].flow.index, 4);
assert.deepEqual(progressing[0].flow.done, [0,1,2,3]);
assert.equal(progressing[0].status, 'running');
assert.ok(progressing.slice(1).every(row => row.inFlow));
const passedQA = {checks:[{name:'engine',required:true,state:'passed'}]};
assert.equal(flowFixture(passedQA)[0].flow.index, 5);
assert.equal(flowFixture(passedQA)[0].status, 'waiting');
assert.equal(flowFixture(passedQA,'MERGED')[0].status, 'done');
assert.equal(flowFixture(passedQA,'OPEN','new')[0].flow.index, 3);
assert.equal(flowFixture({checks:[{required:true,state:'failed'}]})[0].status,'blocked');
const { trackerText } = await import('../integrations/herdr-app/blockodile/ticket.js');
assert.deepEqual(
  trackerText('# Example\n\nRequirements\n--- comment by Alex:\nHello\n--- your comment:\nReply'),
  {
    body: 'Requirements',
    comments: [
      { author: 'Alex', body: 'Hello' },
      { author: 'You', body: 'Reply' },
    ],
  },
);
// With or without a backslash of its own, text from others can't start a picture.
const { withoutImages } = await import('../integrations/herdr-app/blockodile/settings.js');
for (const image of ['![x](https://example.org/a)', '\\![x](https://example.org/a)', '![x][a]'])
  assert.doesNotMatch(withoutImages(image), /!\[/);
const {resolveProject,scoped}=await import('../integrations/herdr-app/blockodile/project.js');
hooks.deregister();
// Settings waiting for approval aren't applied, so the engine reports no projects. The tab must still open to approve them.
const unapproved = { repos: '', items: [], guards: { changed: ['settings.json#autopilot'] } };
assert.equal(scoped(unapproved, 'one/a').repos, 'one/a');
assert.equal(scoped(unapproved, 'one/a').guards.changed.length, 1);
assert.throws(() => scoped({ repos: '', items: [], guards: { changed: [] } }, 'one/a'), /Add one\/a/);
assert.throws(() => scoped({ ...unapproved, repos: 'two/b' }, 'one/a'), /Add one\/a/);
delete globalThis.element;
globalThis.spaces = [{active:true,machine:null,folder:'/other',tabs:[{id:2}]},{active:false,machine:null,folder:'/home/dev/a',tabs:[{id:1}]}];
globalThis.panes = [{pane:1,tab:1,mod:'blockodile'}];
globalThis.git = ([,folder,cmd])=>({code:0,stdout:cmd==='rev-parse'?folder:'git@github.com:One/A.git'});
const panel = new Panel();
const items = ['third', 'first', 'second'].map((id, rank) => ({
  id, repo:'one/a',
  status: 'queued',
  queued: 'same',
  rank: [3, 1, 2][rank],
}));
const calls = [];
let paused = true;
panel.cli = async (args) => {
  if (args[0] === 'build-space') return JSON.stringify({available: 2**30, estimated:2**31});
  if (args[0] === 'queue') return JSON.stringify({ paused, repos:'two/b one/a',items:[...items,{repo:'two/b',status:'queued',id:'hidden',queued:'same',rank:1.5}],mine:[{repo:'two/b'}] });
  calls.push(args);
  return 'ok';
};
let task;
const cx = {
  notify() {},
  timer: {
    every(ms, fn) {
      this[ms] = fn;
    },
  },
  spawn(fn) {
    task = fn(cx);
  },
};
items.push({ id: 'archived',url:'https://github.com/one/a/issues/8', status: 'done', title: 'Previous result' });
panel.init({}, cx);
const wikiSearch = panel.wiki.search;
assert.ok(wikiSearch, 'Herdr requires Wiki search state before render');
assert.notEqual(wikiSearch, panel.input);
assert.equal(task,undefined);
panel.render(cx);
mouse.get('size:panel')({},cx);

await task;
assert.deepEqual(panel.scope,{repo:'one/a',folder:'/home/dev/a'});
globalThis.spaces.reverse();
globalThis.spaces[0].active=true;
assert.deepEqual(panel.data.mine,[]);
assert.deepEqual(panel.data.items.map(x=>x.id),['first','second','third','archived']);
async function click(id) {
  buttons.clear();
  panel.render(cx);
  assert.ok(buttons.has(id), id);
  buttons.get(id)(null, cx);
  await task;
}
// Redraw while jq is still preparing the replacement Queue's local times.
panel.data.clock = '22:14';
panel.data.items.at(-1).time = '22:10';
let duringRefresh;
globalThis.queueTimes = () => {
  timelineLabels();
  duringRefresh = [...labels];
  return {code:0, stdout:JSON.stringify({clock:'22:15', times:[null,null,null,{time:'22:11'}]})};
};
panel.load(cx, null, true);
await task;
delete globalThis.queueTimes;
assert.ok(duringRefresh.includes('22:14') && duringRefresh.includes('22:10'));
timelineLabels();
assert.ok(labels.includes('22:15') && labels.includes('22:11'));
// A failed time read leaves the Queue working, only without times.
globalThis.queueTimes = () => ({code:5, stdout:''});
panel.load(cx, null, true);
await task;
delete globalThis.queueTimes;
assert.equal(panel.error, '');
assert.equal(panel.data.clock, '');
const initialItems = panel.data.items;
const finished = [2, 5, 1, 4, 3].map(n => ({
  id: 'past-' + n, title: 'Result ' + n, status: n === 1 ? 'skipped' : 'done',
  finished: '2026-12-0' + n, inFlow: n === 1,
}));
panel.data.items = [...finished, {id:'live',status:'running'}, ...initialItems.slice(0,3)];
function timelineLabels() {
  labels.length = 0;
  buttons.clear();
  panel.render(cx);
  return labels.filter(label => /^(Result \d|Now|Next|live|first|second|third)$/.test(label));
}
const preview = ['Result 3','Result 4','Result 5','Now','live','Next','first','second','third'];
assert.deepEqual(timelineLabels(), preview);
assert.ok(![...buttons.keys()].some(id => id.startsWith('filter-')));
assert.ok(labels.includes('Show 2 earlier runs'));
await click('earlier');
assert.deepEqual(timelineLabels(), ['Result 1','Result 2', ...preview]);
assert.equal(scrolls.at(-1), 1);
assert.ok(labels.includes('Hide earlier runs'));
await click('earlier');
assert.equal(scrolls.at(-1), 0);
assert.deepEqual(timelineLabels(), preview);
panel.input.set_value('Result');
assert.deepEqual(timelineLabels().slice(0,5), ['Result 1','Result 2','Result 3','Result 4','Result 5']);
assert.ok(!buttons.has('earlier'));
await click('clear');
// An open ticket's card covers its own finished steps, and a merged one keeps its single row.
panel.data.items = [...finished,
  {id:'step',kind:'ticket',title:'Result 6',status:'done',finished:'2026-12-06',inFlow:true},
  {id:'merged',kind:'workflow',title:'Result 7',status:'done',finished:'2026-12-07',flow:{key:'one/a#7',labels:['Implement'],index:0,done:[0]}},
];
assert.deepEqual(timelineLabels().slice(0,4), ['Result 4','Result 5','Result 7','Now']);
assert.ok(labels.includes('Show 4 earlier runs'));
await click('earlier');
assert.deepEqual(timelineLabels().slice(0,7), ['Result 1','Result 2','Result 3','Result 4','Result 5','Result 6','Now']);
assert.equal(scrolls.at(-1), 5, 'the newest hidden run comes into view');
await click('earlier');
panel.data.items = finished.slice(0,4);
timelineLabels();
assert.ok(labels.includes('Show 1 earlier run'));
// A skipped run is not a result: it waits with the earlier ones, however recent.
panel.data.items = [...finished, {id:'skip',kind:'findings',title:'Result 6',status:'skipped',finished:'2026-12-06'}];
assert.deepEqual(timelineLabels().slice(0,4), ['Result 3','Result 4','Result 5','Now']);
assert.ok(labels.includes('Show 3 earlier runs'));
await click('earlier');
assert.deepEqual(timelineLabels().slice(4,7), ['Result 5','Result 6','Now']);
await click('earlier');
panel.data.items = initialItems;
await click('autopilot');
await click('cancel-global');
assert.deepEqual(calls, []);
await click('autopilot');
paused = false;
await click('confirm-global');
assert.deepEqual(calls, [], 'cancel stale toggle');
await click('refresh');
await click('autopilot');
await click('confirm-global');
assert.deepEqual(calls.shift(), ['pause']);
paused = true;
await click('refresh');
await click('autopilot');
await click('confirm-global');
assert.deepEqual(calls.shift(), ['resume']);
await click('check-tracker');
await click('confirm-global');
assert.deepEqual(calls.shift(), ['refresh']);
function drag(source, target, release = { x: 20, y: 80 }) {
  mouse.clear();
  panel.render(cx);
  mouse.get('on_mouse_down:grip-' + source)({}, cx);
  mouse.get('on_mouse_move:drop-' + target)(
    { pressed_button: 'left', bounds: { x: 0, y: 50, width: 300, height: 60 } },
    cx,
  );
  mouse.get('on_window_mouse_up:panel')({ position: release }, cx);
}
drag('third', 'third');
drag('first', 'third', { x: 20, y: 180 });
assert.equal(panel.drag, null);
assert.deepEqual(calls, []);
drag('first', 'third');
await task;
assert.deepEqual(calls.shift(), ['order', 'first', 'down', '3']);
await click('row-0');
assert.equal(panel.selected, 'archived');
panel.input.set_value('  SECOND ');
await click('row-0');
assert.equal(panel.selected, 'second');
await click('clear');
items[0].rank = 0;
drag('second', 'first');
await task;
assert.deepEqual(calls, [], 'a changed queue order invalidates the move');
items[0].rank = 3;
await click('refresh');
drag('third', 'first');
await task;
assert.deepEqual(calls.shift(), ['order', 'third', 'up', '3']);
await click('quick-third');
labels.length=0;
panel.render(cx);
assert.ok(labels.some(label=>label.includes('1.0 GiB available') && label.includes('2.0 GiB estimated')));
assert.ok(buttons.has('build-cleanup'));
await click('build-postpone');
assert.equal(panel.pending,null);
assert.equal(calls.length, 0);
await click('quick-third');
items[0].status = 'paused';
await click('confirm');
assert.deepEqual(calls, [], 'a stale confirmation must not start a paused ticket');
assert.match(panel.error, /changed/i);
await click('refresh');
await click('quick-third');
await click('confirm');
assert.deepEqual(calls, [['unpause', 'third']]);
await click('quick-third');
buttons.clear();
panel.render(cx);
const confirm = buttons.get('confirm');
confirm(null, cx);
confirm(null, cx);
await task;
assert.equal(calls.length, 2, 'double click must send just one more request');

// Start in the Queue acts on the click. Only low disk space, as above, still asks.
const fullCli = panel.cli;
panel.cli = async (args) => args[0] === 'build-space' ? JSON.stringify({ available: 2 ** 40, estimated: 2 ** 30 }) : fullCli(args);
await click('quick-first');
await task;
assert.deepEqual(calls.at(-1), ['start', 'first']);
assert.equal(panel.pending, null);
panel.cli = fullCli;
panel.selected = null;
await click('row-2');
await click('act-Pause');
assert.deepEqual(calls.at(-1), ['pause', 'first']);
items[1].kind = 'ticket';
items[1].key = 'ticket';
const originalCli = panel.cli;
panel.cli = async (args) => args[0] === 'remove' && args.length === 2
  ? JSON.stringify({id:'first',status:'queued',token:'preview',warning:'The card returns to Todo.',takeover:true,trees:[{repo:'one/a',path:'/tree',changes:2,unpushed:1,mode:'risk'}]})
  : originalCli(args);
await click('refresh');
await click('act-Remove');
panel.render(cx);
assert.ok(labels.includes('The card returns to Todo.'));
await click('delete-anyway');
assert.notEqual(calls.at(-1)[0], 'remove');
await click('confirm-delete');
assert.deepEqual(calls.at(-1), ['remove','first','preview','delete-anyway']);
panel.cli = async ([cmd]) =>
  cmd === 'board'
    ? JSON.stringify([{ key: 'ticket',repo:'one/a', url: 'https://example.org/ticket' }])
    : JSON.stringify({
        items,
        repos: 'one/a',
        mine: [{ repo: 'one/a', number: 92 }],
      });
await click('Board');
await click('row-0');
panel.render(cx);
assert.ok(buttons.has('ticket-remove'));
items[1].kind = undefined;
items[1].key = undefined;
await click('ticket-close');
await click('refresh');
await click('row-0');
// The Board only adds a ticket to the Queue, in one click. Start is the Queue's.
const boardCli = panel.cli, added = [];
panel.cli = async (args) => args[0] === 'add' ? (added.push(args), 'added') : (assert.notEqual(args[0], 'start'), boardCli(args));
await click('act-Add to queue');
assert.deepEqual(added, [['add', 'https://example.org/ticket']]);
assert.equal(panel.pending, null);
panel.cli = boardCli;
await click('ticket-close');
const pr = {
  number: 92,
  title: 'Test',
  state: 'OPEN',
  isDraft: false,
  isCrossRepository: false,
  headRefOid: 'a'.repeat(40),
  baseRefOid: 'b'.repeat(40),
  changedFiles: 0,
  updatedAt: 'test',
};
panel.gh = async (args) => (args[1] === 'list' ? [pr] : args[1] === 'view' ? pr : [[]]);
await click('Reviews');
assert.equal(panel.pending, null);
await click('row-0');
await click('section-Comments');
assert.equal(panel.section, 'Comments');
await click('section-Findings');
assert.equal(panel.section, 'Findings');
await click('section-Diff');
buttons.clear(); panel.render(cx);
assert.ok(!buttons.has('section-Wiki'));
panel.data.wikiDirByRepo='one/a=old one/a=docs/notes';
const wikiGh = panel.gh;
const wikiFiles = ['docs/notes-other/page.md','docs/notes/page.md','docs/notes/new.md','docs/notes/gone.md'].map(filename =>
  ({filename,patch:'@@ -1 +1 @@\n-old\n+new',status:'modified',additions:1,deletions:1,blob_url:'https://github.com/one/a/blob/sha/'+filename}));
wikiFiles[2].status='added';
wikiFiles[3].status='removed';
panel.gh = async args => args.at(-1).includes('/files?') ? [wikiFiles] : wikiGh(args);
globalThis.store = req => {
  assert.equal(req.listOnly,true);
  assert.equal(req.wikiDirByRepo,panel.data.wikiDirByRepo);
  return {code:0,stdout:JSON.stringify({pages:['page.md']})};
};
await click('row-0');
await click('section-Wiki');
buttons.clear(); panel.render(cx);
assert.ok(buttons.has('file-1') && !buttons.has('file-0'));
assert.equal(panel.fileIndex,1);
assert.ok(buttons.has('wiki-local'));
let openedPage;
cx.open_url = url => { openedPage = url; };
await click('wiki-revision');
assert.equal(openedPage, wikiFiles[1].blob_url);
for (const i of [2,3]) {
  await click('file-'+i);
  buttons.clear(); panel.render(cx);
  assert.ok(!buttons.has('wiki-local'));
  await click('wiki-revision');
  assert.equal(openedPage,wikiFiles[i].blob_url);
}
panel.gh = wikiGh;
delete globalThis.store;
delete cx.open_url;
await click('section-Diff');
// Merge isn't offered while the project requires more, and says what is missing.
const wikiRule = (state) => JSON.stringify([{name:'Wiki',state,why:'src/a.rs changed',fix:'Update the Wiki',evidence:''}]);
globalThis.required = wikiRule('failed');
await click('row-0');
buttons.clear(); labels.length=0; panel.render(cx);
assert.ok(!buttons.has('act-Merge PR') && buttons.has('act-Run QA'));
assert.ok(labels.includes('src/a.rs changed · Update the Wiki') && labels.some(label=>label.includes('Merge waits')));
// A run that ended is asked about again, without opening the PR anew.
globalThis.required = wikiRule('passed');
panel.recheck(cx);
await task;
await click('act-Merge PR');
assert.deepEqual(panel.pending, ['merge', 'one/a#92']);
await click('cancel');
// A push, or a failed read, takes the old answers away. The next check brings them back.
globalThis.required = 'Pull request changed';
panel.recheck(cx);
await task;
buttons.clear(); labels.length=0; panel.render(cx);
assert.ok(!buttons.has('act-Merge PR') && !labels.includes('src/a.rs changed · Update the Wiki'));
assert.ok(labels.some(label=>label.includes('Requirements unavailable')));
delete globalThis.required;
panel.recheck(cx);
await task;
await click('act-Merge PR');
await click('cancel');
await click('act-Run QA');
assert.equal(panel.buildPreview.action[0],'qa');
await task;
assert.equal(panel.pending, null);
buttons.clear();
panel.render(cx);
assert.equal(panel.qaRuns.size, 1, panel.error);
assert.ok(!buttons.has('act-Merge PR'));
globalThis.qaResult =
  JSON.stringify({
    checks: [{ name: 'Unit tests', required: true, state: 'failed', seconds: 2, why: 'Exit 1' }],
  }) + '\n{"complete":true}\n';
cx.timer[2000](cx);
await task;
delete globalThis.qaResult;
buttons.clear();
panel.render(cx);
assert.ok(labels.includes('Unit tests'));
assert.ok(!buttons.has('act-Merge PR'));
// Behind its base or in conflict, your PR offers Sync in one click, and Merge only comes back after it.
const ghBefore = panel.gh, cliBefore = panel.cli, itemsBefore = panel.data.items;
let compared = { behind_by: 2 };
// The tab lists its own copy of each PR.
const change = (fields) => Object.assign(panel.pulls.find((p) => p.number === 92), Object.assign(pr, fields));
change({ author: { login: 'me' }, mergeable: 'CONFLICTING', baseRefName: 'main' });
panel.gh = async (args) =>
  args[1] === 'user' ? { login: 'me' } : args[1].includes('/compare/') ? compared : ghBefore(args);
const actionsShown = async () => {
  await click('row-0');
  buttons.clear(); labels.length = 0; panel.render(cx);
  return ['Sync', 'Merge PR'].filter((name) => buttons.has('act-' + name)).join();
};
panel.qaRuns.clear();
assert.equal(await actionsShown(), 'Sync');
assert.ok(labels.includes('Merge conflicts'));
change({ mergeable: 'MERGEABLE' });
assert.equal(await actionsShown(), 'Sync');
assert.ok(labels.includes('Behind main'));
let synced;
panel.cli = async (args) => { synced = args; return 'queued'; };
await click('act-Sync');
assert.deepEqual(synced, ['sync', 'one/a#92']);
assert.equal(panel.message, 'queued');
// A round already on its branch is the one to open, and someone else's PR isn't yours to sync.
panel.data.items = [{ id: 'fix-one-a-92', kind: 'fix', followup: 'sync', repo: 'one/a', number: 92, status: 'running' }];
assert.equal(await actionsShown(), '');
assert.ok(buttons.has('open-round'));
panel.data.items = itemsBefore;
change({ author: { login: 'you' } });
assert.equal(await actionsShown(), '');
assert.ok(labels.includes('Behind main'));
compared = { behind_by: 0 };
assert.equal(await actionsShown(), 'Merge PR');
panel.gh = ghBefore;
panel.cli = cliBefore;
panel.review.pr.isDraft = true;
buttons.clear();
panel.render(cx);
assert.ok(!buttons.has('act-Review PR'));
assert.ok(buttons.has('act-Mark ready'));
panel.review.pr.isDraft = false;
await click('act-Review PR');
assert.deepEqual(panel.pending, ['findings', 'one/a#92']);

await click('Queue');
panel.data.items.unshift(
  {
    id: 'run',
    status: 'running',
    kind: 'ticket', key: 'one/a#32',
    title: 'Live ticket',
    doing: 'Testing changes',
    limit: 30,
    elapsed: 12,
  },
  { id: 'held', status: 'flagged', note: 'Needs review' },
);
labels.length = 0;
buttons.clear();
panel.render(cx);
panel.data.items.unshift(progressing[0]);
panel.render(cx);
assert.ok(labels.includes('✓ Re-review'));
assert.ok(labels.includes('QA'));
assert.ok(buttons.has('review-workflow-ticket-94'));
assert.ok(!buttons.has('pause-workflow-ticket-94'));
assert.ok(!buttons.has('focus-workflow-ticket-94'));
panel.data.items.shift();
assert.ok(labels.includes('12 of 30 min'));
assert.ok(labels.includes('Testing changes'));
assert.ok(labels.includes('Needs review'));
assert.ok(buttons.has('focus-run'));
assert.ok(buttons.has('pause-run'));
assert.ok(labels.includes('Ticket implementation   ·   a #32'));
const review = {
  id: 'check', kind: 'findings', status: 'running', title: 'Review title',
  repo: 'one/a', number: 94, doing: 'Running', project: { review: { paired: true } },
};
panel.data.items.unshift(review);
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('PR review   ·   a PR #94'));
review.since = '9c025a30768';
panel.selected = review.id;
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('PR re-review   ·   a PR #94'));
assert.ok(labels.includes('Checking changes since 9c025a3'));
assert.ok(labels.includes('PR Review Toolkit + Ponytail'));
assert.equal(labels.filter(label => label === review.title).length, 1);
Object.assign(review, {kind: 'fix', followup: 'findings'});
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('PR fixes   ·   a PR #94'));
assert.ok(!labels.includes('PR Review Toolkit + Ponytail'));
panel.data.items.shift();
panel.selected = null;
globalThis.commands = [];
globalThis.spaces[0].id = 'project';
const info = JSON.stringify({bin:'/opt/homebrew/bin/herdr',session:'autopilot'});
const originalCLI = panel.cli;
const liveData = panel.data;
panel.cli = async (args) => {
  if (args[0] === 'queue') return JSON.stringify({...liveData,items:liveData.items.map(row=>({...row,repo:'one/a'}))});
  assert.deepEqual(args,['focus','run','--attach-info']);
  return info;
};
await click('focus-run');
panel.cli = originalCLI;
assert.deepEqual(globalThis.commands[0], ['tab.new', {space:'project',folder:'/home/dev/a',name:'Runs · autopilot',argv:['/opt/homebrew/bin/herdr','--session','autopilot']}]);
globalThis.spaces[0].tabs.push({id:3,name:'Runs · autopilot'});
panel.openSession(info);
assert.deepEqual(globalThis.commands[1], ['tab.select',{id:3}]);
assert.throws(()=>panel.openSession(''), /Update/);
assert.ok(buttons.has('approve-held'));
assert.ok(!mouse.has('on_mouse_down:grip-run'));

panel.page = 'Board';
panel.board = [];
panel.busy = true;
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Loading tickets…'));
assert.ok(!labels.includes('0 tickets'));
panel.board = [{ key: 'demo', title: 'Cached ticket' }];
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Cached ticket'));
assert.ok(!labels.includes('Loading tickets…'));
panel.busy = false;
panel.setBoard([
  { key: 'one/a#1', title: 'Implement', status: 'Todo', type: 'enhancement, P1' },
  { key: 'two/b#2', title: 'Review me', status: 'Open' },
  { key: 'one/a#3', status: 'Done', title: 'Shipped' },
]);
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Todo') && labels.includes('Done') && !labels.includes('Open'));
assert.ok(labels.includes('P1'));
assert.ok(!buttons.has('project-all'));
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Implement') && !labels.includes('Review me'));
function dropTicket(lane) {
  mouse.clear();
  panel.render(cx);
  mouse.get('on_mouse_down:row-0')({ position: { x: 10, y: 30 } }, cx);
  mouse.get('on_mouse_move:lane-' + lane)(
    { pressed_button: 'left', bounds: { x: 250, y: 0, width: 230, height: 500 } },
    cx,
  );
  mouse.get('on_window_mouse_up:panel')({ position: { x: 300, y: 80 } }, cx);
}
dropTicket('Done');
assert.deepEqual(panel.pending, ['move', 'one/a#1', 'Done']);
await click('cancel');
dropTicket('Done');
const source = structuredClone(panel.board);
panel.cli = async (args) => {
  if (args[0] === 'board') return JSON.stringify(source);
  if (args[0] === 'queue') return JSON.stringify({ repos:'one/a',paused: true, items: [], mine: [] });
  calls.push(args);
  return 'ok';
};
source[0].status = 'In Progress';
await click('confirm');
assert.match(panel.error, /Ticket changed/);
assert.notEqual(calls.at(-1)[0], 'move');
await click('refresh');
dropTicket('Done');
await click('confirm');
assert.deepEqual(calls.at(-1), ['move', 'one/a#1', 'Done']);

// The large lane renders just the requested window. Hit testing must include the scroll offset.
await task;
panel.setBoard([
  ...Array.from({ length: 1000 }, (_, i) => ({
    key: 'one/a#' + i,
    status: 'Todo',
    title: 'Large ticket ' + i,
    url: 'https://example.org/' + i,
  })),
  { key: 'one/a#done', status: 'Done' },
]);
panel.pending = null;
panel.selected = null;
labels.length = 0;
panel.render(cx);
assert.equal(labels.filter((x) => x.startsWith('Large ticket ')).length, 6);
mouse.get('on_mouse_down:stack-Todo-all-area')({
  position: { x: 10, y: 30 },
  local_position: { x: 10, y: 20 },
  bounds: { width: 220 },
});
assert.equal(panel.drag.ticket.key, 'one/a#2');
panel.drag = null;
const activate = (key) => mouse.get('item:stack-Todo-all')(key, cx);
let releaseIssue;
const issueCalls = [];
panel.gh = async (args) => {
  const path = args.at(-1);
  issueCalls.push(path);
  if (path.includes('/comments?'))
    return [
      [{ user: { login: 'sam' }, created_at: '2026-12-17T10:00:00Z', body: 'First comment' }],
      [{ body: 'Last comment' }],
    ];
  if (path.endsWith('/1'))
    return new Promise((resolve) => {
      releaseIssue = resolve;
    });
  return { body: 'Acceptance criteria', user: { login: 'dev' } };
};
activate('ticket:one/a#1');
const olderIssue = task;
activate('ticket:one/a#2');
await task;
assert.equal(issueCalls.length, 4);
releaseIssue({ body: 'Wrong ticket' });
await olderIssue;
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Acceptance criteria'));
assert.ok(labels.includes('First comment') && labels.includes('Last comment'));
assert.ok(!labels.includes('Wrong ticket'));
await click('ticket-thread');
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Last comment') && !labels.includes('Acceptance criteria'));
await click('ticket-overview');
assert.equal(issueCalls.length, 4);
labels.length = 0;
panel.render(cx);
assert.ok(labels.indexOf('Add to queue') > labels.indexOf('Large ticket 2'));
assert.ok(labels.indexOf('Add to queue') < labels.indexOf('Large ticket 3'));
const field = panel.ticket.draft.field;
const literal = '@file **test**\n$(echo hello)';
field.set_value(literal);
panel.render(cx);
const post = buttons.get('ticket-post');
const posts = [];
panel.gh = async (args) => {
  posts.push(args);
  if (posts.length === 1) throw Error('offline');
  return { id: 123, body: literal, user: { login: 'me' } };
};
post(null, cx);
post(null, cx);
await task;
assert.equal(posts.length, 1);
assert.deepEqual(posts[0], [
  'api',
  '--method',
  'POST',
  'repos/one/a/issues/2/comments',
  '--raw-field',
  'body=' + literal,
]);
assert.equal(field.value(), literal);
assert.match(panel.ticket.draft.error, /offline/);
await click('ticket-post');
assert.equal(field.value(), '');
assert.equal(panel.ticket.comments.at(-1).body, literal);
post(null, cx);
assert.equal(posts.length, 2);
const largeCli = panel.cli, queued = [];
panel.cli = async (args) => args[0] === 'add' ? (queued.push(args), 'added') : largeCli(args);
activate('add:one/a#2');
await task;
assert.deepEqual(queued, [['add', 'https://example.org/2']]);
assert.equal(panel.pending, null);
panel.cli = largeCli;
panel.gh = async (args) => {
  if (args.at(-1).includes('/comments?')) throw Error('Could not read thread');
  return { body: 'Still available' };
};
activate('ticket:one/a#3');
await task;
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Still available'));
assert.ok(labels.some((label) => label.includes('Could not read thread')));
await click('ticket-close');
assert.equal(panel.selected, null);
// Herdr rejects event handlers during layout, including on completed local tickets.
const done = Array.from({ length: 43 }, (_, i) => ({
  key: 'one/a#' + (101 + i), title: 'Finished ' + i, status: 'Done', done: true,
}));
panel.setBoard(done);
const localDone = { kind: 'ticket', id: 'finished', key: done.at(-1).key, status: 'done' };
panel.data.items.push(localDone);
panel.render(cx);
const showDone = lists.get('stack-Done-all');
labels.length = 0;
let lastKey;
for (let start = 0; start < done.length; start += 6) lastKey = showDone(start).at(-1);
assert.deepEqual(labels.filter(x => x.startsWith('Finished ')), done.map(row => row.title));
mouse.get('item:stack-Done-all')(lastKey, cx);
await task;
assert.equal(panel.selected, localDone.key);
panel.render(cx);
const originalPreviewRemoval = panel.previewRemoval;
const previews = [];
panel.previewRemoval = (_, ticket) => previews.push(ticket);
const secondaryClick = mouse.get('secondary:stack-Done-all');
secondaryClick(lists.get('stack-Done-all')(0)[0], {}, cx);
assert.deepEqual(previews, []);
secondaryClick(lastKey, {}, cx);
assert.deepEqual(previews, [localDone]);
panel.previewRemoval = originalPreviewRemoval;
panel.data.items.pop();
await click('ticket-close');
const savedBoard = panel.board;

let resolveBoard,
  reads = 0;
panel.cli = async ([cmd]) => {
  if (cmd === 'board') {
    reads++;
    return new Promise((resolve) => {
      resolveBoard = resolve;
    });
  }
  return JSON.stringify({ repos:'one/a',items: [], mine: [] });
};
panel.load(cx, null, true);
assert.equal(reads, 0);
panel.load(cx);
const flight = task;
panel.load(cx, null, true);
assert.equal(reads, 1);
assert.equal(panel.busy, false);
assert.equal(panel.board, savedBoard);
await click('Queue');
resolveBoard(JSON.stringify(source));
await flight;
assert.equal(panel.page, 'Queue');
assert.deepEqual(panel.board, source);
assert.equal(panel.scope.repo,'one/a');
await click('Board');
assert.equal(reads, 1);

panel.cli = async () =>
  JSON.stringify({ repos: 'one/a', items: [], mine: [], guards: { changed: [] } });


const edits = [];
globalThis.store = (req) => {
  if (req.change) edits.push(req.change);
  if (req.section === 'skills') {
    assert.equal(req.scope, 'local');
    return {code:0, stdout:JSON.stringify([
      {provider:'codex',path:'/home/dev/.agents/skills/blockodile/SKILL.md',
       available:true,status:'Missing',actions:['Install'],version:'missing'},
    ])};
  }
  return {
    code: 0,
    stdout: JSON.stringify({
      model: 'opus',
      ticket: 'codex',
      providers: {},
      enabled: true,
      provider: 'claude',
      checks: [],
      version: 'v1',
    }),
  };
};
await click('Settings');
await click('model');
await click('model-sonnet');
await click('effort');
await click('effort-high');
await click('ticket');
await click('ticket-gpt-6.3-astra');
await click('Queue');
assert.equal(panel.page, 'Settings');
await click('save');
assert.deepEqual(edits.pop(), { model: 'sonnet', effort: 'high', ticket: 'gpt-6.3-astra' });
await click('settings-providers');
await click('provider-implementation-codex');
await click('provider-review-both');
await click('skill-codex-Install');
assert.deepEqual(edits.pop(), {provider:'codex',action:'Install',version:'missing',path:'/home/dev/.agents/skills/blockodile/SKILL.md'});
await click('provider-fixing-claude');
assert.ok(!buttons.has('provider-fixing-both'));
await click('save');
assert.deepEqual(edits.pop(),{providers:{implementation:'codex',review:'both',fixing:'claude'}});
await click('settings-review');
buttons.clear();
panel.render(cx);
assert.ok(!buttons.has('flow-paired') && !buttons.has('provider-both'));
panel.preferences.rules.set_value('Check migrations');
await click('save');
assert.deepEqual(edits.pop(), {rules:'Check migrations'});
await click('scope-project');
await click('provider-both');
await click('save');
assert.deepEqual(edits.pop(), {provider:'both',required:{review:false,screenshots:[],wiki:[]}});
await click('require-review');
panel.preferences.shots.set_value('apps/web, src/*.vue');
panel.preferences.pages.set_value('src');
await click('save');
assert.deepEqual(edits.pop().required, {review:true,screenshots:['apps/web','src/*.vue'],wiki:['src']});
await click('scope-local');
const previousCli = panel.cli;
let active = true;
panel.cli = async () => JSON.stringify({
  repos: 'one/a two/b', herdrSession: 'existing',
  items: active ? [{repo:'two/b',status:'running',id:'other'}] : [],
});
await click('settings-session');
assert.equal(panel.preferences.session.value(), 'existing');
panel.preferences.session.set_value('new-session');
await click('save');
assert.equal(edits.length, 0);
assert.equal(panel.preferences.deferred, true);
active = false;
cx.timer[10000](cx);
await task;
assert.deepEqual(edits.pop(), {name:'new-session'});
assert.equal(panel.preferences.deferred, false);
panel.data.herdrSession = 'new-session';
panel.data.guards = {changed:[], fresh:false, sum:'approved'};
labels.length = 0;
panel.render(cx);
assert.ok(labels.some(label => label.includes('Approved · Restart')));
assert.ok(!labels.some(label => label.includes('Verified by the engine')));
panel.startupGuards = 'approved';
labels.length = 0;
panel.render(cx);
assert.ok(labels.some(label => label.includes('Verified by the engine')));
panel.cli = previousCli;
const cleanupCalls=[];
const savedQueue=panel.cli;
panel.cli=async(args)=>{
  if(args[0]!=='cleanup')return savedQueue(args);
  cleanupCalls.push(args);
  if(args.length===3)return 'removed';
  return JSON.stringify({trees:[{path:'/ws/tree',id:'ready',token:'abc'},{path:'/ws/dirty',id:'dirty',why:'uncommitted'}],
    sessions:[{id:'lost',status:'failed',why:'Worker stopped'}]});
};
await click('settings-cleanup');
await click('cleanup-mode-auto');
await click('save');
assert.deepEqual(edits.pop(),{automatic:true});
await click('cleanup-remove-0');
assert.ok(!buttons.has('cleanup-remove-1'));
assert.equal(cleanupCalls.length,1);
await click('cleanup-confirm-0');
assert.deepEqual(cleanupCalls[1],['cleanup','one/a','abc']);
await click('cleanup-recover-lost');
assert.equal(panel.page,'Queue');
assert.equal(panel.target.id,'lost');
panel.cli=savedQueue;
await click('Settings');
await click('settings-qa');
await click('add-check');
const row = panel.preferences.rows[0];
row.name.set_value('lint');
row.run.set_value('pnpm lint');
await click('check-0-required');
await click('save');
assert.deepEqual(edits.pop(), {
  checks: [{ name: 'lint', run: 'pnpm lint', required: true, timeoutMinutes: 20, needs: [] }],
});
const checks = [];
const wikiRuns = [];
const savedCli = panel.cli,
  savedStore = globalThis.store;
panel.cli = async (args) => {
  if (args[0] === 'wiki') {
    wikiRuns.push(args);
    return 'queued';
  }
  return savedCli(args);
};
globalThis.store = () => ({
  code: 0,
  stdout: JSON.stringify({
    folder: '/home/dev/a',
    wiki: { enabled: true, updateOnPullRequest: true },
  }),
});
const setupCalls = [];
let setupFails = '';
globalThis.setup = ([, action, folder, request]) => {
  setupCalls.push({ action, folder, ...JSON.parse(request) });
  if (action === 'setup' && setupFails) return { code: 1, stdout: '', stderr: setupFails };
  return { code: 0, stdout: JSON.stringify(action === 'preview' ? {
    sources: ['npm · package.json'], version: 'v1',
    files: [{path:'instructions.md', after:'Guide\n'}, {path:'qa.json', after:'Checks\n'}],
  } : 'https://github.com/one/a/pull/42') };
};
panel.data.wikiDirByRepo = 'two/b=notes one/a=docs/vault';
await click('settings-setup');
assert.deepEqual(setupCalls, [{action:'preview', folder:panel.scope.folder, repo:'one/a', wiki:'docs/vault'}]);
await click('setup-cancel');
assert.equal(setupCalls.length, 1);
await click('setup-preview');
await click('setup-file-0');
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('+Checks') && !labels.includes('+Guide'));
setupFails = 'Setup changed';
await click('setup-publish');
labels.length = 0;
panel.render(cx);
assert.ok(labels.includes('Setup changed') && labels.includes('+Checks'), 'a failure keeps the selection');
setupFails = '';
await click('setup-publish');
assert.deepEqual(setupCalls.at(-1), {action:'setup', folder:panel.scope.folder, repo:'one/a', wiki:'docs/vault', version:'v1', paths:['qa.json']});
labels.length = 0;
panel.render(cx);
assert.ok(labels.some(l => l.includes('/pull/42')));
assert.equal(edits.length, 0);
globalThis.readiness = (args) => {
  checks.push(args);
  return {
    code: 0,
    stdout: JSON.stringify({
      at: '2026-12-17',
      level: 2,
      name: 'Documented',
      total: 3,
      passed: 1,
      next: { level: 3, name: 'Standardized', criteria: ['test'], need: 1 },
      history: [],
      pillars: [{ pillar: 'Testing', passed: 1, total: 2 }],
      criteria: [
        {
          id: 'test',
          pillar: 'Testing',
          name: 'Tests',
          result: 'failed',
          reason: 'Missing',
          fix: 'Add tests',
          level: 2,
        },
      ],
    }),
  };
};
await click('Readiness');
assert.deepEqual(checks[0], ['readiness', '/home/dev/a', '--json', '--last']);
panel.render(cx);
assert.ok(labels.includes('Add tests'));
assert.ok(!buttons.has('wiki-prepare'));
await click('ready-run');
assert.deepEqual(checks.at(-1), ['readiness', '/home/dev/a', '--json']);
await click('ready-wiki');
await click('wiki-prepare');
await click('wiki-cancel');
assert.deepEqual(wikiRuns, []);
await click('wiki-prepare');
await click('wiki-confirm');
assert.deepEqual(wikiRuns, [['wiki', 'one/a']]);
assert.equal(checks.at(-1).at(-1), '--last');
const readinessStore = globalThis.store;
globalThis.store = ({section,page='index.md'})=>{
  assert.equal(section,'wiki');
  return {code:0,stdout:JSON.stringify({pages:['index.md','wiki/setup.md'],page,revision:'b'.repeat(40),
    freshness:{state:'stale',commit:'a'.repeat(40),changes:['src/guide.js']},
    body:page==='index.md'?'[[wiki/setup|Guide]]':'# Set up'})};
};
panel.busy = true;
panel.background = true;
await click('Wiki');
assert.equal(panel.page,'Readiness');
panel.busy = false;
panel.background = false;
await click('Wiki');
panel.render(cx);
assert.ok(labels.includes('[Guide](wiki:1)'));
assert.ok(labels.includes('src/guide.js') && labels.some(label=>label.includes('Stale')));
const loadedWiki=panel.wiki.doc;
const browseWiki=globalThis.store;
globalThis.store = req => {
  assert.equal(req.revision,loadedWiki.revision);
  assert.equal(req.repo,'one/a');
  assert.equal(req.page,'index.md');
  assert.equal(req.question,'Why?');
  return {code:0,stdout:JSON.stringify({provider:'claude',answer:'See [1]',missing:'No code',
    links:[{label:'PR #1',url:'https://github.com/one/a/pull/1'}]})};
};
panel.wiki.question.set_value('Why?');
await click('wiki-ask');
panel.render(cx);
assert.ok(labels.includes('See [1]') && labels.includes('No code'));
cx.open_url=url=>{openedPage=url;};
await click('wiki-source-0');
assert.equal(openedPage,'https://github.com/one/a/pull/1');
delete cx.open_url;
globalThis.store=browseWiki;
panel.wiki.doc=undefined;
panel.render(cx);
assert.ok(buttons.has('wiki-home'));
panel.wiki.doc=loadedWiki;
mouse.get('link')('wiki:1',cx);
await task;
assert.equal(panel.wiki.doc.page,'wiki/setup.md');
assert.equal(panel.wiki.response,undefined);
panel.wiki.search.set_value('setup');
buttons.clear();
panel.render(cx);
assert.ok(buttons.has('page-wiki/setup.md'));
assert.ok(!buttons.has('page-index.md'));
await click('wiki-home');
assert.equal(panel.wiki.doc.page,'index.md');
assert.equal(panel.wiki.search, wikiSearch);
assert.equal(wikiSearch.value(), 'setup');
globalThis.store=readinessStore;
await click('wiki-auto');
assert.equal(panel.page,'Readiness');
assert.equal(panel.readiness.wikiOpen,true);
assert.equal(wikiRuns.length,1);
panel.cli = savedCli;
delete globalThis.readiness;
globalThis.store = savedStore;
await click('Settings');
delete globalThis.store;

// A home-based space uses only its own terminal folders. Never guess across checkouts.
globalThis.git = ([,folder,cmd])=>({code:folder==='/home/dev'?1:0,stdout:cmd==='rev-parse'?folder:'https://github.com/two/b.git'});
globalThis.spaces[0].folder='/home/dev';
globalThis.panes.push({tab:2,cwd:'/other'}, {tab:1,cwd:'/work'});
assert.deepEqual(await resolveProject(1),{repo:'two/b',folder:'/work'});
const githubCheckout = globalThis.git;
globalThis.git = ([,folder,cmd]) => ({code:cmd === 'rev-parse' ? 0 : 1, stdout:folder});
assert.deepEqual(await resolveProject(1),{folder:'/home/dev'});
const local = new Panel();
local.init({}, cx);
local.pane = 1;
local.load(cx);
await task;
buttons.clear();
local.render();
buttons.get('setup-preview')(null, cx);
await task;
assert.deepEqual(setupCalls.at(-1), {action:'preview', folder:'/home/dev'});
buttons.clear();
labels.length = 0;
local.render();
assert.ok(labels.includes('+Guide') && !buttons.has('setup-publish'), 'no origin: preview only');
globalThis.git = ([,folder,cmd]) => ({code:cmd === 'rev-parse' ? 0 : null, stdout:folder});
await assert.rejects(resolveProject(1),/origin/);
globalThis.git = githubCheckout;
globalThis.panes.push({tab:1,cwd:'/another'});
await assert.rejects(resolveProject(1),/Multiple checkouts/);
globalThis.spaces[0].machine='remote';
await assert.rejects(resolveProject(1),/local Herdr/);
assert.throws(()=>scoped({repos:'one/a'},'two/b'),/Add two/);

// Finished and failed attempts open by ID even from a collapsed timeline.
const budget = 'Source exceeded the 650000-byte limit';
const attempt = {kind:'ticket',key:'one/a#55',repo:'one/a',id:'attempt-2',started:'2026-12-11',status:'failed',note:budget,stage:'Planning'};
panel.page='Board';
panel.scope={repo:'one/a',folder:'/work'};
panel.error=panel.query='';
panel.pending=panel.selected=panel.ticket=null;
panel.busy=false;
panel.data={repos:'one/a',paused:true,items:finished.map(row=>({...row,repo:'one/a'}))};
panel.data.items.push({id:'live',status:'running',repo:'one/a'});
panel.cli=async args=>{assert.equal(args[0],'queue');return JSON.stringify(panel.data)};
panel.visit(cx,'Queue',finished[2]);
await task;
assert.equal(panel.selected,'past-1');
assert.deepEqual(timelineLabels(),['Result 1']);
panel.input.set_value('Result 2');
assert.deepEqual(timelineLabels(),['Result 2']);
panel.input.set_value('live');
assert.deepEqual(timelineLabels(),['Now','live']);
await click('clear');
assert.deepEqual(timelineLabels(),['Result 3','Result 4','Result 5','Now','live']);
panel.page='Board';
panel.returnTo=panel.selected=null;
panel.data.items=[{...attempt,id:'attempt-1',started:'2026-12-10',note:'Earlier failure'},attempt];
panel.setBoard([{key:attempt.key,title:'Ticket flow',status:'In Progress'}]);
const handle=panel.boardHandles.get('In Progress');
labels.length=0;
panel.render(cx);
assert.ok(labels.some(label=>label.includes('650000')));
await click('row-0');
assert.equal(panel.page,'Queue');
assert.equal(panel.selected,attempt.id);
labels.length=0;
panel.render(cx);
assert.ok(labels.includes(budget) && labels.includes('Stage · Planning') && labels.includes('Log unavailable'));
assert.ok(buttons.has('retry-attempt-2'));
const interrupted=panel.data.items.find(row=>row.id==='attempt-2');
interrupted.recovery={action:'inspect',reason:'Inspect local edits before retrying'};
buttons.clear(); labels.length=0; panel.render(cx);
assert.ok(labels.some(label=>label.includes('Inspect local edits')));
assert.ok(!buttons.has('recover-attempt-2'));
await click('retry-attempt-2');
assert.deepEqual(panel.pending,['retry','attempt-2'],'an interrupted run can start over, after a confirmation');
labels.length=0; panel.render(cx);
assert.ok(labels.some(label=>label.includes('queues it again')));
panel.pending=null; panel.buildPreview=null;
buttons.clear();
interrupted.recovery={action:'resume',reason:'Open the saved session',token:'fresh'}; panel.render(cx);
assert.ok(buttons.has('recover-attempt-2') && buttons.has('retry-attempt-2'),'a session that no longer opens can still be retried');
buttons.clear();
interrupted.recovery={action:'retry',reason:'Retry verified step',token:'fresh'};
panel.render(cx);
assert.ok(!buttons.has('retry-attempt-2'));
// These act on the click. What the engine was asked is kept, and nothing is reloaded in between.
const acted=[], realLoad=panel.load;
panel.load=(_,action)=>{panel.pending=null; acted.push(action)};
await click('recover-attempt-2');
assert.deepEqual(acted.pop(),['recover','attempt-2','fresh']);
panel.buildPreview=null; delete interrupted.recovery; panel.render(cx);
assert.equal(panel.pending,null);
// A provider that ran out: the other one for this step, or Claude's own session when it had changed something.
interrupted.note='Claude usage limit reached. Resets Tue 22 Dec 18:00.';
interrupted.failure={kind:'quota',provider:'claude',switch:['codex'],resume:false};
buttons.clear(); labels.length=0; panel.render(cx);
assert.ok(labels.includes(interrupted.note));
assert.ok(buttons.has('retry-attempt-2') && !buttons.has('continue-attempt-2'));
await click('switch-attempt-2');
assert.deepEqual(acted.pop(),['retry','attempt-2','--with','codex']);
panel.buildPreview=null;
interrupted.failure={kind:'quota',provider:'claude',switch:[],resume:true};
buttons.clear(); panel.render(cx);
assert.ok(!buttons.has('switch-attempt-2'));
await click('continue-attempt-2');
assert.deepEqual(acted.pop(),['continue','attempt-2']);
panel.buildPreview=null; panel.load=realLoad;
// A retry that throws away saved work still asks.
await click('retry-attempt-2');
labels.length=0; panel.render(cx);
assert.ok(labels.some(label=>label.includes('starts over')));
panel.pending=null; panel.buildPreview=null; interrupted.note=budget; delete interrupted.failure; panel.render(cx);
// Retry and Approve only queue it, so the tab starts it too: no second click with Autopilot off.
const sent=[], queueCli=panel.cli;
panel.cli=async(args)=>{if(args[0]==='queue')return JSON.stringify(panel.data);if(args[0]!=='build-space')sent.push(args);return 'ok'};
await click('retry-attempt-2');
await task;
assert.deepEqual(sent,[['retry','attempt-2'],['start','attempt-2']],panel.error);
// Another run has the slot: it waits its turn, which is no error.
const slotCli=panel.cli; sent.length=0;
panel.cli=async(args)=>{const out=await slotCli(args);if(args[0]==='start')throw Error('attempt-2 queued: 1/1 tickets already running');return out};
await click('retry-attempt-2');
await task;
assert.equal(sent.length,2); assert.equal(panel.error,'');
// With Autopilot on, the queue takes it in its own order.
panel.data.paused=false; sent.length=0;
await click('retry-attempt-2');
await task;
assert.deepEqual(sent,[['retry','attempt-2']]);
panel.data.paused=true;
panel.cli=queueCli;
await click('back-ticket');
assert.equal(panel.page,'Board');
assert.equal(panel.boardHandles.get('In Progress'),handle);
panel.render(cx);
mouse.get('key:row-0')({keystroke:'enter'},cx);
await task;
assert.equal(panel.selected,attempt.id);
await click('back-ticket');
panel.render(cx);
panel.input.submit({},cx);
await task;
assert.equal(panel.selected,attempt.id);
panel.data.items=[];
labels.length=0;
panel.render(cx);
assert.ok(labels.some(label=>label.includes('Run unavailable') && label.includes(budget)));
const workflowPr = {state:'OPEN',headRefOid:'a',baseRefOid:'b'};
const reviewed = {kind:'findings',status:'done',sha:'a',baseSha:'b'};
const qa = {head:'a',base:'b',...passedQA};
const cleanReport = {head:'a',findings:[]};
const passedScreen = [{name:'On-screen QA',state:'passed'}];
const broken = {...qa,checks:[{name:'engine',required:true,state:'failed'}]};
assert.equal(delivery(workflowPr,reviewed,cleanReport,broken,passedScreen).verification,'Check required tests');
assert.equal(delivery(workflowPr,reviewed,cleanReport,null,[...passedScreen,{name:'QA: engine',state:'waiting'}]).verification,'Check required tests');
assert.equal(delivery(workflowPr,reviewed,cleanReport,qa).next,'Confirm merge in Reviews');
assert.equal(delivery(workflowPr,{...reviewed,status:'failed'},cleanReport,qa).next,'Retry failed review');
assert.equal(delivery(workflowPr,reviewed,{head:'a',findings:[{state:'open'}]},qa).next,'Resolve 1 open finding');
assert.equal(delivery({...workflowPr,headRefOid:'c'},reviewed,cleanReport,qa).next,'Review again');
assert.equal(delivery({state:'MERGED'}).next,'Merged');
const need = (state,fix='') => ({name:'Wiki',state,why:'src/a.rs changed',fix,evidence:''});
assert.equal(delivery(workflowPr,reviewed,cleanReport,qa,[need('failed','Update the Wiki')]).next,'Update the Wiki');
assert.equal(delivery(workflowPr,reviewed,cleanReport,qa,[need('waiting')]).next,'src/a.rs changed');
assert.equal(delivery(workflowPr,reviewed,cleanReport,qa,[need('passed'),need('inapplicable')]).next,'Confirm merge in Reviews');
assert.equal(delivery({state:'CLOSED'}).next,'Closed without merge');

panel.globalAction='resume';
panel.data.mergeSync={};
panel.cli=async ([cmd])=>{if(cmd==='reconcile')return '';return JSON.stringify(panel.data)};
panel.reconcile(cx);
await task;
assert.equal(panel.globalAction,'resume','background sync keeps the open confirmation');
panel.globalAction=null;
// A background sync refreshes Reviews' data and keeps the reader's place.
const reading={files:[]};
Object.assign(panel,{page:'Reviews',review:reading,section:'Files',fileIndex:3,offset:40,fetching:false,busy:false});
panel.data.items=[{...attempt,note:'before'}];
panel.cli=async ([cmd])=>cmd==='reconcile'?'':JSON.stringify({...panel.data,items:[{...attempt,note:'after'}]});
panel.reconcile(cx);
await task;
assert.equal(panel.data.items[0].note,'after');
assert.deepEqual([panel.review,panel.section,panel.fileIndex,panel.offset,panel.busy],[reading,'Files',3,40,false]);
// Whatever loads meanwhile wins over the background sync's older answer.
const newer={...panel.data,items:[{...attempt,note:'newer'}]};
panel.cli=async ([cmd])=>{if(cmd==='reconcile')return '';panel.request++;panel.data=newer;return JSON.stringify({...newer,items:[]})};
panel.reconcile(cx);
await task;
assert.equal(panel.data,newer);
// Changed files that wait for approval: the Queue names them, and Approve opens the engine's dialog.
let trusts=false; const asked=[];
const waits={...newer,guards:{changed:['autopilot.sh','/home/dev/.config/blockodile/settings.json#autopilot']}};
Object.assign(panel,{page:'Queue',review:null,data:waits,error:'',busy:false});
panel.cli=async ([cmd])=>{
  if(cmd!=='guards')return JSON.stringify(trusts?{...waits,guards:{changed:[]}}:waits);
  asked.push(cmd);
  if(!trusts)throw Error('not approved: User canceled. not trusted: the next run waits for your Approve in the window');
  return 'guard files trusted';
};
labels.length=0; panel.render(cx);
assert.ok(labels.includes('Nothing starts until you approve 2 changed files'));
assert.ok(labels.includes('autopilot.sh · settings.json#autopilot'));
await click('approve-guards'); await task;
assert.deepEqual([asked.length,panel.error,panel.data.guards.changed.length],[1,'',2],'Cancel leaves it waiting, without an error');
trusts=true;
await click('approve-guards'); await task;
labels.length=0; panel.render(cx);
assert.deepEqual([panel.error,labels.some(l=>l.startsWith('Nothing starts until'))],['',false]);
panel.data={...newer,guards:{changed:['autopilot.sh']}};
labels.length=0; panel.render(cx);
assert.ok(labels.includes('Nothing starts until you approve 1 changed file'));
panel.data=newer;
// The Board tab opens the Board, also after a visit that started in Reviews.
panel.page='Queue'; panel.review=null;
panel.returnTo={page:'Reviews',query:'',selected:'one/a#92',ticket:null};
panel.render(cx);
await click('Board');
assert.equal(panel.page,'Board');
assert.equal(panel.returnTo,null);
panel.data.items=[]; panel.data.mergeSync={};
const syncState=scoped({repos:'one/a two/b',items:[],mergeSync:{'one/a#55':{pending:'Retry A'},'two/b#7':{pending:'Retry B'}}},'one/a');
assert.deepEqual(Object.keys(syncState.mergeSync),['one/a#55']);
const linked='https://github.com/one/a/pull/92';
panel.board[0].prs=[linked];
panel.gh=async()=>pr;
panel.returnTo={query:'',selected:attempt.key,ticket:{key:attempt.key,evidence:{[linked]:{pr:{isDraft:true}}}}};
panel.boardFreshMs=5000;
panel.back(cx);
await task;
assert.equal(panel.ticket.evidence[linked].pr.isDraft,false,'refresh PR evidence when returning');

import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, statfsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { AGENT_COMMANDS, agentPaths, asRoot, runEngine } from './agent.js';
import { engineDir } from './apply.js';

const pages = ['Board', 'Queue', 'Reviews'];
const help = [
  'Board    add <link> · ticket-text <key> · move <key> <status> · check <tracker> <repo>',
  'Queue    start <id> · next · pause [id] · resume · unpause <id> · retry <id> · order <id> up|down',
  'Runs     show · focus · tail · reply · approve · skip · cancel · remove · takeover · continue · deliver   <id>',
  'Reviews  findings · report · fix-pr · sync · diff · ready · qa · merge   <owner/repo#number>',
  'Tools    scan · refresh (may start jobs) · doctor · clone · usage · disk · cleanup · wiki · automation',
  'Setup    projects · settings · config · rules · guards · mentions-on · mentions-off',
  'Rows     @1 selects the first visible entry, e.g. start @1 or show @1',
  'View     /search · / clears · [ previous · ] next · Enter reload · q close tab',
].join('\n');
const commands = new Set(
  'add next unpause order focus takeover cleanup deliver fix-pr sync scan refresh reconcile recover doctor clone board ticket-text move check mentions-on mentions-off json'.split(
    ' ',
  ),
);
const fields = [
  'id',
  'key',
  'title',
  'status',
  'kind',
  'model',
  'note',
  'doing',
  'wait',
  'worktree',
  'url',
  'prs',
  'started',
  'finished',
];
type Row = Record<string, unknown>;
type Snapshot = {
  paused: boolean;
  items: Row[];
  mine: Row[];
  guards: { changed: string[]; fresh: boolean };
  warn?: string;
  mineFailed?: string;
  mergeSync?: Record<string, { pending?: string }>;
};
const clean = (value: unknown) => String(value ?? '').replace(/[\p{Cc}\p{Cf}]/gu, ' ');
const prPattern = /^([\w.-]+)\/([\w.-]+)#([1-9]\d{0,8})$/;
const read = (...args: string[]) => {
  const r = spawnSync(join(engineDir(), 'autopilot.sh'), args, {
    encoding: 'utf8',
    timeout: 45000,
    maxBuffer: 32 * 1024 * 1024,
  });
  if (r.status !== 0)
    throw Error(clean(r.stderr || r.error?.message || r.stdout || 'Engine unavailable'));
  return JSON.parse(r.stdout);
};
const snapshot = (): Snapshot => read('json');
export function rows(page: string, s: Snapshot, board: Row[] = []) {
  if (page === 'Board')
    return board.map((t) => ({
      target: {
        link: t.url,
        key: t.key,
        local: s.items.find((i) => i.kind === 'ticket' && i.key === t.key)?.id,
      },
      label: [t.status || (t.ready ? 'ready' : 'open'), t.key, t.title],
    }));
  const review = (i: Row) => ['review', 'fix', 'findings'].includes(String(i.kind));
  const priority = (i: Row) =>
    ['running', 'flagged', 'blocked', 'failed', 'queued', 'paused', 'handoff'].indexOf(
      String(i.status),
    );
  const items = s.items
    .filter((i) => page === 'Queue' || review(i))
    .sort((a, b) => {
      const rank = (i: Row) => (priority(i) < 0 ? 10 : priority(i));
      return (
        rank(a) - rank(b) ||
        (a.status === 'queued' && b.status === 'queued'
          ? String(a.queued).localeCompare(String(b.queued)) ||
            Number(a.rank ?? 0) - Number(b.rank ?? 0) ||
            String(a.id).localeCompare(String(b.id))
          : 0)
      );
    })
    .map((i) => ({
      target: i.id,
      label: [i.status, i.id, i.model, i.wait || i.doing || i.note || i.title],
    }));
  if (page === 'Queue') return items;
  return [
    ...s.mine.map((p) => ({
      target: String(p.repo) + '#' + String(p.number),
      label: [
        p.isDraft ? 'draft' : 'open',
        String(p.repo) + '#' + String(p.number),
        p.ci,
        p.decision,
        p.title,
      ],
    })),
    ...items,
  ];
}
function inspect(id: string) {
  const item = snapshot().items.find((i) => i.id === id);
  if (!item) throw Error('Unknown queue item');
  for (const k of fields) if (item[k]) console.log(k.padEnd(12), clean(item[k]));
}
function edit(name: string) {
  if (!process.stdin.isTTY || process.env.BLOCKODILE_RUN) throw Error('Use an owner terminal');
  const file =
    name === 'projects'
      ? join(process.env.AUTOPILOT_STATE || agentPaths().state, 'projects.json')
      : name === 'rules'
        ? join(process.env.HOME!, '.blockodile/rules.json')
        : name === 'config'
          ? process.env.AUTOPILOT_CONFIG || agentPaths().config
          : process.env.BLOCKODILE_SETTINGS ||
            join(process.env.HOME!, '.config/blockodile/settings.json');
  mkdirSync(dirname(file), { recursive: true, mode: 0o700 });
  console.log('Review the changes with guards before restarting jobs.');
  // A new config can contain provider credentials.
  const mask = process.umask(0o077);
  try {
    return spawnSync(process.env.EDITOR || 'vi', [file], { stdio: 'inherit' }).status ?? 1;
  } finally {
    process.umask(mask);
  }
}
// Read existing outputs only. A fresh checkout has no measurement, not a zero-cost build.
export function buildSpace(folder: string, qa = false) {
  let available: number | null = null;
  try {
    const stats = statfsSync(qa ? tmpdir() : folder);
    available = stats.bavail * stats.bsize;
  } catch {
    /* The volume may have been unmounted. */
  }
  const paths = [
    'target',
    'apps/terminal-pr/target',
    'node_modules',
    'dist',
    'build',
    '.next',
    'apps/web/.next',
  ]
    .map((p) => resolve(folder, p))
    .filter((p) => existsSync(p));
  let estimated: number | null = null;
  if (paths.length) {
    const scan = spawnSync('/usr/bin/du', ['-sk', ...paths], { encoding: 'utf8', timeout: 3000 });
    if (scan.status === 0) {
      const size = scan.stdout
        .trim()
        .split('\n')
        .reduce((total, row) => total + Number(row.split('\t')[0]) * 1024, 0);
      if (Number.isFinite(size) && size > 0) estimated = size;
    }
  }
  return { available, estimated };
}

function action([cmd, ...args]: string[]): number {
  if (!cmd) return runEngine(['console']);
  if (cmd === 'help') {
    console.log(help);
    return 0;
  }
  if (cmd === 'build-space' && args[0]) {
    console.log(JSON.stringify(buildSpace(args[0], args[1] === 'qa')));
    return 0;
  }
  if (cmd === 'board' && args.length === 0) return runEngine(['board', 'all']);
  if (cmd === 'queue') return runEngine([args[0] === '--json' ? 'json' : 'status']);
  if (cmd === 'reviews') {
    console.log(JSON.stringify(snapshot().mine, null, 2));
    return 0;
  }
  if (cmd === 'show') {
    inspect(args[0]);
    return 0;
  }
  if (['settings', 'config', 'rules', 'projects'].includes(cmd)) return edit(cmd);
  if (cmd === 'guards' && snapshot().guards.fresh)
    throw Error('First install: review your configuration and run blockodile agent install');
  if (cmd === 'guards') return runEngine(['trust-guards', '--ask']);
  if (['report', 'diff', 'ready', 'qa', 'merge'].includes(cmd)) {
    const m = prPattern.exec(args[0] ?? '');
    if (!m || args.length !== 1) throw Error('Use owner/repo#number');
    if (cmd === 'diff')
      return (
        spawnSync('gh', ['pr', 'diff', m[3], '-R', m[1] + '/' + m[2]], { stdio: 'inherit' })
          .status ?? 1
      );
    if (cmd === 'report') return runEngine(['report', args[0]]);
    return runEngine(['terminal-pr', cmd, args[0]]);
  }
  if (Object.hasOwn(AGENT_COMMANDS, cmd)) return runEngine([AGENT_COMMANDS[cmd], ...args]);
  if (commands.has(cmd)) return runEngine([cmd, ...args]);
  throw Error('Unknown Herdr command. Type help.');
}

export function lineArgs(line: string, targets: unknown[]) {
  const [command, ...args] = line.trim().split(/\s+/);
  if (/^@\d+$/.test(args[0] ?? '')) {
    const row = targets[Number(args[0].slice(1)) - 1];
    let target: unknown = row;
    if (row && typeof row === 'object' && 'key' in row && 'link' in row) {
      if (!['move', 'ticket-text', 'add', 'remove'].includes(command))
        throw Error('Use add, remove, move or ticket-text on a Board row');
      target =
        command === 'remove' ? 'local' in row && row.local : command === 'add' ? row.link : row.key;
      if (command === 'add' && (typeof target !== 'string' || !target.startsWith('https://')))
        throw Error('Missing ticket link');
    }
    if (typeof target !== 'string' || !target || clean(target) !== target)
      throw Error('Select a visible row with a valid target');
    args[0] = target;
  }
  if (command === 'move' && args.length > 2) return [command, args[0], args.slice(1).join(' ')];
  return [command, ...args];
}

async function view(page: string) {
  if (!pages.includes(page) || !process.stdout.isTTY || !process.stdin.isTTY)
    throw Error('Expected a Herdr terminal and Board, Queue or Reviews');
  let filter = '',
    offset = 0,
    targets: unknown[] = [];
  let board: Row[] | undefined;
  const out = process.stdout;
  const lime = '\x1b[38;5;154m',
    dim = '\x1b[90m',
    reset = '\x1b[0m';
  const hint =
    page === 'Board'
      ? 'start @1   ticket-text @1   move @1 In Review   remove @1'
      : page === 'Queue'
        ? 'show @1   start @1   focus @1   retry @1   pause @1   remove @1'
        : 'diff @1   findings @1   report @1   qa @1   merge @1';
  function draw() {
    targets = [];
    const width = Math.max(24, out.columns - 2),
      size = Math.max(1, out.rows - 9);
    const clip = (s: string) => (s.length > width ? s.slice(0, width - 1) + '…' : s);
    out.write('\x1b[H\x1b[2J');
    try {
      const s = snapshot();
      console.log(
        lime +
          ' BLOCKODILE   ' +
          page.toUpperCase() +
          reset +
          '    ' +
          (s.paused ? 'Autopilot off' : 'Autopilot on') +
          '    ' +
          new Date().toLocaleTimeString(),
      );
      const guard =
        s.guards.fresh || s.guards.changed.length
          ? 'Approval needed · guards'
          : s.warn || (page === 'Reviews' && s.mineFailed ? 'Last PR refresh failed' : '');
      if (guard) console.log(clip(clean(guard)));
      if (page === 'Queue') {
        const pending = Object.entries(s.mergeSync ?? {})
          .filter(([, state]) => state.pending)
          .map(([key, state]) => key + ' · ' + state.pending);
        if (pending.length) console.log(clip(clean(pending.join(', '))));
      }
      if (page === 'Board' && !board) board = read('board', 'all');
      const all = rows(page, s, board)
        .map((row) => ({ ...row, text: row.label.filter(Boolean).map(clean).join('   ') }))
        .filter((r) => r.text.toLowerCase().includes(filter));
      if (offset >= all.length) offset = Math.max(0, Math.floor((all.length - 1) / size) * size);
      console.log(
        dim +
          clip(
            ' ' +
              all.length +
              ' entries   ' +
              (filter ? '/' + filter + '   ' : '') +
              '[ ] page   / filter   Enter reload   help   q quit',
          ) +
          reset,
      );
      for (const row of all.slice(offset, offset + size)) {
        targets.push(row.target);
        console.log(
          lime +
            ('@' + targets.length).padStart(4) +
            reset +
            '  ' +
            row.text.slice(0, Math.max(1, width - 6)),
        );
      }
      if (!all.length) console.log(' No matching entries');
    } catch (e) {
      console.log(clip(clean(e)));
    }
    console.log('\n' + dim + clip(' ' + hint) + reset);
  }
  const ask = (prompt: string, interval = 0) =>
    new Promise<string>((resolve) => {
      const rl = createInterface({ input: process.stdin, output: out });
      const timer = interval
        ? setInterval(() => {
            if (!rl.line) {
              draw();
              rl.prompt(true);
            }
          }, interval)
        : undefined;
      rl.setPrompt(prompt);
      rl.prompt();
      rl.once('line', (line) => {
        resolve(line);
        rl.close();
      });
      rl.once('SIGINT', () => rl.close());
      rl.once('close', () => {
        clearInterval(timer);
        resolve('q');
      });
    });
  for (;;) {
    draw();
    const line = (await ask(' › ', page === 'Board' ? 0 : 6000)).trim();
    if (line === 'q' || line === 'quit') return 0;
    if (!line) {
      board = undefined;
      continue;
    }
    if (line.startsWith('/')) {
      filter = line.slice(1).toLowerCase();
      offset = 0;
      continue;
    }
    if (line === '[' || line === ']') {
      offset = Math.max(0, offset + (line === ']' ? 1 : -1) * Math.max(1, out.rows - 9));
      continue;
    }
    try {
      const args = lineArgs(line, targets);
      if (args[0] === 'remove') {
        if (args.length !== 2) throw Error('Use remove @1 or remove <ticket id>');
        const plan = read(...args);
        console.log(clean(plan.warning));
        if (plan.takeover) console.log('The takeover tab will close. Save your work first.');
        let risk = false;
        for (const tree of plan.trees) {
          console.log(
            clean(tree.path),
            tree.why || `${tree.changes} changes, ${tree.unpushed} unpushed commits`,
            tree.mode === 'clean' ? 'Remove' : 'Keep',
          );
          risk ||= tree.mode === 'risk';
        }
        const choice = await ask(
          'Remove run and clean worktrees? [yes/keep' + (risk ? '/delete-anyway' : '') + '/no] ',
        );
        if (choice === 'delete-anyway' && risk) {
          if (
            (await ask(
              'Discard the listed local changes and risk losing unpushed commits? Type DELETE ',
            )) !== 'DELETE'
          )
            continue;
        } else if (choice !== 'yes' && choice !== 'keep') continue;
        args.push(plan.token, choice === 'yes' ? 'safe' : choice);
      }
      if (
        [
          'cancel',
          'skip',
          'start',
          'retry',
          'takeover',
          'resume',
          'refresh',
          'deliver',
          'mentions-off',
          'move',
        ].includes(args[0]) &&
        (await ask('Confirm ' + args.join(' ') + ' [yes/no] ')) !== 'yes'
      )
        continue;
      if (action(args) !== 0) console.log('Command failed');
      if (args[0] === 'move' || args[0] === 'refresh') board = undefined;
    } catch (e) {
      console.error(clean(e));
    }
    await ask('Enter to return ');
  }
}
export async function herdrCommand(args: string[]) {
  if (asRoot() || process.env.BLOCKODILE_RUN) return 1;
  try {
    return args[0] === 'view' ? await view(args[1]) : action(args);
  } catch (e) {
    console.error(clean(e));
    return 1;
  }
}

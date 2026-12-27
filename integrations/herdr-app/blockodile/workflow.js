import { exec, home, readTextFile } from 'herdr';
import { requirements, unmet } from './reviews.js';
import { archived } from './timeline.js';

// The QA helper lives outside the agent scheduler. Read only the small status
// records, never evidence or log contents from the checkout.
export async function qaRecords(repo) {
  if (!/^[\w-]+\/[\w.-]+$/.test(repo)) return [];
  const result = await exec(
    '/usr/bin/find',
    [
      home() + '/.local/state/blockodile/qa',
      '-maxdepth',
      '1',
      '-type',
      'f',
      '-name',
      repo.replace('/', '-') + '-*.json',
      '-exec',
      '/usr/bin/jq',
      '-c',
      '{url,head,base,started:(.at|todateiso8601),in_progress,checks:[.checks[]|{name,state,required}]}',
      '{}',
      '+',
    ],
    { timeout: 3000 },
  );
  if (!result.stdout?.trim()) return [];
  return result.stdout
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
}

async function newest(folder) {
  const result = await exec('/bin/ls', ['-1t', folder], { timeout: 2000 });
  return result.code === 0 ? result.stdout.split('\n')[0] : '';
}

export async function stepDetails(data) {
  await Promise.all(
    data.items
      .filter((r) => r.flow?.number && !archived(r))
      .map(async (r) => {
        const dir = home() + '/.local/state/blockodile/';
        const id = data.repos.replace('/', '-') + '-' + r.flow.number;
        if (r.kind === 'workflow' && r.status === 'running' && /^[a-f0-9]{40}$/.test(r.sha)) {
          const folder = dir + 'qa/' + id + '/' + r.sha + '/';
          const run = await newest(folder).catch(() => '');
          if (/^run-[a-zA-Z0-9_-]+$/.test(run)) {
            const log = await newest(folder + run + '/logs').catch(() => '');
            if (/^[\w.-]+\.log$/.test(log)) r.doing = 'Running QA · ' + log.slice(0, -4);
          }
        }
        try {
          const report = JSON.parse(await readTextFile(dir + 'findings/' + id + '.json'));
          if (report.url === r.url && report.head === r.sha) {
            r.flow.open = report.findings.filter((f) => f.state === 'open').length;
            if (r.flow.open && r.kind === 'workflow' && r.status === 'waiting') {
              r.doing = 'Resolve remaining findings in Reviews';
              r.flow.index = 2;
            }
          }
        } catch {
          /* A ticket may not have a review yet. */
        }
      }),
  );
}

const labels = ['Implement', 'Review', 'Fix', 'Re-review', 'QA', 'Merge'];
const stageOf = (r) => (r.kind === 'ticket' ? 0 : r.kind === 'fix' ? 2 : r.since ? 3 : 1);

// Join only by an exact PR URL recorded by the ticket. Keep the underlying
// engine IDs and queue order intact for actions and the timeline.
export function ticketFlows(data, records, pulls) {
  const links = new Map();
  const prefix = 'https://github.com/' + data.repos + '/pull/';
  for (const ticket of data.items) {
    if (ticket.kind !== 'ticket') continue;
    if (!archived(ticket)) ticket.flow = { labels, index: 0, done: [] };
    for (const url of ticket.prs || []) {
      if (
        typeof url === 'string' &&
        url.startsWith(prefix) &&
        /^[1-9]\d*$/.test(url.slice(prefix.length))
      )
        links.set(url, ticket);
    }
  }
  for (const [url, ticket] of links) {
    const number = Number(url.slice(prefix.length));
    const pr = pulls.find((p) => p.number === number);
    const runs = data.items.filter(
      (r) => r.url === url && ['findings', 'review', 'fix'].includes(r.kind),
    );
    const review = runs.find((r) => r.kind !== 'fix');
    const qa = records.find(
      (q) =>
        q.url === url &&
        (!pr || (q.head === pr.headRefOid && (!pr.baseRefOid || q.base === pr.baseRefOid))),
    );
    if (ticket.prEnded === 'merged' || data.mergeSync?.[ticket.key]?.merged) continue;
    const merged = pr?.state === 'MERGED';
    const current = runs.find((r) => !archived(r));
    if (ticket.status !== 'done' || !ticket.key || pr?.state === 'CLOSED') continue;
    const done = [0];
    const checked = !!ticket.checkedHead && ticket.checkedHead === pr?.headRefOid;
    const screen = ticket.screenQA?.[url];
    const state = screen && screen.head === pr?.headRefOid ? screen.state : null;
    if (checked) done.push(1);
    if (review?.since || runs.some((r) => r.followup === 'findings')) done.push(1);
    for (const r of runs) {
      if (r.status === 'done' && (!r.sha || !pr || r.sha === pr.headRefOid)) done.push(stageOf(r));
    }
    const failed = qa?.checks?.filter((c) => c.required && c.state !== 'passed') || [];
    const running = state === 'running' || qa?.in_progress;
    const blocked = state === 'failed' || state === 'unavailable';
    const passed =
      !running &&
      !failed.length &&
      (state
        ? ['passed', 'skipped'].includes(state)
        : !checked && !screen && qa?.checks?.some((c) => c.required));
    if (passed) done.push(4);
    if (merged) done.push(5);
    let row = current;
    if (!row) {
      if (!pr && !qa?.in_progress) continue;
      const reviewed =
        checked ||
        state ||
        (review?.status === 'done' && (!review.sha || review.sha === pr?.headRefOid));
      const index = merged || passed ? 5 : qa || reviewed ? 4 : done.includes(2) ? 3 : 1;
      const doing = merged
        ? 'Merged'
        : state === 'running'
          ? 'Running on-screen QA'
          : blocked
            ? state === 'failed'
              ? 'QA failed'
              : 'QA couldn’t check every point'
            : qa?.in_progress
              ? 'Running local QA checks'
              : failed.length
                ? 'QA failed · ' + failed.map((c) => c.name).join(', ')
                : passed
                  ? state === 'skipped'
                    ? 'Config only · Awaiting merge'
                    : 'QA passed · Awaiting merge'
                  : pr?.isDraft
                    ? 'Waiting for the PR to be marked ready'
                    : index === 4
                      ? 'Review complete · Awaiting QA'
                      : index === 3
                        ? 'Waiting for re-review'
                        : 'Waiting for review';
      row = {
        id: 'workflow-' + ticket.id + '-' + number,
        kind: 'workflow',
        repo: data.repos,
        number,
        url,
        title: ticket.title,
        sha: pr?.headRefOid || qa?.head,
        started: qa?.started,
        finished: pr?.mergedAt,
        doing,
        status: merged
          ? 'done'
          : running
            ? 'running'
            : blocked || failed.length
              ? 'blocked'
              : 'waiting',
        flow: { labels, index, done, number, key: ticket.key },
      };
      data.items.unshift(row);
    } else {
      row.flow = { labels, index: stageOf(row), done, number, key: ticket.key };
    }
    ticket.inFlow = true;
    for (const run of runs) if (archived(run)) run.inFlow = true;
  }
}

// Only verification of this revision can advance the next action to human merge.
export function delivery(pr, review, report, qa, required) {
  if (pr?.state === 'MERGED') return { next: 'Merged' };
  if (pr?.state === 'CLOSED') return { next: 'Closed without merge' };
  if (!pr?.headRefOid) return { next: 'Refresh PR state' };
  const current =
    review?.sha === pr.headRefOid && (!review.baseSha || review.baseSha === pr.baseRefOid);
  const open =
    report?.head === pr.headRefOid ? report.findings?.filter((f) => f.state === 'open') : null;
  const checks = qa?.head === pr.headRefOid && qa.base === pr.baseRefOid ? qa.checks : null;
  const screen = required?.find((r) => r.name === 'On-screen QA');
  const missing = required?.some((r) => r.name?.startsWith('QA: ') && r.state !== 'passed');
  const verification =
    checks && qa.in_progress
      ? 'Running'
      : missing || checks?.some((c) => c.required && c.state !== 'passed')
        ? 'Check required tests'
        : screen && !['passed', 'inapplicable'].includes(screen.state)
          ? screen.why
          : screen || checks?.length
            ? 'Passed'
            : 'Pending';
  let next = 'Review PR';
  if (pr.isDraft) next = 'Inspect draft in Reviews';
  else if (review && !current) next = 'Review again';
  else if (review?.status === 'failed') next = 'Retry failed review';
  else if (review && review.status !== 'done') next = 'Check review in Queue';
  else if (open?.length)
    next = 'Resolve ' + open.length + ' open finding' + (open.length === 1 ? '' : 's');
  else if ((review?.status === 'done' && (open || review.kind === 'review')) || (open && screen))
    next =
      verification === 'Passed'
        ? 'Confirm merge in Reviews'
        : verification === 'Pending'
          ? 'Run QA in Reviews'
          : 'Check QA in Reviews';
  const [first] = unmet(required);
  if (first && next === 'Confirm merge in Reviews') next = first.fix || first.why;
  return { next, verification, open };
}

export function linksFor(panel, row) {
  const sync = panel.data.mergeSync?.[row.key];
  const prefix = 'https://github.com/' + panel.data.repos + '/pull/';
  return [
    ...new Set([
      ...(row.prs || []),
      ...(panel.localTicket(row.key)?.prs || []),
      ...(sync?.prs || []),
    ]),
  ].filter(
    (url) =>
      typeof url === 'string' &&
      url.startsWith(prefix) &&
      /^[1-9]\d*$/.test(url.slice(prefix.length)),
  );
}

export async function evidence(panel, row) {
  const repo = panel.data.repos;
  const links = linksFor(panel, row);
  if (!links.length) return {};
  const records = await qaRecords(repo).catch(() => []);
  const dir = home() + '/.local/state/blockodile/';
  const result = {};
  for (const url of links) {
    const number = url.split('/').pop();
    const review = panel.data.items.find(
      (r) => r.url === url && ['review', 'findings'].includes(r.kind),
    );
    const read = async (file) => {
      try {
        return await readTextFile(dir + file);
      } catch {
        return '';
      }
    };
    const pr = await panel
      .gh([
        'pr',
        'view',
        number,
        '-R',
        repo,
        '--json',
        'number,state,isDraft,isCrossRepository,headRefOid,baseRefOid',
      ])
      .catch(() => null);
    if (String(pr?.number) !== number) continue;
    const { required, warning } = await requirements({ ...pr, repo });
    const qa = records.find(
      (q) => q.url === url && q.head === pr.headRefOid && q.base === pr.baseRefOid,
    );
    let report;
    try {
      const file = JSON.parse(await panel.cli(['report', repo + '#' + number]));
      if (file.url === url) report = file;
    } catch {
      /* No local findings yet. */
    }
    const rules =
      review && /^[\w.-]+$/.test(review.id) ? await read('text/' + review.id + '.rules.txt') : '';
    result[url] = { pr, qa, report, rules, required, warning };
  }
  return result;
}

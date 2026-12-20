import { exec, home, readTextFile } from 'herdr';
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
          if (report.url === r.url && report.head === r.sha)
            r.flow.open = report.findings.filter((f) => f.state === 'open').length;
        } catch {
          /* A ticket may not have a review yet. */
        }
      }),
  );
}

const labels = ['Implement', 'Review', 'Fix', 'Re-review', 'QA', 'Merge'];
const stageOf = (r) => (r.kind === 'ticket' ? 0 : r.kind === 'fix' ? 2 : r.since ? 3 : 1);

// Join only by an exact PR URL recorded by the ticket. Keep the underlying
// engine IDs and queue order intact for actions and the History filter.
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
    const merged = pr?.state === 'MERGED';
    const current = runs.find((r) => !archived(r));
    if (ticket.status !== 'done' || !ticket.key || pr?.state === 'CLOSED') continue;
    const done = [0];
    if (review?.since || runs.some((r) => r.followup === 'findings')) done.push(1);
    for (const r of runs) {
      if (r.status === 'done' && (!r.sha || !pr || r.sha === pr.headRefOid)) done.push(stageOf(r));
    }
    const failed = qa?.checks?.filter((c) => c.required && c.state !== 'passed') || [];
    const passed = qa && !qa.in_progress && qa.checks?.length && !failed.length;
    if (passed) done.push(4);
    if (merged) done.push(5);
    let row = current;
    if (!row) {
      if (!pr && !qa?.in_progress) continue;
      const reviewed = review?.status === 'done' && (!review.sha || review.sha === pr?.headRefOid);
      const index = merged || passed ? 5 : qa || reviewed ? 4 : done.includes(2) ? 3 : 1;
      const doing = merged
        ? 'Merged'
        : qa?.in_progress
          ? 'Running local QA checks'
          : failed.length
            ? 'QA failed · ' + failed.map((c) => c.name).join(', ')
            : passed
              ? 'QA passed · Awaiting merge'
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
          : qa?.in_progress
            ? 'running'
            : failed.length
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

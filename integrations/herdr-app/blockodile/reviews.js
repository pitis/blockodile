import { h_flex, v_flex } from 'gpui-base';
import { exec, focused, home, props, readTextFile, settings, spaces } from 'herdr';

const repoName = /^[\w-]+\/[\w.-]+$/;
const fields =
  'number,title,state,isDraft,updatedAt,author,headRefOid,baseRefOid,headRefName,baseRefName,isCrossRepository,mergeable,reviewDecision,additions,deletions,changedFiles';
export const key = (pr) => pr.repo + '#' + pr.number;
const valid = (pr) => repoName.test(pr.repo) && /^[1-9]\d{0,8}$/.test(String(pr.number));
export async function gh(args) {
  const r = await exec('gh', args, { timeout: 45000 });
  if (r.code !== 0) throw Error(r.stderr || 'GitHub unavailable');
  return JSON.parse(r.stdout);
}
export async function prList(panel, s) {
  const repos = [
    ...new Set(
      [...String(s.repos || '').split(/\s+/), ...(s.mine || []).map((pr) => pr.repo)].filter(
        (name) => typeof name === 'string' && repoName.test(name),
      ),
    ),
  ];
  const errors = [],
    all = new Map();
  for (const repo of repos) {
    const fetch = async (state, limit) => {
      try {
        const prs = await panel.gh([
          'pr',
          'list',
          '-R',
          repo,
          '--state',
          state,
          '--limit',
          limit,
          '--json',
          fields,
        ]);
        for (const row of prs) {
          const pr = { ...row, repo };
          if (valid(pr)) all.set(key(pr), pr);
        }
      } catch (e) {
        errors.push(repo + ' ' + state + ': ' + e.message);
      }
    };
    await Promise.all([fetch('open', '100'), fetch('closed', '10')]);
  }
  const rows = [...all.values()].sort(
    (a, b) =>
      Number(b.state === 'OPEN') - Number(a.state === 'OPEN') ||
      b.updatedAt.localeCompare(a.updatedAt),
  );
  return { rows, warning: errors.join(' · ') };
}

async function current(panel, pr) {
  if (!valid(pr)) throw Error('Invalid pull request');
  const data = await panel.gh(['pr', 'view', String(pr.number), '-R', pr.repo, '--json', fields]);
  if (
    data.number !== pr.number ||
    data.headRefOid !== pr.headRefOid ||
    data.baseRefOid !== pr.baseRefOid ||
    data.state !== pr.state ||
    data.isDraft !== pr.isDraft
  )
    throw Error('Pull request changed. Refresh to review the latest revision.');
  return { ...data, repo: pr.repo };
}

const HELPER = home() + '/Library/Application Support/Blockodile/lib/terminal-pr';
export const unmet = (required) =>
  (required || []).filter((r) => ['failed', 'waiting'].includes(r.state));

// What the project requires before a merge, from the helper that Merge itself asks. Read only.
export async function requirements(pr) {
  if (
    !valid(pr) ||
    pr.state !== 'OPEN' ||
    pr.isCrossRepository !== false ||
    ![pr.headRefOid, pr.baseRefOid].every((sha) => /^[a-f0-9]{40}$/.test(sha))
  )
    return { required: [] };
  try {
    const args = ['--terminal-pr', '--herdr-app', 'checks', key(pr), pr.headRefOid, pr.baseRefOid];
    const r = await exec(HELPER, args, { timeout: 60000 });
    if (r.code !== 0) throw Error(r.stderr || 'Update the installed helper');
    return { required: JSON.parse(r.stdout) };
  } catch (e) {
    return { required: [], warning: 'Requirements unavailable: ' + e.message };
  }
}

export function requirementRows(required, { t, text, line }) {
  const color = { passed: t.ansi2, failed: t.ansi1, waiting: t.ansi3, inapplicable: t.muted };
  return required.map((r) => {
    const row = line()
      .flex_none()
      .flex_wrap()
      .child(text(r.name).font_medium())
      .child(text(r.state === 'inapplicable' ? 'not needed' : r.state, color[r.state], 12))
      .child(text([r.why, r.fix].filter(Boolean).join(' · '), t.muted, 12));
    return r.evidence ? row.tooltip(r.evidence) : row;
  });
}

// How far a PR is behind its base branch as GitHub has it now, and whether it is yours to sync.
async function baseGap(panel, pr) {
  if (pr.state !== 'OPEN' || pr.isDraft !== false || pr.isCrossRepository !== false) return {};
  const range = encodeURIComponent(pr.baseRefName) + '...' + pr.headRefOid;
  const [user, compared] = await Promise.all([
    panel.gh(['api', 'user']),
    panel.gh(['api', 'repos/' + pr.repo + '/compare/' + range, '--jq', '{behind_by}']),
  ]);
  return {
    behind: compared.behind_by,
    mine: Boolean(user.login) && user.login === pr.author?.login,
  };
}

export async function details(panel, pr) {
  if (!valid(pr)) throw Error('Invalid pull request');
  const errors = [];
  const fetch = async (type, part) => {
    try {
      const data = await panel.gh([
        'api',
        '--paginate',
        '--slurp',
        'repos/' + pr.repo + '/' + type + '/' + pr.number + '/' + part + '?per_page=100',
      ]);
      return data.flat();
    } catch (e) {
      errors.push(type + '/' + part + ': ' + e.message);
      return [];
    }
  };
  const [files, inline, reviews, discussion, report, rules, gap] = await Promise.all([
    fetch('pulls', 'files'),
    fetch('pulls', 'comments'),
    fetch('pulls', 'reviews'),
    fetch('issues', 'comments'),
    panel
      .cli(['report', key(pr)])
      .then(JSON.parse)
      .catch(() => null),
    requirements(pr),
    baseGap(panel, pr).catch((e) => {
      errors.push('base branch: ' + e.message);
      return {};
    }),
  ]);
  const live = await current(panel, pr);
  const comments = [...inline, ...reviews, ...discussion]
    .filter((c) => c.body || c.state)
    .sort((a, b) =>
      String(a.created_at || a.submitted_at).localeCompare(String(b.created_at || b.submitted_at)),
    );
  if (files.length !== live.changedFiles) errors.push('Incomplete file list');
  const qa = await savedQA(live);
  return { pr: live, files, comments, report, qa, rules, gap, warning: errors.join(' · ') };
}

function eligible(pr, action) {
  if (
    pr.state !== 'OPEN' ||
    pr.isCrossRepository !== false ||
    !/^[a-f0-9]{40}$/.test(pr.headRefOid)
  )
    return false;
  if (action === 'ready') return pr.isDraft === true;
  if (action === 'qa') return true;
  return (
    action === 'merge' &&
    pr.isDraft === false &&
    pr.mergeable !== 'CONFLICTING' &&
    pr.reviewDecision !== 'CHANGES_REQUESTED'
  );
}

async function savedQA(pr) {
  try {
    const id = pr.repo.replace('/', '-') + '-' + pr.number;
    const result = JSON.parse(
      await readTextFile(home() + '/.local/state/blockodile/qa/' + id + '.json'),
    );
    if (
      result?.url === 'https://github.com/' + pr.repo + '/pull/' + pr.number &&
      result.head === pr.headRefOid
    )
      return result;
  } catch {
    /* The engine independently verifies required checks before merging. */
  }
  return null;
}

// A worker writes its QA results first and a completion record last, even on refusal.
export function qaCompletion(raw) {
  if (!raw?.endsWith('\n')) return null;
  const lines = raw.trim().split('\n');
  const end = JSON.parse(lines.pop());
  if (!end.complete) return null;
  return { ...(lines.length ? JSON.parse(lines[0]) : {}), error: end.error };
}

export async function pollQA(job) {
  const result = qaCompletion(await readTextFile(job.path));
  if (result) return result;
  const alive = await exec('/bin/kill', ['-0', String(job.pid)]);
  if (alive.code === 0) return null;
  return (
    qaCompletion(await readTextFile(job.path)) || {
      error: 'QA stopped before reporting a result. Refresh to check the saved run.',
    }
  );
}

// Pass an argv vector to the installed helper. It checks the owner, clone and
// guards, requires a macOS approval and performs the shared merge preflight.
export async function launch(panel, pr, action) {
  const fresh = await current(panel, pr);
  const pane = panel.pane ?? props()?.pane;
  if (!pane || focused()?.pane !== pane) throw Error('Return to the Reviews pane and try again.');
  if (!eligible(fresh, action)) throw Error('This action is unavailable for the current PR.');
  if (!spaces().some((s) => s.active && s.machine === null))
    throw Error('Open Blockodile in a local Herdr space.');
  if (!/^[a-f0-9]{40}$/.test(pr.baseRefOid)) throw Error('Refresh to load the base commit.');
  const result = await exec(
    action === 'ready'
      ? home() + '/Library/Application Support/Blockodile/lib/agent/autopilot.sh'
      : HELPER,
    action === 'ready'
      ? ['terminal-pr', 'ready', key(pr), pr.headRefOid, pr.baseRefOid]
      : ['--terminal-pr', '--herdr-app', action, key(pr), pr.headRefOid, pr.baseRefOid],
    { timeout: 600000 },
  );
  if (result.code !== 0) throw Error(result.stderr || result.stdout || 'PR action failed');
  if (action !== 'qa') return result.stdout.trim();
  const job = JSON.parse(result.stdout);
  const dir = home() + '/.local/state/blockodile/herdr-qa/';
  if (
    !Number.isSafeInteger(job.pid) ||
    job.pid <= 1 ||
    !job.path?.startsWith(dir) ||
    !/^result-[a-zA-Z0-9_-]+$/.test(job.path.slice(dir.length))
  )
    throw Error('Invalid QA worker response');
  return job;
}

export function diffLines(patch) {
  let old = 0,
    next = 0;
  return patch.split('\n').map((value) => {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(value);
    if (hunk) {
      old = Number(hunk[1]);
      next = Number(hunk[2]);
    }
    const meta = hunk || value.startsWith('\\');
    return {
      value,
      old: meta || value.startsWith('+') ? null : old++,
      next: meta || value.startsWith('-') ? null : next++,
    };
  });
}

const pageSize = 180;
export function wikiPages({ pr, files }, wikiDirByRepo) {
  const prefix = pr.repo + '=';
  const dir =
    (wikiDirByRepo || '')
      .split(/\s+/)
      .filter((pair) => pair.startsWith(prefix))
      .at(-1)
      ?.slice(prefix.length) || '.blockodile/wiki';
  const root = dir + '/';
  const page = (path) => path?.startsWith(root) && path.endsWith('.md') && path.slice(root.length);
  const pages = new Map();
  files.forEach((file, i) => {
    const path = page(file.filename) || page(file.previous_filename);
    if (path) pages.set(i, path);
  });
  return pages;
}

function diff(panel, { t, text, line, button, click }, pages) {
  const files = panel.review.files;
  const file = files[panel.fileIndex];
  if (!file) return text('No changed files available', t.muted);
  const stack = h_flex().items_stretch().flex_1().min_h(0).gap(10);
  const paths = v_flex()
    .h_full()
    .id('files-' + panel.selected)
    .w(205)
    .min_w(120)
    .gap(3)
    .overflow_y_scrollbar();
  files.forEach((f, i) => {
    if (panel.section === 'Wiki' && !pages.has(i)) return;
    const parts = f.filename.split('/');
    const name = parts.pop();
    paths.child(
      click('file-' + i, () => {
        panel.fileIndex = i;
        panel.offset = 0;
        panel.highlight = null;
      })
        .flex_none()
        .p(7)
        .rounded(6)
        .bg(file === f ? t.selected : t.background)
        .hover((s) => s.bg(t.hover))
        .child(
          v_flex()
            .flex_1()
            .min_w(0)
            .gap(3)
            .child(text(name, t.foreground, 12).truncate())
            .child(text(parts.join('/') || f.status, t.muted, 11).truncate()),
        )
        .child(text('+' + f.additions, t.ansi2, 11))
        .child(text('−' + f.deletions, t.ansi1, 11))
        .tooltip(f.filename),
    );
  });
  const body = v_flex().h_full().flex_1().min_w(0).min_h(0).rounded(6).bg(t.canvas).p(8).gap(8);
  const header = line().child(
    text(file.filename, t.foreground, 12).flex_1().truncate().tooltip(file.filename),
  );
  const page = pages.get(panel.fileIndex);
  if (page) {
    header.child(
      // GitHub's own link: the PR's version, or for a removed page the one its diff starts from.
      button('wiki-revision', file.status === 'removed' ? 'Base page' : 'PR page', (cx) =>
        cx.open_url(file.blob_url),
      ),
    );
    if (panel.review.localPages?.has(page))
      header.child(
        button('wiki-local', 'Local Wiki', (cx) => {
          if (panel.busy || panel.pending) return;
          panel.wiki.page = page;
          panel.visit(cx, 'Wiki');
        }),
      );
  }
  if (!file.patch)
    body
      .child(header)
      .child(
        text('GitHub omitted the patch for this file. It may be binary or too large.', t.muted),
      );
  else {
    const lines = diffLines(file.patch);
    const start = panel.offset;
    if (lines.length > pageSize) {
      if (start > 0)
        header.child(
          button('previous', 'Previous', () => {
            panel.offset = Math.max(0, panel.offset - pageSize);
          }),
        );
      header.child(
        text(
          start + 1 + '–' + Math.min(start + pageSize, lines.length) + ' / ' + lines.length,
          t.muted,
          11,
        ),
      );
      if (start + pageSize < lines.length)
        header.child(
          button('next', 'Next', () => {
            panel.offset += pageSize;
          }),
        );
    }
    const code = v_flex()
      .id('diff-' + panel.selected + '-' + panel.fileIndex + '-' + start)
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar()
      .font_family(settings().font_family);
    for (const [index, row] of lines.slice(start, start + pageSize).entries()) {
      const color = row.value.startsWith('+')
        ? t.ansi2
        : row.value.startsWith('-')
          ? t.ansi1
          : row.value.startsWith('@@')
            ? t.accent
            : t.foreground;
      code.child(
        h_flex()
          .items_start()
          .flex_none()
          .gap(7)
          .py(2)
          .bg(panel.highlight === start + index ? t.selected : t.canvas)
          .child(
            text(row.old ?? '', t.dim, 11)
              .w(34)
              .text_right()
              .flex_none(),
          )
          .child(
            text(row.next ?? '', t.dim, 11)
              .w(34)
              .text_right()
              .flex_none(),
          )
          .child(text(row.value.replaceAll('\t', '    '), color, 12).min_w(0).flex_1()),
      );
    }
    body.child(header).child(code);
  }
  return stack.child(paths).child(body);
}

function discussion(panel, { t, text, line, button }) {
  const { report, comments, files, pr } = panel.review;
  const local = panel.section === 'Findings';
  const entries = local ? report?.findings || [] : comments;
  const list = v_flex()
    .id(panel.selected + panel.section)
    .flex_1()
    .min_h(0)
    .overflow_y_scrollbar()
    .gap(9);
  if (local && report?.head !== pr.headRefOid && report)
    list.child(
      text('Report for a different revision · ' + String(report.head).slice(0, 8), t.blocked),
    );
  if (!entries.length)
    list.child(
      text(
        local
          ? report
            ? 'No recorded findings'
            : 'No local report available'
          : 'No GitHub comments or reviews',
        t.muted,
      ),
    );
  entries.forEach((c, i) => {
    const where = c.path;
    const number = c.line || c.original_line;
    const author = c.user?.login || c.by || 'Reviewer';
    const old = (c.commit_id || c.head) && (c.commit_id || c.head) !== pr.headRefOid;
    const heading = line()
      .flex_wrap()
      .child(text(author).font_semibold())
      .child(
        text(
          [c.priority, c.state, old && 'Earlier revision', c.created_at || c.submitted_at || c.at]
            .filter(Boolean)
            .join(' · '),
          t.muted,
          12,
        ),
      );
    const box = v_flex().flex_none().rounded(8).bg(t.canvas).p(14).gap(8).child(heading);
    if (where) {
      const idx = files.findIndex((f) => f.filename === where);
      const label = where + (number ? ':' + number : '');
      if (idx < 0) box.child(text(label, t.accent, 12));
      else
        box.child(
          button('jump-' + i, label, () => {
            panel.fileIndex = idx;
            const at = old
              ? -1
              : diffLines(files[idx].patch || '').findIndex(
                  (l) => number && (c.side === 'LEFT' ? l.old : l.next) === number,
                );
            panel.highlight = at;
            panel.offset = Math.max(0, at - 4);
            panel.section = 'Diff';
          }),
        );
    }
    for (const paragraph of String(c.body || c.text || '').split(/\n\s*\n/)) {
      if (paragraph.trim()) box.child(text(paragraph));
    }
    list.child(box);
  });
  return list;
}

function matchingReview(items, pr) {
  return items?.find(
    (row) =>
      ['review', 'findings'].includes(row.kind) &&
      key(row) === key(pr) &&
      (!row.sha || row.sha === pr.headRefOid) &&
      (!row.baseSha || row.baseSha === pr.baseRefOid),
  );
}

export function reviewStatus(items, pr) {
  const item = matchingReview(items, pr);
  if (!item) return '';
  if (item.status === 'queued') return item.wait || item.note || 'Review queued';
  if (item.status === 'failed' && item.note === 'worker died')
    return 'Interrupted · ' + (item.recovery?.reason || 'Refresh to check recovery');
  const stages = item.reviewProgress?.stages;
  if (!stages?.length) return item.note || '';
  const last = stages[stages.length - 1];
  const running = item.status === 'running';
  const pending = last.name === 'Publication pending';
  const parts = [running || pending ? last.name : item.status];
  const progress = item.reviewProgress;
  if (progress.retry) parts.push('Retry');
  function duration(label, seconds) {
    if (Number.isFinite(seconds) && seconds >= 0) parts.push(label + ' ' + seconds + 's');
  }
  function interval(label, from, to) {
    const time = (name) => stages.find((stage) => stage.name === name)?.seconds;
    duration(label, time(to) - time(from));
  }
  duration('Before retry', progress.retrySeconds);
  duration('CI', progress.ciSeconds);
  duration('Queue', progress.queueSeconds);
  for (const name of ['Claude', 'Codex']) {
    if (stages.some((stage) => stage.name === name + ' reused')) parts.push(name + ' reused');
    interval(name + ' startup', name, name + ' started');
    interval(name, name, name + ' finished');
  }
  interval('Publish', 'Publish', 'Published');
  duration('Total', progress.totalSeconds);
  parts.push(running ? item.doing : pending ? null : item.note, last.at || item.finished);
  return parts.filter(Boolean).join(' · ');
}

export function reviews(panel, visible, ui) {
  const { t, text, line, button, click, spinner } = ui;
  const root = h_flex().items_stretch().flex_1().min_h(0).gap(14);
  const list = v_flex().h_full().id('pr-list').w(264).min_w(160).overflow_y_scrollbar().gap(5);
  for (const [index, pr] of visible.entries()) {
    const id = key(pr);
    const state = pr.isDraft && pr.state === 'OPEN' ? 'Draft' : pr.state;
    const color =
      pr.state === 'MERGED'
        ? t.ansi5
        : pr.state === 'CLOSED'
          ? t.ansi1
          : pr.isDraft
            ? t.muted
            : t.ansi2;
    list.child(
      click('row-' + index, (cx) => panel.openReview(cx, pr))
        .flex_none()
        .rounded(7)
        .p(11)
        .bg(panel.selected === id ? t.selected : t.canvas)
        .hover((st) => st.bg(t.hover))
        .child(
          v_flex()
            .flex_1()
            .min_w(0)
            .gap(6)
            .child(
              line()
                .child(text(id, t.muted, 12).flex_1().truncate())
                .child(text(state, color, 11)),
            )
            .child(text(pr.title).font_medium()),
        ),
    );
  }
  const main = v_flex().h_full().flex_1().min_w(0).min_h(0).gap(12);
  const finish = () => root.child(list).child(main);
  if (!visible.length) return text('No matching pull requests', t.muted);
  if (panel.fetching) {
    main.child(line().child(spinner()).child(text('Loading changes…', t.muted)));
    return finish();
  }
  if (!panel.review || !visible.some((pr) => key(pr) === panel.selected)) {
    main.child(text('Select a pull request', t.muted));
    return finish();
  }
  const { pr, files, comments, report, warning } = panel.review;
  main.child(text(pr.title, t.foreground, 17).font_semibold());
  const status = reviewStatus(panel.data?.items, pr);
  if (status) main.child(text(status, t.muted));
  main.child(
    line()
      .flex_wrap()
      .child(
        text(
          [
            pr.author?.login,
            pr.headRefName + ' → ' + pr.baseRefName,
            pr.headRefOid.slice(0, 8),
            pr.reviewDecision,
          ]
            .filter(Boolean)
            .join('   ·   '),
          t.muted,
          12,
        ),
      )
      .child(text('+' + pr.additions, t.ansi2, 12))
      .child(text('−' + pr.deletions, t.ansi1, 12)),
  );
  if (warning) main.child(text(warning, t.blocked, 12).truncate().tooltip(warning));
  const qa = panel.qaRuns.get(key(pr) + '@' + pr.headRefOid) || panel.review.qa;
  const failed = qa?.checks?.some((check) => check.required && check.state !== 'passed');
  if (qa) {
    const summary = v_flex().flex_none().gap(5).p(10).rounded(6).bg(t.canvas);
    if (qa.pid)
      summary.child(
        line()
          .child(spinner())
          .child(text('QA · Awaiting approval or running checks on ' + pr.headRefOid.slice(0, 8))),
      );
    else if (qa.in_progress)
      summary.child(text('QA in progress or interrupted. Refresh to check results.', t.muted));
    else {
      if (qa.error) summary.child(text(qa.error, t.blocked, 12));
      const checks = v_flex().id('qa-results').max_h(112).overflow_y_scrollbar().gap(4);
      for (const check of qa.checks || []) {
        checks.child(
          line()
            .flex_none()
            .child(text(check.name).font_medium())
            .child(text(check.required ? 'Required' : 'Optional', t.muted, 11))
            .child(text(check.state, check.state === 'passed' ? t.ansi2 : t.ansi1, 12))
            .child(text(check.why, t.muted, 12).truncate().flex_1())
            .child(text(check.seconds + ' s', t.muted, 11))
            .tooltip(check.log || check.name),
        );
      }
      if (qa.checks?.length) summary.child(checks);
    }
    if (failed) summary.child(text('Required checks must pass before merge.', t.blocked, 12));
    main.child(summary);
  }
  const rules = panel.review.rules || {};
  const waiting = rules.warning || unmet(rules.required).length > 0;
  if (rules.warning) main.child(text(rules.warning, t.blocked, 12));
  if (rules.required?.length) {
    const box = v_flex().id('required').flex_none().max_h(132).overflow_y_scrollbar();
    box.gap(5).p(10).rounded(6).bg(t.canvas);
    box.child(
      text(
        waiting ? 'Merge waits for this project’s requirements' : 'Required before merge',
        waiting ? t.blocked : t.muted,
        12,
      ),
    );
    for (const row of requirementRows(rules.required, ui)) box.child(row);
    main.child(box);
  }
  if (panel.delivering)
    main.child(
      line()
        .child(spinner())
        .child(text('Waiting for Blockodile · ' + panel.delivering, t.muted)),
    );
  if (pr.state === 'OPEN' && !panel.delivering) {
    const actions = line().flex_wrap();
    if (panel.pending) {
      const [action] = panel.pending;
      actions
        .child(
          text(
            {
              findings:
                'Publish review findings on this PR? Managed PRs may also receive fixes and reviewer requests.',
              qa: 'Run this commit’s code locally for QA?',
              ready: 'Mark this draft ready for review?',
              merge: 'Merge ' + key(pr) + ' into ' + pr.baseRefName + '?',
            }[action] +
              '   ·   ' +
              pr.headRefOid.slice(0, 8),
            t.foreground,
            12,
          ),
        )
        .child(
          button('cancel', 'Cancel', () => {
            panel.pending = null;
          }),
        )
        .child(
          button(
            'confirm',
            { qa: 'Run QA', ready: 'Mark ready', merge: 'Merge PR', findings: 'Review PR' }[action],
            (cx) => panel.deliver(cx, pr, action),
            true,
          ),
        );
    } else {
      const add = (name, action) =>
        actions.child(
          button(
            'act-' + name,
            name,
            (cx) => {
              if (action === 'qa') panel.prepareBuild(cx, [action, key(pr)]);
              else panel.pending = [action, key(pr)];
            },
            action === 'merge',
          ),
        );
      if (!pr.isCrossRepository && pr.isDraft === false) {
        const previous = matchingReview(panel.data?.items, pr);
        if (previous?.status === 'failed' && previous.note === 'worker died')
          actions.child(
            button('inspect-interruption', 'Open in Queue', (cx) =>
              panel.visit(cx, 'Queue', previous),
            ),
          );
        else {
          const retry = previous?.kind === 'findings' && previous.status === 'failed';
          add(retry ? 'Retry review' : 'Review PR', 'findings');
        }
      }
      // Merge refuses a branch behind its base, so what is offered instead is the sync, or the round already on it.
      const gap = panel.review.gap || {};
      const conflicts = pr.mergeable === 'CONFLICTING';
      if (gap.mine && (gap.behind || conflicts)) {
        const round = panel.data?.items?.find(
          (row) =>
            row.kind === 'fix' &&
            key(row) === key(pr) &&
            ['running', 'queued', 'paused', 'blocked', 'flagged'].includes(row.status),
        );
        actions.child(
          round
            ? button('open-round', 'Open in Queue', (cx) => panel.visit(cx, 'Queue', round))
            : button('act-Sync', 'Sync', (cx) => panel.deliver(cx, pr, 'sync'), true),
        );
      }
      for (const [name, action] of [
        ['Mark ready', 'ready'],
        ['Run QA', 'qa'],
        ['Merge PR', 'merge'],
      ]) {
        if (
          eligible(pr, action) &&
          !qa?.pid &&
          !(action === 'merge' && (gap.behind || warning || qa?.in_progress || failed || waiting))
        )
          add(name, action);
      }
      if (pr.isCrossRepository) actions.child(text('Fork · read only', t.muted));
      else if (conflicts) actions.child(text('Merge conflicts', t.blocked));
      else if (gap.behind) actions.child(text('Behind ' + pr.baseRefName, t.muted));
    }
    main.child(actions);
  }
  const tabs = line().flex_wrap();
  const pages = panel.review.pages;
  for (const [name, count] of [
    ['Diff', files.length],
    ...(pages.size ? [['Wiki', pages.size]] : []),
    ['Comments', comments.length],
    ['Findings', report?.findings?.length || 0],
  ]) {
    tabs.child(
      button(
        'section-' + name,
        name + '  ' + count,
        () => {
          panel.section = name;
          if (name === 'Wiki' && !pages.has(panel.fileIndex)) {
            panel.fileIndex = pages.keys().next().value;
            panel.offset = 0;
            panel.highlight = null;
          }
        },
        name === panel.section,
      ),
    );
  }
  main
    .child(tabs)
    .child(
      ['Diff', 'Wiki'].includes(panel.section) ? diff(panel, ui, pages) : discussion(panel, ui),
    );
  return finish();
}

import { h_flex, Textarea, TextareaState, TextView, v_flex } from 'gpui-base';
import { div } from 'gpui-kit';
import { run } from 'herdr';
import { requirementRows } from './reviews.js';
import { withoutImages } from './settings.js';
import { delivery, evidence, linksFor } from './workflow.js';

// Jira and Linear share the engine's escaped ticket-text format.
export function trackerText(raw) {
  const parts = raw
    .replace(/\r\n/g, '\n')
    .replace(/^# [^\n]*\n\n/, '')
    .split(/\n--- (your comment|comment by [^\n]*):\n/);
  const body = parts.shift();
  const comments = [];
  for (let i = 0; i < parts.length; i += 2)
    comments.push({
      author: parts[i] === 'your comment' ? 'You' : parts[i].slice(11),
      body: parts[i + 1],
    });
  return { body, comments };
}

const entry = (item) => ({
  author: item.user?.login || 'Unknown author',
  at: item.created_at?.slice(0, 10),
  body: item.body || '',
});

export function refreshEvidence(panel, cx) {
  const state = panel.ticket;
  if (!state || panel.selected !== state.key) return;
  const row = panel.board.find((r) => r.key === state.key);
  if (!row || !linksFor(panel, row).length) return;
  const request = (state.request = (state.request || 0) + 1);
  cx.spawn(async (cx) => {
    const result = await evidence(panel, row);
    if (request === state.request) state.evidence = result;
    cx.notify();
  });
}

export function openTicket(panel, key, cx) {
  const state = { key, loading: true, page: 0 };
  panel.ticket = state;
  refreshEvidence(panel, cx);
  const current = () => panel.page === 'Board' && panel.selected === key && panel.ticket === state;
  cx.notify();
  cx.spawn(async (cx) => {
    try {
      const match = /^([\w-]+\/[\w.-]+)#([1-9]\d*)$/.exec(key);
      if (match) {
        const path = 'repos/' + match[1] + '/issues/' + match[2];
        if (!panel.commentDrafts.has(key)) {
          const field = TextareaState.new({
            value: '',
            placeholder: 'Write a comment… Markdown supported',
            rows: 3,
          });
          field.on('change', (_, cx) => cx.notify());
          panel.commentDrafts.set(key, { field, path });
        }
        state.draft = panel.commentDrafts.get(key);
        const read = async (field, args, parse) => {
          try {
            state[field] = parse(await panel.gh(args));
          } catch (e) {
            state[field + 'Error'] = e.message || String(e);
          }
          if (current()) cx.notify();
        };
        await Promise.all([
          read('issue', ['api', path], entry),
          read(
            'comments',
            ['api', '--paginate', '--slurp', path + '/comments?per_page=100'],
            (pages) => pages.flat().map(entry),
          ),
        ]);
      } else {
        const { body, comments } = trackerText(await panel.cli(['ticket-text', key]));
        state.issue = { body };
        state.comments = comments;
      }
    } catch (e) {
      state.issueError = e.message || String(e);
    } finally {
      state.loading = false;
      if (current()) cx.notify();
    }
  });
}

function postComment(panel, state, value, cx) {
  const draft = state.draft;
  if (
    panel.page !== 'Board' ||
    panel.ticket !== state ||
    panel.selected !== state.key ||
    draft.posting ||
    !value.trim() ||
    value.length > 65536 ||
    draft.field.value() !== value
  )
    return;
  draft.posting = true;
  draft.error = '';
  cx.spawn(async (cx) => {
    try {
      const result = await panel.gh([
        'api',
        '--method',
        'POST',
        draft.path + '/comments',
        '--raw-field',
        'body=' + value,
      ]);
      if (!result?.id) throw Error('Missing GitHub confirmation.');
      if (panel.commentDrafts.get(state.key) !== draft) return;
      if (draft.field.value() === value) draft.field.set_value('');
      if (panel.ticket === state) {
        state.comments.push(entry(result));
        state.thread = true;
        state.page = Math.floor((state.comments.length - 1) / 10);
        state.posted = true;
      } else if (
        panel.page === 'Board' &&
        panel.ticket?.key === state.key &&
        panel.selected === state.key
      ) {
        openTicket(panel, state.key, cx);
      }
    } catch (e) {
      draft.error = 'Post unconfirmed. Reload before retrying. ' + (e.message || String(e));
    } finally {
      draft.posting = false;
      cx.notify();
    }
  });
}

export function withTicket(board, panel, visible, { line, button, text, t, spinner, reset }) {
  const state = panel.ticket;
  if (!state || state.key !== panel.selected || panel.pending?.[0] === 'move') return board;
  const row = visible.find((r) => r.key === state.key);
  if (!row) return board;
  const note = (s, color = t.muted) => text(s, color, 12);
  const side = v_flex()
    .w(420)
    .max_w_1_2()
    .flex_none()
    .min_h(0)
    .h_full()
    .bg(t.canvas)
    .rounded(9)
    .p(14)
    .gap(12);
  const top = line().child(text(row.key, t.accent, 13).font_semibold().truncate().flex_1());
  if (state.loading || state.draft?.posting) top.child(spinner());
  else top.child(button('ticket-reload', 'Reload', (cx) => openTicket(panel, row.key, cx)));
  const local = panel.localTicket(row.key);
  if (local && !state.draft?.posting)
    top.child(button('ticket-remove', 'Remove', (cx) => panel.previewRemoval(cx, local)));
  top.child(button('ticket-close', 'Close', reset));
  side.child(top);
  const comments = state.comments;
  if (comments?.length)
    side.child(
      line()
        .child(
          button(
            'ticket-overview',
            'Overview',
            () => {
              state.thread = false;
              state.page = 0;
            },
            !state.thread,
          ),
        )
        .child(
          button(
            'ticket-thread',
            'Comments · ' + comments.length,
            () => {
              state.thread = true;
              state.page = 0;
            },
            !!state.thread,
          ),
        ),
    );
  const body = v_flex()
    .id('ticket-body-' + row.key + '-' + (state.thread ? 'thread' : 'overview') + '-' + state.page)
    .flex_1()
    .min_h(0)
    .overflow_y_scrollbar()
    .gap(12);
  const heading = (s) => text(s, t.foreground, 14).font_semibold();
  const byline = (item) => note([item.author, item.at].filter(Boolean).join('   ·   '));
  const content = (id, value, empty) => {
    if (!value?.trim()) return note(empty);
    // Keep HTML literal and remote images unloaded. Only follow web links on click.
    return TextView.markdown('ticket-' + row.key + '-' + id, withoutImages(value))
      .raw_html(false)
      .selectable(true)
      .scrollable(false)
      .on_link_click((url, cx) => {
        if (/^https?:\/\//i.test(url)) cx.open_url(url);
      });
  };
  body.child(text(row.title || row.key, t.foreground, 17).font_semibold());
  if (!state.thread) {
    workflow(panel, state, row, local, body, { line, text, button, t });
    if (state.issue?.author) body.child(byline(state.issue));
    body.child(heading('Description'));
    if (state.issueError) body.child(note(state.issueError, t.blocked));
    else if (state.issue)
      body.child(content('description', state.issue.body, 'No description provided.'));
    else body.child(note('Loading description…'));
    body.child(div().h(1).flex_none().bg(t.border));
  }
  body.child(heading(comments ? 'Comments · ' + comments.length : 'Comments'));
  if (state.commentsError) body.child(note(state.commentsError, t.blocked));
  else if (!comments && state.loading) body.child(note('Loading comments…'));
  else if (comments) {
    if (!comments.length) body.child(note('No comments yet.'));
    const start = state.page * 10;
    for (const [i, c] of comments.slice(start, start + 10).entries()) {
      body.child(
        v_flex()
          .flex_none()
          .p(12)
          .gap(8)
          .rounded(7)
          .bg(t.background)
          .child(byline(c))
          .child(content('comment-' + (start + i), c.body, 'Empty comment')),
      );
    }
  }
  side.child(body);
  if (comments?.length > 10) {
    const footer = line();
    if (state.page)
      footer.child(
        button('ticket-prev', 'Previous', () => {
          state.page--;
        }),
      );
    footer
      .child(div().flex_1())
      .child(note(state.page + 1 + ' / ' + Math.ceil(comments.length / 10)));
    if ((state.page + 1) * 10 < comments.length)
      footer.child(
        button('ticket-next', 'Next', () => {
          state.thread = true;
          state.page++;
        }),
      );
    side.child(footer);
  }
  const draft = state.draft;
  if (draft && comments && state.issue) {
    const value = draft.field.value();
    const actions = line().flex_none();
    if (draft.error) side.child(note(draft.error.slice(0, 200), t.blocked));
    side.child(
      Textarea.new(draft.field)
        .h(76)
        .flex_none()
        .px(10)
        .rounded(6)
        .border_1()
        .border_color(t.border)
        .bg(t.background)
        .text_size(13)
        .text_color(t.foreground),
    );
    if (draft.posting) actions.child(spinner()).child(note('Posting…'));
    else if (value.length > 65536)
      actions.child(note('Comment exceeds 65,536 characters.', t.blocked));
    else if (value.trim())
      actions
        .child(note('GitHub'))
        .child(div().flex_1())
        .child(
          button(
            'ticket-post',
            'Post to #' + row.key.split('#')[1],
            (cx) => postComment(panel, state, value, cx),
            true,
          ),
        );
    else actions.child(note(state.posted ? 'Comment posted on GitHub' : 'Comment on GitHub'));
    side.child(actions);
  }
  return h_flex().flex_1().min_h(0).min_w(0).gap(12).child(board.min_w(0)).child(side);
}

function workflow(panel, state, row, local, body, { line, text, button, t }) {
  const links = linksFor(panel, row);
  const sync = panel.data.mergeSync?.[row.key];
  if (!local && !links.length && !sync?.pending) return;
  const note = (label, color = t.muted) => body.child(text(label, color, 12));
  const actions = line().flex_wrap();
  const jump = (job, label) =>
    button('run-' + job.id, label, (cx) => panel.visit(cx, 'Queue', job));
  if (sync?.pending) note(sync.pending + ' · Refresh to retry', t.ansi3);
  if (local) {
    note(
      'Planning · ' +
        (local.started ? 'Started' : 'Queued') +
        '   Work · ' +
        local.status +
        '   Tests · ' +
        (local.testsPassed ? 'Passed' : 'See run'),
    );
    if (local.status === 'failed') note(local.note || 'Run failed', t.blocked);
    else if (!links.length) note(local.doing || local.note || 'Next · Check the queue');
    actions.child(
      jump(local, local.status === 'failed' && !local.prEnded ? 'Inspect & retry' : 'View run'),
    );
    if (local.status === 'running')
      actions.child(
        button('session', 'Terminal', (cx) => panel.load(cx, ['focus', local.id, '--attach-info'])),
      );
  }
  actions
    .child(
      button('changes', 'Changes', () => {
        run('layout.select', { stack: 'panel-body', child: 'changes' });
        run('layout.show', { id: 'panel' });
      }),
    )
    .child(button('wiki-ticket', 'Wiki', (cx) => panel.visit(cx, 'Wiki')))
    .child(button('providers', 'Providers', (cx) => panel.visit(cx, 'Settings')));
  body.child(actions);
  for (const url of links) {
    const number = url.split('/').pop();
    const key = panel.data.repos + '#' + number;
    const { pr, qa, report, rules, required, warning } = state.evidence?.[url] || {};
    const runs = panel.data.items.filter((r) => r.url === url);
    const review = runs.find((r) => ['review', 'findings'].includes(r.kind));
    const merged =
      (sync?.merged && sync.prs.includes(url)) ||
      (local?.prEnded === 'merged' && local.prs?.includes(url));
    const progress = delivery(merged ? { state: 'MERGED' } : pr, review, report, qa, required);
    const controls = line()
      .flex_wrap()
      .child(button('pr-' + number, 'PR #' + number, (cx) => cx.open_url(url)))
      .child(button('reviews-' + number, 'Reviews', (cx) => panel.visit(cx, 'Reviews', null, key)));
    if (!merged && pr?.state === 'OPEN' && !pr.isDraft && !pr.isCrossRepository)
      controls.child(
        button('again-' + number, review ? 'Review again' : 'Review PR', (cx) =>
          panel.visit(cx, 'Reviews', null, key, true),
        ),
      );
    body.child(controls);
    note(progress.next, t.accent);
    note(
      'Review · ' +
        (review?.status || 'No run') +
        '   Fix rounds · ' +
        (report?.rounds ?? local?.fixRounds ?? runs.filter((r) => r.kind === 'fix').length) +
        '   Verification · ' +
        (progress.verification || (progress.next === 'Merged' ? 'Merged' : 'Unavailable')),
    );
    if (!merged) {
      if (warning) note(warning, t.blocked);
      for (const item of requirementRows(required || [], { t, text, line })) body.child(item);
    }
    if (review) {
      const config = review.project?.review || {};
      const stages = review.reviewProgress?.stages || [];
      for (const provider of ['Claude', 'Codex']) {
        const name = provider.toLowerCase();
        if (![name, 'both'].includes(config.provider || 'claude')) continue;
        const finished = stages.find((s) => s.name === provider + ' finished');
        const outcome = finished?.failed ? 'failed' : finished ? 'finished' : review.status;
        const count = progress.open?.filter((f) => [name, 'both'].includes(f.by)).length;
        note(
          provider +
            ' · ' +
            (config[name]?.command || 'default') +
            ' · ' +
            outcome +
            (count === undefined ? '' : ' · ' + count + ' open'),
        );
      }
      body.child(
        line()
          .flex_wrap()
          .child(
            jump(
              review,
              review.status === 'failed' && !merged ? 'Inspect & retry review' : 'Review run',
            ),
          )
          .child(
            button('context-' + number, 'Review context', () => {
              state.context = state.context === url ? null : url;
            }),
          ),
      );
      if (state.context === url) {
        body.child(
          button('review-provider-' + number, 'Change review provider', (cx) =>
            panel.visit(cx, 'Settings', null, null, true),
          ),
        );
        note(
          'Base · ' +
            (review.baseSha?.slice(0, 8) || 'Unavailable') +
            '   Head · ' +
            (review.sha?.slice(0, 8) || 'Unavailable'),
        );
        note('Rules · ' + (rules || 'No base guidance recorded'));
        note('Skills · ' + (review.reviewSkills || 'None applied'));
        note('Focus · ' + (report?.focus || 'No extra focus'));
      }
    }
  }
}

import { h_flex, Scrollbar, v_flex, v_virtual_list } from 'gpui-base';
import { div } from 'gpui-kit';
import { settings } from 'herdr';
import { openTicket, withTicket } from './ticket.js';

export const projectOf = (r) => String(r.key).replace(/#\d+$|-[0-9]+$/, '');
export const statusOf = (r) => r.status || (r.done ? 'Done' : r.ready ? 'Todo' : 'Open');
const order = ['backlog', 'open', 'todo', 'to do', 'in progress', 'in review', 'done', 'closed'];
const rank = (status) => {
  const index = order.indexOf(status.toLowerCase());
  return index < 0 ? 5.5 : index;
};
const columns = () => h_flex().flex_1().min_h(0).gap(10).id('board-columns').overflow_x_scrollbar();
const column = (t) =>
  v_flex().w(225).min_w(214).flex_grow(1).h_full().min_h(0).rounded(9).bg(t.canvas).p(7).gap(8);

export function loadingBoard(t) {
  const lanes = columns().loop('opacity', { from: 0.38, to: 0.95, period: 1450 });
  const bar = (w) => div().w(w).max_w_full().h(9).rounded(4).bg(t.raised);
  for (const count of [4, 3, 2, 4, 3]) {
    const lane = column(t).overflow_hidden();
    lane.child(div().p(8).child(bar(94)));
    for (let i = 0; i < count; i++)
      lane.child(
        v_flex()
          .p(14)
          .gap(12)
          .rounded(8)
          .bg(t.background)
          .child(bar(60))
          .child(bar(158))
          .child(bar(i % 2 ? 108 : 130)),
      );
    lanes.child(lane);
  }
  return lanes;
}

export function kanban(panel, rows, visible, ui) {
  const { t, text, line, button, reset } = ui;
  const lanes = columns();
  const groups = new Map();
  const workflows = new Map();
  for (const row of rows) {
    const status = statusOf(row),
      project = projectOf(row);
    if (!groups.has(status)) groups.set(status, []);
    if (!workflows.has(project)) workflows.set(project, new Set());
    workflows.get(project).add(status);
  }
  const indices = new Map();
  visible.forEach((row, index) => {
    groups.get(statusOf(row)).push(row);
    indices.set(row, index);
  });
  const statuses = [...groups.keys()].sort((a, b) => rank(a) - rank(b));
  const jobs = new Map();
  for (const row of visible) {
    const run = panel.localTicket(row.key);
    if (run && ['failed', 'running', 'queued', 'paused', 'flagged', 'blocked'].includes(run.status))
      jobs.set(row.key, run);
  }
  for (const status of statuses) {
    const cards = groups.get(status);
    const color =
      rank(status) >= 6
        ? t.ansi2
        : rank(status) === 5
          ? t.ansi5
          : rank(status) === 4
            ? t.ansi3
            : rank(status) > 1
              ? t.accent
              : t.muted;
    const target = panel.drag?.ticket && panel.drag.to === status;
    const lane = column(t)
      .id('lane-' + status)
      .border(1)
      .border_color(target ? t.accent : t.canvas)
      .on_mouse_move((e, cx) => {
        const drag = panel.drag;
        if (!drag?.ticket || e.pressed_button !== 'left') return;
        const to = drag.allowed.includes(status) ? status : null;
        drag.bounds = e.bounds;
        if (drag.to !== to) {
          drag.to = to;
          cx.notify();
        }
      });
    lane.child(
      line()
        .h(32)
        .px(6)
        .flex_none()
        .child(div().size(10).rounded(5).border(2).border_color(color))
        .child(text(status).font_semibold().truncate())
        .child(text(cards.length, t.muted, 12)),
    );
    const id = 'stack-' + status + '-' + (panel.project || 'all');
    const handle = panel.boardHandles.get(status);
    const virtual = cards.length > 10 && !!handle;
    const begin = (r, e) => {
      if (!r || panel.busy || panel.pending || panel.error) return;
      const allowed = [...workflows.get(projectOf(r))].filter((name) => name !== status);
      panel.drag = { ticket: r, allowed, origin: e.position };
    };
    const select = (key, cx) => {
      if (panel.busy || panel.pending?.[0] === 'move') return;
      const run = jobs.get(key);
      if (run?.status === 'failed') return panel.visit(cx, 'Queue', run);
      const selected = panel.selected === key;
      reset();
      if (!selected) {
        panel.selected = key;
        openTicket(panel, key, cx);
        return;
      }
      cx.notify();
    };
    const canAdd = (r) => !jobs.has(r.key) && !r.done && String(r.url).startsWith('https://');
    const question = (action, r) => 'Move ' + r.key + ' to ' + action[2] + ' in the tracker?';
    const details = (r) => {
      const detail = v_flex().px(10).pb(10).gap(8);
      if (panel.pending) {
        const action = panel.pending;
        detail.child(text(question(action, r), t.foreground, 12)).child(
          line()
            .flex_wrap()
            .child(button('cancel', 'Cancel', reset))
            .child(button('confirm', 'Confirm', (cx) => panel.load(cx, action), true)),
        );
      } else {
        detail.child(
          text(r.key, t.muted, 12)
            .truncate()
            .tooltip(String(r.url || r.key)),
        );
        if (canAdd(r))
          detail.child(
            button(
              'act-Add to queue',
              'Add to queue',
              (cx) => panel.load(cx, ['add', r.url]),
              true,
            ),
          );
      }
      return detail;
    };
    const renderCard = (r) => {
      const selected = panel.selected === r.key;
      const job = jobs.get(r.key);
      const card = v_flex()
        .flex_none()
        .min_w(0)
        .bg(t.background)
        .rounded(8)
        .border(1)
        .border_color(selected ? t.accent : t.border);
      const body = v_flex()
        .p(10)
        .gap(5)
        .rounded(8)
        .cursor_pointer()
        .hover((st) => st.bg(t.hover));
      if (!virtual) {
        const local = panel.localTicket(r.key);
        if (local) body.on_mouse_down('right', (_, cx) => panel.previewRemoval(cx, local));
        body
          .id('row-' + indices.get(r))
          .tab_index(indices.get(r) + 1)
          .on_key_down((e, cx) => {
            if (e.keystroke === 'enter') select(r.key, cx);
          })
          .on_mouse_down('left', (e) => begin(r, e))
          .on_click((_, cx) => select(r.key, cx));
      } else body.h_full().overflow_hidden();
      const heading = line().child(
        text(virtual && selected ? r.key : String(r.key).replace(/^[^/]+\//, ''), t.muted, 12)
          .font_medium()
          .truncate()
          .flex_1(),
      );
      if (job) heading.child(text(job.status, job.status === 'failed' ? t.blocked : t.accent, 11));
      else if (panel.data.mergeSync?.[r.key]?.merged) heading.child(text('Merged', t.ansi2, 11));
      else if (r.mine || r.assignee)
        heading.child(text(r.mine ? 'Me' : r.assignee, t.muted, 11).truncate());
      const title = text(r.title || r.key, t.foreground, 13.5).font_medium();
      if (virtual)
        title
          .max_h(job?.status === 'failed' ? 42 : 66)
          .flex_none()
          .overflow_hidden();
      body.child(heading).child(title);
      if (job?.status === 'failed')
        body.child(
          text(
            job.note?.replace(/^.*?source.*?(\d{4,})[ -]bytes?.*$/i, 'Source limit · $1 bytes') ||
              'Open failed run',
            t.blocked,
            12,
          )
            .truncate()
            .tooltip(job.note || job.id),
        );
      const labels = line().gap(5).flex_wrap();
      const tags = String(r.type || '')
        .split(',')
        .map((x) => x.trim())
        .filter(Boolean);
      for (const tag of tags) {
        const ink = /^(bug|P0)$/i.test(tag)
          ? t.ansi1
          : tag === 'P1'
            ? t.ansi3
            : tag === 'enhancement'
              ? t.accent
              : t.muted;
        labels.child(text(tag, ink, 11).bg(t.raised).px(6).py(3).rounded(4));
      }
      for (const pr of r.prs || []) {
        const number = String(pr).match(/\/(\d+)$/)?.[1];
        if (number) labels.child(text('PR #' + number, t.ansi5, 11));
      }
      if (tags.length || r.prs?.length) body.child(labels);
      card.child(body);
      if (!virtual && job?.status === 'failed')
        card.child(
          button('details-' + r.key, 'Ticket details', (cx) => {
            panel.selected = r.key;
            openTicket(panel, r.key, cx);
          }),
        );
      if (selected && !panel.error && !virtual) card.child(details(r));
      return card;
    };
    if (virtual) {
      // Native virtual rows cannot own handlers. Give each inline control
      // its own stable list key and route clicks through the list itself.
      const height = 152;
      const index = cards.findIndex((r) => r.key === panel.selected);
      const selected = cards[index];
      const pending = panel.pending;
      const extras = [];
      const control = (kind, label, size) =>
        extras.push({
          key: kind + ':' + selected.key,
          kind,
          label,
          size,
        });
      if (selected && !panel.error) {
        if (pending) {
          control('question', question(pending, selected), 68);
          control('cancel', 'Cancel', 36);
          control('confirm', 'Confirm', 40);
        } else if (canAdd(selected)) control('add', 'Add to queue', 40);
      }
      const sizes = extras.length ? Array(cards.length).fill(height) : height;
      if (extras.length) sizes.splice(index + 1, 0, ...extras.map((x) => x.size));
      const extraHeight = extras.reduce((total, x) => total + x.size, 0);
      const extraAt = (i) =>
        i > index && i <= index + extras.length ? extras[i - index - 1] : null;
      const cardAt = (i) => cards[i > index ? i - extras.length : i];
      const renderItem = (i) => {
        const extra = extraAt(i);
        if (!extra)
          return div()
            .h(height)
            .pb(8)
            .child(renderCard(cardAt(i)).h_full().overflow_hidden());
        if (extra.kind === 'question')
          return text(extra.label, t.foreground, 12).h(extra.size).px(8).overflow_hidden();
        const primary = extra.kind !== 'cancel';
        return div()
          .h(extra.size)
          .px(6)
          .child(
            line()
              .h(28)
              .justify_center()
              .rounded(6)
              .cursor_pointer()
              .bg(primary ? t.accent : t.raised)
              .hover((st) => st.bg(t.selected))
              .child(
                text(extra.label, primary ? t.accent_foreground : t.foreground, 12.5).font_medium(),
              ),
          );
      };
      const activate = (key, cx) => {
        const extra = extras.find((x) => x.key === key);
        if (!extra) {
          if (key.startsWith('ticket:')) select(key.slice(7), cx);
          return;
        }
        if (
          panel.busy ||
          panel.error ||
          panel.selected !== selected.key ||
          panel.pending !== pending
        )
          return;
        if (extra.kind === 'add') panel.load(cx, ['add', selected.url]);
        if (extra.kind === 'cancel') reset();
        if (extra.kind === 'confirm') panel.load(cx, pending);
        cx.notify();
      };
      const stack = v_flex()
        .relative()
        .flex_1()
        .min_h(0)
        .id(id + '-area')
        .on_mouse_down('left', (e) => {
          if (!e.local_position || !e.bounds) return;
          const zoom = settings().zoom || 1;
          let y = e.local_position.y / zoom + handle.offset().y;
          if (y >= (index + 1) * height) {
            if (y < (index + 1) * height + extraHeight) return;
            y -= extraHeight;
          }
          if (y % height < height - 8 && e.local_position.x < e.bounds.width - 12 * zoom)
            begin(cards[Math.floor(y / height)], e);
        });
      stack
        .child(
          v_virtual_list(
            id,
            cards.length + extras.length,
            sizes,
            (i) => extraAt(i)?.key ?? 'ticket:' + cardAt(i).key,
            (range) =>
              Array.from({ length: range.end - range.start }, (_, n) =>
                renderItem(range.start + n),
              ),
          )
            .track_scroll(handle)
            .on_item_click(activate)
            .on_item_secondary_click((key, _, cx) => {
              if (!key.startsWith('ticket:')) return;
              const local = panel.localTicket(key.slice(7));
              if (local) panel.previewRemoval(cx, local);
            }),
        )
        .child(Scrollbar.vertical(id).absolute().inset_0());
      lane.child(stack);
    } else {
      const stack = v_flex().flex_1().min_h(0).gap(8).id(id).overflow_y_scrollbar();
      if (!cards.length) stack.child(text('No matches', t.muted, 12).p(10));
      for (const row of cards) stack.child(renderCard(row));
      lane.child(stack);
    }
    lanes.child(lane);
  }
  return withTicket(lanes, panel, visible, ui);
}

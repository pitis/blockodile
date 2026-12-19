import { h_flex } from 'gpui-base';
import { div } from 'gpui-kit';
import { exec, home, readTextFile } from 'herdr';

// The Mac mod has no npm runtime. Convert the engine's UTC stamps to local
// wall times in one pass with macOS jq. No ticket text is passed to the process.
export async function annotate(data) {
  const stamps = data.items.map((r) => r.finished || r.started || r.queued || null);
  const result = await exec('/usr/bin/jq', [
    '-nc',
    '--argjson',
    'stamps',
    JSON.stringify(stamps),
    `
    now as $n | {clock: ($n|strflocaltime("%H:%M")), times:($stamps|map(
      try (fromdateiso8601 | {time:strflocaltime("%H:%M"), day:strflocaltime("%d %b"),
        today:(strflocaltime("%F")==($n|strflocaltime("%F"))),
        elapsed:([0,(($n-.)/60|floor)]|max)}) catch null))}`,
  ]);
  const { clock, times } = JSON.parse(result.stdout);
  data.clock = clock;
  data.items.forEach((r, i) => Object.assign(r, times?.[i]));
}

export async function ticketLimit() {
  const overrides = await readTextFile(home() + '/.local/state/blockodile/limits.env');
  const limit = overrides?.match(/^MAX_TICKETS=\d$/gm)?.pop();
  if (limit) return Math.min(3, Number(limit.slice(-1)));
  const settings = await readTextFile(home() + '/.config/blockodile/settings.json');
  const count = JSON.parse(settings || 'null')?.autopilot?.maxTickets;
  return Number.isInteger(count) && count >= 0 ? count : null;
}

export const archived = (r) => ['done', 'skipped', 'cancelled', 'canceled'].includes(r.status);
export const byFinish = (a, b) => String(a.finished || '').localeCompare(String(b.finished || ''));
export const lime = (t) => (parseInt(t.background.slice(1, 3), 16) > 145 ? '#527900' : '#b8ef35');

export function timeline(t, text) {
  const green = lime(t);
  const rail = (label, color, mark, body) => {
    const row = h_flex().relative().flex_none().items_start().gap(10);
    row.child(div().absolute().left(65).top(0).bottom(0).w(1).bg(t.border));
    row.child(text(label, t.muted, 12).w(49).text_right().mt(11).flex_none());
    const dot = h_flex()
      .mt(13)
      .size(13)
      .rounded(7)
      .flex_none()
      .items_center()
      .justify_center()
      .bg(t.background)
      .border(1)
      .border_color(color);
    if (mark === 'live') dot.bg(color);
    else if (mark === 'paused') {
      const bar = () => div().w(1.5).h(6).rounded(0.5).bg(color);
      dot.gap(2).child(bar()).child(bar());
    } else if (mark) dot.child(text(mark, color, 10).line_height(1).font_semibold());
    row.child(dot).child(body.flex_1().min_w(0));
    return row;
  };
  const now = (clock) =>
    rail(
      'Now',
      green,
      'live',
      h_flex()
        .items_center()
        .h(39)
        .gap(10)
        .child(div().h(1).flex_1().bg(green).opacity(0.45))
        .child(text(clock, green, 12).font_medium()),
    );
  const next = (canDrag) =>
    rail(
      'Next',
      t.muted,
      '',
      text(
        canDrag ? 'Drag a handle to change what starts first' : 'Waiting to start',
        t.muted,
        12,
      ).py(10),
    );
  const wrap = (r, pos, row) => {
    if (pos) return rail(String(pos), t.muted, '', row);
    const running = r.status === 'running',
      past = archived(r);
    const color = running ? green : past ? t.muted : r.status === 'failed' ? t.ansi1 : t.ansi3;
    const mark = running
      ? 'live'
      : past
        ? r.status === 'done'
          ? '✓'
          : '–'
        : r.status === 'paused'
          ? 'paused'
          : '!';
    const label = r.today ? r.time : r.day || r.time || '';
    if (!past)
      row
        .border(1)
        .border_color(running ? t.border : color)
        .rounded(9)
        .bg(t.canvas)
        .mb(9);
    return rail(label, color, mark, row);
  };
  return { now, next, wrap };
}

export function runningBar(t, elapsed, limit) {
  const fraction = Math.min(1, Math.max(0, elapsed / limit));
  const bar = h_flex().h(3).rounded(2).bg(t.border);
  if (fraction > 0)
    bar.child(
      div()
        .w(0)
        .flex_grow(fraction * 100)
        .h_full()
        .bg(lime(t)),
    );
  if (fraction < 1)
    bar.child(
      div()
        .w(0)
        .flex_grow((1 - fraction) * 100)
        .h_full(),
    );
  return bar;
}

// A port of the window's panel logic (apps/desktop/src/model.rs): same rules, same names.
import type { HostRequest, ItemAction, PanelItem, PanelState } from '@blockodile/core';
import { DateTime } from 'luxon';

/** What a button asks of the engine: an item's action, or Autopilot's own. */
export type Act = Extract<HostRequest, { type: 'act' }>;

/** Only a web page opens from the panel, as the window's `link_row`: the links come from the code host. */
export const isWebLink = (url: string | null | undefined): url is string =>
  !!url?.startsWith('https://');

export const NEEDS_YOU = ['behind', 'blocked', 'failed', 'flagged'];
export const FINISHED = ['done', 'cancelled', 'skipped'];

/** A pull request's item: a review, a fix round, a mention or a review for you. */
export const isReview = (i: PanelItem) => ['review', 'fix', 'mention', 'findings'].includes(i.kind);

/** Whether `i` is in lane `lane`: tickets 0, reviews 1. */
export const inLane = (i: PanelItem, lane: 0 | 1) => Number(isReview(i)) === lane;

export const needsYou = (items: PanelItem[]) => items.filter((i) => NEEDS_YOU.includes(i.status));

// Absent sorts first, as the window's Option does.
const by = (a: string | null | undefined, b: string | null | undefined) =>
  (a ?? '') < (b ?? '') ? -1 : (a ?? '') > (b ?? '') ? 1 : 0;

/** Queued in the order Autopilot starts them (queued time, then rank), then paused. */
export const upNext = (items: PanelItem[]) => [
  ...items
    .filter((i) => i.status === 'queued')
    .sort((a, b) => by(a.queued, b.queued) || (a.rank ?? 0) - (b.rank ?? 0)),
  ...items.filter((i) => i.status === 'paused'),
];

/** Newest first; ISO 8601 UTC times sort as text, and an item without a finish time goes last. */
export const done = (items: PanelItem[]) =>
  items.filter((i) => FINISHED.includes(i.status)).sort((a, b) => by(b.finished, a.finished));

export function needsYouActions(i: PanelItem): ItemAction[] {
  // Main moved after the work was done: Continue merges it and tests again, and Retry would start over.
  if (i.status === 'behind') return ['continue', 'skip'];
  const actions: ItemAction[] = [];
  if (i.status === 'flagged') actions.push('approve');
  if (i.status === 'failed' && i.session) actions.push('continue');
  return [...actions, 'retry', 'skip'];
}

export function queueActions(i: PanelItem): ItemAction[] {
  if (i.status === 'queued') return ['run', 'skip'];
  if (i.status === 'paused') return ['unpause', 'skip'];
  return [];
}

/** "shop #55" for a review, the ticket key otherwise. */
export function label(i: PanelItem) {
  if (isReview(i) && i.repo && i.number != null) return `${i.repo.split('/').pop()} #${i.number}`;
  return i.key || i.id;
}

/** The note without its DONE/BLOCKED/BEHIND/FAILED word and links (those show as PR links). */
export function summary(i: PanelItem) {
  let note = i.note ?? '';
  for (const word of ['DONE', 'BLOCKED', 'BEHIND', 'FAILED'])
    if (note.startsWith(word)) note = note.slice(word.length);
  const text = note
    .split(/\s+/)
    .filter((w) => w && !/^https?:\/\//.test(w))
    .join(' ')
    .replace(/^[ —,-]+|[ —,-]+$/g, '');
  return text || null;
}

/** How many finished done or cancelled today (a local YYYY-MM-DD), and what those that finished today cost. */
export function todayDone(items: PanelItem[], today: string) {
  const finishedToday = items.filter(
    (i) => i.finished && DateTime.fromISO(i.finished).toISODate() === today,
  );
  return {
    n: finishedToday.filter((i) => i.status === 'done' || i.status === 'cancelled').length,
    cost: finishedToday.reduce((sum, i) => sum + (i.cost ?? 0), 0),
  };
}

/** The toolbar's tooltip and the panel's state line. */
export function stateText(s: PanelState | null, error: boolean) {
  if (!s) return error ? 'Status unknown' : 'Loading…';
  const running = s.items.filter((i) => i.status === 'running').length;
  const parts = [
    s.paused ? 'Stopped' : running ? `Working on ${running}` : `Idle · next check ${s.nextTick}`,
  ];
  const needs = needsYou(s.items).length;
  if (needs) parts.push(needs === 1 ? '1 needs you' : `${needs} need you`);
  if (s.guardsWaiting) parts.push('needs your approval');
  return parts.join(' · ');
}

// The window's palette (apps/desktop/src/main.rs), and the amber the menu bar icon uses.
const RED = '#ff6b5e';
const YELLOW = '#ffd60a';
const LIME = '#b4ee35';
const LINE2 = '#303030';
const INK = '#0a0a0a';
const FG = '#d0d0d0';

/** The menu bar icon's states, as the toolbar badge. `error`: the last read of Autopilot failed. */
export function badge(s: PanelState | null, error: boolean) {
  const count = (status: string) => s?.items.filter((i) => i.status === status).length ?? 0;
  const shown = (text: string, color: string, textColor: string) => ({ text, color, textColor });
  if (error) return shown('!', RED, INK);
  if (!s) return shown('', LINE2, FG);
  const needs = needsYou(s.items).length;
  if (needs || s.guardsWaiting) return shown(needs ? String(needs) : '!', YELLOW, '#000000');
  if (s.paused) return shown('off', LINE2, FG);
  if (count('running')) return shown(String(count('running')), LIME, INK);
  if (count('queued')) return shown(String(count('queued')), LINE2, FG);
  return shown('', LINE2, FG);
}

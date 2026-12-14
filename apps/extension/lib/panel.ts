// A port of the window's panel logic (apps/desktop/src/model.rs): same rules, same names.
import {
  panelBoardSchema,
  type BoardProject,
  type BoardTicket,
  type HostRequest,
  type ItemAction,
  type PanelBoard,
  type PanelItem,
  type PanelState,
} from '@blockodile/core';
import { DateTime, Duration } from 'luxon';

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

/** Up next, in the order Autopilot starts them (queued time, then rank); a paused row keeps its place. */
export const upNext = (items: PanelItem[]) =>
  items
    .filter((i) => i.status === 'queued' || i.status === 'paused')
    .sort((a, b) => by(a.queued, b.queued) || (a.rank ?? 0) - (b.rank ?? 0));

/** How many places (down positive) a queued row dragged onto `to` moves; paused rows don't count, as they keep theirs. */
export function placesTo(rows: PanelItem[], from: string, to: string) {
  const queued = rows.filter((i) => i.status === 'queued').map((i) => i.id);
  const [a, b] = [queued.indexOf(from), rows.findIndex((i) => i.id === to)];
  if (a < 0 || b < 0) return 0;
  // Dropped on a paused row: beside it, on the side the row came from.
  const above = rows.slice(0, b).filter((i) => i.status === 'queued').length;
  const at = rows[b]!.status === 'queued' ? queued.indexOf(to) : above > a ? above - 1 : above;
  return at - a;
}

/** A run: when it started, its step and what it's doing, and the time it used of its limit. */
export function runDetail(i: PanelItem, now: DateTime = DateTime.now()) {
  const start = DateTime.fromISO(i.started ?? '');
  const m = i.steps?.length;
  const used = start.isValid ? Math.max(0, Math.floor(now.diff(start, 'minutes').minutes)) : null;
  return [
    start.isValid ? `started ${start.toFormat('HH:mm')}` : null,
    m ? `${Math.min(i.step ?? 0, m)}/${m}` : null,
    i.doing,
    used == null ? null : i.limit ? `${used} of ${i.limit} min` : `${used} min`,
  ]
    .filter(Boolean)
    .join(' · ');
}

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

export type Color = 'accent' | 'warning' | 'danger' | 'success' | 'default';
/** A word per status, after the window's marks (model.rs `Item::mark`). */
export const MARKS: Record<string, [string, Color]> = {
  running: ['Running', 'accent'],
  blocked: ['Waiting', 'warning'],
  behind: ['Waiting', 'warning'],
  paused: ['Paused', 'warning'],
  failed: ['Failed', 'danger'],
  flagged: ['Flagged', 'danger'],
  done: ['Done', 'success'],
  queued: ['Queued', 'default'],
  cancelled: ['Cancelled', 'default'],
  skipped: ['Skipped', 'default'],
};

/**
 * The status of the agent's item for a ticket, finished too (model.rs `holding`): the live state's,
 * an unfinished one first, else the board's mark, which sees past the finished items the state keeps.
 */
export function heldStatus(items: PanelItem[], t: BoardTicket) {
  const live = items.filter((i) => i.key === t.key);
  return (live.find((i) => !FINISHED.includes(i.status)) ?? live[0])?.status ?? t.held ?? undefined;
}

/** A read of the boards as `storage.local` kept it, or null when it can't be used. */
export function keptBoard(v: unknown): { data: PanelBoard; at: string } | null {
  const b = v as { data?: unknown; at?: unknown } | null;
  const data = panelBoardSchema.safeParse(b?.data);
  return data.success && typeof b?.at === 'string' && DateTime.fromISO(b.at).isValid
    ? { data: data.data, at: b.at }
    : null;
}

const NOT_INSTALLED =
  "Blockodile isn't installed on this Mac yet. Open Blockodile from Applications and click Install.";
// The host's answer to a request it doesn't know, as a CLI older than the extension gives `board` and `queue`.
const REFUSED =
  'Blockodile on this Mac is older than this extension. Open Blockodile from Applications and click Install.';

/** A host's failure in words: its codes `not-installed` and `refused` as what to do. */
export const inWords = (e: string) =>
  e === 'not-installed' ? NOT_INSTALLED : e === 'refused' ? REFUSED : e;

/** How long a board read may run: the host's 300 s, and a minute more; one the worker lost ends then. */
export const READ_LIMIT = Duration.fromObject({ minutes: 6 });

/** "read 14:02", with the day when it isn't today's. */
export function readAt(at: string) {
  const t = DateTime.fromISO(at);
  return `read ${t.toFormat(t.hasSame(DateTime.now(), 'day') ? 'HH:mm' : 'd LLL HH:mm')}`;
}

/** "GitHub", "Jira API", "Linear ENG": a project's tracker as `json` names it (`jira:API`, or TICKETS' `jira API`). */
export function trackerLabel(tracker: string) {
  const [name = '', scope] = tracker.trim().split(/[:\s]+/);
  const names: Record<string, string> = { github: 'GitHub', jira: 'Jira', linear: 'Linear' };
  if (!name || name === 'off') return 'No tickets';
  return [names[name] ?? name, scope].filter(Boolean).join(' ');
}

/** `#16` for a GitHub issue, the key otherwise (model.rs `ticket_short`). */
export const ticketShort = (key: string) => (key.includes('#') ? `#${key.split('#').pop()}` : key);

/**
 * Whether a ticket is the project's (model.rs `ticket_in_repo`): its own Jira project's or Linear
 * team's (the engine's `repo`), its GitHub key's, or the Mac's tracker's in a project without its own.
 */
export function inProject(t: BoardTicket, p: BoardProject) {
  const of = t.repo ?? (t.key.includes('#') ? t.key.slice(0, t.key.lastIndexOf('#')) : null);
  return of ? of.toLowerCase() === p.repo.toLowerCase() : !p.own;
}

export type ProjectView = 'start' | 'mine';

/**
 * Each project's tickets for a sub-tab: Can start (`ready`, yours first) or Mine (not someone else's),
 * less what `find` doesn't match in its key or title. Every project shows while `find` is empty.
 */
export function projectRows(
  board: PanelBoard,
  view: ProjectView,
  find = '',
  items: PanelItem[] = [],
) {
  const q = find.trim().toLowerCase();
  const shown = board.tickets.filter(
    (t) =>
      // Mine as the window's `yours`: an engine that can't say who you are counts them all, and
      // a ticket the agent holds is yours.
      (view === 'start' ? t.ready : t.mine !== false || !!heldStatus(items, t)) &&
      (!q || `${t.key} ${t.title}`.toLowerCase().includes(q)),
  );
  // A stable sort: the tracker's order within yours and the rest.
  if (view === 'start') shown.sort((a, b) => Number(b.mine === true) - Number(a.mine === true));
  return board.projects
    .map((project) => ({ project, tickets: shown.filter((t) => inProject(t, project)) }))
    .filter((r) => !q || r.tickets.length);
}

/** A sub-tab's count: each ticket once, though the Mac's tracker's show in several projects. */
export const viewCount = (board: PanelBoard, view: ProjectView, items: PanelItem[] = []) =>
  new Set(projectRows(board, view, '', items).flatMap((r) => r.tickets.map((t) => t.key))).size;

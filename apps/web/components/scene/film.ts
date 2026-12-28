/*
 * Blockodile at work, as a film. Its clock is `p`, from 0 to LAST: one unit
 * per chapter, and each whole number is a chapter at rest. What switches (the
 * tab in front, how many beats have happened) is read from it as flags, so the
 * page re-renders only when one of them flips.
 */

export const CHAPTERS = ['board', 'queue', 'file', 'ask', 'review'] as const;
export const LAST = CHAPTERS.length - 1;

/** Screens of scroll: the rise, a rest on the first chapter, each chapter, the exit. */
export const SCROLL = { intro: 0.85, rest: 0.4, chapter: 0.8, exit: 0.9 } as const;

/** The share of a chapter's scroll spent moving; the rest holds the picture. */
const MOVING = 0.7;

/** Fastest the film plays, in chapters per second, however hard the flick. */
export const MAX_RATE = 2.2;

/**
 * When each beat happens in Herdr, on the film's clock. Every beat of a
 * chapter lands once its caption shows and before the chapter rests (its
 * whole number).
 */
export const BEATS = {
  add: 0.42,
  start: 0.58,
  writes: 0.84,
  session: 1.42,
  read: 1.55,
  readFile: 1.72,
  fileBlocked: 1.88,
  edit: 2.45,
  push: 2.62,
  pushAsks: 2.82,
  reviews: 3.42,
  checked: 3.66,
  merge: 3.86,
} as const;

export type Beat = keyof typeof BEATS;

/** What Herdr shows: a page of the Blockodile tab, or your own Claude Code tab. */
export type View = 'board' | 'queue' | 'session' | 'reviews';

const viewAt = (p: number): View =>
  p >= BEATS.reviews
    ? 'reviews'
    : p >= BEATS.session
      ? 'session'
      : p >= BEATS.start
        ? 'queue'
        : 'board';

const clamp = (value: number, low = 0, high = 1) => Math.min(high, Math.max(low, value));

/** The film's clock for a scroll position, in screens from the scene's top. */
export function clockAt(screens: number) {
  const run = screens - SCROLL.intro - SCROLL.rest;
  if (run <= 0) return 0;
  const index = Math.floor(run / SCROLL.chapter);
  const within = (run - index * SCROLL.chapter) / SCROLL.chapter;
  return Math.min(LAST, index + clamp(within / MOVING));
}

/** The scroll position, in screens from the scene's top, where a chapter rests. */
export function restAt(chapter: number) {
  if (chapter <= 0) return SCROLL.intro + SCROLL.rest * 0.5;
  return (
    SCROLL.intro + SCROLL.rest + (chapter - 1) * SCROLL.chapter + SCROLL.chapter * (MOVING + 0.1)
  );
}

/** The scene's full height, in screens. */
export const SCENE_SCREENS = SCROLL.intro + SCROLL.rest + LAST * SCROLL.chapter + SCROLL.exit + 1;

/** The discrete state of the film at a moment. */
export function flagsAt(p: number) {
  return {
    view: viewAt(p),
    /** How many beats have happened. */
    printed: Object.values(BEATS).filter((at) => p >= at).length,
    /** The chapter the captions and steps speak for. */
    chapter: Math.min(LAST, Math.floor(p + 0.6)),
  };
}

export type Flags = ReturnType<typeof flagsAt>;

/** The beats in the order they happen, whatever order they are listed in. */
const ORDER = (Object.keys(BEATS) as Beat[]).sort((a, b) => BEATS[a] - BEATS[b]);

/** Whether a beat has happened by the time `printed` beats have. */
export const hasPrinted = (beat: Beat, printed: number) => ORDER.indexOf(beat) < printed;

/** Every flag compared, so one added later still re-renders the page. */
export const sameFlags = (a: Flags, b: Flags) =>
  (Object.keys(a) as (keyof Flags)[]).every((key) => a[key] === b[key]);

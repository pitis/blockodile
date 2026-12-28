import { describe, expect, it } from 'vitest';
import {
  BEATS,
  CHAPTERS,
  LAST,
  SCENE_SCREENS,
  SCROLL,
  clockAt,
  flagsAt,
  hasPrinted,
  restAt,
  sameFlags,
  type Beat,
} from './film';

/** The chapter each beat belongs to. */
const CHAPTER_OF: Record<Beat, number> = {
  add: 1,
  start: 1,
  writes: 1,
  session: 2,
  read: 2,
  readFile: 2,
  fileBlocked: 2,
  edit: 3,
  push: 3,
  pushAsks: 3,
  reviews: 4,
  checked: 4,
  merge: 4,
};
const beats = Object.keys(BEATS) as Beat[];

describe('the film', () => {
  it('rests on each chapter where the steps scroll to', () => {
    CHAPTERS.forEach((_, chapter) => {
      expect(clockAt(restAt(chapter))).toBe(chapter);
      expect(flagsAt(chapter).chapter).toBe(chapter);
    });
  });

  it('only moves forward with scroll, and rests on the last chapter before the scene leaves', () => {
    let last = -1;
    for (let screens = 0; screens < 12; screens += 0.01) {
      const p = clockAt(screens);
      expect(p).toBeGreaterThanOrEqual(last);
      last = p;
    }
    expect(last).toBe(LAST);
    expect(restAt(LAST)).toBeLessThan(SCENE_SCREENS - 1 - SCROLL.exit);
  });

  it('shows exactly the beats whose time has come', () => {
    for (let p = 0; p <= LAST; p += 0.01) {
      const { printed } = flagsAt(p);
      for (const beat of beats) expect(hasPrinted(beat, printed)).toBe(p >= BEATS[beat]);
    }
  });

  it("happens under its own chapter's caption, before that chapter rests", () => {
    for (const beat of beats) {
      expect(flagsAt(BEATS[beat]).chapter).toBe(CHAPTER_OF[beat]);
      CHAPTERS.forEach((_, chapter) =>
        expect(hasPrinted(beat, flagsAt(chapter).printed)).toBe(CHAPTER_OF[beat] <= chapter),
      );
    }
  });

  it('rests each chapter on its own page, and ends on the pull request', () => {
    expect(CHAPTERS.map((_, chapter) => flagsAt(chapter).view)).toEqual([
      'board',
      'queue',
      'session',
      'session',
      'reviews',
    ]);
    expect(flagsAt(LAST).printed).toBe(beats.length);
  });

  it('tells two moments apart whenever any flag differs', () => {
    for (let a = 0; a <= LAST; a += 0.05)
      for (let b = 0; b <= LAST; b += 0.25)
        expect(sameFlags(flagsAt(a), flagsAt(b))).toBe(
          JSON.stringify(flagsAt(a)) === JSON.stringify(flagsAt(b)),
        );
  });
});

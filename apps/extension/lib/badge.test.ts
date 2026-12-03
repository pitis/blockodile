import type { PanelItem, PanelState } from '@blockodile/core';
import { describe, expect, it } from 'vitest';
import { badge } from './panel';

const state = (statuses: string[], more: Partial<PanelState> = {}): PanelState => ({
  paused: false,
  nextTick: '10:40',
  items: statuses.map((status, n): PanelItem => ({ id: `i${n}`, kind: 'ticket', status })),
  mine: [],
  mineAt: '',
  mineFailed: '',
  guardsWaiting: false,
  ...more,
});

const RED = '#ff6b5e';
const YELLOW = '#ffd60a';
const LIME = '#b4ee35';
const LINE2 = '#303030';

describe('the toolbar badge', () => {
  it('a failed read shows ! on red', () => {
    expect(badge(null, true)).toMatchObject({ text: '!', color: RED });
  });

  it('a failed read wins over everything', () => {
    const everything = state(['failed', 'running'], { guardsWaiting: true, paused: true });
    expect(badge(everything, true)).toMatchObject({ text: '!', color: RED });
  });

  it('needs you shows the count on yellow with black text', () => {
    expect(badge(state(['failed', 'blocked', 'running']), false)).toEqual({
      text: '2',
      color: YELLOW,
      textColor: '#000000',
    });
  });

  it('guards waiting alone shows !', () => {
    expect(badge(state(['queued'], { guardsWaiting: true }), false)).toMatchObject({
      text: '!',
      color: YELLOW,
    });
  });

  it('needs you wins over stopped and running', () => {
    expect(badge(state(['flagged', 'running'], { paused: true }), false).text).toBe('1');
  });

  it('stopped shows off on line grey', () => {
    expect(badge(state(['running', 'queued'], { paused: true }), false)).toMatchObject({
      text: 'off',
      color: LINE2,
    });
  });

  it('running shows the running count on lime with ink text', () => {
    expect(badge(state(['running', 'running', 'queued']), false)).toEqual({
      text: '2',
      color: LIME,
      textColor: '#0a0a0a',
    });
  });

  it('queued shows the queued count on line grey', () => {
    expect(badge(state(['queued', 'queued', 'queued', 'done']), false)).toMatchObject({
      text: '3',
      color: LINE2,
    });
  });

  it('nothing to do shows no badge', () => {
    expect(badge(state(['done']), false).text).toBe('');
    expect(badge(state([]), false).text).toBe('');
    expect(badge(null, false).text).toBe('');
  });
});

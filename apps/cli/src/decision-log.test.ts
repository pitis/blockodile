import { readFileSync, writeFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { useFakeCli } from '../test/setup.js';
import { logDecision } from './decision-log.js';
import { paths } from './home.js';

useFakeCli();

it('keeps the last 1,000 decisions once past 1,100', () => {
  const old = (i: number) => JSON.stringify({ at: 'x', rule: `r${i}` });
  writeFileSync(
    paths().decisions,
    Array.from({ length: 1100 }, (_, i) => old(i)).join('\n') + '\n',
  );
  logDecision({ agent: 'claude-code', kind: 'command', decision: 'block', rule: 'newest' });
  const lines = readFileSync(paths().decisions, 'utf8').trim().split('\n');
  expect(lines).toHaveLength(1000);
  expect(JSON.parse(lines[0]!).rule).toBe('r101');
  expect(JSON.parse(lines.at(-1)!).rule).toBe('newest');
});

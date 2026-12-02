import type { AgentInfo } from 'claude-code';
import { expect, test } from 'claude-code/testing';

const agent = (id: string, type: string, parentId?: string) =>
  ({
    id,
    type,
    description: id,
    status: 'running' as const,
    kind: 'local_agent' as const,
    ...(parentId ? { parentId } : {}),
  }) as unknown as AgentInfo; // the fields the guard reads; the rest it never does

test("the guard holds a run and its own agents, and leaves everyone else's calls alone", async ($, on) => {
  on('agent.list', () => ({
    value: [
      agent('run', 'autopilot:ticket'),
      agent('review', 'general-purpose', 'run'),
      agent('other', 'general-purpose'),
    ],
  }));
  const reached: string[] = [];
  on('tool.call', (_, e) => {
    reached.push(`${e.agentId ?? 'main'} ${String(e.tool)}`);
    return { result: 'ran' };
  });

  const refused = async (call: Parameters<typeof $.tool.call>[0]) =>
    'deny' in (await $.tool.call(call));

  expect(await refused({ tool: 'Bash', command: 'git push -f origin x', agentId: 'run' })).toBe(
    true,
  );
  expect(await refused({ tool: 'Bash', command: 'gh pr merge 3', agentId: 'review' })).toBe(true);
  expect(
    await refused({
      tool: 'Monitor',
      command: 'git status',
      description: 'x',
      timeout_ms: 1000,
      agentId: 'run',
    }),
  ).toBe(true);
  expect(
    await refused({ tool: 'Bash', command: 'git push -u origin feat/3-x', agentId: 'run' }),
  ).toBe(false);
  expect(await refused({ tool: 'Bash', command: 'git push -f origin x', agentId: 'other' })).toBe(
    false,
  );
  expect(await refused({ tool: 'Bash', command: 'git push -f origin x' })).toBe(false);
  // An agent Claude Code doesn't list: nothing says whose it is, so it's guarded.
  expect(await refused({ tool: 'Bash', command: 'git push -f origin x', agentId: 'ghost' })).toBe(
    true,
  );
  expect(await refused({ tool: 'Bash', command: 'git status', agentId: 'ghost' })).toBe(false);
  expect(reached).toEqual(['run Bash', 'other Bash', 'main Bash', 'ghost Bash']);
});

test('the guard refuses when it cannot tell whose call it is', async ($, on) => {
  on('agent.list', () => {
    throw new Error('no list');
  });
  on('tool.call', () => ({ result: 'ran' }));

  expect(await $.tool.call({ tool: 'Bash', command: 'ls', agentId: 'run' })).toEqual({
    deny: 'autopilot: its guard failed.',
  });
});

import type { On } from 'claude-code';
import type { Engine } from 'claude-code/testing';
import { expect, mock, test } from 'claude-code/testing';

const issue = (number: number) => ({ number, title: `issue ${number}`, url: `u${number}` });

// The engine beneath the mod, stood in: gh answers from `gh`, agents spawn as `spawned` says.
function standIn(
  on: On,
  gh: (argv: readonly string[]) => { exitCode: number; stdout: string; stderr: string },
  spawned: { agentId: string } | { deny: string } = { agentId: 'run-1' },
) {
  const said: string[] = [];
  const ran: string[][] = [];
  // The kit hands a spawn over as the Agent tool's input (`subagent_type`), a session as `subagentType`.
  const spawns: { type: unknown; prompt: unknown }[] = [];
  // A stand-in for a call on $ answers { value }, what the call resolves to.
  on('process.run', (_, e) => {
    ran.push([...e.argv]);
    return { value: { ...gh(e.argv), isStdoutTruncated: false, isStderrTruncated: false } };
  });
  on('agent.list', () => ({ value: [] }));
  on('agent.register', () => ({ value: { agent: 'autopilot:ticket' } }));
  // An event: it answers its own result. The engine keeps a hook's agentId from it (only core starts
  // an agent), so here a spawn starts none and the run's own record can't be checked.
  on('agent.spawn', (_, e) => {
    const input = e as unknown as Record<string, unknown>;
    spawns.push({ type: input.subagentType ?? input.subagent_type, prompt: input.prompt });
    return 'deny' in spawned ? spawned : { model: 'm', ...spawned };
  });
  on('ui.toast', (_, e) => (said.push(e.text), { value: undefined }));
  on('ui.status', () => ({ value: undefined }));
  on('ui.open', () => ({ value: { isPlaced: true } }));
  on(
    'ui.notify',
    (_, e) => (said.push(e.text), { value: { isSent: true, channel: 'terminal_bell' } }),
  );

  return { said, ran, spawns };
}

// /blockodile as typed: the kit fills in where it came from.
const OPEN = { command: 'blockodile', args: '' } as Parameters<Engine['command']['run']>[0];

const listed = (argv: readonly string[]) => argv[1] === 'issue' && argv[2] === 'list';
const ok = (stdout: unknown) => ({ exitCode: 0, stdout: JSON.stringify(stdout), stderr: '' });

// The kit runs any command.run hook, registered or not; Claude Code runs only a registered (or built-in) one.
test('the session registers /blockodile, the command that opens the pane', async ($, on) => {
  standIn(on, () => ok([]));
  const registered: string[] = [];
  on('command.register', (_, e) => (registered.push(e.name), { value: { command: e.name } }));
  mock.clock(on); // held: a stand-in answering at once would fire the tick back to back
  on('session.start', (_, e) => ({ cwd: e.cwd }));
  await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true });

  expect(registered).toEqual(['blockodile']);
  // The name registered is the one the mod answers: a rename can't leave the two apart.
  const answer = await $.command.run({ ...OPEN, command: String(registered[0]) });
  expect(answer.text).toContain('Autopilot is off');
});

test('a refused /blockodile is said in the transcript, and the session starts', async ($, on) => {
  standIn(on, () => ok([]));
  const logged: string[] = [];
  on('command.register', () => ({ deny: '"/blockodile" refused: it is the user\'s /blockodile' }));
  on('ui.log', (_, e) => (logged.push(e.text), { value: undefined }));
  mock.clock(on);
  on('session.start', (_, e) => ({ cwd: e.cwd }));

  expect(await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true })).toEqual({
    cwd: '/',
  });
  expect(logged).toHaveLength(1);
  expect(logged[0]).toMatch(
    /^Autopilot couldn't register \/blockodile, so nothing opens it: .*it is the user's/,
  );
});

test('a start that fails keeps its issue in the queue and says why', async ($, on) => {
  const { said } = standIn(on, (argv) =>
    listed(argv) ? ok([issue(5)]) : { exitCode: 1, stdout: '', stderr: 'boom' },
  );
  await $.command.run(OPEN);
  const pane = await $.ui.mount({
    plugin: 'autopilot',
    surface: 'terminal',
    component: 'Pane',
    requestId: 'autopilot',
    props: {
      title: 'Autopilot',
      isFocused: true,
      bodyColumns: 100,
      placement: 'dock',
      scroll: { offset: 0, bodyRows: 40 },
      view: {},
    },
  });
  await pane.press({ key: 'queue-5' });
  await pane.press({ key: 'power' });

  expect(said).toContain("Couldn't read #5: boom");
  expect(await pane.find({ key: 'unqueue-5' })).toBeDefined(); // still queued, for the next try
  expect(await pane.find({ text: /Couldn't read #5: boom/ })).toBeDefined();
  await pane.unmount();
});

test('while on, a closed issue leaves the queue with a word, and an open one asks for one run', async ($, on) => {
  const { said, ran, spawns } = standIn(on, (argv) =>
    listed(argv)
      ? ok([issue(5), issue(6)])
      : argv[3] === '6'
        ? ok({ ...issue(6), body: 'b', state: 'CLOSED' })
        : ok({ ...issue(5), body: 'b', state: 'OPEN' }),
  );
  await $.command.run(OPEN);
  const pane = await $.ui.mount({
    plugin: 'autopilot',
    surface: 'terminal',
    component: 'Pane',
    requestId: 'autopilot',
    props: {
      title: 'Autopilot',
      isFocused: true,
      bodyColumns: 100,
      placement: 'dock',
      scroll: { offset: 0, bodyRows: 40 },
      view: {},
    },
  });
  await pane.press({ key: 'queue-6' });
  await pane.press({ key: 'power' });

  expect(said).toContain('#6 is closed: it left the queue.');
  expect(await pane.find({ key: 'unqueue-6' })).toBeUndefined();

  expect(spawns).toHaveLength(0);

  await pane.press({ key: 'queue-5' });
  expect(ran.filter((argv) => argv[2] === 'view' && argv[3] === '5')).toHaveLength(1);
  expect(spawns).toHaveLength(1);
  expect(spawns[0]?.type).toBe('autopilot:ticket');
  expect(spawns[0]?.prompt).toContain('<<<TICKET\n# issue 5\n\nb\nTICKET>>>');
  await pane.unmount();
});

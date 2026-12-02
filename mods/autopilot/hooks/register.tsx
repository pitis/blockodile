import type { EngineInterface, Register } from 'claude-code';
import { atom, read, update } from 'claude-code';

import type { AutopilotIssue, AutopilotRun } from '../types';
import type { Issue, Result } from './rules';
import {
  AGENT_PROMPT,
  blockedReason,
  isRunAgent,
  moved,
  parseResult,
  startable,
  ticketPrompt,
} from './rules';

const AT_ONCE = 1; // while on, the queue's next issue starts only while fewer runs than this go (Start's included)
const EVERY = 2 * 60 * 1000;
const TYPE = 'autopilot:ticket';
const PANE = 'autopilot';
// Tools no run, and no agent of a run's, may call: Autopilot denies them too, and Monitor runs shell
// commands this guard wouldn't read.
const NEVER = ['Monitor', 'RemoteTrigger', 'Workflow', 'ScheduleWakeup', 'CronCreate'];
const ENDED = new Set(['completed', 'failed', 'killed']);
const power = atom({ plugin: 'autopilot', key: 'on' } as const, false);
const runs = atom({ plugin: 'autopilot', key: 'runs' } as const, [] as AutopilotRun[]);
const issues = atom({ plugin: 'autopilot', key: 'issues' } as const, [] as AutopilotIssue[]);
const queue = atom({ plugin: 'autopilot', key: 'queued' } as const, [] as AutopilotIssue[]);
const unfolded = atom({ plugin: 'autopilot', key: 'unfolded' } as const, null as string | null);
const problem = atom({ plugin: 'autopilot', key: 'problem' } as const, null as string | null);
// Until /blockodile opens it (or it's on), the mod asks GitHub nothing: it's installed in every session.
const isOpened = atom({ plugin: 'autopilot', key: 'opened' } as const, false);
// Agents a guarded agent started, recorded as they start: the guard doesn't rest on $.agent.list()'s parentId alone.
const children = atom({ plugin: 'autopilot', key: 'children' } as const, [] as string[]);
const starting = new Set<number>(); // from a start's first line to its run's record, so nothing starts one twice

// Whether the guard holds this agent's calls: a run, an agent under one (by parentId or as recorded when it
// started), or an agent Claude Code doesn't list at all, as nothing then says whose it is.
async function isGuarded($: EngineInterface, agentId: string) {
  const agents = await $.agent.list();
  if (!agents.some((agent) => agent.id === agentId)) return true;

  return (
    isRunAgent(agents, agentId, TYPE) ||
    (await read($, runs)).some((run) => run.agentId === agentId) ||
    (await read($, children)).includes(agentId)
  );
}

// gh never rejects here: a missing or hung gh comes back as a failed run, which every caller reports.
const gh = ($: EngineInterface, ...args: string[]) =>
  $.process
    .run(['gh', ...args], { timeoutMs: 60_000 })
    .catch((error: unknown) => ({ exitCode: -1, stdout: '', stderr: String(error) }));

const openPane = ($: EngineInterface) => $.ui.open({ id: PANE, title: 'Autopilot' });

// Shown in the pane until the next good refresh, and as a toast: the status line is overwritten too often.
async function report($: EngineInterface, text: string) {
  if ((await read($, problem)) === text) return; // the same failure every 2 minutes is said once
  await update($, problem, () => text);
  $.ui.toast(text);
}

// The runs still going: no result yet, and their agent still there and not ended.
async function liveRuns($: EngineInterface) {
  const going = new Set(
    (await $.agent.list()).filter((agent) => !ENDED.has(agent.status)).map((agent) => agent.id),
  );

  return (await read($, runs)).filter((run) => !run.result && going.has(run.agentId));
}

async function showStatus($: EngineInterface) {
  const live = await liveRuns($);
  const isOn = await read($, power);
  const waiting = (await read($, queue)).length;
  const parts = [
    ...live.map((run) => `#${run.number} running`),
    ...(waiting ? [`${waiting} queued`] : []),
  ];
  $.ui.status(
    isOn || parts.length
      ? `${isOn ? 'on' : 'off'}${parts.length ? ` · ${parts.join(' · ')}` : ''}`
      : undefined,
  );

  return live;
}

// Your open issues, as GitHub has them now. Only yours: a run takes the text as its task, unscreened.
async function refresh($: EngineInterface) {
  const listed = await gh(
    $,
    'issue',
    'list',
    '--author',
    '@me',
    '--state',
    'open',
    '--json',
    'number,title,url',
    '--limit',
    '30',
  );
  if (listed.exitCode !== 0)
    return report($, `gh issue list failed: ${listed.stderr.trim().slice(0, 160)}`);
  await update($, issues, () => JSON.parse(listed.stdout) as AutopilotIssue[]);
  await update($, problem, () => null);
}

async function start($: EngineInterface, number: number) {
  if (starting.has(number)) return;
  starting.add(number); // before any await, so a second press or tick sees it
  try {
    if ((await liveRuns($)).some((run) => run.number === number)) return;
    const viewed = await gh(
      $,
      'issue',
      'view',
      String(number),
      '--json',
      'number,title,url,body,state',
    );
    if (viewed.exitCode !== 0)
      return await report($, `Couldn't read #${number}: ${viewed.stderr.trim().slice(0, 160)}`);
    const issue = JSON.parse(viewed.stdout) as Issue & { state: string };
    if (issue.state !== 'OPEN') {
      await update($, queue, (list) => list.filter((one) => one.number !== number));
      return await report($, `#${number} is closed: it left the queue.`);
    }

    const spawned = await $.agent.spawn({
      subagentType: TYPE,
      description: `#${issue.number} ${issue.title}`.slice(0, 60),
      prompt: ticketPrompt(issue),
    });
    if ('deny' in spawned || !spawned.agentId)
      return await report(
        $,
        `Couldn't start #${number}: ${'deny' in spawned ? spawned.deny : 'no agent id'}`,
      );
    const { agentId } = spawned;
    // One row per issue: a new run takes the place of the ones before it. It leaves the queue only now
    // that it runs, so a failed start keeps its place for the next try.
    await update($, runs, (list) => [
      ...list.filter((run) => run.number !== number),
      { agentId, number, title: issue.title, url: issue.url },
    ]);
    await update($, queue, (list) => list.filter((one) => one.number !== number));
  } catch (error) {
    await report($, `Couldn't start #${number}: ${String(error)}`);
  } finally {
    starting.delete(number);
    await showStatus($);
  }
}

// Every EVERY, on /blockodile, Turn on/off, Queue and each run's end, once you've opened it: refresh your
// issues, then, while on, start the queue's next one if fewer than AT_ONCE runs go.
async function tick($: EngineInterface) {
  try {
    const isOn = await read($, power);
    if (!isOn && !(await read($, isOpened))) return;
    await refresh($);
    const [next] = await read($, queue);
    const live = await showStatus($);
    // No await between this check and start's first line, so two ticks can't both pass it.
    if (isOn && next && live.length + starting.size < AT_ONCE) await start($, next.number);
  } catch (error) {
    await report($, `Autopilot's check failed: ${String(error)}`);
  }
}

function comment(result: Result) {
  if (result.kind === 'BLOCKED')
    return `The agent stopped before building this:\n\n${result.questions ?? result.detail}\n\nAnswer in the issue's text, then run it again.`;

  return `The agent stopped: ${result.detail}`;
}

export const register: Register = (on) => {
  on('session.start', async ($, e, next) => {
    // A refusal (a name or spec Claude Code or a mod above turns down) is said in the transcript: thrown, it
    // would skip the rest of this hook, and outside --plugin-dir only the debug log would say why.
    const refused = (what: string) => (error: unknown) =>
      $.ui.log(`Autopilot couldn't register ${what}: ${String(error)}`);
    await $.agent
      .register({
        name: 'ticket',
        description:
          'Works one GitHub issue into a pull request, unattended. Started from /blockodile, not by hand.',
        prompt: AGENT_PROMPT,
        isolation: 'worktree',
        background: true,
        disallowedTools: NEVER,
      })
      .catch(refused('its ticket agent, so no run can start'));
    $.clock.every(EVERY, () => void tick($));
    void tick($); // not awaited: the session's first prompt doesn't wait on gh
    // Not /autopilot: Claude Code reserves it, and runs command.run only for a command it knows.
    await $.command
      .register({
        name: 'blockodile',
        description: 'Autopilot: queue your GitHub issues and have them worked into pull requests.',
        argumentHint: '[on|off]',
      })
      .catch(refused('/blockodile, so nothing opens it'));

    return next(e);
  });

  on('command.run', { command: 'blockodile' }, async ($, e) => {
    const arg = e.args.trim();
    if (arg === 'on' || arg === 'off') await update($, power, () => arg === 'on');
    await update($, isOpened, () => true);
    await openPane($);
    await tick($);

    return {
      text: `Autopilot is ${(await read($, power)) ? 'on' : 'off'}, with ${(await read($, queue)).length} queued. Queue issues or start one in its pane.`,
    };
  });

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Button, Text } = $.ui.resolve(e);
    const isOn = await read($, power);
    const list = await read($, runs);
    const queued = await read($, queue);
    const shown = await read($, unfolded);
    const trouble = await read($, problem);
    const agents = await $.agent.list();
    const going = new Set(
      agents.filter((agent) => !ENDED.has(agent.status)).map((agent) => agent.id),
    );
    const exists = new Set(agents.map((agent) => agent.id));
    const open = startable(await read($, issues), list, going);
    const isQueued = new Set(queued.map((one) => one.number));
    const watching = e.props.view.agentId;

    return (
      <Box flexDirection="column" gap={1}>
        <Box flexDirection="row" gap={1}>
          <Button
            key="power"
            variant={isOn ? 'secondary' : 'primary'}
            onPress={async () => {
              await update($, power, (value) => !value);
              await tick($);
            }}
          >
            {isOn ? 'Turn off' : 'Turn on'}
          </Button>
          <Text>
            {isOn
              ? `On: works the queue, top first, ${AT_ONCE} at a time.`
              : 'Off: the queue waits. Start still runs one now.'}
          </Text>
        </Box>
        {trouble && <Text>⚠ {trouble}</Text>}

        <Box flexDirection="column">
          <Text>Queue</Text>
          {queued.length === 0 && <Text dimColor>Empty. Queue issues from your list below.</Text>}
          {queued.map((issue, i) => (
            <Box key={`queued-${issue.number}`} flexDirection="row" gap={1}>
              {i > 0 && (
                <Button
                  key={`up-${issue.number}`}
                  onPress={() => update($, queue, (all) => moved(all, issue.number, -1))}
                >
                  ↑
                </Button>
              )}
              {i < queued.length - 1 && (
                <Button
                  key={`down-${issue.number}`}
                  onPress={() => update($, queue, (all) => moved(all, issue.number, 1))}
                >
                  ↓
                </Button>
              )}
              <Button
                key={`unqueue-${issue.number}`}
                onPress={() =>
                  update($, queue, (all) => all.filter((one) => one.number !== issue.number))
                }
              >
                Remove
              </Button>
              <Text>
                {i + 1}. #{issue.number} {issue.title}
              </Text>
            </Box>
          ))}
        </Box>

        {list.length > 0 && (
          <Box flexDirection="column">
            <Text>Runs</Text>
            {[...list].reverse().map((run) => {
              const isGoing = !run.result && going.has(run.agentId);
              const state = run.result
                ? `${run.result.kind} ${run.result.detail}`
                : isGoing
                  ? 'running'
                  : 'ended';

              return (
                <Box key={`run-${run.agentId}`} flexDirection="column">
                  <Box flexDirection="row" gap={1}>
                    {!isGoing && (
                      <Button key={`again-${run.agentId}`} onPress={() => start($, run.number)}>
                        Run again
                      </Button>
                    )}
                    <Button
                      key={run.agentId}
                      plain
                      onPress={async () => {
                        // Its transcript, while Claude Code still has its agent; else how it ended, unfolded here.
                        const { deny } = exists.has(run.agentId)
                          ? await $.ui.view({ agentId: run.agentId })
                          : { deny: 'gone' };
                        if (deny)
                          await update($, unfolded, (now) =>
                            now === run.agentId ? null : run.agentId,
                          );
                      }}
                    >
                      #{run.number} {run.title} <Text dimColor>{state}</Text>
                    </Button>
                  </Box>
                  {shown === run.agentId && (
                    <Text dimColor maxLines={15}>
                      {run.answer?.trim() || 'It ended without a final message.'}
                    </Text>
                  )}
                </Box>
              );
            })}
            <Text dimColor>
              Press a run to watch it (type there to steer it), or, once its agent is gone, to see
              how it ended.
            </Text>
          </Box>
        )}

        <Box flexDirection="column">
          <Text>Your open issues</Text>
          {open.length === 0 && <Text dimColor>None, or not loaded yet.</Text>}
          {open.map((issue) => (
            <Box key={`issue-${issue.number}`} flexDirection="row" gap={1}>
              {isQueued.has(issue.number) ? (
                <Text dimColor>queued</Text>
              ) : (
                // flexShrink 0: a long title wraps instead of cutting Start short
                <Box flexDirection="row" gap={1} flexShrink={0}>
                  <Button
                    key={`queue-${issue.number}`}
                    onPress={async () => {
                      await update($, queue, (all) =>
                        all.some((one) => one.number === issue.number) ? all : [...all, issue],
                      );
                      await tick($);
                    }}
                  >
                    Queue
                  </Button>
                  <Button key={`start-${issue.number}`} onPress={() => start($, issue.number)}>
                    Start
                  </Button>
                </Box>
              )}
              <Text>
                #{issue.number} {issue.title}
              </Text>
            </Box>
          ))}
        </Box>

        {watching && (
          <Button key="back" onPress={() => void $.ui.view({})}>
            Back to the chat
          </Button>
        )}
      </Box>
    );
  });

  // The guard, for a run and any agent a run starts (a review tool's): the tools in NEVER, any command text
  // blockedReason refuses (Bash's, or another tool's `command`), and anything naming this mod's folder by
  // its absolute or ~ path. Best effort on text, like Autopilot's; the policy hook is the boundary.
  on('tool.call', async ($, e, next) => {
    if (!e.agentId || !(await isGuarded($, e.agentId))) return next(e);
    if (NEVER.includes(String(e.tool)))
      return { deny: `autopilot: a run can't use ${String(e.tool)}.` };
    const text = JSON.stringify(e);
    const root = $.plugin.root;
    if (text.includes(root) || text.includes(root.replace(/^\/(Users|home)\/[^/]+/, '~')))
      return { deny: `autopilot: a run can't touch ${root}.` };
    const command = 'command' in e && typeof e.command === 'string' ? e.command : undefined;
    const why = command === undefined ? undefined : blockedReason(command);

    return why ? { deny: `autopilot: ${why}.` } : next(e);
  }).catch(($, e, next) => (next.called ? next(e) : { deny: 'autopilot: its guard failed.' }));

  // An agent a guarded agent starts (a review tool's) is recorded once it starts: before its first call can
  // come, as that needs a model answer first.
  on('agent.spawn', async ($, e, next) => {
    const started = await next(e);
    const childId = 'deny' in started ? undefined : started.agentId;
    if (childId && e.parentAgentId && (await isGuarded($, e.parentAgentId)))
      await update($, children, (list) => [...list, childId]);

    return started;
  });

  // Each turn a run ends (a steered one ends again) records its result; a new result is commented on the
  // issue unless it's DONE (the PR says it) or you stopped the run. Then the queue moves on.
  on('turn.complete', async ($, e, next) => {
    const done = await next(e);
    const run = e.agentId
      ? (await read($, runs)).find((one) => one.agentId === e.agentId)
      : undefined;
    if (!run) return done;

    const isStopped = e.isAborted || e.reason === 'aborted';
    const result: Result = isStopped
      ? { kind: 'FAILED', detail: 'stopped' }
      : e.reason === 'refusal'
        ? {
            kind: 'FAILED',
            detail: `the model refused: ${e.refusal.explanation ?? e.refusal.category ?? 'no reason given'}`,
          }
        : e.reason === 'error'
          ? { kind: 'FAILED', detail: 'the run ended on an API error' }
          : parseResult(e.answer);
    const isNew = run.result?.kind !== result.kind || run.result.detail !== result.detail;
    const answer = e.answer.slice(-2000);
    await update($, runs, (list) =>
      list.map((one) => (one.agentId === run.agentId ? { ...one, result, answer } : one)),
    );

    if (!isStopped && isNew) {
      if (result.kind !== 'DONE') {
        const posted = await gh(
          $,
          'issue',
          'comment',
          String(run.number),
          '--body',
          comment(result),
        );
        if (posted.exitCode !== 0)
          await report(
            $,
            `Couldn't post #${run.number}'s ${result.kind} on it: ${posted.stderr.trim().slice(0, 160)}`,
          );
      }
      const told = await $.ui
        .notify(`#${run.number} ${result.kind}: ${result.detail}`, { title: 'Autopilot' })
        .catch(() => ({ isSent: false }));
      if (!told.isSent) $.ui.toast(`#${run.number} ${result.kind}: ${result.detail}`);
    }
    void tick($);

    return done;
  });
};

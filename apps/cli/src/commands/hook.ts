import { cleanRunTag, DEFAULT_POLICY, type Policy } from '@blockodile/core';
import { fileURLToPath } from 'node:url';
import { parentPort, Worker, workerData } from 'node:worker_threads';
import { adapters, type AgentName } from '../agents/index.js';
import { isObject } from '../agents/input.js';
import type { Adapter, Env, Outcome } from '../agents/types.js';
import { logDecision } from '../decision-log.js';
import { decide, RANK } from '../evaluate.js';
import { passwdHome } from '../home.js';
import { readLocalRules, withLocal, type LocalRules } from '../local-rules.js';

const MAX_INPUT = 1024 * 1024;

export type DecisionJob = {
  agent: AgentName;
  event: string;
  payload: unknown;
  env: Env;
  policy: Policy;
  /** This Mac's own rules (`rules.json`), none when it has none. */
  local: LocalRules | null;
  home: string;
  /** The agent shell's HOME, which `~` in its commands means (env can move it). */
  shellHome: string | null;
  run: string | null;
};
export type DecisionResult = { outcome: Outcome } | { error: string };

export type HookIo = {
  stdin: AsyncIterable<Buffer | string> | Iterable<Buffer | string>;
  env: Env;
  stdout: (s: string) => void;
  stderr: (s: string) => void;
  exit: (code: number) => void;
  /** Where `decideJob` runs: a worker in real use, in-process in tests. */
  decideOff: (job: DecisionJob) => Promise<DecisionResult>;
  timeoutMs: number;
};

/** The part of a hook that can run long: the adapter's reading of the payload, and the decision. */
export function decideJob(job: DecisionJob): DecisionResult {
  try {
    const adapter = adapters[job.agent]!;
    const n = adapter.normalise(job.event, job.payload, job.env);
    const ctx = {
      home: job.home,
      shellHome: job.shellHome,
      run: job.run,
      canAsk: adapter.canAsk(job.event),
    };
    const base = decide(job.policy, n, ctx);
    // Nothing is stricter than a block: no second pass (it would redo the disk work in the same 3 s).
    if (!job.local || base.decision === 'block') return { outcome: base };
    // Decided again with this Mac's rules added, and the stricter kept: they can only add to the
    // default's, and a second pass names the rule that decided (`local:`, "local rule").
    const mine = decide(withLocal(job.policy, job.local), n, { ...ctx, whose: 'local' });
    if (RANK[mine.decision] <= RANK[base.decision]) return { outcome: base };
    return { outcome: { ...mine, rule: `local:${mine.rule}` } };
  } catch (e) {
    return { error: internalError(e) };
  }
}

/**
 * Runs `decideJob` in a worker started from this same file (the bundle), so the main thread stays
 * free and its watchdog fires even when the decision never returns (a backtracking glob). `file`
 * is for tests.
 */
export function inWorker(
  job: DecisionJob,
  file = fileURLToPath(import.meta.url),
): Promise<DecisionResult> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(file, {
      workerData: job,
      // Out of memory then ends the worker with an error, not the process with a crash code.
      resourceLimits: { maxOldGenerationSizeMb: 256 },
    });
    worker.once('message', resolve);
    worker.once('error', reject);
    worker.once('exit', (code) => reject(new Error(`the decision worker exited with ${code}`)));
  });
}

/** The worker's side of `inWorker`: bin.ts runs it when it is not the main thread. */
export function decisionWorker(): void {
  parentPort!.postMessage(decideJob(workerData as DecisionJob));
}

const processIo = (): HookIo => ({
  stdin: process.stdin,
  env: process.env,
  stdout: (s) => void process.stdout.write(s),
  stderr: (s) => void process.stderr.write(s),
  exit: (code) => process.exit(code),
  decideOff: inWorker,
  // Agents treat a hook that times out as an allow: a slow hook blocks instead.
  timeoutMs: 3000,
});

const internalError = (e: unknown) =>
  `internal error: ${e instanceof Error ? e.message : String(e)}`;

async function readInput(stdin: HookIo['stdin']): Promise<string> {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of stdin) {
    const b = Buffer.from(chunk);
    size += b.length;
    if (size > MAX_INPUT) throw new Error('the agent sent more than 1 MB');
    chunks.push(b);
  }
  return Buffer.concat(chunks).toString('utf8');
}

/**
 * `blockodile hook <agent> <event>`: the agent's pre-action hook. It decides with the default
 * policy and this Mac's rules, and fails closed: anything unexpected exits 2 (exit 1 is an allow
 * to every agent), and a slow run is cut off by a watchdog.
 */
export async function hookCommand(argv: string[], io: HookIo = processIo()): Promise<number> {
  const [agent, event] = argv;
  let adapter: Adapter | undefined;

  /** Never throws: a throw here would reject, and a rejected hook exits 1, which is an allow. */
  const fail = (reason: string): number => {
    try {
      io.stderr(`blockodile: ${reason}. Run "blockodile status".\n`);
      // An unknown agent has no source to log under: the stderr line is all there is.
      if (adapter)
        logDecision({
          agent: adapter.source,
          kind: 'error',
          decision: 'block',
          rule: 'hook:error',
        });
    } catch {
      // the exit code still blocks
    }
    return 2;
  };
  const fatal = (e: unknown) => io.exit(fail(internalError(e)));
  const watchdog = setTimeout(() => io.exit(fail('timed out')), io.timeoutMs);
  watchdog.unref();
  process.on('uncaughtException', fatal);
  process.on('unhandledRejection', fatal);

  try {
    if (agent !== undefined && Object.hasOwn(adapters, agent))
      adapter = adapters[agent as keyof typeof adapters];
    if (!adapter) return fail(agent ? `unknown agent "${agent}"` : 'no agent given');
    if (!event) return fail('no event given');
    const text = await readInput(io.stdin);
    if (!text.trim()) return fail('the agent sent no input');
    let payload: unknown;
    try {
      payload = JSON.parse(text);
    } catch {
      return fail('the agent sent invalid JSON');
    }
    let local: LocalRules | null;
    try {
      local = readLocalRules();
    } catch (e) {
      return fail(`this Mac's rules can't be read (${e instanceof Error ? e.message : String(e)})`);
    }

    const result = await io.decideOff({
      agent: agent as AgentName,
      event,
      payload,
      env: { ...io.env },
      policy: DEFAULT_POLICY,
      local,
      home: passwdHome(),
      // The installed wrapper runs the hook without HOME and passes the shell's as this.
      shellHome: io.env.BLOCKODILE_SHELL_HOME || io.env.HOME || null,
      run: cleanRunTag(io.env.BLOCKODILE_RUN ?? ''),
    });
    if ('error' in result) return fail(result.error);
    const o = result.outcome;
    const answer = adapter.respond(event, o);
    const { decision, kind, rule } = o;
    if (decision !== 'allow') {
      const call = callId(payload);
      logDecision({
        agent: adapter.source,
        kind,
        decision,
        rule: rule ?? '',
        ...(call && { call }),
      });
    }
    io.stdout(answer.stdout);
    return answer.exitCode;
  } catch (e) {
    return fail(internalError(e));
  } finally {
    clearTimeout(watchdog);
    process.off('uncaughtException', fatal);
    process.off('unhandledRejection', fatal);
  }
}

/** The agent's id for the tool call (`tool_use_id`, which Claude Code and Codex send): an id only,
 * never what ran, so anything that isn't one isn't logged. */
function callId(payload: unknown): string | undefined {
  const id = isObject(payload) ? payload.tool_use_id : undefined;
  return typeof id === 'string' && /^[A-Za-z0-9_-]{1,100}$/.test(id) ? id : undefined;
}

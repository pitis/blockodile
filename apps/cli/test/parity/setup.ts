import { afterEach, expect, vi } from 'vitest';
import type { Adapter, Env } from '../../src/agents/types.js';
import type { HookIo } from '../../src/commands/hook.js';
import { compareHook, copyHome, forget, readLog, runHook, same, settle, type Run } from './rust.js';

// The CLI's and core's own tests run as they are, with these functions wrapped: each call also goes to
// the Rust version, and a test whose answers differ fails.

// Faults these plant in the TypeScript side: Rust can't have them.
const planted = () =>
  /thrown error inside the adapter|bug inside a check|decision worker that fails/.test(
    expect.getState().currentTestName ?? '',
  );

afterEach(() => {
  if (planted()) forget();
  expect(settle().join('\n\n')).toBe('');
});

vi.mock('../../src/shell.js', async (original) => {
  const real = await original<typeof import('../../src/shell.js')>();
  return { ...real, parseCommand: same('parseCommand', real.parseCommand) };
});

vi.mock('../../src/evaluate.js', async (original) => {
  const real = await original<typeof import('../../src/evaluate.js')>();
  return {
    ...real,
    decide: same('decide', real.decide, { now: true }),
    expandBraces: same('expandBraces', real.expandBraces),
    expandCurlGlob: same('expandCurlGlob', real.expandCurlGlob),
  };
});

const compared = vi.hoisted(() => async (name: string, adapter: Adapter): Promise<Adapter> => {
  const rust = await import('./rust.js');
  return {
    ...adapter,
    normalise: rust.same('normalise', adapter.normalise, {
      args: (event: string, payload: unknown, env: Env) => [
        name,
        event,
        payload,
        env.CLAUDE_CODE_SESSION_ATTENDED ?? null,
      ],
    }),
    canAsk: rust.same('canAsk', adapter.canAsk, { args: (event) => [name, event] }),
    respond: rust.same('respond', adapter.respond, { args: (event, o) => [name, event, o] }),
  };
});

vi.mock('../../src/agents/claude-code.js', async (original) => {
  const real = await original<typeof import('../../src/agents/claude-code.js')>();
  return { ...real, claudeCode: await compared('claude-code', real.claudeCode) };
});
vi.mock('../../src/agents/codex.js', async (original) => {
  const real = await original<typeof import('../../src/agents/codex.js')>();
  return { ...real, codex: await compared('codex', real.codex) };
});
vi.mock('../../src/agents/gemini-cli.js', async (original) => {
  const real = await original<typeof import('../../src/agents/gemini-cli.js')>();
  return { ...real, geminiCli: await compared('gemini-cli', real.geminiCli) };
});
vi.mock('../../src/agents/cursor.js', async (original) => {
  const real = await original<typeof import('../../src/agents/cursor.js')>();
  return { ...real, cursor: await compared('cursor', real.cursor) };
});

vi.mock('../../src/local-rules.js', async (original) => {
  const real = await original<typeof import('../../src/local-rules.js')>();
  return {
    ...real,
    readLocalRules: same('readLocalRules', real.readLocalRules, {
      now: true,
      result: (r) => r !== null,
    }),
    withLocal: same('withLocal', real.withLocal, {
      result: ({ agents }) => ({
        models: agents.models,
        mcpAllow: agents.mcp.allow,
        mcpBlock: agents.mcp.block,
        block: agents.commands.block,
        ask: agents.commands.ask,
        protectedFiles: agents.protectedFiles,
      }),
    }),
  };
});

vi.mock('../../src/commands/hook.js', async (original) => {
  const real = await original<typeof import('../../src/commands/hook.js')>();
  const { paths } = await import('../../src/home.js');
  return {
    ...real,
    decideJob: same('decideJob', real.decideJob, {
      now: true,
      result: (r) => ('error' in r ? new Error(r.error) : r.outcome),
    }),
    hookCommand: async (argv: string[], io: HookIo) => {
      if (!Array.isArray(io.stdin) || planted()) return real.hookCommand(argv, io);
      const home = paths().dir;
      const copy = copyHome(home);
      const input = Buffer.concat(io.stdin.map((c) => Buffer.from(c)));
      const ts: Run = { status: 0, stdout: '', stderr: '', log: [] };
      const status = await real.hookCommand(argv, {
        ...io,
        stdout: (s) => {
          ts.stdout += s;
          io.stdout(s);
        },
        stderr: (s) => {
          ts.stderr += s;
          io.stderr(s);
        },
      });
      ts.status = status;
      ts.log = readLog(home);
      // No real environment holds a NUL.
      const env = Object.fromEntries(
        Object.entries(io.env).map(([k, v]) => [k, v?.replaceAll('\0', '')]),
      );
      compareHook(`${argv.join(' ')} ${input}`, ts, runHook(argv, input, env, copy, home));
      return status;
    },
  };
});

vi.mock('../../../../packages/core/src/secrets.js', async (original) => {
  const real = await original<typeof import('../../../../packages/core/src/secrets.js')>();
  return {
    ...real,
    findSecrets: same('findSecrets', real.findSecrets),
    redact: same('redactWithin', real.redact, { args: (text, max = 300) => [text, max, 10] }),
    redactWithin: same('redactWithin', real.redactWithin),
  };
});
vi.mock('../../../../packages/core/src/files.js', async (original) => {
  const real = await original<typeof import('../../../../packages/core/src/files.js')>();
  return { ...real, fileMatches: same('fileMatches', real.fileMatches) };
});
vi.mock('../../../../packages/core/src/policy.js', async (original) => {
  const real = await original<typeof import('../../../../packages/core/src/policy.js')>();
  return {
    ...real,
    evaluateCommandSegments: same('evaluateCommandSegments', real.evaluateCommandSegments),
    isRuleAsk: same('isRuleAsk', real.isRuleAsk),
    evaluateMcp: same('evaluateMcp', real.evaluateMcp),
    evaluateModel: same('evaluateModel', real.evaluateModel),
    evaluateSecrets: same('evaluateSecrets', real.evaluateSecrets, {
      result: ({ decision, rule }) => ({ decision, rule }),
    }),
    evaluateFile: same('evaluateFile', real.evaluateFile),
  };
});

// shortcut: built from Cursor docs (2026-10-30), not a recorded payload; record one and re-check before dogfooding Cursor.
import type { Policy } from '@blockodile/core';
import { join } from 'node:path';
import { detectAgent } from './detect.js';
import { anyTool, ignoreDisabled, isObject, noPath, optional, pathAction, text } from './input.js';
import { shQuote } from './quote.js';
import type { Action, Adapter, Normalised } from './types.js';

/** A JSON string (Cursor's `tool_input`) or an object, as an object. */
function toolInput(raw: unknown): Record<string, unknown> {
  const v = typeof raw === 'string' ? (JSON.parse(raw) as unknown) : raw;
  if (!isObject(v)) throw new Error('the payload has no tool_input object');
  return v;
}

/** `preToolUse`: the docs give only Shell's `tool_input`, so a file tool whose paths can't be found is blocked. */
function preToolActions(tool: string, input: Record<string, unknown>): Action[] {
  const found = anyTool(input);
  if (tool === 'Grep') {
    const globs = [input.glob, input.include]
      .flat()
      .filter((g): g is string => typeof g === 'string');
    return [
      { kind: 'search', path: optional(input, 'path'), globs },
      ...found,
      ...ignoreDisabled(input),
    ];
  }
  // No file or uri action: the shape is unknown, so the call is blocked next to whatever else was found.
  if (
    /^(Write|Delete|Read)$/.test(tool) &&
    !found.some((a) => a.kind === 'file' || a.kind === 'uri')
  )
    return [...found, noPath(tool)];
  return found;
}

const EVENTS = [
  'beforeShellExecution',
  'beforeMCPExecution',
  'beforeReadFile',
  'beforeSubmitPrompt',
  'preToolUse',
];

// preToolUse covers the tools with no hook of their own; Shell and MCP have theirs.
const PRE_TOOL_MATCHER = 'Write|Delete|Grep|Read';

function hooksJson(_policy: Policy, bin: string) {
  return {
    version: 1,
    hooks: Object.fromEntries(
      EVENTS.map((e) => [
        e,
        [
          {
            command: `${shQuote(bin)} hook cursor ${e}`,
            timeout: 10,
            failClosed: true,
            ...(e === 'preToolUse' && { matcher: PRE_TOOL_MATCHER }),
          },
        ],
      ]),
    ),
  };
}

export const cursor: Adapter = {
  source: 'cursor',
  detect: () => detectAgent('cursor-agent', '.cursor'),
  managedFiles: (policy, bin, root) => [
    {
      path: join(
        root,
        process.platform === 'darwin' ? 'Library/Application Support/Cursor' : 'etc/cursor',
        'hooks.json',
      ),
      content: JSON.stringify(hooksJson(policy, bin), null, 2) + '\n',
    },
  ],
  // preToolUse accepts ask but does not enforce it; reads and prompts have none.
  canAsk: (event) => event === 'beforeShellExecution' || event === 'beforeMCPExecution',

  normalise(event, payload) {
    if (!isObject(payload)) throw new Error('the payload is not a JSON object');
    const roots = payload.workspace_roots;
    const cwd =
      optional(payload, 'cwd') ??
      (Array.isArray(roots) && typeof roots[0] === 'string' ? roots[0] : process.cwd());
    const base = { model: optional(payload, 'model'), cwd, headless: false };
    const done = (n: Pick<Normalised, 'actions' | 'input'>): Normalised => ({ ...n, ...base });
    switch (event) {
      case 'beforeShellExecution': {
        const command = text(payload, 'command');
        return done({ actions: [{ kind: 'command', command }], input: command });
      }
      case 'beforeReadFile':
        // The file's content is not scanned: the read is judged by its path.
        return done({ actions: [pathAction('Read', payload, 'file_path')], input: '' });
      case 'beforeSubmitPrompt': {
        const prompt = text(payload, 'prompt');
        // Attached files are read too.
        const attached = Array.isArray(payload.attachments) ? payload.attachments : [];
        const files = attached.flatMap((a): Action[] =>
          isObject(a) && typeof a.file_path === 'string'
            ? [{ kind: 'file', path: a.file_path }]
            : [],
        );
        return done({ actions: files, input: prompt });
      }
      case 'preToolUse': {
        const input = toolInput(payload.tool_input);
        return done({
          actions: preToolActions(text(payload, 'tool_name'), input),
          input: JSON.stringify(input),
        });
      }
      case 'beforeMCPExecution': {
        // tool_input is a JSON string per the docs; an object is accepted too.
        const input = toolInput(payload.tool_input);
        return done({
          actions: [{ kind: 'mcp', server: text(payload, 'mcp_server_name') }, ...anyTool(input)],
          input: JSON.stringify(input),
        });
      }
      default:
        throw new Error(`unknown event "${event}"`);
    }
  },

  respond(event, o) {
    // With failClosed, "no output" blocks the action (docs): allow is answered explicitly.
    const allow = o.decision === 'allow' || o.decision === 'warn'; // a warn is an allow plus its decision-log line
    const out = (v: object) => ({ stdout: JSON.stringify(v), exitCode: 0 });
    switch (event) {
      case 'beforeSubmitPrompt':
        return out(allow ? { continue: true } : { continue: false, user_message: o.message });
      case 'preToolUse': // ask is accepted but not enforced there: it denies
      case 'beforeReadFile': // allow/deny only: ask denies
        return out(
          allow ? { permission: 'allow' } : { permission: 'deny', user_message: o.message },
        );
      case 'beforeShellExecution':
      case 'beforeMCPExecution':
        return out(
          allow
            ? { permission: 'allow' }
            : {
                permission: o.decision === 'ask' ? 'ask' : 'deny',
                user_message: o.message,
                agent_message: o.message,
              },
        );
      default:
        throw new Error(`unknown event "${event}"`);
    }
  },
};

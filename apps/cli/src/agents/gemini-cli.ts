// shortcut: built from Gemini CLI docs (2026-10-30), not a recorded payload; record one and re-check before dogfooding Gemini CLI.
import type { Policy } from '@blockodile/core';
import { join, resolve } from 'node:path';
import { detectAgent } from './detect.js';
import {
  anyTool,
  ignoreDisabled,
  isObject,
  mcpServers,
  noPath,
  optional,
  pathAction,
  text,
} from './input.js';
import { shQuote, tomlStr } from './quote.js';
import type { Action, Adapter } from './types.js';
import { eventHooks } from './user-hooks.js';

const FILE_TOOLS = new Set(['read_file', 'write_file', 'replace']);

const SEARCH_TOOLS = new Set(['read_many_files', 'grep_search', 'glob', 'list_directory']);

/** Every folder the tool may start from (which key it reads is not recorded): cwd, `path`, `dir_path`. */
const rootsOf = (input: Record<string, unknown>, ...more: (string | undefined)[]) => [
  ...new Set([undefined, ...more, optional(input, 'path'), optional(input, 'dir_path')]),
];

function toolActions(tool: string, input: Record<string, unknown>, mcpServer?: string): Action[] {
  // First: an MCP tool may share a built-in's name, and its server has a root of its own.
  if (tool.startsWith('mcp_') || mcpServer) {
    // `mcp_<server>_<tool>`: both names may hold "_", so every split is a candidate.
    const servers: Action[] = mcpServer
      ? [{ kind: 'mcp', server: mcpServer }]
      : mcpServers(tool.startsWith('mcp_') ? tool.slice('mcp_'.length) : tool, '_');
    return [...servers, ...anyTool(input)];
  }
  if (tool === 'run_shell_command') return [{ kind: 'command', command: text(input, 'command') }];
  if (FILE_TOOLS.has(tool)) return [pathAction(tool, input, 'file_path')];
  if (tool === 'glob') {
    const pattern = optional(input, 'pattern');
    if (!pattern) return [noPath(tool)];
    return rootsOf(input).map((root) => ({ kind: 'file', path: join(root ?? '', pattern) }));
  }
  if (tool === 'grep_search') {
    const include = optional(input, 'include') ?? optional(input, 'include_pattern');
    const globs = include ? [include] : [];
    return rootsOf(input).map((path) => ({
      kind: 'search',
      path,
      globs,
      dot: true,
      rooted: true,
      deep: true,
    }));
  }
  const found = anyTool(input);
  // A file tool with no path or glob it can check is blocked.
  if (
    (tool === 'read_many_files' || tool === 'list_directory') &&
    !found.some((a) => a.kind === 'file' || a.kind === 'search')
  )
    return [...found, noPath(tool)];
  // read_many_files (`include` globs, `paths`): anyTool reads both, and Gemini searches its own root.
  if (tool === 'read_many_files')
    return found.flatMap((a): Action[] =>
      a.kind === 'search'
        ? rootsOf(input, a.path).map((path) => ({ ...a, path, rooted: true }))
        : [a],
    );
  return found;
}

/** `policies/blockodile.toml`: the policy engine's deny rules (the admin tier outranks users'). */
// shortcut: no native file rules (the policy engine only matches a regex over the JSON args), so the hook is the file check; upgrade when Gemini documents a path rule.
const policyToml = (policy: Policy) =>
  policy.agents.commands.block
    .filter((r) => r.trim())
    .map(
      (r) =>
        `[[rule]]\ntoolName = "run_shell_command"\ncommandPrefix = ${tomlStr(r)}\ndecision = "deny"\npriority = 900\ndeny_message = ${tomlStr(`blockodile: blocked by rule "${r}"`)}\n`,
    )
    .join('\n');

// timeout is in milliseconds (docs: default 60000); the hook's own watchdog is 3 s.
const hooks = (bin: string) =>
  eventHooks([
    {
      event: 'BeforeTool',
      matcher: '.*',
      command: `${shQuote(bin)} hook gemini-cli BeforeTool`,
      timeout: 10000,
    },
    {
      event: 'BeforeAgent',
      command: `${shQuote(bin)} hook gemini-cli BeforeAgent`,
      timeout: 10000,
    },
  ]);

function managedSettings(policy: Policy, bin: string) {
  const a = policy.agents;
  return {
    // The system file outranks user settings: pin the hooks switch so a user-settings write can't turn them off.
    // shortcut: GEMINI_CLI_SYSTEM_SETTINGS_PATH can still point Gemini at another file (best effort); upgrade if Gemini locks it.
    hooksConfig: { enabled: true },
    hooks: hooks(bin).add({}).hooks,
    // Unset allows every server and [] allows none, so an empty list writes no key.
    ...((a.mcp.allow.length || a.mcp.block.length) && {
      mcp: {
        ...(a.mcp.allow.length && { allowed: a.mcp.allow }),
        ...(a.mcp.block.length && { excluded: a.mcp.block }),
      },
    }),
    ...(a.noBypass && { security: { disableYoloMode: true } }),
  };
}

export const geminiCli: Adapter = {
  source: 'gemini-cli',
  detect: () => detectAgent('gemini', '.gemini'),
  managedFiles(policy, bin, root) {
    const dir = join(
      root,
      process.platform === 'darwin' ? 'Library/Application Support/GeminiCli' : 'etc/gemini-cli',
    );
    return [
      {
        path: join(dir, 'settings.json'),
        content: JSON.stringify(managedSettings(policy, bin), null, 2) + '\n',
      },
      // Always written, so emptying the list replaces the old deny rules (apply keeps files it no longer makes).
      { path: join(dir, 'policies', 'blockodile.toml'), content: policyToml(policy) },
    ];
  },
  userHook: (bin, home) => ({ path: join(home, '.gemini', 'settings.json'), ...hooks(bin) }),
  // Gemini documents no ask.
  canAsk: () => false,

  normalise(event, payload) {
    if (!isObject(payload)) throw new Error('the payload is not a JSON object');
    const cwd = optional(payload, 'cwd') ?? process.cwd();
    // No documented headless env var: BLOCKODILE_RUN is the only marker.
    const headless = false;
    if (event === 'BeforeAgent')
      return { actions: [], input: text(payload, 'prompt'), cwd, headless };
    if (event !== 'BeforeTool') throw new Error(`unknown event "${event}"`);
    const tool = text(payload, 'tool_name');
    const input = payload.tool_input;
    if (!isObject(input)) throw new Error('the payload has no tool_input object');
    const ctx = payload.mcp_context;
    const server = isObject(ctx) ? optional(ctx, 'server_name') : undefined;
    // The shell tool runs in `dir_path` (relative to the workspace root): paths are judged from there.
    const dir = tool === 'run_shell_command' ? optional(input, 'dir_path') : undefined;
    return {
      actions: [
        ...toolActions(tool, input, server),
        ...(SEARCH_TOOLS.has(tool) ? ignoreDisabled(input) : []),
      ],
      input: tool === 'run_shell_command' ? text(input, 'command') : JSON.stringify(input),
      cwd: dir === undefined ? cwd : resolve(cwd, dir),
      headless,
    };
  },

  respond(event, o) {
    if (event !== 'BeforeTool' && event !== 'BeforeAgent')
      throw new Error(`unknown event "${event}"`);
    // Gemini documents no ask: it denies. A warn is an allow plus its decision-log line; nothing is printed,
    // so the agent's own confirmation still runs.
    if (o.decision === 'allow' || o.decision === 'warn') return { stdout: '', exitCode: 0 };
    return { stdout: JSON.stringify({ decision: 'deny', reason: o.message }), exitCode: 0 };
  },
};

import type { Policy } from '@blockodile/core';
import { join } from 'node:path';
import { detectAgent } from './detect.js';
import { anyTool, isObject, mcpServers, noPath, optional, pathAction, text } from './input.js';
import { shQuote } from './quote.js';
import type { Action, Adapter, Json, Normalised, Outcome } from './types.js';
import { eventHooks } from './user-hooks.js';

const FILE_TOOLS: Record<string, string> = {
  Read: 'file_path',
  Edit: 'file_path',
  Write: 'file_path',
  MultiEdit: 'file_path',
  NotebookEdit: 'notebook_path',
};

/** What a tool call does, by tool name (recorded from Claude Code 2.1.314, see the fixtures). */
function toolActions(tool: string, input: Record<string, unknown>): Action[] {
  if (tool === 'Bash') return [{ kind: 'command', command: text(input, 'command') }];
  const key = FILE_TOOLS[tool];
  if (key) return [pathAction(tool, input, key)];
  if (tool === 'Grep')
    return [{ kind: 'search', path: optional(input, 'path'), globs: splitGlobs(input.glob) }];
  if (tool === 'Glob') {
    const pattern = optional(input, 'pattern');
    return [
      pattern ? { kind: 'file', path: join(optional(input, 'path') ?? '', pattern) } : noPath(tool),
    ];
  }
  // A filesystem or shell server reads paths and runs commands: its input is read like any tool's.
  if (tool.startsWith('mcp__'))
    return [...mcpServers(tool.slice('mcp__'.length), '__'), ...anyTool(input)];
  if (tool === 'ReadMcpResourceTool' || tool === 'ListMcpResourcesTool') {
    const server = optional(input, 'server');
    return [...(server === undefined ? [] : [{ kind: 'mcp', server } as const]), ...anyTool(input)];
  }
  return anyTool(input);
}

/** Are `{` and `}` paired, in order? */
function balanced(piece: string): boolean {
  let depth = 0;
  for (const c of piece) {
    if (c === '{') depth++;
    else if (c === '}' && --depth < 0) return false;
  }
  return depth === 0;
}

/**
 * Grep's `glob` as Claude Code hands it to ripgrep: split on whitespace, then each piece on commas
 * unless it holds a `{…}` pair. With an unbalanced brace there is no telling how it groups: every
 * comma piece (braces dropped) is judged as a name, and a `*` stands for "selects everything".
 */
function splitGlobs(glob: unknown): string[] {
  if (typeof glob !== 'string') return [];
  const pieces = glob.split(/\s+/).filter(Boolean);
  if (!pieces.every(balanced))
    return [...pieces.flatMap((p) => p.replace(/[{}]/g, '').split(',')).filter(Boolean), '*'];
  // Balanced, so any `{` opens a pair.
  return pieces.flatMap((p) => (p.includes('{') ? [p] : p.split(',').filter(Boolean)));
}

/** A hook payload in Claude Code's protocol (Codex sends the same): its actions, the text scanned for secrets, its cwd. */
export function hookPayload(
  event: string,
  payload: unknown,
  toolActions: (tool: string, input: Record<string, unknown>) => Action[],
): Pick<Normalised, 'actions' | 'input' | 'cwd'> {
  if (!isObject(payload)) throw new Error('the payload is not a JSON object');
  const cwd = optional(payload, 'cwd') ?? process.cwd();
  if (event === 'UserPromptSubmit') return { actions: [], input: text(payload, 'prompt'), cwd };
  if (event !== 'PreToolUse') throw new Error(`unknown event "${event}"`);
  const tool = text(payload, 'tool_name');
  const input = payload.tool_input;
  if (!isObject(input)) throw new Error('the payload has no tool_input object');
  // Every tool's input is scanned for secrets; a command reads better as itself.
  const scanned = tool === 'Bash' ? text(input, 'command') : JSON.stringify(input);
  return { actions: toolActions(tool, input), input: scanned, cwd };
}

/** An answer in Claude Code's protocol. `ask`: the agent honours one (Codex parses it and goes on). */
export function hookAnswer(event: string, o: Outcome, ask: boolean) {
  if (event !== 'PreToolUse' && event !== 'UserPromptSubmit')
    throw new Error(`unknown event "${event}"`);
  // A warn is an allow plus its decision-log line: printing nothing leaves the agent's own permission
  // flow as it is (an explicit "allow" would skip the user's prompts).
  if (o.decision === 'allow' || o.decision === 'warn') return { stdout: '', exitCode: 0 };
  // Prompts have no ask: an ask on a prompt blocks it.
  if (event === 'UserPromptSubmit')
    return { stdout: JSON.stringify({ decision: 'block', reason: o.message }), exitCode: 0 };
  return {
    stdout: JSON.stringify({
      hookSpecificOutput: {
        hookEventName: 'PreToolUse',
        permissionDecision: o.decision === 'ask' && ask ? 'ask' : 'deny',
        permissionDecisionReason: o.message,
      },
    }),
    exitCode: 0,
  };
}

/** A policy file pattern in Claude Code's Read/Edit syntax (docs: permissions, "Read and Edit"). */
function permissionPattern(p: string): string {
  if (p.startsWith('~/')) return p;
  if (p.startsWith('/')) return `/${p}`; // `//abs`: one leading slash would anchor at the settings source
  const rel = p.replace(/^\.\//, '');
  return rel.startsWith('**/') ? rel : `**/${rel}`;
}

// timeout is in seconds; the hook's own watchdog is 3 s.
const hooks = (bin: string) =>
  eventHooks([
    {
      event: 'PreToolUse',
      matcher: '*',
      command: `${shQuote(bin)} hook claude-code PreToolUse`,
      timeout: 10,
    },
    {
      event: 'UserPromptSubmit',
      command: `${shQuote(bin)} hook claude-code UserPromptSubmit`,
      timeout: 10,
    },
  ]);

/** Your own settings: `off` when they turn every hook off, `on` when both of `bin`'s hooks are in them. */
export function claudeUserState(s: Json, bin: string): 'on' | 'missing' | 'off' {
  if (s.disableAllHooks === true) return 'off';
  const has = (event: string) => {
    const groups = isObject(s.hooks) ? s.hooks[event] : undefined;
    const want = `${shQuote(bin)} hook claude-code ${event}`;
    return (
      Array.isArray(groups) &&
      groups.some(
        (g) =>
          isObject(g) &&
          Array.isArray(g.hooks) &&
          g.hooks.some((h) => isObject(h) && h.command === want),
      )
    );
  };
  return has('PreToolUse') && has('UserPromptSubmit') ? 'on' : 'missing';
}

/** The system-wide settings file (docs: settings, "Managed"; every key checked against them 2026-10-30). */
function managedSettings(policy: Policy, bin: string) {
  const a = policy.agents;
  const files = [...a.protectedFiles.map(permissionPattern), '~/.blockodile/**'];
  const servers = (names: string[]) => names.map((serverName) => ({ serverName }));
  return {
    hooks: hooks(bin).add({}).hooks,
    permissions: {
      deny: [
        ...a.commands.block.map((r) => `Bash(${r}:*)`),
        ...files.flatMap((f) => [`Read(${f})`, `Edit(${f})`]),
      ],
      ...(a.commands.ask.length && { ask: a.commands.ask.map((r) => `Bash(${r}:*)`) }),
      ...(a.noBypass && { disableBypassPermissionsMode: 'disable' }),
    },
    ...(a.models.length && { availableModels: a.models }),
    // Unset allows every server and [] allows none, so an empty policy list writes no key. Without
    // the lock a user's own allowlist merges in and broadens it.
    ...(a.mcp.allow.length && {
      allowedMcpServers: servers(a.mcp.allow),
      allowManagedMcpServersOnly: true,
    }),
    ...(a.mcp.block.length && { deniedMcpServers: servers(a.mcp.block) }),
    ...(a.lockHooks && { allowManagedHooksOnly: true }),
  };
}

/** Claude Code's system-wide settings file, under `root`. */
export const claudeSettingsPath = (root: string) =>
  join(
    root,
    process.platform === 'darwin' ? 'Library/Application Support/ClaudeCode' : 'etc/claude-code',
    'managed-settings.json',
  );

export const claudeCode: Adapter = {
  source: 'claude-code',
  detect: () => detectAgent('claude', '.claude'),
  managedFiles: (policy, bin, root) => [
    {
      path: claudeSettingsPath(root),
      content: JSON.stringify(managedSettings(policy, bin), null, 2) + '\n',
    },
  ],
  userHook(bin, home) {
    const path = join(home, '.claude', 'settings.json');
    return {
      path,
      add(s) {
        const out = hooks(bin).add(s);
        // A hook in your settings is skipped while this is on (docs: hooks, "Disable or remove hooks").
        if (out.disableAllHooks === true) delete out.disableAllHooks;
        return out;
      },
      remove: hooks(bin).remove,
      note: (before) =>
        before.disableAllHooks === true ? `turned disableAllHooks off in ${path}` : undefined,
    };
  },
  // Prompts have no ask in Claude Code.
  canAsk: (event) => event === 'PreToolUse',

  normalise: (event, payload, env) => ({
    ...hookPayload(event, payload, toolActions),
    // The payload has no headless flag: Claude Code marks an unattended session in the hook's env.
    headless: env.CLAUDE_CODE_SESSION_ATTENDED === '0',
  }),

  respond: (event, o) => hookAnswer(event, o, true),
};

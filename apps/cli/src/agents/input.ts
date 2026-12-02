import { shQuote } from './quote.js';
import type { Action } from './types.js';

/** Reading an agent's hook payload: shared by every adapter. */

export const isObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);

export function text(o: Record<string, unknown>, key: string): string {
  const v = o[key];
  if (typeof v !== 'string') throw new Error(`the payload has no "${key}" text`);
  return v;
}

export const optional = (o: Record<string, unknown>, key: string) =>
  typeof o[key] === 'string' ? (o[key] as string) : undefined;

/** A known file tool that names no path it can check: blocked, never left with no action at all. */
export const noPath = (tool: string): Action => ({
  kind: 'unreadable',
  rule: 'tool:unreadable',
  target: tool,
  why: `blockodile: this ${tool} call names no path it can check`,
});

/** The file action for `input[key]`, or `noPath` when it is missing, empty or not a string. */
export const pathAction = (tool: string, input: Record<string, unknown>, key: string): Action => {
  const path = optional(input, key);
  return path ? { kind: 'file', path } : noPath(tool);
};

/**
 * Every server an MCP tool name `<server><sep><tool>` may name (either part may hold `sep`): one
 * action per split, and the strictest wins.
 */
export function mcpServers(rest: string, sep: string): Action[] {
  const cuts = [...rest.matchAll(new RegExp(`(?=${sep})`, 'g'))]
    .map((m) => m.index)
    .filter((i) => i > 0 && i + sep.length < rest.length);
  return (cuts.length ? cuts.map((i) => rest.slice(0, i)) : [rest]).map((server) => ({
    kind: 'mcp',
    server,
  }));
}

// Lower case: keys are matched in any case (`Command`).
const COMMAND_KEYS = new Set(['command', 'cmd', 'script']);
const PATH_KEYS = new Set([
  'file_path',
  'filepath',
  'path',
  'dir_path',
  'notebook_path',
  'source',
  'destination',
  'target',
  'from',
  'to',
  'src',
  'dest',
]);
const MAX_NODES = 100_000;

/** An argv array as one shell command, each word quoted, so `['sh', '-c', script]` keeps its script whole. */
const argvCommand = (words: unknown[]) => words.map((w) => shQuote(String(w))).join(' ');

/**
 * A search tool call that switches off ignore files or default excludes. The agents without a
 * native Read() deny (Gemini, Cursor) have no backstop for a folder search except those defaults,
 * so a call that disables them is blocked.
 * shortcut: with them on, a folder search relies on the tool's own ignores; upgrade when a native file rule exists.
 */
export function ignoreDisabled(input: Record<string, unknown>): Action[] {
  const off = new Set([
    'usedefaultexcludes',
    'respect_git_ignore',
    'respect_gemini_ignore',
    'respectgitignore',
    'respectgeminiignore',
    'respect_ignore',
  ]);
  const on = new Set([
    'no_ignore',
    'noignore',
    'no_ignore_vcs',
    'hidden',
    'include_hidden',
    'includehidden',
    'include_ignored',
  ]);
  const todo: unknown[] = [input];
  for (let seen = 0; todo.length && seen <= MAX_NODES; seen++) {
    const v = todo.pop();
    if (Array.isArray(v)) todo.push(...v);
    else if (isObject(v))
      for (const [key, x] of Object.entries(v)) {
        const k = key.toLowerCase();
        if ((off.has(k) && x === false) || (on.has(k) && x === true))
          return [
            {
              kind: 'unreadable',
              rule: 'search:ignore-disabled',
              target: key,
              why: `blockodile: this search turns off ignore files or default excludes (${key})`,
            },
          ];
        todo.push(x);
      }
  }
  return [];
}

const searchRoot = (o: Record<string, unknown>) => optional(o, 'path') ?? optional(o, 'dir_path');

/**
 * A tool nobody mapped (`Monitor` runs shell commands), or an MCP tool: every command- or
 * path-named field in its input (a string, or an argv array for a command; a `file:` `uri`), at
 * any depth, so a new tool fails toward a check, not past it.
 */
export function anyTool(input: Record<string, unknown>): Action[] {
  const actions: Action[] = [];
  const todo: unknown[] = [input];
  for (let seen = 0; todo.length; seen++) {
    if (seen > MAX_NODES) throw new Error('the tool input is too large to check');
    const v = todo.pop();
    if (Array.isArray(v)) for (const x of v) todo.push(x);
    else if (isObject(v))
      for (const [key, x] of Object.entries(v)) {
        const k = key.toLowerCase();
        if (COMMAND_KEYS.has(k) && (typeof x === 'string' || Array.isArray(x)))
          actions.push({ kind: 'command', command: typeof x === 'string' ? x : argvCommand(x) });
        else if (typeof x === 'string' && PATH_KEYS.has(k)) actions.push({ kind: 'file', path: x });
        else if (k === 'uri' && typeof x === 'string' && /^file:/i.test(x))
          actions.push({ kind: 'uri', uri: x });
        else if (k === 'include' && (typeof x === 'string' || Array.isArray(x))) {
          // A glob selecting files (Gemini's read_many_files): its engine matches dotfiles, so `dot`.
          // It searches under the input's own `path` when it has one.
          for (const g of [x].flat())
            if (typeof g === 'string')
              actions.push({ kind: 'search', path: searchRoot(v), globs: [g], dot: true });
        } else if (k === 'paths' && Array.isArray(x))
          for (const p of x)
            if (typeof p !== 'string') continue;
            // A glob character, an escape or an extglob group (`@(…)`): a glob to that engine.
            else if (/[*?[{\\]|[@!+]\(/.test(p))
              actions.push({ kind: 'search', path: searchRoot(v), globs: [p], dot: true });
            else actions.push({ kind: 'file', path: p });
        todo.push(x);
      }
  }
  return actions;
}

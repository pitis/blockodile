import { isObject } from './input.js';
import type { Json, UserHook } from './types.js';

/** Hooks in a shape Blockodile can't read: the file is left as it is rather than overwritten. */
export class Unreadable extends Error {}

/** A hook command Blockodile wrote, from any install folder (the path before it may change). */
export const isOurs = (command: unknown) =>
  typeof command === 'string' &&
  /blockodile'? hook (claude-code|codex|gemini-cli|cursor) /.test(command);

function hooksOf(s: Json): Record<string, unknown[]> {
  const h = s.hooks ?? {};
  if (!isObject(h) || !Object.values(h).every(Array.isArray)) throw new Unreadable();
  return h as Record<string, unknown[]>;
}

/**
 * Our hooks out of every event's list, then `entries`' appended (`add`) or not (`remove`). An event,
 * or `hooks` itself, that our removal leaves empty goes too; your own empty ones stay.
 */
function merging<E extends { event: string }>(
  entries: E[],
  strip: (list: unknown[]) => unknown[],
  shape: (e: E) => unknown,
): Pick<UserHook, 'add' | 'remove'> {
  const without = (s: Json) => {
    const before = hooksOf(s);
    const hooks: Record<string, unknown[]> = {};
    for (const [event, list] of Object.entries(before)) {
      const kept = strip(list);
      if (kept.length || !list.length) hooks[event] = kept;
    }
    return { before, hooks };
  };
  return {
    add(s) {
      const { hooks } = without(s);
      for (const e of entries) hooks[e.event] = [...(hooks[e.event] ?? []), shape(e)];
      return { ...s, hooks };
    },
    remove(s) {
      if (s.hooks === undefined) return s;
      const { before, hooks } = without(s);
      if (Object.keys(hooks).length || !Object.keys(before).length) return { ...s, hooks };
      const rest = { ...s };
      delete rest.hooks;
      return rest;
    },
  };
}

/** The `{ <event>: [{ matcher?, hooks: [{ type, command, timeout }] }] }` shape of Claude Code, Codex and Gemini CLI. */
export const eventHooks = (
  entries: { event: string; matcher?: string; command: string; timeout: number }[],
) =>
  merging(
    entries,
    (groups) =>
      groups.flatMap((g) => {
        if (!isObject(g) || !Array.isArray(g.hooks)) return [g];
        const hooks = g.hooks.filter((h) => !(isObject(h) && isOurs(h.command)));
        if (hooks.length === g.hooks.length) return [g];
        return hooks.length ? [{ ...g, hooks }] : [];
      }),
    ({ matcher, command, timeout }) => ({
      ...(matcher && { matcher }),
      hooks: [{ type: 'command', command, timeout }],
    }),
  );

/** Cursor's `{ version: 1, hooks: { <event>: [{ command, … }] } }`. */
export function flatHooks(
  entries: {
    event: string;
    command: string;
    timeout: number;
    failClosed: true;
    matcher?: string;
  }[],
): Pick<UserHook, 'add' | 'remove'> {
  const m = merging(
    entries,
    (list) => list.filter((h) => !(isObject(h) && isOurs(h.command))),
    ({ event: _, ...hook }) => hook,
  );
  return { add: (s) => ({ version: 1, ...m.add(s) }), remove: m.remove };
}

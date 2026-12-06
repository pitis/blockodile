// shortcut: built from Codex docs (2026-10-30), not a recorded payload; record one and re-check before dogfooding Codex.
import type { Policy } from '@blockodile/core';
import { dirname, join } from 'node:path';
import { parseCommand, runsProgram } from '../shell.js';
import { hookAnswer, hookPayload } from './claude-code.js';
import { detectAgent } from './detect.js';
import { anyTool, isObject, mcpServers, optional, text } from './input.js';
import { shQuote, tomlStr } from './quote.js';
import type { Action, Adapter } from './types.js';
import { eventHooks } from './user-hooks.js';

/**
 * What an `apply_patch` touches, read like Codex does: per line, trimmed, any case and spacing.
 * A `***` line that is not a known marker, or a patch with no path at all, cannot be judged: it is
 * blocked (`patch:unreadable`), never let through.
 */
export function patchActions(patch: string): Action[] {
  const paths: string[] = [];
  let unreadable = false;
  for (const raw of patch.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line.startsWith('***')) continue;
    const m = /^\*\*\*\s*(?:update file|add file|delete file|move to)\s*:\s*(.+)$/i.exec(line);
    if (m) paths.push(m[1]!.trim());
    else if (!/^\*\*\*\s*(?:begin patch|end patch|end of file)$/i.test(line)) unreadable = true;
  }
  if (unreadable || !paths.length)
    return [
      {
        kind: 'unreadable',
        rule: 'patch:unreadable',
        target: 'apply_patch',
        why: "blockodile: this patch can't be read with certainty (patch:unreadable)",
      },
    ];
  return paths.map((path) => ({ kind: 'file', path }));
}

function toolActions(tool: string, input: Record<string, unknown>): Action[] {
  if (tool === 'Bash') {
    const command = text(input, 'command');
    // `apply_patch` run as a program (any segment whose argv[0] is it): its heredoc or argument is a patch.
    const parsed = parseCommand(command);
    const patch =
      !('unparsable' in parsed) &&
      parsed.segments.some((seg) => runsProgram(seg, /^(?:apply_patch|applypatch)$/));
    return [{ kind: 'command', command }, ...(patch ? patchActions(command) : [])];
  }
  // Input to a process that already passed the hook (unified exec); `unified_exec = false` is the real lock.
  if (tool === 'write_stdin')
    return [{ kind: 'command', command: optional(input, 'chars') ?? '' }, ...anyTool(input)];
  if (tool === 'apply_patch') return patchActions(optional(input, 'command') ?? '');
  if (tool.startsWith('mcp__'))
    return [...mcpServers(tool.slice('mcp__'.length), '__'), ...anyTool(input)];
  return anyTool(input);
}

function requirementsToml(policy: Policy, bin: string): string {
  const a = policy.agents;
  const hook = (event: string) =>
    `[[hooks.${event}]]\nmatcher = "*"\n[[hooks.${event}.hooks]]\ntype = "command"\ncommand = ${tomlStr(`${shQuote(bin)} hook codex ${event}`)}\ntimeout = 10\n`;
  const rule = (r: string, decision: string) =>
    `  { pattern = [${r
      .split(/\s+/)
      .filter(Boolean)
      .map((t) => `{ token = ${tomlStr(t)} }`)
      .join(
        ', ',
      )}], decision = "${decision}", justification = ${tomlStr(`blockodile rule "${r}"`)} },`;
  const rules = [
    ...a.commands.block.filter((r) => r.trim()).map((r) => rule(r, 'forbidden')),
    ...a.commands.ask.filter((r) => r.trim()).map((r) => rule(r, 'prompt')),
  ];
  return [
    // Top-level keys first: a key after a table header would belong to that table.
    ...(a.noBypass
      ? [
          'allowed_approval_policies = ["untrusted", "on-request"]',
          'allowed_sandbox_modes = ["read-only", "workspace-write"]',
        ]
      : []),
    ...(a.lockHooks ? ['allow_managed_hooks_only = true'] : []),
    '',
    // unified_exec = false: `write_stdin` into a running process skips PreToolUse, and users can't re-enable it.
    '[features]\nhooks = true\nunified_exec = false\n',
    // Codex runs managed hooks from this folder: bin is <install dir>/bin/blockodile.
    `[hooks]\nmanaged_dir = ${tomlStr(dirname(dirname(bin)))}\n`,
    hook('PreToolUse'),
    hook('UserPromptSubmit'),
    ...(rules.length ? [`[rules]\nprefix_rules = [\n${rules.join('\n')}\n]\n`] : []),
  ].join('\n');
}

export const codex: Adapter = {
  source: 'codex',
  detect: () => detectAgent('codex', '.codex'),
  // MCP servers are not written: requirements.toml allows a server by its command or url, which a
  // policy of names does not have. The hook checks the server name instead.
  managedFiles: (policy, bin, root) => [
    { path: join(root, 'etc/codex/requirements.toml'), content: requirementsToml(policy, bin) },
  ],
  userHook: (bin, home) => ({
    path: join(home, '.codex', 'hooks.json'),
    ...eventHooks(
      ['PreToolUse', 'UserPromptSubmit'].map((event) => ({
        event,
        ...(event === 'PreToolUse' && { matcher: '*' }),
        command: `${shQuote(bin)} hook codex ${event}`,
        timeout: 10,
      })),
    ),
    note: () =>
      "Codex runs a hook from your settings only once you trust it: open /hooks in Codex and trust Blockodile's.",
  }),
  // Codex parses "ask" but does not support it: the call goes on.
  canAsk: () => false,

  normalise: (event, payload) => ({
    ...hookPayload(event, payload, toolActions),
    model: isObject(payload) ? optional(payload, 'model') : undefined,
    // No documented headless env var: BLOCKODILE_RUN is the only marker.
    headless: false,
  }),

  // `decide` has already made an ask a block (canAsk); one that still arrives denies.
  respond: (event, o) => hookAnswer(event, o, false),
};

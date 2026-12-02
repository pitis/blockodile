import { policySchema, type Policy } from '@blockodile/core';
import { readFileSync } from 'node:fs';
import { z } from 'zod';
import { paths } from './home.js';

const list = z.array(z.string()).optional();

/**
 * `~/.blockodile/rules.json`: this Mac's own rules, the owner's 2026-11-02 ruling. Only what can
 * add a restriction on top of the default policy: more commands to block or ask about, more MCP
 * servers to block, more protected files. Strict: a typo'd key is an error, not a rule dropped.
 */
export const localRulesSchema = z.strictObject({
  commands: z.strictObject({ block: list, ask: list }).optional(),
  mcp: z.strictObject({ block: list }).optional(),
  protectedFiles: list,
});
export type LocalRules = z.infer<typeof localRulesSchema>;

/** How many rules it holds. */
export const ruleCount = (r: LocalRules): number =>
  (r.commands?.block?.length ?? 0) +
  (r.commands?.ask?.length ?? 0) +
  (r.mcp?.block?.length ?? 0) +
  (r.protectedFiles?.length ?? 0);

/** None (no file, or no rules in it) is null; a file that can't be read or parsed throws: the hook fails closed on it. */
export function readLocalRules(): LocalRules | null {
  const file = paths().rules;
  let text: string;
  try {
    text = readFileSync(file, 'utf8');
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null;
    throw e;
  }
  let json: unknown;
  try {
    json = JSON.parse(text);
  } catch {
    throw new Error(`${file} is not valid JSON`);
  }
  const r = localRulesSchema.safeParse(json);
  if (!r.success) {
    const i = r.error.issues[0]!;
    const at = i.code === 'unrecognized_keys' ? [...i.path, ...i.keys] : i.path;
    throw new Error(`${file}: ${at.join('.') || 'the file'}: ${i.message}`);
  }
  return ruleCount(r.data) > 0 ? r.data : null;
}

/** The policy with this Mac's rules added, normalised as the schema parses it. */
export function withLocal(policy: Policy, local: LocalRules): Policy {
  const { agents } = policy;
  return policySchema.parse({
    ...policy,
    agents: {
      ...agents,
      commands: {
        block: [...agents.commands.block, ...(local.commands?.block ?? [])],
        ask: [...agents.commands.ask, ...(local.commands?.ask ?? [])],
      },
      mcp: { ...agents.mcp, block: [...agents.mcp.block, ...(local.mcp?.block ?? [])] },
      protectedFiles: [...agents.protectedFiles, ...(local.protectedFiles ?? [])],
    },
  });
}

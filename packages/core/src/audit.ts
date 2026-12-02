import type { Decision } from './policy.js';
import { redact } from './secrets.js';

/** What a device reports an incident from. */
export const AUDIT_SOURCES = ['claude-code', 'codex', 'gemini-cli', 'cursor', 'browser'] as const;
export type AuditSource = (typeof AUDIT_SOURCES)[number];

export const AUDIT_KINDS = ['command', 'mcp', 'model', 'site', 'secret', 'file', 'error'] as const;
export type AuditKind = (typeof AUDIT_KINDS)[number];

/** A decision worth logging: `allow` is never stored. */
export type AuditDecision = Exclude<Decision, 'allow'>;
export const AUDIT_DECISIONS = ['ask', 'warn', 'block'] as const satisfies readonly AuditDecision[];

/** A run tag (`BLOCKODILE_RUN`) as the audit log stores it: no control characters, 120 characters, secrets masked; empty is none. */
export function cleanRunTag(raw: string): string | null {
  const text = [...raw]
    .filter((c) => c.charCodeAt(0) > 31 && c !== '\x7f')
    .join('')
    .slice(0, 120);
  return redact(text, 120) || null;
}

import type { AuditKind, AuditSource, Decision } from '@blockodile/core';
import { DateTime } from 'luxon';
import { appendFileSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { ensureDir, paths } from './home.js';

const KEEP = 1000;
const TRIM_AT = 1100;

export type LoggedDecision = {
  at: string;
  agent: AuditSource;
  kind: AuditKind;
  decision: Exclude<Decision, 'allow'>;
  rule: string;
  /** The agent's id for the tool call (Claude Code's `tool_use_id`), an id only: the window puts the
   * decision under that call in the conversation (#157). */
  call?: string;
};

/**
 * One line in `decisions.jsonl` per ask, warn or block: when, which agent, what kind of action, the
 * decision and the rule that fired. Never the command, file or prompt (the owner's 2026-11-02
 * ruling: the window's rules feed reads it). The last 1,000 are kept, trimmed once past 1,100.
 * Never throws: the decision stands whether or not it was logged.
 * shortcut: a line another hook appends while this one trims can be lost; upgrade if the log ever has to be complete.
 */
export function logDecision(d: Omit<LoggedDecision, 'at'>): void {
  try {
    ensureDir();
    const file = paths().decisions;
    // This Mac's time, with its offset: the window shows it as written.
    const line: LoggedDecision = { at: DateTime.now().toISO()!, ...d };
    appendFileSync(file, JSON.stringify(line) + '\n');
    const lines = readFileSync(file, 'utf8').split('\n').filter(Boolean);
    if (lines.length > TRIM_AT) {
      const tmp = `${file}.${process.pid}`;
      writeFileSync(tmp, lines.slice(-KEEP).join('\n') + '\n');
      renameSync(tmp, file);
    }
  } catch {
    // a log, not the decision
  }
}

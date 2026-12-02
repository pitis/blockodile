import { describe, expect, it } from 'vitest';
import { AUDIT_DECISIONS, AUDIT_KINDS, AUDIT_SOURCES } from './audit.js';

describe('audit enums', () => {
  it('lists what devices report, and never stores allow', () => {
    expect(AUDIT_SOURCES).toEqual(['claude-code', 'codex', 'gemini-cli', 'cursor', 'browser']);
    expect(AUDIT_KINDS).toEqual(['command', 'mcp', 'model', 'site', 'secret', 'file', 'error']);
    expect(AUDIT_DECISIONS).toEqual(['ask', 'warn', 'block']);
  });
});

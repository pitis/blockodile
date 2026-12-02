import { claudeCode } from './claude-code.js';
import { codex } from './codex.js';
import { cursor } from './cursor.js';
import { geminiCli } from './gemini-cli.js';
import type { Adapter } from './types.js';

export type AgentName = 'claude-code' | 'codex' | 'gemini-cli' | 'cursor';

export const adapters: Record<AgentName, Adapter> = {
  'claude-code': claudeCode,
  'gemini-cli': geminiCli,
  codex,
  cursor,
};

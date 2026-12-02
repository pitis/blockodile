import { parseArgs } from 'node:util';
import { adapters } from '../agents/index.js';
import { paths, rootDir } from '../home.js';
import { readLocalRules, ruleCount } from '../local-rules.js';
import { agentInstalled, agentStatus } from './agent.js';
import { claudeHookState } from './apply.js';

export async function statusCommand(
  argv: string[],
  io: { write: (s: string) => void } = { write: (s) => void process.stdout.write(s) },
): Promise<number> {
  const { values } = parseArgs({ args: argv, options: { json: { type: 'boolean' } } });
  // A rules.json that can't be read blocks every agent action: said here, where the hook sends you.
  let localRules: number | string;
  try {
    const local = readLocalRules();
    localRules = local ? ruleCount(local) : 0;
  } catch (e) {
    localRules = e instanceof Error ? e.message : String(e);
  }
  const hook = claudeHookState();
  const info = {
    agents: Object.entries(adapters)
      .filter(([, a]) => a.detect(rootDir()))
      .map(([name]) => name),
    localRules: typeof localRules === 'number' ? localRules : null,
    localRulesError: typeof localRules === 'string' ? localRules : null,
    // The hook blocks every action with a rules.json it can't read: then nothing is applied that a
    // run could work under.
    applied: typeof localRules === 'number' && hook.applied,
    hooksLocked: hook.hooksLocked,
    // Only whether it's there: the engine asks for this before every run, so listing its queue here
    // would run the engine inside each of those checks. The text output lists it.
    agent: { installed: agentInstalled() },
  };
  if (values.json) {
    io.write(JSON.stringify(info) + '\n');
    return 0;
  }
  io.write(
    [
      "Policy: the default, plus this Mac's rules",
      `Claude Code hook: ${info.applied ? 'applied' : 'not applied on this machine: run "sudo blockodile apply"'}`,
      ...(info.hooksLocked ? ['Hooks: locked (lockHooks)'] : []),
      info.localRulesError
        ? `Local rules: unreadable, every agent action is blocked until fixed: ${info.localRulesError}`
        : `Local rules: ${info.localRules} (${paths().rules})`,
      `Agents found: ${info.agents.join(', ') || 'none'}`,
      agentStatus(),
    ].join('\n') + '\n',
  );
  return 0;
}

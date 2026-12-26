import { EXTENSION_ORIGIN } from '@blockodile/core';
import { parseArgs } from 'node:util';
import { AGENT_COMMANDS, agentCommand, agentSetup } from './commands/agent.js';
import { applyCommand } from './commands/apply.js';
import { herdrCommand } from './commands/herdr.js';
import { hookCommand } from './commands/hook.js';
import { processesCommand } from './commands/processes.js';
import { readinessCommand } from './commands/readiness.js';
import { statusCommand } from './commands/status.js';
import { nativeHost } from './native-host.js';

const COMMANDS: Record<string, string> = {
  herdr: 'Open Board, Queue and Reviews in Herdr (herdr help for commands)',
  apply:
    'Install the policy hook for your coding agents (no sudo; sudo blockodile apply --lock locks it)',
  hook: "Run as a coding agent's pre-action hook",
  status: "Show the policy, this Mac's rules and the agent",
  start: 'Start a ticket now (its link) or a queued item (its id)',
  approve: 'Approve an item held for you (asks in a dialog)',
  reply: 'Answer what an item asked (your words on stdin)',
  continue: 'Let an item go on where it stopped',
  retry: 'Run an item again from the start',
  skip: 'Leave an item out',
  cancel: 'Stop an item',
  remove: 'Preview local ticket removal: <id>. Confirm with <id> <token> [keep|delete-anyway]',
  pause: 'Pause an item, or the agent with no id',
  resume: 'Turn the agent back on',
  tail: "Follow an item's run",
  usage: 'Runs, PRs and cost per project: [week|month|all] [--json|--csv]',
  disk: 'Disk use by project and ticket, and what may go: [--json] | clean <path>…',
  providers: 'Effective providers, models and availability: owner/repo',
  plan: 'Plan a task for owner/repo (request on stdin)',
  chat: 'Ask about owner/repo (question on stdin)',
  'process-edit': 'Draft a process change for owner/repo (instructions on stdin)',
  findings: "Review a GitHub PR with the project's reviewers (owner/repo#number)",
  wiki: "Write a project's wiki into its repository (owner/repo)",
  automation:
    'A prompt of yours on a schedule: list, add, edit, run, pause, resume, remove, log (starters, check)',
  processes: 'Project rules: [show|init|import|propose|preview|setup] [folder] [request JSON]',
  readiness: 'How ready a repository is for an agent: [<folder>] [--json] [--last]',
  update: 'Install what is merged on main, with nothing to approve',
  agent: 'Set the agent up: install [--from <folder>], uninstall, doctor, trust',
};

const HELP = `Usage: blockodile <command> [options]

Commands:
${Object.entries(COMMANDS)
  .map(([name, about]) => `  ${name.padEnd(12)}${about}`)
  .join('\n')}
`;

export async function main(argv: string[]): Promise<number> {
  // Chrome starts the native host with the caller's origin as its first argument.
  if (argv[0]?.startsWith('chrome-extension://')) {
    if (argv[0] === EXTENSION_ORIGIN) return nativeHost(argv[0]);
    process.stderr.write('blockodile: unknown caller\n');
    return 1;
  }
  const { values, positionals } = parseArgs({
    args: argv,
    options: { help: { type: 'boolean', short: 'h' } },
    allowPositionals: true,
    strict: false, // each command parses its own options
  });
  const command = positionals[0];
  if (values.help) {
    process.stdout.write(HELP);
    return 0;
  }
  if (command === undefined || !Object.hasOwn(COMMANDS, command)) {
    const unknown = command === undefined ? '' : `blockodile: unknown command "${command}"\n\n`;
    process.stderr.write(unknown + HELP);
    return 1;
  }
  const rest = argv.slice(argv.indexOf(command) + 1);
  if (command === 'herdr') return herdrCommand(rest);
  if (command === 'apply') return applyCommand(rest);
  if (command === 'status') return statusCommand(rest);
  if (command === 'agent') return agentSetup(rest);
  if (command === 'processes') return processesCommand(rest);
  if (command === 'readiness') return readinessCommand(rest);
  if (Object.hasOwn(AGENT_COMMANDS, command)) return agentCommand(command, rest);
  return hookCommand(rest);
}

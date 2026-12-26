import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { setProvider } from '../../../../integrations/herdr-app/blockodile/settings-store.mjs';
import { engineDir } from './apply.js';

/** The agent's daily commands: each runs the installed engine's own (`start` is its `run`). */
export const AGENT_COMMANDS: Record<string, string> = {
  start: 'run',
  approve: 'approve',
  reply: 'reply',
  continue: 'continue',
  retry: 'retry',
  skip: 'skip',
  cancel: 'cancel',
  remove: 'remove',
  pause: 'pause',
  resume: 'resume',
  tail: 'tail',
  usage: 'usage',
  disk: 'disk',
  providers: 'providers',
  plan: 'plan',
  chat: 'chat',
  'process-edit': 'process-edit',
  findings: 'findings',
  wiki: 'wiki',
  automation: 'automation',
  update: 'update',
};

type Io = { write: (s: string) => void };
const stdout: Io = { write: (s) => void process.stdout.write(s) };
const engine = () => join(engineDir(), 'autopilot.sh');
const NOT_INSTALLED = "the agent isn't installed: run blockodile apply";

/** The installed engine with `args` as its argv, never a shell string; its exit code. */
export function runEngine(args: string[]): number {
  if (!existsSync(engine())) {
    process.stderr.write(`blockodile: ${NOT_INSTALLED}\n`);
    return 1;
  }
  return spawnSync(engine(), args, { stdio: 'inherit' }).status ?? 1;
}

/** Under sudo your config, state and tick would end up root's: the agent is yours. */
export function asRoot(): boolean {
  if (process.getuid?.() !== 0) return false;
  process.stderr.write(
    'blockodile: run it as yourself, without sudo: the agent and its files are yours\n',
  );
  return true;
}

export function agentCommand(name: string, argv: string[]): number {
  if (asRoot()) return 1;
  if (name === 'providers' && argv.length > 1) {
    const [repo, target, operation, choice] = argv;
    try {
      if (!repo || !target || !operation || !choice || argv.length !== 4)
        throw Error(
          'Usage: blockodile providers owner/repo --machine|/checkout operation claude|codex|both|inherit',
        );
      setProvider(repo, target, operation, choice);
      process.stdout.write(
        target === '--machine'
          ? 'Saved. Review the settings before starting new runs.\n'
          : 'Saved. Commit and merge the project configuration.\n',
      );
      return 0;
    } catch (error) {
      process.stderr.write(String(error) + '\n');
      return 1;
    }
  }
  return runEngine([AGENT_COMMANDS[name]!, ...argv]);
}

/** Where the installed engine keeps your files (autopilot.sh's own defaults when installed). */
export const agentPaths = (home = homedir()) => ({
  config: join(home, '.config', 'blockodile', 'config.env'),
  state: join(home, '.local', 'state', 'blockodile'),
});

/**
 * `agent install [--from <folder>]`: an Autopilot run from its repo moves in (its config, state and
 * automations copied, never over yours), the guards are trusted as they now are, and the tick is installed (it
 * replaces the old one: same launchd label). Then `uninstall`, `doctor` and `trust`.
 */
export function agentSetup(argv: string[], io: Io = stdout): number {
  const { values, positionals } = parseArgs({
    args: argv,
    options: { from: { type: 'string' } },
    allowPositionals: true,
  });
  if (asRoot()) return 1;
  const sub = positionals[0];
  if (sub === 'uninstall') return runEngine(['uninstall']);
  if (sub === 'doctor') return runEngine(['doctor']);
  if (sub === 'trust') return runEngine(['trust-guards']);
  if (sub !== 'install') {
    process.stderr.write(
      'usage: blockodile agent install [--from <folder>] | uninstall | doctor | trust\n',
    );
    return 1;
  }
  if (!existsSync(engine())) return runEngine([]);
  if (values.from) {
    const from = resolve(values.from);
    const to = agentPaths();
    const [config, state] = [join(from, 'config.env'), join(from, '.state')];
    if (!existsSync(config) && !existsSync(state)) {
      process.stderr.write(
        `blockodile: nothing to move in from ${from}: no config.env or .state there\n`,
      );
      return 1;
    }
    if (existsSync(config) && existsSync(to.config)) io.write(`kept your config at ${to.config}\n`);
    else if (existsSync(config)) {
      mkdirSync(dirname(to.config), { recursive: true });
      copyFileSync(config, to.config);
      chmodSync(to.config, 0o600); // it holds the trackers' tokens
      io.write(`copied ${config} to ${to.config}\n`);
    }
    // Merged, never over a file that's there: any engine run makes the folder (and its empty items/).
    if (existsSync(state)) {
      cpSync(state, to.state, { recursive: true, force: false, errorOnExist: false });
      io.write(`copied ${state} into ${to.state} (what was there is kept)\n`);
    }
    // Its automations live beside its config, and so beside yours here: the same merge.
    const [autos, yours] = [join(from, 'automations'), join(dirname(to.config), 'automations')];
    if (existsSync(autos)) {
      cpSync(autos, yours, { recursive: true, force: false, errorOnExist: false });
      io.write(`copied ${autos} into ${yours} (what was there is kept)\n`);
    }
  }
  return runEngine(['trust-guards']) || runEngine(['install']);
}

export const agentInstalled = () => existsSync(engine());

/** For `status`: the agent's queue as the engine lists it, or why it can't. */
export function agentStatus(): string {
  if (!agentInstalled())
    return 'Agent: not installed (blockodile apply, then blockodile agent install)';
  const r = spawnSync(engine(), ['status'], { encoding: 'utf8', timeout: 10_000 });
  if (r.status === 0) return `Agent:\n${r.stdout.trimEnd()}`;
  const why = (r.stderr || r.stdout || r.error?.message || 'no answer').trim().split('\n').pop();
  return `Agent: couldn't be read: ${why}`;
}

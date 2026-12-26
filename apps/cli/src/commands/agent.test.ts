import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { main } from '../main.js';
import { agentCommand, agentSetup } from './agent.js';
import { engineDir } from './apply.js';

let root: string;
let log: string;
const saved = { home: process.env.HOME };

/** A stand-in for the installed autopilot.sh: logs its argv, answers `status`, exits $FAKE_RC. */
function installEngine() {
  mkdirSync(engineDir(), { recursive: true });
  const engine = join(engineDir(), 'autopilot.sh');
  writeFileSync(
    engine,
    '#!/bin/sh\necho "$*" >> "$FAKE_ENGINE_LOG"\nprintf "%s\\n" "$@" > "$FAKE_ENGINE_LOG.argv"\n[ "$1" = status ] && echo "autopilot: on, next check 10:00"\nexit "${FAKE_RC:-0}"\n',
  );
  chmodSync(engine, 0o755);
}
const calls = () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : []);

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'blockodile-agent-'));
  process.env.BLOCKODILE_ROOT = join(root, 'root');
  process.env.HOME = join(root, 'home');
  mkdirSync(process.env.HOME);
  log = join(root, 'engine.log');
  process.env.FAKE_ENGINE_LOG = log;
  vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
});
afterEach(() => {
  rmSync(root, { recursive: true, force: true });
  delete process.env.BLOCKODILE_ROOT;
  delete process.env.FAKE_ENGINE_LOG;
  delete process.env.FAKE_RC;
  process.env.HOME = saved.home;
  vi.restoreAllMocks();
});

it("runs the installed engine's own command, by argv", () => {
  installEngine();
  expect(agentCommand('start', ['ABC-1'])).toBe(0);
  expect(agentCommand('approve', ['ABC-1'])).toBe(0);
  expect(agentCommand('reply', ['ABC-1'])).toBe(0);
  expect(calls()).toEqual(['run ABC-1', 'approve ABC-1', 'reply ABC-1']);
});

it("passes the engine's exit code through", () => {
  installEngine();
  process.env.FAKE_RC = '3';
  expect(agentCommand('cancel', ['ABC-1'])).toBe(3);
});

it("says the agent isn't installed when there's no engine", () => {
  const err = vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  expect(agentCommand('start', ['ABC-1'])).toBe(1);
  expect(err).toHaveBeenCalledWith(
    expect.stringContaining("the agent isn't installed: run blockodile apply"),
  );
});

it("installs: copies an existing Autopilot's config and state, trusts the guards, then the tick", () => {
  installEngine();
  const old = join(root, 'old');
  mkdirSync(join(old, '.state/items'), { recursive: true });
  writeFileSync(join(old, 'config.env'), 'TICKETS=github\n');
  writeFileSync(join(old, '.state/items/A.json'), '{"id":"A"}\n');
  const out: string[] = [];
  expect(agentSetup(['install', '--from', old], { write: (s) => void out.push(s) })).toBe(0);
  const home = process.env.HOME!;
  expect(readFileSync(join(home, '.config/blockodile/config.env'), 'utf8')).toBe(
    'TICKETS=github\n',
  );
  expect(readFileSync(join(home, '.local/state/blockodile/items/A.json'), 'utf8')).toBe(
    '{"id":"A"}\n',
  );
  expect(calls()).toEqual(['trust-guards', 'install']);

  // Never over what's there: a second install keeps your new config.
  writeFileSync(join(old, 'config.env'), 'TICKETS=jira\n');
  out.length = 0;
  expect(agentSetup(['install', '--from', old], { write: (s) => void out.push(s) })).toBe(0);
  expect(readFileSync(join(home, '.config/blockodile/config.env'), 'utf8')).toBe(
    'TICKETS=github\n',
  );
  expect(out.join('')).toContain('kept');
});

it('runs doctor, trust and uninstall on the engine', () => {
  installEngine();
  expect(agentSetup(['doctor'])).toBe(0);
  expect(agentSetup(['trust'])).toBe(0);
  expect(agentSetup(['uninstall'])).toBe(0);
  expect(calls()).toEqual(['doctor', 'trust-guards', 'uninstall']);
});

it.each([
  ['start', 'run'],
  ['approve', 'approve'],
  ['reply', 'reply'],
  ['continue', 'continue'],
  ['retry', 'retry'],
  ['skip', 'skip'],
  ['cancel', 'cancel'],
  ['pause', 'pause'],
  ['resume', 'resume'],
  ['tail', 'tail'],
  ['usage', 'usage'],
  ['disk', 'disk'],
  ['update', 'update'],
  ['findings', 'findings'],
  ['wiki', 'wiki'],
  ['automation', 'automation'],
])('blockodile %s reaches the engine as %s', async (cli, eng) => {
  installEngine();
  expect(await main([cli, 'ABC-1'])).toBe(0);
  expect(calls()).toEqual([`${eng} ABC-1`]);
});

it('blockodile agent reaches the setup', async () => {
  installEngine();
  expect(await main(['agent', 'doctor'])).toBe(0);
  expect(calls()).toEqual(['doctor']);
});

it('passes each argument as it is: a link with ? and &, words with a space', () => {
  installEngine();
  expect(agentCommand('start', ['https://x.co/i/1?a=1&b=2', 'two words'])).toBe(0);
  expect(readFileSync(`${log}.argv`, 'utf8')).toBe('run\nhttps://x.co/i/1?a=1&b=2\ntwo words\n');
});

it("moves the old state in even after an engine run made its empty folders, keeping what's there", () => {
  installEngine();
  const old = join(root, 'old');
  mkdirSync(join(old, '.state/items'), { recursive: true });
  writeFileSync(join(old, '.state/items/A.json'), '{"id":"A"}\n');
  writeFileSync(join(old, '.state/items/B.json'), '{"id":"B"}\n');
  const state = join(process.env.HOME!, '.local/state/blockodile');
  mkdirSync(join(state, 'items'), { recursive: true });
  writeFileSync(join(state, 'items/B.json'), '{"id":"B","mine":true}\n');
  expect(agentSetup(['install', '--from', old], { write: () => {} })).toBe(0);
  expect(readFileSync(join(state, 'items/A.json'), 'utf8')).toBe('{"id":"A"}\n');
  expect(readFileSync(join(state, 'items/B.json'), 'utf8')).toBe('{"id":"B","mine":true}\n');
});

it("moves the old automations in beside your config, keeping one of yours that's there", () => {
  installEngine();
  const old = join(root, 'old');
  mkdirSync(join(old, 'automations/digest/memory'), { recursive: true });
  mkdirSync(join(old, 'automations/nightly'), { recursive: true });
  writeFileSync(join(old, 'config.env'), 'TICKETS=github\n');
  writeFileSync(join(old, 'automations/digest/instructions.md'), 'Summarise.\n');
  writeFileSync(join(old, 'automations/digest/memory/notes.md'), 'seen #4\n');
  writeFileSync(join(old, 'automations/nightly/instructions.md'), 'The old one.\n');
  const yours = join(process.env.HOME!, '.config/blockodile/automations');
  mkdirSync(join(yours, 'nightly'), { recursive: true });
  writeFileSync(join(yours, 'nightly/instructions.md'), 'Mine.\n');
  const out: string[] = [];
  expect(agentSetup(['install', '--from', old], { write: (s) => void out.push(s) })).toBe(0);
  expect(readFileSync(join(yours, 'digest/instructions.md'), 'utf8')).toBe('Summarise.\n');
  expect(readFileSync(join(yours, 'digest/memory/notes.md'), 'utf8')).toBe('seen #4\n');
  expect(readFileSync(join(yours, 'nightly/instructions.md'), 'utf8')).toBe('Mine.\n');
  expect(out.join('')).toContain(`into ${yours} (what was there is kept)`);
});

it('hands automation add to the engine with its options as they are, and its environment', async () => {
  installEngine();
  // A run's BLOCKODILE_RUN must reach the engine: that is how it refuses a run's own automation commands.
  writeFileSync(
    join(engineDir(), 'autopilot.sh'),
    '#!/bin/sh\nprintf "%s\\n" "run=$BLOCKODILE_RUN" "$@" > "$FAKE_ENGINE_LOG.argv"\n',
  );
  process.env.BLOCKODILE_RUN = 'ABC-1';
  const add = ['add', 'Daily digest', '--project', 'acme/web', '--schedule', 'daily at 9am'];
  try {
    expect(await main(['automation', ...add, '--starter', 'digest'])).toBe(0);
  } finally {
    delete process.env.BLOCKODILE_RUN;
  }
  expect(readFileSync(`${log}.argv`, 'utf8').trim().split('\n')).toEqual([
    'run=ABC-1',
    'automation',
    ...add,
    '--starter',
    'digest',
  ]);
});

it('the copied config is readable only by you', () => {
  installEngine();
  const old = join(root, 'old');
  mkdirSync(old);
  writeFileSync(join(old, 'config.env'), 'JIRA_TOKEN=t\n', { mode: 0o644 });
  expect(agentSetup(['install', '--from', old], { write: () => {} })).toBe(0);
  expect(statSync(join(process.env.HOME!, '.config/blockodile/config.env')).mode & 0o777).toBe(
    0o600,
  );
});

it('refuses a folder with nothing to move in', () => {
  installEngine();
  mkdirSync(join(root, 'empty'));
  const err = vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  expect(agentSetup(['install', '--from', join(root, 'empty')], { write: () => {} })).toBe(1);
  expect(err).toHaveBeenCalledWith(expect.stringContaining('nothing to move in from'));
  expect(calls()).toEqual([]);
});

it('refuses to run as root: your files would end up owned by root', () => {
  installEngine();
  vi.spyOn(process, 'getuid').mockReturnValue(0);
  const err = vi.spyOn(process.stderr, 'write').mockImplementation(() => true);
  expect(agentCommand('start', ['ABC-1'])).toBe(1);
  expect(agentSetup(['install'])).toBe(1);
  expect(err).toHaveBeenCalledWith(expect.stringContaining('run it as yourself, without sudo'));
  expect(calls()).toEqual([]);
});

it('drives the existing Herdr engine without a desktop process', async () => {
  installEngine();
  expect(await main(['herdr'])).toBe(0);
  expect(await main(['herdr', 'start', 'https://github.com/acme/demo/issues/42'])).toBe(0);
  expect(await main(['herdr', 'move', 'ABC-1', 'In review'])).toBe(0);
  expect(await main(['herdr', 'queue', '--json'])).toBe(0);
  expect(await main(['herdr', '_work', 'other'])).toBe(1);
  expect(await main(['herdr', 'trust-guards'])).toBe(1);
  expect(calls()).toEqual([
    'console',
    'run https://github.com/acme/demo/issues/42',
    'move ABC-1 In review',
    'json',
  ]);
});

it('edits machine provider choices without changing other settings or allowing runs to edit them', async () => {
  const file = join(root, 'home', '.config', 'blockodile', 'settings.json');
  expect(await main(['providers', 'one/a', '--machine', 'chat', 'codex'])).toBe(0);
  expect(await main(['providers', 'one/a', '--machine', 'review', 'both'])).toBe(0);
  expect(await main(['providers', 'one/a', '--machine', 'chat', 'both'])).toBe(1);
  expect(await main(['providers', 'one/a', '--machine', 'chat', 'inherit'])).toBe(0);
  vi.stubEnv('BLOCKODILE_RUN', 'test');
  try {
    expect(await main(['providers', 'one/a', '--machine', 'review', 'claude'])).toBe(1);
  } finally {
    vi.unstubAllEnvs();
  }
  expect(JSON.parse(readFileSync(file, 'utf8')).autopilot.providers).toEqual({ review: 'both' });
});

it('edits the same alternate settings file as the engine', async () => {
  const alternate = join(root, 'alternate.json');
  vi.stubEnv('BLOCKODILE_SETTINGS', alternate);
  try {
    expect(await main(['providers', 'one/a', '--machine', 'chat', 'codex'])).toBe(0);
    expect(JSON.parse(readFileSync(alternate, 'utf8')).autopilot.providers.chat).toBe('codex');
    expect(existsSync(join(root, 'home', '.config', 'blockodile', 'settings.json'))).toBe(false);
  } finally {
    vi.unstubAllEnvs();
  }
});

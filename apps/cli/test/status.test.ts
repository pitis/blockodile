import { createHash } from 'node:crypto';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { claudeCode, run } from './rust.js';
import { claudeManaged, engineDir, lockDir, paths, useFakeCli, userDir } from './setup.js';

useFakeCli();

// Never the real system paths: on a Mac where apply ran, status would read them.
const saved = { home: process.env.HOME };
beforeEach(() => {
  process.env.BLOCKODILE_ROOT = mkdtempSync(join(tmpdir(), 'blockodile-status-root-'));
  process.env.HOME = join(process.env.BLOCKODILE_ROOT, 'home');
});
afterEach(() => {
  rmSync(process.env.BLOCKODILE_ROOT!, { recursive: true, force: true });
  delete process.env.BLOCKODILE_ROOT;
  process.env.HOME = saved.home;
});

/** Your ~/.claude/settings.json, as `blockodile apply` merges the hook into it (or `content`). */
function yourSettings(content?: string) {
  const file = join(process.env.HOME!, '.claude/settings.json');
  mkdirSync(dirname(file), { recursive: true });
  const bin = join(userDir(), 'bin/blockodile');
  writeFileSync(file, content ?? JSON.stringify(claudeCode.add({ model: 'opus' }, bin)));
}
/** The Lock's program and yours, `lock` and `yours` their contents. */
function programs(lock: string, yours: string) {
  const root = process.env.BLOCKODILE_ROOT!;
  for (const [at, body] of [
    [join(root, lockDir()), lock],
    [userDir(), yours],
  ] as const) {
    mkdirSync(join(at, 'lib'), { recursive: true });
    writeFileSync(join(at, 'lib/blockodile'), body);
  }
}

const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const text = () => run(['status']).out;
const json = () => JSON.parse(run(['status', '--json']).out) as Record<string, unknown>;
/** Claude Code's managed settings as `apply` writes them: the default policy's. */
const theDefault = () =>
  claudeCode.managed(`${lockDir()}/bin/blockodile`, process.env.BLOCKODILE_ROOT!)[0]!.content;
/** Claude Code's managed settings as `content`, and apply's record of them. */
function appliedAs(content: string, more: object = {}) {
  const root = process.env.BLOCKODILE_ROOT!;
  const settings = claudeManaged(root);
  mkdirSync(dirname(settings), { recursive: true });
  mkdirSync(join(root, lockDir()), { recursive: true });
  writeFileSync(settings, content);
  writeFileSync(
    join(root, lockDir(), 'applied.json'),
    JSON.stringify({ ...more, files: [{ path: settings, sha256: sha(content) }] }),
  );
}

it('prints a summary', () => {
  const shown = text();
  expect(shown).toContain("Policy: the default, plus this Mac's rules");
});

it('--json has only applied, userHook, locked, lockCurrent, agents, hooksLocked, localRules… and agent', () => {
  expect(json()).toEqual({
    agents: expect.any(Array),
    localRules: 0,
    localRulesError: null,
    applied: false,
    userHook: 'missing',
    locked: false,
    lockCurrent: false,
    hooksLocked: false,
    agent: { installed: false },
  });
});

it('your own hook applies: on, missing or turned off by disableAllHooks', () => {
  yourSettings();
  expect(json()).toMatchObject({ userHook: 'on', applied: true, locked: false });
  expect(text()).toContain('Claude Code hook: applied');
  writeFileSync(paths().rules, '{');
  expect(json()).toMatchObject({ userHook: 'on', applied: false });
  rmSync(paths().rules);
  yourSettings('{"hooks":{},"disableAllHooks":true}');
  expect(json()).toMatchObject({ userHook: 'off', applied: false });
  expect(text()).toContain(
    'Claude Code hook: off, disableAllHooks is on in your settings: run "blockodile apply"',
  );
  yourSettings('{"model": "opus",}');
  expect(json()).toMatchObject({ userHook: 'missing', applied: false });
  const shown = text();
  expect(shown).toContain('Claude Code hook: not applied on this machine: run "blockodile apply"');
  expect(shown).not.toContain('sudo');
});

it('says whether the Lock is on and from the build you have', () => {
  appliedAs(theDefault());
  programs('one build', 'another');
  expect(json()).toMatchObject({ locked: true, lockCurrent: false, applied: true });
  expect(text()).toContain('Lock: on, from an older build: run "sudo blockodile apply --lock"');
  programs('the same', 'the same');
  expect(json()).toMatchObject({ locked: true, lockCurrent: true });
  expect(text()).toMatch(/^Lock: on$/m);
});

it('lists the agents it found', () => {
  expect(text()).toMatch(/Agents found: /);
});

it("says whether Claude Code's hook is on this machine as apply writes it: the default's", () => {
  const content = theDefault();
  const settings = claudeManaged(process.env.BLOCKODILE_ROOT!);

  appliedAs(content);
  expect(json()).toMatchObject({ applied: true, hooksLocked: false });
  expect(text()).toContain('Claude Code hook: applied');

  // Settings that aren't the default's, recorded as written: not applied, and apply writes the
  // default's over them.
  appliedAs(content.replace('{', '{"availableModels":["sonnet"],'));
  expect(json()).toMatchObject({ applied: false, hooksLocked: false });
  expect(text()).not.toContain('Hooks: locked');
  // Managed settings that switch hooks off, whoever wrote them (IT's, say): a run's own hook
  // wouldn't run, so hooks are locked.
  for (const left of [
    '{"hooks":{},"allowManagedHooksOnly":true}\n',
    '{"disableAllHooks":true}\n',
  ]) {
    appliedAs(left);
    expect(json()).toMatchObject({ applied: false, hooksLocked: true });
    writeFileSync(settings, left); // not recorded at all
    expect(json()).toMatchObject({ applied: false, hooksLocked: true });
    expect(text()).toContain('Hooks: locked');
  }
  writeFileSync(settings, '{"disableAllHooks":false,"allowManagedHooksOnly":false}\n');
  expect(json()).toMatchObject({ hooksLocked: false });

  writeFileSync(settings, '{"hooks":{},"edited":true}\n'); // changed since apply
  expect(json()).toMatchObject({ applied: false, hooksLocked: false });
  appliedAs(content);
  // The hook would block every action: a rules.json it can't read.
  writeFileSync(paths().rules, '{');
  expect(json()).toMatchObject({ applied: false });
  rmSync(paths().rules);
  expect(json()).toMatchObject({ applied: true });
  rmSync(settings);
  expect(json()).toMatchObject({ applied: false });
  expect(text()).toContain('Claude Code hook: not applied on this machine: run "blockodile apply"');
});

it('says how many local rules this Mac has, and that a broken rules.json blocks everything', () => {
  expect(text()).toContain(`Local rules: 0 (${paths().rules})`);
  writeFileSync(paths().rules, JSON.stringify({ commands: { block: ['curl'], ask: ['npm'] } }));
  expect(text()).toContain('Local rules: 2');
  writeFileSync(paths().rules, '{');
  expect(text()).toContain('Local rules: unreadable, every agent action is blocked until fixed');
});

it("shows the agent's queue below the policy, or that it isn't installed", () => {
  expect(text()).toContain(
    'Agent: not installed (blockodile apply, then blockodile agent install)',
  );
  mkdirSync(engineDir(), { recursive: true });
  const engine = join(engineDir(), 'autopilot.sh');
  writeFileSync(
    engine,
    '#!/bin/sh\n[ "$1" = status ] && echo "ABC-1  running  0.42  writing the export"\n',
  );
  chmodSync(engine, 0o755);
  const shown = text();
  expect(shown).toContain('Policy: the default');
  expect(shown).toContain('Agent:\nABC-1  running  0.42  writing the export');
  expect(json().agent).toEqual({ installed: true });
  writeFileSync(engine, '#!/bin/sh\necho "config.env not trusted" >&2\nexit 1\n');
  const broken = text();
  expect(broken).toContain('Policy: the default');
  expect(broken).toContain("Agent: couldn't be read: config.env not trusted");
});

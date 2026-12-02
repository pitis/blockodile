import { DEFAULT_POLICY } from '@blockodile/core';
import { createHash } from 'node:crypto';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { useFakeCli } from '../../test/setup.js';
import { claudeCode, claudeSettingsPath } from '../agents/claude-code.js';
import { paths } from '../home.js';
import { engineDir, installDir } from './apply.js';
import { statusCommand } from './status.js';

useFakeCli();

// Never the real system paths: on a Mac where apply ran, status would read them.
beforeEach(() => {
  process.env.BLOCKODILE_ROOT = mkdtempSync(join(tmpdir(), 'blockodile-status-root-'));
});
afterEach(() => {
  rmSync(process.env.BLOCKODILE_ROOT!, { recursive: true, force: true });
  delete process.env.BLOCKODILE_ROOT;
});

const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const text = async () => {
  const out: string[] = [];
  await statusCommand([], { write: (s) => void out.push(s) });
  return out.join('');
};
const json = async () => {
  const out: string[] = [];
  await statusCommand(['--json'], { write: (s) => void out.push(s) });
  return JSON.parse(out.join('')) as Record<string, unknown>;
};
/** Claude Code's managed settings as `apply` writes them: the default policy's. */
const theDefault = () =>
  claudeCode.managedFiles(
    DEFAULT_POLICY,
    `${installDir()}/bin/blockodile`,
    process.env.BLOCKODILE_ROOT!,
  )[0]!.content;
/** Claude Code's managed settings as `content`, and apply's record of them. */
function appliedAs(content: string, more: object = {}) {
  const root = process.env.BLOCKODILE_ROOT!;
  const settings = claudeSettingsPath(root);
  mkdirSync(dirname(settings), { recursive: true });
  mkdirSync(join(root, installDir()), { recursive: true });
  writeFileSync(settings, content);
  writeFileSync(
    join(root, installDir(), 'applied.json'),
    JSON.stringify({ ...more, files: [{ path: settings, sha256: sha(content) }] }),
  );
}

it('prints a summary', async () => {
  const shown = await text();
  expect(shown).toContain("Policy: the default, plus this Mac's rules");
});

it('--json has only applied, agents, hooksLocked, localRulesError, localRules and agent', async () => {
  expect(await json()).toEqual({
    agents: expect.any(Array),
    localRules: 0,
    localRulesError: null,
    applied: false,
    hooksLocked: false,
    agent: { installed: false },
  });
});

it('lists the agents it found', async () => {
  expect(await text()).toMatch(/Agents found: /);
});

it("says whether Claude Code's hook is on this machine as apply writes it: the default's", async () => {
  const content = theDefault();
  const settings = claudeSettingsPath(process.env.BLOCKODILE_ROOT!);

  appliedAs(content);
  expect(await json()).toMatchObject({ applied: true, hooksLocked: false });
  expect(await text()).toContain('Claude Code hook: applied');

  // Settings that aren't the default's, recorded as written (hooks locked, other knobs): not
  // applied, and apply writes the default's over them.
  for (const left of [
    '{"hooks":{},"allowManagedHooksOnly":true}\n',
    content.replace('{', '{"availableModels":["sonnet"],'),
  ]) {
    appliedAs(left);
    expect(await json()).toMatchObject({ applied: false, hooksLocked: false });
    expect(await text()).not.toContain('Hooks: locked');
  }

  writeFileSync(settings, '{"hooks":{},"edited":true}\n'); // changed since apply
  expect(await json()).toMatchObject({ applied: false, hooksLocked: false });
  appliedAs(content);
  // The hook would block every action: a rules.json it can't read.
  writeFileSync(paths().rules, '{');
  expect(await json()).toMatchObject({ applied: false });
  rmSync(paths().rules);
  expect(await json()).toMatchObject({ applied: true });
  rmSync(settings);
  expect(await json()).toMatchObject({ applied: false });
  expect(await text()).toContain(
    'Claude Code hook: not applied on this machine: run "sudo blockodile apply"',
  );
});

it('says how many local rules this Mac has, and that a broken rules.json blocks everything', async () => {
  const run = async () => {
    const out: string[] = [];
    await statusCommand([], { write: (s) => void out.push(s) });
    return out.join('');
  };
  expect(await run()).toContain(`Local rules: 0 (${paths().rules})`);
  writeFileSync(paths().rules, JSON.stringify({ commands: { block: ['curl'], ask: ['npm'] } }));
  expect(await run()).toContain('Local rules: 2');
  writeFileSync(paths().rules, '{');
  expect(await run()).toContain(
    'Local rules: unreadable, every agent action is blocked until fixed',
  );
});

it("shows the agent's queue below the policy, or that it isn't installed", async () => {
  expect(await text()).toContain(
    'Agent: not installed (sudo blockodile apply, then blockodile agent install)',
  );
  mkdirSync(engineDir(), { recursive: true });
  const engine = join(engineDir(), 'autopilot.sh');
  writeFileSync(
    engine,
    '#!/bin/sh\n[ "$1" = status ] && echo "ABC-1  running  0.42  writing the export"\n',
  );
  chmodSync(engine, 0o755);
  const shown = await text();
  expect(shown).toContain('Policy: the default');
  expect(shown).toContain('Agent:\nABC-1  running  0.42  writing the export');
  expect((await json()).agent).toEqual({ installed: true });
  writeFileSync(engine, '#!/bin/sh\necho "config.env not trusted" >&2\nexit 1\n');
  const broken = await text();
  expect(broken).toContain('Policy: the default');
  expect(broken).toContain("Agent: couldn't be read: config.env not trusted");
});

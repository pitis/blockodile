import { describe, expect, it } from 'vitest';
import {
  DEFAULT_POLICY,
  evaluateCommand,
  evaluateCommandSegments,
  evaluateFileName,
  evaluateMcp,
  evaluateModel,
  evaluateSecrets,
  evaluateSite,
  isRuleAsk,
  isRunTimeWord,
  parsePolicy,
  policyOutputSchema,
  policySchema,
  RUN_TIME_WORD,
  RUN_TIME_WORDS,
  type Policy,
  type Verdict,
} from './policy.js';

const withAgents = (agents: Partial<Policy['agents']>): Policy => ({
  ...DEFAULT_POLICY,
  agents: { ...DEFAULT_POLICY.agents, ...agents },
});

describe('DEFAULT_POLICY', () => {
  it('is the open policy', () => {
    expect(DEFAULT_POLICY).toEqual({
      version: 1,
      sites: { approved: [], blockOtherAi: false },
      agents: {
        models: [],
        mcp: { allow: [], block: [] },
        commands: { block: [], ask: [] },
        noBypass: false,
        lockHooks: false,
        protectedFiles: [],
        unattended: { ask: 'block' },
      },
      secrets: { action: 'block' },
    });
  });
});

describe('DEFAULT_POLICY is shared', () => {
  it('is frozen all the way down', () => {
    expect(Object.isFrozen(DEFAULT_POLICY)).toBe(true);
    expect(Object.isFrozen(DEFAULT_POLICY.agents.mcp)).toBe(true);
    expect(() => DEFAULT_POLICY.agents.commands.block.push('rm')).toThrow(TypeError);
    expect(DEFAULT_POLICY.agents.commands.block).toEqual([]);
  });
});

describe('policyOutputSchema', () => {
  it('is the plain shape the normalising schema ends in', () => {
    expect(policyOutputSchema.parse(DEFAULT_POLICY)).toEqual(DEFAULT_POLICY);
    expect(policySchema.parse(DEFAULT_POLICY)).toEqual(DEFAULT_POLICY);
    // No transforms: what it reads is what it returns.
    const raw = { ...DEFAULT_POLICY, sites: { approved: ['HTTPS://X.com/a'], blockOtherAi: true } };
    expect(policyOutputSchema.parse(raw).sites.approved).toEqual(['HTTPS://X.com/a']);
  });
});

describe('parsePolicy unknown keys', () => {
  it('refuses a typo with the path of the key', () => {
    const r = parsePolicy({
      ...DEFAULT_POLICY,
      sites: { aproved: ['claude.ai'], approved: [], blockOtherAi: true },
    });
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.issues).toEqual([{ path: 'sites.aproved', message: 'Unknown key' }]);
  });

  it('refuses one at the top level and deep down', () => {
    const r = parsePolicy({
      ...withAgents({ mcp: { allow: [], block: [], bloc: [] } as never }),
      extra: true,
    });
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.issues.map((i) => i.path).sort()).toEqual(['agents.mcp.bloc', 'extra']);
  });
});

describe('parsePolicy', () => {
  it('normalises and dedupes sites', () => {
    const r = parsePolicy({
      ...DEFAULT_POLICY,
      sites: {
        approved: ['https://ChatGPT.com/c/1', 'chatgpt.com', '*.claude.ai'],
        blockOtherAi: false,
      },
    });
    expect(r.ok && r.policy.sites.approved).toEqual(['chatgpt.com', 'claude.ai']);
  });

  it('reports a bad site with its path', () => {
    const r = parsePolicy({
      ...DEFAULT_POLICY,
      sites: { approved: ['nope nope'], blockOtherAi: false },
    });
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.issues.map((i) => i.path)).toContain('sites.approved.0');
  });

  it('drops blank sites, so a trailing newline or an emptied field still saves', () => {
    const approved = (list: string[]) =>
      parsePolicy({ ...DEFAULT_POLICY, sites: { approved: list, blockOtherAi: false } });
    expect(approved(['chatgpt.com', '', '  '])).toMatchObject({
      ok: true,
      policy: { sites: { approved: ['chatgpt.com'] } },
    });
    expect(approved([''])).toMatchObject({ ok: true, policy: { sites: { approved: [] } } });
    const bad = approved(['not a host!']);
    expect(bad.ok).toBe(false);
    if (!bad.ok) expect(bad.issues.map((i) => i.path)).toEqual(['sites.approved.0']);
  });

  it('cleans command rules', () => {
    const r = parsePolicy(
      withAgents({
        commands: { block: ['  git   push  --force ', 'git push --force', ''], ask: [] },
      }),
    );
    expect(r.ok && r.policy.agents.commands.block).toEqual(['git push --force']);
  });
});

describe('parsePolicy secrets.action', () => {
  const withAction = (action: string) => ({ ...DEFAULT_POLICY, secrets: { action } });
  it('accepts off', () => {
    const r = parsePolicy(withAction('off'));
    expect(r.ok && r.policy.secrets.action).toBe('off');
  });
  it('rejects an unknown action', () => {
    const r = parsePolicy(withAction('nope'));
    expect(r.ok).toBe(false);
    if (!r.ok) expect(r.issues.map((i) => i.path)).toContain('secrets.action');
  });
});

describe('evaluateCommand', () => {
  const policy = withAgents({ commands: { block: ['git push --force'], ask: [] } });
  const blocked = { decision: 'block', rule: 'git push --force' };

  it('blocks across whitespace and chained commands', () => {
    expect(evaluateCommand(policy, 'git  push\t--force origin')).toEqual(blocked);
    expect(evaluateCommand(policy, 'npm test && git push --force').decision).toBe('block');
  });
  it('matches whole tokens only', () => {
    expect(evaluateCommand(policy, 'git push --force-with-lease').decision).toBe('allow');
  });
  it('does not parse quoting (shortcut: pins today behaviour)', () => {
    expect(evaluateCommand(policy, 'echo "git push --force"').decision).toBe('allow');
  });
  it.each([
    'echo hi\ngit push --force',
    'git push --force &',
    'sleep 1 & git push --force',
    '(git push --force)',
    '{ git push --force; }',
    'sudo git push --force',
    'sudo -E git push --force',
    'GIT_TRACE=1 git push --force',
    'env FOO=1 git push --force',
    '/usr/bin/git push --force',
  ])('blocks the trivial bypass %j', (cmd) => {
    expect(evaluateCommand(policy, cmd)).toEqual(blocked);
  });
  it.each([
    '/usr/bin/env git push --force',
    '/usr/bin/sudo git push --force',
    'sudo -u root git push --force',
    'sudo -E -u root git push --force',
    'nice -n 10 git push --force',
    'env -i git push --force',
    'env -u HOME git push --force',
    'exec -a x git push --force',
    'time -p git push --force',
    'sudo -- git push --force',
    'if x; then git push --force; fi',
    'for i in 1; do git push --force; done',
    'while true; do git push --force; done',
    '! git push --force',
  ])('blocks wrapper/keyword bypass %j', (cmd) => {
    expect(evaluateCommand(policy, cmd)).toEqual(blocked);
  });
  it.each([
    'doas git push --force',
    'setsid git push --force',
    'unbuffer git push --force',
    'noglob git push --force',
    'nocorrect git push --force',
    '- git push --force',
    'coproc git push --force',
    'builtin command git push --force',
    'repeat 3 git push --force',
  ])('unwraps every name in COMMAND_WRAPPERS %j', (cmd) => {
    expect(evaluateCommand(policy, cmd)).toEqual(blocked);
  });
  it('does not strip keywords that are arguments', () => {
    expect(evaluateCommand(policy, 'git log --grep then').decision).toBe('allow');
  });
  it('does not parse bash -c strings (shortcut: pins today behaviour)', () => {
    expect(evaluateCommand(policy, 'bash -c "git push --force"').decision).toBe('allow');
  });
  it('matches rules that themselves start with a wrapper or a path', () => {
    const sudoRule = withAgents({ commands: { block: ['sudo rm -rf'], ask: [] } });
    expect(evaluateCommand(sudoRule, 'sudo rm -rf /').decision).toBe('block');
    expect(evaluateCommand(sudoRule, 'rm -rf build').decision).toBe('allow');
    const pathRule = withAgents({ commands: { block: ['/usr/bin/git push'], ask: [] } });
    expect(evaluateCommand(pathRule, '/usr/bin/git push origin').decision).toBe('block');
  });
  it('block beats ask', () => {
    const both = withAgents({ commands: { block: ['rm -rf'], ask: ['rm'] } });
    expect(evaluateCommand(both, 'rm -rf /tmp/x').decision).toBe('block');
    expect(evaluateCommand(both, 'rm file').decision).toBe('ask');
  });
});

describe('evaluateMcp', () => {
  it('blocks listed servers', () => {
    const p = withAgents({ mcp: { allow: [], block: ['evil'] } });
    expect(evaluateMcp(p, 'evil')).toEqual({ decision: 'block', rule: 'mcp.block' });
    expect(evaluateMcp(p, 'github').decision).toBe('allow');
  });
  it('blocks what an allowlist leaves out', () => {
    const p = withAgents({ mcp: { allow: ['github'], block: [] } });
    expect(evaluateMcp(p, 'linear')).toEqual({ decision: 'block', rule: 'mcp.allow' });
    expect(evaluateMcp(p, 'GitHub').decision).toBe('allow');
  });
});

describe('evaluateModel', () => {
  it('matches a case-insensitive prefix', () => {
    const p = withAgents({ models: ['claude-opus'] });
    expect(evaluateModel(p, 'Claude-Opus-5-5').decision).toBe('allow');
    expect(evaluateModel(p, 'gpt-6')).toEqual({ decision: 'block', rule: 'agents.models' });
    expect(evaluateModel(withAgents({ models: [] }), 'gpt-6').decision).toBe('allow');
  });
});

describe('evaluateSite', () => {
  const policy: Policy = {
    ...DEFAULT_POLICY,
    sites: { approved: ['claude.ai'], blockOtherAi: true },
  };
  it('blocks other known AI hosts', () => {
    expect(evaluateSite(policy, 'claude.ai').decision).toBe('allow');
    expect(evaluateSite(policy, 'chatgpt.com')).toEqual({
      decision: 'block',
      rule: 'sites.blockOtherAi',
    });
    expect(evaluateSite(policy, 'github.com').decision).toBe('allow');
  });
  it('allows everything when blockOtherAi is off', () => {
    const off = { ...policy, sites: { ...policy.sites, blockOtherAi: false } };
    expect(evaluateSite(off, 'chatgpt.com').decision).toBe('allow');
  });
  it('blocks a fully-qualified host with a trailing dot', () => {
    expect(evaluateSite(policy, 'chatgpt.com.').decision).toBe('block');
  });
});

describe('evaluateSecrets', () => {
  const key = 'sk_' + 'live_' + 'a'.repeat(24);
  const withSecrets = (action: 'block' | 'warn' | 'off'): Policy => ({
    ...DEFAULT_POLICY,
    secrets: { action },
  });
  it('blocks by default', () => {
    expect(evaluateSecrets(DEFAULT_POLICY, 'key ' + key)).toEqual({
      decision: 'block',
      rule: 'secrets:stripe-live-key',
      types: ['stripe-live-key'],
    });
  });
  it('warns when configured', () => {
    expect(evaluateSecrets(withSecrets('warn'), key)).toEqual({
      decision: 'warn',
      rule: 'secrets:stripe-live-key',
      types: ['stripe-live-key'],
    });
  });
  it('allows when off', () => {
    const v = evaluateSecrets(withSecrets('off'), key);
    expect(v).toEqual({ decision: 'allow', rule: null, types: ['stripe-live-key'] });
  });
  it('lists distinct types in first-occurrence order and names the first', () => {
    const gh = 'gh' + 'p_' + 'a'.repeat(36);
    expect(evaluateSecrets(DEFAULT_POLICY, [gh, key, gh].join(' '))).toEqual({
      decision: 'block',
      rule: 'secrets:github-token',
      types: ['github-token', 'stripe-live-key'],
    });
  });
  it('allows text without secrets', () => {
    expect(evaluateSecrets(DEFAULT_POLICY, 'hello')).toEqual({
      decision: 'allow',
      rule: null,
      types: [],
    });
  });
});

describe('evaluateCommandSegments', () => {
  const policy = withAgents({ commands: { block: ['git push --force'], ask: [] } });
  it('matches pre-split segments, through unwrap', () => {
    expect(evaluateCommandSegments(policy, [['git', 'push', '--force']]).decision).toBe('block');
    expect(
      evaluateCommandSegments(policy, [['sudo', '-u', 'x', 'git', 'push', '--force']]).decision,
    ).toBe('block');
    expect(evaluateCommandSegments(policy, [['git', 'status']]).decision).toBe('allow');
  });
  it('tells an ask rule given as written from an ask that rests on a run-time word', () => {
    const p = withAgents({ commands: { block: ['git push --force'], ask: ['npm publish'] } });
    const W = RUN_TIME_WORD;
    expect(isRuleAsk(p, [['npm', 'publish']])).toBe(true);
    expect(isRuleAsk(p, [['sudo', 'npm', 'publish']])).toBe(true);
    expect(isRuleAsk(p, [[W, 'publish']])).toBe(false); // $X publish
    expect(isRuleAsk(p, [[W, 'push', '--force']])).toBe(false); // a masked block rule
    // A masked block rule beside a written ask rule: the block rule may be what runs.
    expect(
      isRuleAsk(p, [
        ['npm', 'publish'],
        [W, 'push', '--force'],
      ]),
    ).toBe(false);
    expect(isRuleAsk(p, [['git', 'status']])).toBe(false);
  });
  it('asks when a rule matches only through run-time words, and still blocks a literal match', () => {
    const W = RUN_TIME_WORD;
    const ask = { decision: 'ask', rule: 'git push --force' };
    const decide = (seg: string[]) => evaluateCommandSegments(policy, [seg]);
    expect(decide(['git', W, '--force'])).toEqual(ask); // git $(echo push) --force
    expect(decide([W, 'push', '--force'])).toEqual(ask); // $CMD push --force
    expect(decide([W, 'git', 'push', '--force'])).toEqual(ask); // $SUDO git push --force
    expect(decide(['sudo', W, 'git', 'push', '--force'])).toEqual(ask);
    expect(decide(['git', 'commit', '-m', W]).decision).toBe('allow');
    expect(decide(['cd', W]).decision).toBe('allow');
    expect(decide(['git', 'push', '--force', W])).toEqual({ ...ask, decision: 'block' });
  });
  it('lets an unquoted run-time word stand for any number of words, and still only ask', () => {
    const WS = RUN_TIME_WORDS;
    const ask = { decision: 'ask', rule: 'git push --force' };
    const decide = (seg: string[], p = policy) => evaluateCommandSegments(p, [seg]);
    expect(decide([WS])).toEqual(ask); // $CMD
    expect(decide(['git', WS])).toEqual(ask); // git $ARGS
    expect(decide(['git', WS, '--force'])).toEqual(ask);
    expect(decide(['git', 'commit', WS]).decision).toBe('allow');
    expect(decide([RUN_TIME_WORD]).decision).toBe('allow'); // "$CMD": one word
    const oneWord = withAgents({ commands: { block: ['reboot'], ask: [] } });
    expect(decide([RUN_TIME_WORD], oneWord)).toEqual({ decision: 'ask', rule: 'reboot' });
  });
  it('blocks when a run-time word is written exactly as the rule token', () => {
    // The parser writes a run-time word as its sentinel followed by the text as written.
    const glob = withAgents({ commands: { block: ['rm -rf *'], ask: [] } });
    const decide = (seg: string[]) => evaluateCommandSegments(glob, [seg]);
    expect(decide(['rm', '-rf', `${RUN_TIME_WORDS}*`])).toEqual({
      decision: 'block',
      rule: 'rm -rf *',
    });
    expect(decide(['rm', '-rf', `${RUN_TIME_WORDS}*.ts`]).decision).toBe('ask');
    expect(isRunTimeWord(`${RUN_TIME_WORD}"$X"`)).toBe(true);
    expect(isRunTimeWord('git')).toBe(false);
  });
  it('never takes a run-time word for a wrapper or reduces it to a basename', () => {
    // `$D/$X push --force`: the basename `$X` must not become a literal program word.
    expect(
      evaluateCommandSegments(policy, [[`${RUN_TIME_WORDS}$D/$X`, 'push', '--force']]),
    ).toEqual({ decision: 'ask', rule: 'git push --force' });
    expect(
      evaluateCommandSegments(policy, [[`${RUN_TIME_WORDS}$D/sudo*`, 'git', 'push', '--force']])
        .decision,
    ).toBe('ask');
  });
});

describe('protectedFiles and unattended', () => {
  it('fill defaults for a stored policy that lacks them', () => {
    const { models, mcp, commands, noBypass, lockHooks } = DEFAULT_POLICY.agents;
    const old = { models, mcp, commands, noBypass, lockHooks };
    const stored = { ...DEFAULT_POLICY, agents: old };
    expect(policyOutputSchema.parse(stored)).toEqual(DEFAULT_POLICY);
    expect(policySchema.parse(stored)).toEqual(DEFAULT_POLICY);
  });
  it('trims, drops blanks and dedupes protectedFiles', () => {
    const r = parsePolicy({
      ...DEFAULT_POLICY,
      agents: { ...DEFAULT_POLICY.agents, protectedFiles: [' .env ', '', '.env', '~/my dir/**'] },
    });
    expect(r.ok && r.policy.agents.protectedFiles).toEqual(['.env', '~/my dir/**']);
  });
});

describe('Verdict', () => {
  it('names a rule exactly when it is not an allow', () => {
    const block: Verdict = { decision: 'block', rule: 'git push --force' };
    // @ts-expect-error: a block names the rule that decided it
    const nameless: Verdict = { decision: 'block', rule: null };
    // @ts-expect-error: an allow names no rule
    const named: Verdict = { decision: 'allow', rule: 'x' };
    expect([block, nameless, named].map((v) => v.decision)).toEqual(['block', 'block', 'allow']);
  });
});

describe('evaluateFileName', () => {
  const protect = (...protectedFiles: string[]) => withAgents({ protectedFiles });
  it('blocks a protected name, whatever its case', () => {
    expect(evaluateFileName(protect('.env'), '.env')).toEqual({
      decision: 'block',
      rule: 'files:.env',
    });
    expect(evaluateFileName(protect('.env'), '.ENV').decision).toBe('block');
  });
  it('matches a glob against the bare name', () => {
    expect(evaluateFileName(protect('*.pem'), 'id.pem').decision).toBe('block');
  });
  it('allows any other name', () => {
    expect(evaluateFileName(protect('.env'), 'notes.txt')).toEqual({
      decision: 'allow',
      rule: null,
    });
  });
  it('matches a pattern for any folder against the bare name', () => {
    expect(evaluateFileName(protect('**/*.pem'), 'key.pem')).toEqual({
      decision: 'block',
      rule: 'files:**/*.pem',
    });
    expect(evaluateFileName(protect('**/.env'), '.env').decision).toBe('block');
    expect(evaluateFileName(protect('./.env'), '.env').decision).toBe('block');
  });
  it('a pattern that needs a folder matches no bare name: an upload has none', () => {
    const verdict = (p: string, name: string) => evaluateFileName(protect(p), name).decision;
    expect(verdict('config/master.key', 'master.key')).toBe('allow');
    expect(verdict('~/.ssh/', '.ssh')).toBe('allow');
    expect(verdict('/etc/passwd', 'passwd')).toBe('allow');
    expect(verdict('*/.env', '.env')).toBe('allow');
    expect(evaluateFileName(DEFAULT_POLICY, '.blockodile').decision).toBe('allow');
  });
});

import { describe, expect, it } from 'vitest';
import {
  DEFAULT_POLICY,
  evaluateCommandSegments,
  evaluateMcp,
  evaluateModel,
  evaluateSecrets,
  isRuleAsk,
  parseCommand,
  RUN_TIME_WORD,
  RUN_TIME_WORDS,
  type Policy,
} from './rust.js';

const withAgents = (agents: Partial<Policy['agents']>): Policy => ({
  ...DEFAULT_POLICY,
  agents: { ...DEFAULT_POLICY.agents, ...agents },
});

/** A command as the hook reads it, judged by its rules alone. */
const evaluateCommand = (policy: Policy, command: string) => {
  const parsed = parseCommand(command);
  if ('unparsable' in parsed) throw new Error(parsed.unparsable);
  return evaluateCommandSegments(policy, parsed.segments);
};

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
  it('a quoted command is text', () => {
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
  it('reads what bash -c runs', () => {
    expect(evaluateCommand(policy, 'bash -c "git push --force"')).toEqual(blocked);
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
    });
  });
  it('warns when configured', () => {
    expect(evaluateSecrets(withSecrets('warn'), key)).toEqual({
      decision: 'warn',
      rule: 'secrets:stripe-live-key',
    });
  });
  it('allows when off', () => {
    const v = evaluateSecrets(withSecrets('off'), key);
    expect(v).toEqual({ decision: 'allow', rule: null });
  });
  it('names the first', () => {
    const gh = 'gh' + 'p_' + 'a'.repeat(36);
    expect(evaluateSecrets(DEFAULT_POLICY, [gh, key, gh].join(' '))).toEqual({
      decision: 'block',
      rule: 'secrets:github-token',
    });
  });
  it('allows text without secrets', () => {
    expect(evaluateSecrets(DEFAULT_POLICY, 'hello')).toEqual({
      decision: 'allow',
      rule: null,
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

import { describe, expect, it } from 'vitest';
import { fileMatches } from './files.js';
import { DEFAULT_POLICY, evaluateFile } from './policy.js';

const m = (p: string, path: string, home = '/Users/dev') => fileMatches(p, path, home);

describe('fileMatches', () => {
  it('a bare name matches the base name', () => {
    expect(m('.env', '/r/app/.env')).toBe(true);
    expect(m('.env', '/r/app/.envrc')).toBe(false);
    expect(m('.env.*', '/r/.env.local')).toBe(true);
  });
  it('~ is home, ** crosses folders, * does not', () => {
    expect(m('~/.ssh/**', '/Users/dev/.ssh/id_ed25519')).toBe(true);
    expect(m('/etc/*.conf', '/etc/a.conf')).toBe(true);
    expect(m('/etc/*.conf', '/etc/x/a.conf')).toBe(false);
    expect(m('**/secrets/*', '/r/a/b/secrets/k')).toBe(true);
  });
  it('**/ also matches no folder', () => {
    expect(m('**/secrets/*', 'secrets/k')).toBe(true);
    expect(m('**/secrets/*', '/secrets/k')).toBe(true);
  });
  it('matches case-insensitively', () => {
    expect(m('.env', '/r/.ENV')).toBe(true);
    expect(m('.env.*', '/r/.Env.Local')).toBe(true);
    expect(m('~/.ssh/**', '/Users/dev/.SSH/id_rsa')).toBe(true);
  });
  it('does not backtrack on repeated **/', () => {
    const long = `/${'a/'.repeat(200)}y`;
    const t = performance.now();
    expect(m('**/**/**/x', long)).toBe(false);
    expect(performance.now() - t).toBeLessThan(50);
    expect(m('**/**/**/x', '/a/b/x')).toBe(true);
  });
  it('a trailing / protects the folder', () => {
    expect(m('~/.aws/', '/Users/dev/.aws/credentials')).toBe(true);
  });
  it('a folder pattern also matches the folder itself, not its parent', () => {
    expect(m('~/.ssh/**', '/Users/dev/.ssh')).toBe(true);
    expect(m('~/.aws/', '/Users/dev/.aws')).toBe(true);
    expect(m('~/.ssh/**', '/Users/dev/.SSH')).toBe(true);
    expect(m('~/.ssh/**', '/Users/dev')).toBe(false);
    expect(m('~/.ssh/**', '/Users/dev/.sshx')).toBe(false);
  });
  it('a relative pattern with a / matches as a path suffix at any depth', () => {
    expect(m('config/master.key', '/repo/config/master.key')).toBe(true);
    expect(m('config/master.key', '/repo/a/config/master.key')).toBe(true);
    expect(m('./config/master.key', '/repo/config/master.key')).toBe(true);
    expect(m('secrets/', '/repo/secrets/k')).toBe(true);
    expect(m('config/master.key', '/repo/other/master.key')).toBe(false);
    expect(m('config/master.key', '/repo/myconfig/master.key')).toBe(false);
  });
  it('a relative path is matched as given', () => {
    expect(m('.env', '.env')).toBe(true);
    expect(m('~/.ssh/**', '.ssh/id')).toBe(false);
  });
});

describe('evaluateFile', () => {
  it("always protects the CLI's folder", () => {
    expect(evaluateFile(DEFAULT_POLICY, '/Users/dev/.blockodile/rules.json', '/Users/dev')).toEqual(
      {
        decision: 'block',
        rule: 'files:~/.blockodile/**',
      },
    );
  });
  it('blocks a listed pattern with its rule', () => {
    const policy = {
      ...DEFAULT_POLICY,
      agents: { ...DEFAULT_POLICY.agents, protectedFiles: ['.env'] },
    };
    expect(evaluateFile(policy, '/r/.env', '/h')).toEqual({
      decision: 'block',
      rule: 'files:.env',
    });
    expect(evaluateFile(policy, '/r/a.ts', '/h').decision).toBe('allow');
  });
});

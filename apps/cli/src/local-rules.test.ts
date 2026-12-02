import { DEFAULT_POLICY } from '@blockodile/core';
import { readFileSync, writeFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { useFakeCli } from '../test/setup.js';
import { paths } from './home.js';
import { readLocalRules, withLocal } from './local-rules.js';

useFakeCli();

const write = (text: string) => writeFileSync(paths().rules, text);

describe("this Mac's rules file", () => {
  it('is none without a file, or with no rules in it', () => {
    expect(readLocalRules()).toBeNull();
    write('{"commands": {"block": []}}');
    expect(readLocalRules()).toBeNull();
  });

  it('throws on a file that is not JSON, a typo, or a loosening key', () => {
    write('{"commands": ');
    expect(() => readLocalRules()).toThrow(/not valid JSON/);
    write('{"comands": {"block": ["rm"]}}');
    expect(() => readLocalRules()).toThrow(/comands: Unrecognized key/);
    // An allow list would loosen the policy's: not a key it has.
    write('{"mcp": {"allow": ["x"]}}');
    expect(() => readLocalRules()).toThrow(/mcp\.allow/);
    write('{"protectedFiles": "~/.ssh"}');
    expect(() => readLocalRules()).toThrow(/protectedFiles/);
  });

  it('accepts and refuses the cases the desktop window reads too', () => {
    // apps/desktop/src/rules.rs reads the same file: the window says the hook blocks exactly when it does.
    const cases = JSON.parse(
      readFileSync(new URL('../test/fixtures/local-rules-cases.json', import.meta.url), 'utf8'),
    ) as { accept: string[]; refuse: string[] };
    for (const text of cases.accept) {
      write(text);
      expect(() => readLocalRules(), text).not.toThrow();
    }
    for (const text of cases.refuse) {
      write(text);
      expect(() => readLocalRules(), text).toThrow();
    }
  });

  it("adds its rules to the policy's, normalised and once each", () => {
    const policy = structuredClone(DEFAULT_POLICY);
    policy.agents.commands.block = ['git push --force'];
    policy.agents.mcp.allow = ['github'];
    const merged = withLocal(policy, {
      commands: { block: ['  rm   -rf ', 'git push --force'], ask: ['curl'] },
      mcp: { block: ['github'] },
      protectedFiles: ['~/.aws/**'],
    });
    expect(merged.agents.commands).toEqual({
      block: ['git push --force', 'rm -rf'],
      ask: ['curl'],
    });
    expect(merged.agents.mcp).toEqual({ allow: ['github'], block: ['github'] });
    expect(merged.agents.protectedFiles).toEqual(['~/.aws/**']);
  });
});

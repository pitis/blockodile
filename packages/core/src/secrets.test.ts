import { describe, expect, it } from 'vitest';
import * as core from './index.js';
import { findSecrets, redact, redactWithin, type SecretType } from './secrets.js';
import { fastestMs } from './timing.test-helper.js';

// Built by concatenation so no secret-shaped literal exists in the repo.
const fixtures: Record<SecretType, string> = {
  'aws-access-key': 'AK' + 'IA' + 'A'.repeat(16),
  'github-token': 'gh' + 'p_' + 'a'.repeat(36),
  'stripe-live-key': 'sk_' + 'live_' + 'a'.repeat(24),
  'slack-token': 'xo' + 'xb-' + '1234567890' + 'abc',
  'anthropic-key': 'sk-' + 'ant-' + 'a'.repeat(30),
  'openai-key': 'sk-' + 'proj-' + 'a'.repeat(30),
  'google-api-key': 'AI' + 'za' + 'a'.repeat(35),
  'private-key': '-----' + 'BEGIN RSA PRIVATE ' + 'KEY-----',
  jwt: 'ey' + 'J' + 'a'.repeat(12) + '.ey' + 'J' + 'b'.repeat(12) + '.' + 'c'.repeat(12),
};

describe('findSecrets', () => {
  for (const [type, value] of Object.entries(fixtures)) {
    it(`detects ${type} with its span`, () => {
      const text = 'here is ' + value + ' ok';
      // A footer-less private key runs to the end of the text.
      const end = type === 'private-key' ? text.length : 8 + value.length;
      expect(findSecrets(text)).toEqual([{ type, start: 8, end }]);
    });
  }

  it('ignores words that merely contain sk-', () => {
    expect(findSecrets('risk-assessment task-1234567890123456789012')).toEqual([]);
  });

  it('reports an Anthropic key once, not also as OpenAI', () => {
    const m = findSecrets(fixtures['anthropic-key']);
    expect(m).toHaveLength(1);
    expect(m[0]?.type).toBe('anthropic-key');
  });

  it('returns matches sorted by start', () => {
    const text = fixtures.jwt + ' ' + fixtures['aws-access-key'];
    expect(findSecrets(text).map((m) => m.type)).toEqual(['jwt', 'aws-access-key']);
  });
});

describe('private key blocks', () => {
  const head = '-----' + 'BEGIN RSA PRIVATE ' + 'KEY-----';
  const foot = '-----' + 'END RSA PRIVATE ' + 'KEY-----';
  const body = [
    'MIIEowIBAAKCAQEA' + 'x'.repeat(20),
    'q1w2e3r4t5y6u7i8o9p0' + 'z'.repeat(8),
    'Zm9vYmFy' + 'k'.repeat(12),
  ];

  it('matches header through footer and redacts the body', () => {
    const block = [head, ...body, foot].join('\n');
    const text = 'before\n' + block + '\nafter';
    expect(findSecrets(text)).toEqual([{ type: 'private-key', start: 7, end: 7 + block.length }]);
    const out = redact(text);
    expect(out).toBe('before\n[REDACTED:private-key]\nafter');
    expect(findSecrets(out)).toEqual([]);
  });

  it('runs to the end of the text when there is no footer', () => {
    const text = 'before\n' + [head, ...body].join('\n');
    const m = findSecrets(text);
    expect(m).toHaveLength(1);
    expect(m[0]?.end).toBe(text.length);
    const out = redact(text);
    expect(out).toBe('before\n[REDACTED:private-key]');
    for (const line of body) expect(out).not.toContain(line);
  });
});

describe('other PEM private keys', () => {
  it('redacts an ENCRYPTED PRIVATE KEY block and a bare PKCS#8 one', () => {
    for (const label of ['ENCRYPTED PRIVATE ', 'PRIVATE ']) {
      const body = 'MIIFHDBOBgkqhkiG9w0BBQ0w' + 'Q'.repeat(20);
      const text =
        'a\n-----' +
        'BEGIN ' +
        label +
        'KEY-----\n' +
        body +
        '\n-----' +
        'END ' +
        label +
        'KEY-----\nz';
      expect(redact(text)).toBe('a\n[REDACTED:private-key]\nz');
    }
  });
});

describe('redact windowing', () => {
  const aws = fixtures['aws-access-key'];
  const stripe = fixtures['stripe-live-key'];

  it('does not create a match by cutting mid-word', () => {
    const x = 'x' + aws + ' ' + 'y'.repeat(78) + ' ' + stripe + ' ' + 'z'.repeat(400);
    const out = redact(x);
    expect(findSecrets(out)).toEqual([]);
    expect(out.length).toBeLessThanOrEqual(300);
  });

  it('holds for every fixture word-prefixed with the distance to the cut varied', () => {
    for (const value of Object.values(fixtures)) {
      for (let gap = 60; gap <= 90; gap++) {
        const x = ' x' + value + ' ' + 'y'.repeat(gap) + ' ' + stripe + ' ' + 'z'.repeat(400);
        const out = redact(x);
        expect(findSecrets(out)).toEqual([]);
        expect(out.length).toBeLessThanOrEqual(300);
      }
    }
  });
});

describe('redact', () => {
  it('replaces a secret with a typed marker', () => {
    expect(redact('token ' + fixtures['stripe-live-key'] + ' end')).toBe(
      'token [REDACTED:stripe-live-key] end',
    );
  });

  it('windows long text around the first marker', () => {
    const text = 'a'.repeat(600) + ' ' + fixtures['stripe-live-key'] + ' ' + 'b'.repeat(373);
    const out = redact(text);
    expect(out.length).toBeLessThanOrEqual(300);
    expect(out).toContain('[REDACTED:');
    expect(out.startsWith('…')).toBe(true);
    expect(out.endsWith('…')).toBe(true);
  });

  it('never cuts inside a marker', () => {
    for (const pad of [0, 1, 50, 120, 270, 285]) {
      const out = redact(
        'x'.repeat(pad) + ' ' + fixtures['stripe-live-key'] + ' ' + 'y'.repeat(400),
      );
      expect(out.length).toBeLessThanOrEqual(300);
      expect(out).toContain('[REDACTED:stripe-live-key]');
    }
  });

  it('leaves no detectable secret behind', () => {
    for (const value of Object.values(fixtures)) {
      const text = 'a'.repeat(400) + ' ' + value + ' ' + 'b'.repeat(400);
      expect(findSecrets(redact(text))).toEqual([]);
      expect(findSecrets(redact(value + ' ' + value))).toEqual([]);
    }
  });
});

describe('adversarial input stays linear', () => {
  // 512 kB, a large paste. A pattern that restarts inside its own run is
  // quadratic: 'eyJ-' repeated took about 100 s before the JWT pattern was rebuilt.
  const SIZE = 512 * 1024;
  const fill = (unit: string) => unit.repeat(Math.ceil(SIZE / unit.length)).slice(0, SIZE);
  const head = '-----' + 'BEGIN ';
  const jwtPart = 'ey' + 'J' + 'a'.repeat(10);
  const cases: Record<string, string> = {
    'private-key header with a long label run': head + fill('A '),
    'private-key without a footer, many fake footers':
      head + 'RSA PRIVATE ' + 'KEY-----' + fill('-----' + 'END ' + 'A'.repeat(40)),
    'private-key partial headers': fill(head + 'A'.repeat(30)),
    'aws-access-key near misses': fill('AK' + 'IA' + 'A'.repeat(15) + ' '),
    'github-token prefixes': fill('gh' + 'p_'),
    'github-token long underscore run': 'github' + '_pat_' + fill('_') + '-',
    'stripe-live-key run ending in _': 'sk_' + 'live_' + fill('a') + '_',
    'slack-token near misses': fill('xo' + 'xb-' + 'a'.repeat(9) + ' '),
    'anthropic-key prefixes': fill('sk-' + 'ant-' + 'a'.repeat(19) + ' '),
    'openai-key with a long run of -': 'sk-' + fill('-'),
    'openai-key near misses': fill('sk-' + 'a'.repeat(19) + ' '),
    'google-api-key prefixes': fill('AI' + 'za-'),
    'jwt starts after every -': fill('ey' + 'J-'),
    'jwt with one segment, then a run of -': jwtPart + '.' + fill('ey' + 'J-'),
    'jwt with two segments, then a run of -': jwtPart + '.' + jwtPart + '.' + fill('ey' + 'J-'),
    'jwt short segments': fill('ey' + 'J.'),
    'many matches of two types (overlap check)': fill(
      'AK' + 'IA' + 'A'.repeat(16) + ' xo' + 'xb-' + '1234567890 ',
    ),
  };
  for (const [name, text] of Object.entries(cases)) {
    it(`findSecrets and redact each take under 250 ms: ${name}`, () => {
      expect(fastestMs(() => findSecrets(text))).toBeLessThan(250);
      expect(fastestMs(() => redact(text))).toBeLessThan(250);
    });
  }
});

describe('jwt boundaries', () => {
  const jwt = fixtures.jwt;
  it('finds a JWT after a -, a dot or a space, and not glued to a word', () => {
    expect(findSecrets('token-' + jwt)).toEqual([{ type: 'jwt', start: 6, end: 6 + jwt.length }]);
    expect(findSecrets('a.b-c-' + jwt)).toEqual([{ type: 'jwt', start: 6, end: 6 + jwt.length }]);
    expect(findSecrets('x' + jwt)).toEqual([]);
    expect(findSecrets('x_' + jwt)).toEqual([]);
  });

  it('finds a JWT whose header follows an earlier dotted word', () => {
    const text = 'foo.' + jwt;
    expect(findSecrets(text)).toEqual([{ type: 'jwt', start: 4, end: text.length }]);
  });
});

describe("the engine's own copy of the shapes (autopilot.sh's JQ_REDACT)", () => {
  // A review's summary comment on a PR is redacted by jq, where these shapes are written a second
  // time: a type added to PATTERNS must be added there too, and this fails until it is. Node's
  // own modules are typed by hand: core has no Node types, and needs none but here.
  interface Node {
    readFileSync: (path: URL, encoding: 'utf8') => string;
    execFileSync: (command: string, args: string[], options: { encoding: 'utf8' }) => string;
  }
  const node = async (name: string): Promise<Node> => (await import(name)) as Node;

  for (const [type, value] of Object.entries(fixtures)) {
    it(`takes out ${type}`, async () => {
      const { readFileSync } = await node('node:fs');
      const { execFileSync } = await node('node:child_process');
      const engine = readFileSync(new URL('../../../autopilot.sh', import.meta.url), 'utf8');
      const def = /^JQ_REDACT='(.*)'$/m.exec(engine)?.[1] ?? '';
      expect(def).toContain('def redact:');
      const out = execFileSync('jq', ['-rn', '--arg', 't', `a ${value} b`, `${def} $t | redact`], {
        encoding: 'utf8',
      });
      // A footer-less private key runs to the end of the text.
      expect(out.trim()).toBe(type === 'private-key' ? 'a [REDACTED]' : 'a [REDACTED] b');
    });
  }
});

describe('redact fail-safe', () => {
  it('returns [REDACTED] when the re-check passes run out and a secret is still detectable', () => {
    // The cut before 'x' + key turns the key into a match only a re-check pass masks.
    const x =
      'x' + fixtures['aws-access-key'] + ' ' + 'y'.repeat(78) + ' ' + fixtures['stripe-live-key'];
    const text = x + ' ' + 'z'.repeat(400);
    expect(redactWithin(text, 300, 0)).toBe('[REDACTED]');
    expect(redact(text)).not.toBe('[REDACTED]');
    expect(findSecrets(redact(text))).toEqual([]);
  });

  it("keeps its passes out of the package's API: no caller can turn the re-check off", () => {
    expect(Object.keys(core)).toContain('redact');
    expect(Object.keys(core)).not.toContain('redactWithin');
  });
});

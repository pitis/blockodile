export type SecretType =
  | 'aws-access-key'
  | 'github-token'
  | 'stripe-live-key'
  | 'slack-token'
  | 'anthropic-key'
  | 'openai-key'
  | 'google-api-key'
  | 'private-key'
  | 'jwt';

export interface SecretMatch {
  type: SecretType;
  start: number;
  end: number;
}

// Table order is priority: on overlap the earlier pattern wins (anthropic before openai).
const PATTERNS: [SecretType, RegExp][] = [
  [
    'private-key',
    // Whole block, header to footer; no footer means to the end of the text.
    // Linear: a footer-less match consumes the rest, so later headers are not rescanned.
    /-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|$)/g,
  ],
  ['aws-access-key', /\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/g],
  ['github-token', /\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,})\b/g],
  ['stripe-live-key', /\b(?:sk|rk)_live_[A-Za-z0-9]{16,}\b/g],
  ['slack-token', /\bxox[abprs]-[A-Za-z0-9-]{10,}/g],
  ['anthropic-key', /\bsk-ant-[A-Za-z0-9_-]{20,}/g],
  ['openai-key', /\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}/g],
  ['google-api-key', /\bAIza[0-9A-Za-z_-]{35}\b/g],
  // `\beyJ…` would start again after every '-' of a run and rescan the rest of it: quadratic.
  // So a match starts only where a run of [\w-] starts, the lookahead checks the dots once, and
  // `skip` lazily skips '-'-joined words to the first eyJ (the secret starts after it).
  [
    'jwt',
    /(?<![\w-])(?=[\w-]*\.eyJ[\w-]{10,}\.[\w-]{10})(?<skip>(?:\w*-)*?)eyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}/g,
  ],
];

export function findSecrets(text: string): SecretMatch[] {
  let kept: SecretMatch[] = [];
  for (const [type, re] of PATTERNS) {
    // Only spans kept by earlier patterns can beat this one. They are sorted and disjoint, and
    // matches come in ascending order: one sweep finds the overlaps.
    const added: SecretMatch[] = [];
    let k = 0;
    for (const m of text.matchAll(re)) {
      // Only a group named `skip` moves the start: another pattern's groups don't.
      const start = m.index + (m.groups?.skip?.length ?? 0);
      const end = m.index + m[0].length;
      while (k < kept.length && kept[k]!.end <= start) k++;
      if (k === kept.length || end <= kept[k]!.start) added.push({ type, start, end });
    }
    kept = [...kept, ...added].sort((a, b) => a.start - b.start);
  }
  return kept;
}

const MARKER = /\[REDACTED:[a-z-]+\]/g;

function mask(text: string): string {
  let out = '';
  let at = 0;
  for (const m of findSecrets(text)) {
    out += text.slice(at, m.start) + `[REDACTED:${m.type}]`;
    at = m.end;
  }
  return out + text.slice(at);
}

function fit(out: string, max: number): string {
  if (out.length <= max) return out;
  const markers = [...out.matchAll(MARKER)].map((m) => [m.index, m.index + m[0].length] as const);
  const first = markers[0];
  const from = first ? Math.max(0, first[0] - Math.floor(max / 3)) : 0;
  let to = Math.min(out.length, from + max - (from > 0 ? 1 : 0));
  if (to < out.length) {
    to -= 1; // room for the trailing ellipsis
    const cut = markers.find(([s, e]) => s < to && e > to);
    if (cut && (!first || cut[0] >= first[1])) to = cut[0];
  }
  return (from > 0 ? '…' : '') + out.slice(from, to) + (to < out.length ? '…' : '');
}

/**
 * Masks every secret, fits the result into `max` characters around the first marker, then
 * re-checks: a cut turns mid-word text into a word edge (the ellipsis is a non-word character),
 * which can create a match the original did not have, so it masks and re-fits, up to 10 times.
 * If a secret is still detectable after that, the whole text becomes `[REDACTED]`.
 */
export function redact(text: string, max = 300): string {
  return redactWithin(text, max, 10);
}

/** `redact` with its number of re-check passes: for tests, not exported by the package. */
export function redactWithin(text: string, max: number, passes: number): string {
  let out = fit(mask(text), max);
  for (let i = 0; i < passes && findSecrets(out).length > 0; i++) out = fit(mask(out), max);
  return findSecrets(out).length > 0 ? '[REDACTED]' : out;
}

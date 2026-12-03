import { z } from 'zod';
import { BUILT_IN_PROTECTED, fileMatches } from './files.js';
import { findSecrets, type SecretType } from './secrets.js';
import { hostMatches, KNOWN_AI_HOSTS, normalizeSite } from './site.js';

const unique = <T>(items: T[]): T[] => [...new Set(items)];

const ruleList = z.array(z.string());

/**
 * A policy as it is stored: plain, no transforms. Unknown keys are stripped, so an older CLI still
 * reads a newer policy.
 */
export const policyOutputSchema = z.object({
  version: z.literal(1),
  sites: z.object({ approved: z.array(z.string()), blockOtherAi: z.boolean() }),
  agents: z.object({
    models: ruleList,
    mcp: z.object({ allow: ruleList, block: ruleList }),
    commands: z.object({ block: ruleList, ask: ruleList }),
    noBypass: z.boolean(),
    lockHooks: z.boolean(),
    // Stored policies predate these two: reading one back fills the defaults.
    protectedFiles: ruleList.default([]),
    unattended: z.object({ ask: z.enum(['block', 'warn']) }).default({ ask: 'block' }),
  }),
  secrets: z.object({ action: z.enum(['block', 'warn', 'off']) }),
});

export type Policy = z.infer<typeof policyOutputSchema>;

/** Trim, collapse inner whitespace, drop empties, dedupe. */
const rules = ruleList.transform((list) =>
  unique(list.map((r) => r.trim().replace(/\s+/g, ' ')).filter(Boolean)),
);

const site = z.string().transform((raw, ctx) => {
  const host = normalizeSite(raw);
  if (host === null) ctx.issues.push({ code: 'custom', message: 'Not a valid site', input: raw });
  return host ?? z.NEVER;
});

/**
 * What an admin saves: strict (a typo'd key is an error, not a rule silently dropped), normalised,
 * then checked against the output shape.
 */
export const policySchema = z
  .strictObject({
    version: z.literal(1),
    sites: z.strictObject({
      // A blank line (a trailing newline, an emptied textarea) is no site, not a bad one.
      approved: z
        .array(z.string())
        .transform((list) => list.filter((s) => s.trim()))
        .pipe(z.array(site).transform(unique)),
      blockOtherAi: z.boolean(),
    }),
    agents: z.strictObject({
      models: rules,
      mcp: z.strictObject({ allow: rules, block: rules }),
      commands: z.strictObject({ block: rules, ask: rules }),
      noBypass: z.boolean(),
      lockHooks: z.boolean(),
      protectedFiles: z
        .array(z.string())
        .transform((list) => unique(list.map((p) => p.trim()).filter(Boolean)))
        .default([]),
      unattended: z.strictObject({ ask: z.enum(['block', 'warn']) }).default({ ask: 'block' }),
    }),
    secrets: z.strictObject({ action: z.enum(['block', 'warn', 'off']) }),
  })
  // Cast: the output schema's input has the two defaulted fields optional, which `.pipe` rejects; the first stage has already filled them.
  .pipe(policyOutputSchema as z.ZodType<Policy, Policy>);

const deepFreeze = <T>(value: T): T => {
  if (value && typeof value === 'object') Object.values(value).forEach(deepFreeze);
  return Object.freeze(value);
};

/** The open policy. Frozen all the way down: every caller shares this one object. */
export const DEFAULT_POLICY: Policy = deepFreeze({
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

export function parsePolicy(
  input: unknown,
): { ok: true; policy: Policy } | { ok: false; issues: { path: string; message: string }[] } {
  const r = policySchema.safeParse(input);
  if (r.success) return { ok: true, policy: r.data };
  return {
    ok: false,
    // One issue per unknown key, at the key's own path (`sites.aproved`).
    issues: r.error.issues.flatMap((i) =>
      i.code === 'unrecognized_keys'
        ? i.keys.map((key) => ({ path: [...i.path, key].join('.'), message: 'Unknown key' }))
        : [{ path: i.path.join('.'), message: i.message }],
    ),
  };
}

export type Decision = 'allow' | 'ask' | 'warn' | 'block';
/** An allow names no rule; anything else names the rule that decided it. */
export type Verdict =
  { decision: 'allow'; rule: null } | { decision: Exclude<Decision, 'allow'>; rule: string };

const ALLOW: Verdict = { decision: 'allow', rule: null };
const tokens = (s: string) => s.trim().split(/\s+/).filter(Boolean);

/**
 * Commands that run the rest of their line as another command, zsh's precommand modifiers
 * (`noglob`, `nocorrect`, `-`) and `repeat N` included. The CLI's parser uses it too.
 */
export const COMMAND_WRAPPERS = [
  'sudo',
  'doas',
  'env',
  'command',
  'exec',
  'nohup',
  'time',
  'nice',
  'timeout',
  'setsid',
  'stdbuf',
  'flock',
  'ionice',
  'chrt',
  'chroot',
  'taskset',
  'unbuffer',
  'caffeinate',
  'nsenter',
  'noglob',
  'nocorrect',
  '-',
  'coproc',
  'builtin',
  'repeat',
] as const;
const WRAPPERS = new Set<string>(COMMAND_WRAPPERS);
const KEYWORDS = new Set(['then', 'do', 'else', 'elif', 'if', 'while', 'until', '!']);
const ENV_ASSIGNMENT = /^[A-Za-z_][A-Za-z0-9_]*=/;
// Options that consume the next token as their argument.
const VALUE_OPTIONS: Record<string, string[]> = {
  sudo: ['-u', '-g', '-C', '-h', '-p', '-r', '-t', '-U', '-D', '-R'],
  nice: ['-n'],
  env: ['-u', '-S', '-C'],
  exec: ['-a'],
  time: ['-f', '-o'],
};
const basename = (t: string) => t.split('/').pop()!;

/** Drop leading env assignments, shell keywords and wrapper commands (with their options), and reduce the program to its basename. */
function unwrap(seg: string[]): string[] {
  let i = 0;
  while (i < seg.length) {
    const t = seg[i]!;
    const wrapper = basename(t);
    i++;
    if (ENV_ASSIGNMENT.test(t) || KEYWORDS.has(t)) continue;
    if (isRunTimeWord(t) || !WRAPPERS.has(wrapper)) {
      i--;
      break;
    }
    while (seg[i]?.startsWith('-')) {
      const opt = seg[i++]!;
      if (opt === '--') break;
      if (VALUE_OPTIONS[wrapper]?.includes(opt)) i++;
    }
    if (wrapper === 'repeat') i++; // its count
  }
  const rest = seg.slice(i);
  if (rest[0]?.includes('/') && !isRunTimeWord(rest[0])) rest[0] = basename(rest[0]);
  return rest;
}

/**
 * The CLI parser writes a word whose value exists only at run time as one of these sentinels
 * followed by the word as written. `RUN_TIME_WORD` (`"$X"`, `"$(…)"`) stands for exactly one
 * word; `RUN_TIME_WORDS` (unquoted `$X`, `$(…)`, a backtick, a glob, a brace expansion) word-splits
 * and stands for any number. A rule that matches only thanks to one asks: it may or may not be the
 * blocked command, so never block, never allow. Written exactly as the rule token, it matches
 * literally.
 */
export const RUN_TIME_WORD = '\u0000';
export const RUN_TIME_WORDS = '\u0001';
export const isRunTimeWord = (t: string | undefined): boolean =>
  t !== undefined && (t[0] === RUN_TIME_WORD || t[0] === RUN_TIME_WORDS);

/** `runTime`: also match through run-time words (the ask pass). Linear in the segment. */
function matchingRule(list: string[], segments: string[][], runTime: boolean): string | undefined {
  return list.find((rule) => {
    const want = tokens(rule);
    const at = (s: string[], j: number) => {
      for (let i = 0; i < want.length; i++) {
        const w = s[j + i];
        if (w === undefined) return false;
        if (w === want[i] || (isRunTimeWord(w) && w.slice(1) === want[i])) continue;
        if (!runTime || !isRunTimeWord(w)) return false;
        if (w[0] === RUN_TIME_WORDS) return true; // splits into whatever the rest needs
      }
      return true;
    };
    return segments.some((seg) =>
      [seg, unwrap(seg)].some(
        (s) =>
          at(s, 0) ||
          // A run-time program word may be a wrapper (`$SUDO git push`): try every later word.
          (runTime && isRunTimeWord(s[0]) && s.some((_, j) => j > 0 && at(s, j))),
      ),
    );
  });
}

/**
 * The extension's naive splitter; the CLI passes segments from its shell parser instead.
 * shortcut: quotes, $(…), `bash -c`, `env -S`, `sudo --user root` and aliases are not parsed, so not matched; upgrade when the extension enforces command rules.
 */
export function evaluateCommand(policy: Policy, command: string): Verdict {
  const segments = command.split(/&&|\|\||[;|&\n\r]/).map((s) => tokens(s.replace(/[(){}]/g, ' ')));
  return evaluateCommandSegments(policy, segments);
}

export function evaluateCommandSegments(policy: Policy, segments: string[][]): Verdict {
  const { block, ask } = policy.agents.commands;
  const blocked = matchingRule(block, segments, false);
  if (blocked !== undefined) return { decision: 'block', rule: blocked };
  const asked = matchingRule(block, segments, true) ?? matchingRule(ask, segments, true);
  if (asked !== undefined) return { decision: 'ask', rule: asked };
  return ALLOW;
}

/**
 * Does the ask come from an ask rule matched as written? Not when it rests on a run-time word,
 * or when a block rule may match through one: the hook can't be sure, so nobody unattended may
 * let it through.
 */
export function isRuleAsk(policy: Policy, segments: string[][]): boolean {
  const { block, ask } = policy.agents.commands;
  return (
    matchingRule(block, segments, true) === undefined &&
    matchingRule(ask, segments, false) !== undefined
  );
}

export function evaluateMcp(policy: Policy, server: string): Verdict {
  const name = server.toLowerCase();
  const has = (list: string[]) => list.some((s) => s.toLowerCase() === name);
  const { allow, block } = policy.agents.mcp;
  if (has(block)) return { decision: 'block', rule: 'mcp.block' };
  if (allow.length > 0 && !has(allow)) return { decision: 'block', rule: 'mcp.allow' };
  return ALLOW;
}

export function evaluateModel(policy: Policy, model: string): Verdict {
  const { models } = policy.agents;
  const name = model.toLowerCase();
  if (models.length === 0 || models.some((m) => name.startsWith(m.toLowerCase()))) return ALLOW;
  return { decision: 'block', rule: 'agents.models' };
}

export function evaluateSite(policy: Policy, hostname: string): Verdict {
  const host = hostname.toLowerCase();
  if (!policy.sites.blockOtherAi) return ALLOW;
  if (policy.sites.approved.some((s) => hostMatches(host, s))) return ALLOW;
  if (KNOWN_AI_HOSTS.some((s) => hostMatches(host, s))) {
    return { decision: 'block', rule: 'sites.blockOtherAi' };
  }
  return ALLOW;
}

export function evaluateSecrets(policy: Policy, text: string): Verdict & { types: SecretType[] } {
  const found = findSecrets(text);
  const types = [...new Set(found.map((m) => m.type))];
  const first = found[0];
  const { action } = policy.secrets;
  if (!first || action === 'off') return { ...ALLOW, types };
  return { decision: action, rule: `secrets:${first.type}`, types };
}

/** `path` is absolute (the caller resolves it against cwd and follows symlinks); `home` is passed in so core stays browser-safe. */
export function evaluateFile(policy: Policy, path: string, home: string): Verdict {
  const pattern = [BUILT_IN_PROTECTED, ...policy.agents.protectedFiles].find((p) =>
    fileMatches(p, path, home),
  );
  return pattern === undefined ? ALLOW : { decision: 'block', rule: `files:${pattern}` };
}

/**
 * A browser upload names a file and nothing more: the name is matched as a path with no folder.
 * `**\/*.pem` matches `key.pem`; a pattern that needs a folder (`config/master.key`) matches none.
 * shortcut: a path pattern such as `config/master.key` isn't checked on upload; upgrade if Chrome ever exposes paths.
 */
export function evaluateFileName(policy: Policy, name: string): Verdict {
  const pattern = [BUILT_IN_PROTECTED, ...policy.agents.protectedFiles].find((p) =>
    fileMatches(p, name, ''),
  );
  return pattern === undefined ? ALLOW : { decision: 'block', rule: `files:${pattern}` };
}

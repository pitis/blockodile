import type { AuditKind, AuditSource, Decision, Policy } from '@blockodile/core';

/** One thing an agent is about to do, as the policy sees it. */
export type Action =
  /** Something an adapter could not read with certainty: blocked outright (an ask could be let through unattended). */
  | { kind: 'unreadable'; rule: string; target: string; why: string }
  | { kind: 'command'; command: string }
  | { kind: 'mcp'; server: string }
  | { kind: 'file'; path: string }
  /**
   * A content search (Grep) of `path` (default cwd) through `globs`. `dot`: the tool's engine matches
   * dotfiles and ignores case (Gemini's), so its globs are also expanded on disk. `rooted`: the agent's
   * own tool, which reads only under `path` (an MCP server has a root of its own). `deep`: a
   * slash-less glob matches file names at every depth (ripgrep's `--glob`, grep's `--include`).
   */
  | {
      kind: 'search';
      path: string | undefined;
      globs: string[];
      dot?: true;
      rooted?: true;
      deep?: true;
    }
  /** A `file:` URI an input names: judged by each way a server may read it. */
  | { kind: 'uri'; uri: string };

/** An agent's hook event in agent-neutral terms. `input` is the text scanned for secrets (a prompt is only that). */
export type Normalised = {
  actions: Action[];
  input: string;
  model?: string;
  cwd: string;
  headless: boolean;
};

export type Outcome = {
  decision: Decision;
  rule: string | null;
  kind: AuditKind;
  target: string;
  snippet: string;
  message: string;
};

export type ManagedFile = { path: string; content: string };

export type Json = Record<string, unknown>;

/**
 * An agent's own settings file (yours, not the system's), and how Blockodile's hook goes into it and
 * out again, leaving the rest as it is. `note`: a line `apply` prints after writing it, given the file before.
 */
export type UserHook = {
  path: string;
  add(s: Json): Json;
  remove(s: Json): Json;
  note?(before: Json): string | undefined;
};

export type Env = Record<string, string | undefined>;

export type Adapter = {
  source: AuditSource;
  detect(root: string): boolean;
  managedFiles(policy: Policy, bin: string, root: string): ManagedFile[];
  /** The hook in the agent's own settings under `home`, run by `bin`. */
  userHook(bin: string, home: string): UserHook;
  /** Throws on an event or payload it can't read. `env` is the hook's own (Claude Code marks unattended runs only there). */
  normalise(event: string, input: unknown, env: Env): Normalised;
  /** Does the agent honour an ask for this event? Where it can't, `decide` blocks the ask. */
  canAsk(event: string): boolean;
  respond(event: string, o: Outcome): { stdout: string; exitCode: number };
};

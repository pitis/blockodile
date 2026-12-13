import { z } from 'zod';

/** The native messaging host's name: the host manifest and the extension's connect call both use it. */
export const NATIVE_HOST = 'app.blockodile.host';

/**
 * The extension's public key, as Chrome's manifest `key` takes it. It pins the ID, so the host
 * manifest can allow exactly one origin. The private key stays outside the repo; only a Web Store
 * upload under the same ID needs it.
 */
export const EXTENSION_KEY =
  'MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAtCZ3vnk5cH94E+HCTGiCyDwTAGyc67fVmK6tg1WdGmxpf3WizNsXfma66WRk++P+UuVyqWr858f5nBlU00zNVtB7xR1frulnVLF5x4emMfJvrSewT24FsR94hhElKzE4T5DWsbRtiuR+kF/lZGmd3McgJqyK8366x23Wb5CjZvwMR4moDhbZEB9QqO3NRwul8sezm1TV4NbgL0toCfUNtqWIeQ52vB2KdiPG59q4JBBWfTY+cbQvJgh8QXwlXvpEEg1rwzuQ/joXqOGQ0yQiIhJnKi7w3g2yOPAbwL8fjw21FoZNr6jxgGA2pHZiAJQqNi9y7Jk3YbYGS8SBkWZupwIDAQAB';

/** Chrome's ID for the key: the first 32 hex digits of its SHA-256, each written as a letter from a to p. */
export const EXTENSION_ID = 'fgnmfkhakhajabhcjipchhncbibhfhkg';

export const EXTENSION_ORIGIN = `chrome-extension://${EXTENSION_ID}/`;

/** What the panel may do to one item. Trusting guards and the like stay in the app. */
export const ITEM_ACTIONS = [
  'approve',
  'continue',
  'retry',
  'skip',
  'run',
  'unpause',
  'pause',
] as const;
/** What the panel may do to the engine as a whole. */
export const ENGINE_ACTIONS = ['stop', 'start', 'refresh', 'window'] as const;
export type ItemAction = (typeof ITEM_ACTIONS)[number];
export type EngineAction = (typeof ENGINE_ACTIONS)[number];

const ITEM_ID = /^[A-Za-z0-9][A-Za-z0-9._-]{0,199}$/;

/** An item id that is safe as a command argument: it can't start with `-` or climb a path. */
export const isItemId = (s: unknown): s is string => typeof s === 'string' && ITEM_ID.test(s);

const itemId = z.string().refine(isItemId, 'Not an item id');

/** A ticket's link for the engine's `run <link>`: a web page, one argument, nothing a shell or a flag could read. */
const ticketUrl = z
  .string()
  .max(2000)
  .regex(/^https:\/\/[^\s\p{Cc}]+$/u, 'Not a ticket link');

/** Every request the host answers; anything else is refused before it reaches the engine. */
export const hostRequestSchema = z.union([
  z.strictObject({ type: z.literal('state') }),
  z.strictObject({ type: z.literal('board') }),
  // The window's ▶ Start: `run <link>` takes a ticket the agent has no item for yet.
  z.strictObject({ type: z.literal('act'), action: z.literal('queue'), url: ticketUrl }),
  z.strictObject({ type: z.literal('act'), action: z.enum(ITEM_ACTIONS), id: itemId }),
  z.strictObject({ type: z.literal('act'), action: z.enum(ENGINE_ACTIONS) }),
]);

export type HostRequest = z.infer<typeof hostRequestSchema>;

export type HostReply<T> = { ok: true; data: T } | { ok: false; error: string };

/** One item as the engine's JSON names it (`Item` in apps/desktop/src/model.rs); the engine may send null for what it doesn't know. */
export type PanelItem = {
  id: string;
  kind: string;
  status: string;
  key?: string | null;
  title?: string | null;
  url?: string | null;
  note?: string | null;
  wait?: string | null;
  queued?: string | null;
  manual?: boolean;
  finished?: string | null;
  repo?: string | null;
  number?: number | null;
  rank?: number | null;
  prs?: string[] | null;
  session?: string | null;
  cost?: number | null;
  doing?: string | null;
  steps?: string[] | null;
  step?: number | null;
  started?: string | null;
};

/** One of my open pull requests (`MyPr` in model.rs). */
export type MyPr = {
  repo: string;
  number: number;
  url: string;
  title: string;
  isDraft: boolean;
  decision: string;
  ci: string;
};

export type PanelState = {
  paused: boolean;
  nextTick: string;
  items: PanelItem[];
  mine: MyPr[];
  mineAt: string;
  mineFailed: string;
  guardsWaiting: boolean;
};

/** One open ticket of a board (`BoardTicket` in model.rs), as much as the popup shows. */
export type BoardTicket = {
  key: string;
  title: string;
  url: string;
  /** The tracker's own status. */
  status: string;
  /** In the status the agent starts from. */
  ready: boolean;
  /** Assigned to you; null from an engine that doesn't say. */
  mine: boolean | null;
  /** The project whose own Jira project or Linear team it is from. */
  repo: string | null;
  /** The status of the agent's item for it, an unfinished one first; null when it has none. */
  held: string | null;
};

/** A repo the agent works in, and where its tickets come from: its own tracker (`own`), else the Mac's. */
export type BoardProject = { repo: string; tracker: string; own: boolean };

export type PanelBoard = { projects: BoardProject[]; tickets: BoardTicket[] };

/**
 * Facts about Blockodile that more than one place states, so the hero, the
 * footer and the structured data search engines read cannot drift apart.
 */
export const site = {
  name: 'Blockodile',
  url: 'https://blockodile.app',
  title: 'Blockodile: the free, local IDE for coding agents',
  tagline: 'A free, local IDE for your coding agents.',
  description:
    'Blockodile is a free, MIT-licensed Mac app where Claude Code, Codex, Gemini CLI and other coding agents run side by side. A hook checks every action against your rules before it runs, and Autopilot works your tickets into pull requests.',
  contact: 'hello@blockodile.app',
  /** Where to get it: every call to action points here. */
  repo: 'https://github.com/pitis/blockodile',
} as const;

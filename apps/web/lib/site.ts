/**
 * Facts about Blockodile that more than one place states, so the hero, the
 * footer and the structured data search engines read cannot drift apart.
 */
export const site = {
  name: 'Blockodile',
  url: 'https://blockodile.app',
  title: 'Blockodile: local coding agents in Herdr',
  tagline: 'Your coding agents in Herdr.',
  description:
    'Blockodile is a free, MIT-licensed extension for Herdr on macOS where Claude Code, Codex, Gemini CLI and other coding agents run side by side. A hook checks every action against your rules before it runs, and Autopilot works your tickets into pull requests.',
  contact: 'hello@blockodile.app',
  /** Where to get it: every call to action points here. */
  repo: 'https://github.com/pitis/blockodile',
} as const;

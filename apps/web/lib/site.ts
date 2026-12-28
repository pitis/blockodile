/**
 * Facts about Blockodile that more than one place states, so the hero, the
 * footer and the structured data search engines read cannot drift apart.
 */
export const site = {
  name: 'Blockodile',
  url: 'https://blockodile.app',
  title: 'Blockodile: tickets in, pull requests out, on your Mac',
  tagline: 'Tickets in, pull requests out.',
  description:
    'Blockodile is a free, MIT-licensed agent for macOS that works your tickets into pull requests and reviews the ones you are asked to. Use it from Herdr, the terminal or Chrome. A hook checks what your coding agents do against your rules before it runs.',
  contact: 'hello@blockodile.app',
  /** The code, which is also what you install from. */
  repo: 'https://github.com/pitis/blockodile',
} as const;

---
type: architecture
project: blockodile
tags: [website, nextjs, marketing, static]
created: 2026-11-05
updated: 2026-12-28
sources:
  [
    apps/web/app,
    apps/web/components/scene/film.ts,
    apps/web/components/scene/film.test.ts,
    apps/web/components/scene/product-window.tsx,
    apps/web/components/scene/scene.tsx,
    apps/web/components/sections,
    apps/web/components/site-footer.tsx,
    apps/web/lib/site.ts,
    apps/web/README.md,
    integrations/herdr-app/blockodile,
    README.md,
    apps/web/wrangler.jsonc,
    apps/web/public/_headers,
    apps/cli/rust/src/evaluate.rs,
    apps/cli/rust/src/hook.rs,
  ]
---

# The website (`apps/web`)

Blockodile's presentation site for blockodile.app: one page that presents Blockodile as a free,
local agent for one developer on their own Mac, used from Herdr, the terminal or Chrome, and tells
them how to install it from the GitHub repo (`site.repo` in `lib/site.ts`,
https://github.com/pitis/blockodile).
Next.js 16, static export (`output: "export"`), the monorepo's one React app. No analytics, no
cookies, no third-party scripts.

## What it says

- The headline, "Tickets in, pull requests out.", lives in `scene.tsx`. The title, tagline,
  description and contact address live in `lib/site.ts`.
- **Main call to action:** "Install", in the nav, the hero and the footer, to the page's own Install
  section. The hero's chip, "Free and open source", goes to GitHub. The footer's note: "Free and
  MIT-licensed, for macOS. Nothing to register."
- **Install** (`sections/install.tsx`) repeats the root README's from-source commands, each block with
  a Copy button: change both together. There is no release or package to download.
- **Plain, short sentences to one developer**, never to a buyer. The site never promises
  `brew install`.

## The page

- **Opening** (`components/scene`): the chip, the headline, the lede, Install and See it
  work, over a dark ground with the brand green glowing through halftone dots. Then a pinned film
  driven by scroll (`film.ts`, tested in `film.test.ts`): five chapters (board, queue, file,
  ask, review), an exponential ease toward the scroll's goal at most 2.2 chapters a second, captions
  and step dots that scroll to a chapter's rest. The film ends on the pull request; the scene's
  height follows from the chapter count (`SCENE_SCREENS`).
- **The window** (`product-window.tsx`) is Herdr with the Blockodile tab, drawn in HTML and CSS: a real
  screenshot would show private work. Colours are Herdr's default dark theme, plus the tab's lime for
  what runs. When the tab's pages change, this drawing goes stale.
- **The story:** a ticket is added to the queue on the Board; the Queue shows its run; in a Claude Code
  session of your own the hook blocks `cat .env` and asks before `git push`; the pull request waits in
  Reviews for you to merge. The stops are in your own session because a run's tab doesn't print the
  hook's messages. On a phone the frame is portrait, without Herdr's sidebar, the ticket pane, the
  review list and the file list.
- **Sections** (`components/sections`): Ways in (`#ways`: the Herdr tab, the Chrome popup, the CLI),
  Agents (`#agents`: your rules, the agents, secrets), the
  Allow/Ask/Warn/Block wheel (`#decisions`), the hook's log (`#log`: what it keeps, never the
  command, a plain file), Autopilot (`#unattended`: tickets from GitHub, Jira and Linear into pull
  requests, review findings fixed, you merge), Install (`#install`), FAQ (`#faq`), then the footer's call to action and
  wordmark.

## Where the words come from

The film and the cards use the CLI's real strings, so they stay checkable:

- The hook's messages (`apps/cli/rust/src/evaluate.rs`, `VERB` and the `whose` prefix, checked in
  `apps/cli/test/hook.test.ts`): `blockodile: blocked by local rule "files:.env": <path>`
  for a rule of yours, `blockodile: blocked by rule "secrets:anthropic-key"` for the default's, and
  `blockodile: confirmation needed for local rule "git push"` for an ask. A file block names the
  file; a command or secret block doesn't.
- The log's rule names: yours carry `local:` (`local:files:.env`, `local:git push`), the default's
  don't (`secrets:anthropic-key`); the agent is the adapter's source (`claude-code`). The log is
  `~/.blockodile/decisions.jsonl` and keeps no command
  ([[wiki/decisions/2026-11-02-local-rules-and-decision-log|local rules and the decision log]]).
- The window's labels from `integrations/herdr-app/blockodile`, the popup's from
  `apps/extension/entrypoints/popup`, and the commands from the CLI's help.
- Rule names `files:<pattern>` and `secrets:<type>`, the 9 secret types (`apps/cli/rust/src/secrets.rs`)
  and the four decisions.
- Agent support: Claude Code "ready" (used daily); Codex, Gemini CLI and Cursor "preview" (from the
  vendors' docs, untested); Gemini CLI's users can still turn hooks off (the FAQ says so).
- The license is MIT ([[wiki/decisions/2026-12-02-mit-license|MIT]]). The project, the people, the
  repository (`fernhill/shop`) and the times in the window are made up.

## Integration and traps

- **Lint is the root config** (no `eslint-config-next`): Luxon-only applies, so the footer's year
  is `DateTime.now().year`.
- **`next typegen` rewrites `next-env.d.ts`** on every typecheck: it is gitignored and in
  `.prettierignore`, or `format:check` fails after a typecheck.
- `.next/` and `out/` are turbo build outputs and ignored by ESLint and Prettier.
- **`next start` refuses a static export.** Serve `out/` with `pnpm --filter @blockodile/web start`
  (`scripts/serve.mjs`, port 4569, `PORT` to change it), which maps clean URLs and the 404 like a
  static host, without `_headers`: check headers and the CSP on `wrangler dev`.
- Ports: `next dev` on 32569, `start` on 4569.
- **The pinned film in a full-page screenshot** shows one screen of window and then dark ground for
  the rest of the scene: the stage is sticky. Check the film at each chapter's rest instead.
- Icons: `app/icon.svg` and `app/apple-icon.png` from `docs/branding/blockodile`. The share image
  (`app/opengraph-image.png`, `twitter-image.png`, the same file) is a 1200×630 render of an HTML
  page: the lockup, the headline in two lines (the second in green) and "Free and open source. Your
  agents, your rules. blockodile.app". Its source is not in the repo: change the headline and the
  image goes stale until it is rendered again. The `.alt.txt` files beside it hold its text.
- **Host: Cloudflare Workers static assets**: Worker `blockodile-web` in `apps/web/wrangler.jsonc`,
  assets only. `pnpm --filter @blockodile/web run deploy` builds and runs wrangler through
  `pnpm dlx`, so it is not a dependency (without `run`, pnpm's own `deploy` command runs and fails).
  Deploys are by hand, so the live site is whatever the last deploy published, not `main`. The
  `workers.dev` address and preview URLs are off. Unknown paths get `404.html`. Headers live in
  `public/_headers`, which the build copies to `out/`.
- **DNS is on Cloudflare** (zone `blockodile.app`, free plan, LionByte's); Namecheap stays the
  registrar, so records change in Cloudflare, not Namecheap's panel. The mail and verification
  records (Proton, Google, DMARC) live there too. `www` is a proxied `100::` placeholder
  with a 301 redirect rule to the bare domain (path and query kept).
- **Trap: DNSSEC and a nameserver move.** Turn DNSSEC off at the registrar and let the DS clear
  before changing nameservers, or validating resolvers fail the site and mail. To turn it back on,
  enable it at Cloudflare first, check that both nameservers sign, and wait out the cached answers:
  the records' TTL (30 minutes on 2026-11-06), and the outgoing nameservers' TTL at the registry (3
  hours), while Namecheap keeps answering unsigned. Then add the DS at Namecheap (with Custom DNS
  the form is behind Advanced DNS's DNSSEC toggle). Adding it at once came before Google DNS failing
  some subdomain lookups (up to 3 of 10, 2026-11-06), with the bare domain and MX clean; that this
  is the cause is **unverified**.
- **`.wrangler/`** is generated by `wrangler dev` and ignored by git, ESLint and Prettier.

## Open for the owner

- **Warn** is on the wheel, in the log's counts and in "Each ask, warning and block". The hook can
  answer it, but neither the default policy nor `rules.json` produces one today.
- **Copy promises** to confirm: "Claude Code is ready; Codex, Gemini CLI and Cursor are in
  preview".
- **No privacy page or terms**: the site collects nothing, but a public site usually has them.

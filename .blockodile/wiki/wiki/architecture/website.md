---
type: architecture
project: blockodile
tags: [website, nextjs, marketing, static]
created: 2026-11-05
updated: 2026-12-06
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
    apps/web/wrangler.jsonc,
    apps/web/public/_headers,
    apps/cli/src/evaluate.ts,
    apps/cli/src/commands/hook.ts,
    apps/desktop/src/rules.rs,
    apps/desktop/src/rules_view.rs,
  ]
---

# The website (`apps/web`)

Blockodile's presentation site for blockodile.app: one page that presents Blockodile as a free,
local agentic IDE for one developer on their own Mac, and sends them to the code. Every call to
action links to the GitHub repo (`site.repo` in `lib/site.ts`, https://github.com/pitis/blockodile).
Next.js 16, static export (`output: "export"`), the monorepo's one React app. No analytics, no
cookies, no third-party scripts.

## What it says

- **Title:** "Blockodile: the free, local IDE for coding agents". **Tagline:** "A free, local IDE for
  your coding agents." **Headline:** "Every coding agent, in one window on your Mac." All three, the
  description and the contact address live in `lib/site.ts`, which the metadata, the manifest, the
  structured data and the footer read.
- **Main call to action:** "Get it on GitHub", in the nav, the hero, the footer and the FAQ's last
  answer. The hero's chip says "Free and open source". The footer's note: "Free and MIT-licensed,
  for macOS. Nothing to register."
- **Plain, short sentences to one developer**, never to a buyer. The site never promises
  `brew install`.

## The page

- **Opening** (`components/scene`): the chip, the headline, the lede, Get it on GitHub and See it
  work, over a dark ground with the brand green glowing through halftone dots. Then a pinned film
  driven by scroll (`film.ts`, tested in `film.test.ts`): five chapters (agents, apply, file,
  secret, ask), an exponential ease toward the scroll's goal at most 2.2 chapters a second, captions
  and step dots that scroll to a chapter's rest. The film ends on the ask chapter, with the IDE and
  its Rules panel in view; the scene's height follows from the chapter count (`SCENE_SCREENS`).
- **The film's window** (`product-window.tsx`): Blockodile's desktop window, drawn from the demo
  window (`apps/desktop/demo/run.sh`) in its palette from [[wiki/architecture/desktop|desktop]]:
  title bar chips (Project, Workspace, Branch, Remote, with Remote's ↑1 in amber), the Queue's row
  ("2 need you", 3 once claude asks), the Projects tree with the project's Board first, then its
  tickets whose runs started, above its sessions, each with what it's doing and Reply or Review where
  the window has them, 280 wide as the window's [[wiki/architecture/desktop-sidebar|sidebar]]; the
  selected agent's Chat over the shell in its folder, the Rules panel and the rail.
- **The Rules panel** shows what the window's panel shows (`apps/desktop/src/rules_view.rs`): "The
  default" (core's default policy as `rules.rs` lists it: `~/.blockodile/**` protected always, a
  secret blocked, an ask nobody can answer blocked), "Yours · ~/.blockodile/rules.json" (commands
  blocked, commands asked about, protected files), then Decisions: time, decision, rule, kind and
  agent, never the command.
- **The story:** the shell runs `blockodile apply` and prints the agents' own settings it merged the
  hook into (the real output has the CLI's files too) as the Rules panel opens. Claude Code then reads `.env` and is stopped by your rule, puts a key in a
  command and is stopped by the default, and asks before `git push`. Each stop lands in Decisions,
  and the claude row turns to an amber `?`. On a phone the frame is portrait: the chat over the
  shell, no sidebar, panel or rail.
- **Sections** (`components/sections`): Agents (`#agents`: your rules, the agents, secrets), the
  Allow/Ask/Warn/Block wheel (`#decisions`), the hook's log (`#log`: what it keeps, never the
  command, a plain file), Autopilot (`#unattended`: tickets from GitHub, Jira and Linear into pull
  requests, review findings fixed, you merge), FAQ (`#faq`), then the footer's call to action and
  wordmark.

## Where the words come from

The film and the cards use the CLI's and core's real strings, so they stay checkable:

- The hook's messages (`apps/cli/src/evaluate.ts`, `VERB` and the `whose` prefix, checked in
  `apps/cli/src/commands/hook.test.ts`): `blockodile: blocked by local rule "files:.env": <path>`
  for a rule of yours, `blockodile: blocked by rule "secrets:anthropic-key"` for the default's, and
  `blockodile: confirmation needed for local rule "git push"` for an ask. A file block names the
  file; a command or secret block doesn't.
- The log's rule names: yours carry `local:` (`local:files:.env`, `local:git push`), the default's
  don't (`secrets:anthropic-key`); the agent is the adapter's source (`claude-code`). The log is
  `~/.blockodile/decisions.jsonl` and keeps no command
  ([[wiki/decisions/2026-11-02-local-rules-and-decision-log|local rules and the decision log]]).
- `apply`'s `wrote <path>` lines with each agent's own settings file (`userHook` in
  `apps/cli/src/agents/*.ts`; the film writes your home as `~` and leaves out Codex's trust note), rule
  names `files:<pattern>` and `secrets:<type>`, the 9 secret types (`packages/core/src/secrets.ts`)
  and the four decisions.
- Agent support: Claude Code "ready" (used daily); Codex, Gemini CLI and Cursor "preview" (from the
  vendors' docs, untested); Gemini CLI's users can still turn hooks off (the FAQ says so).
- The license is MIT ([[wiki/decisions/2026-12-02-mit-license|MIT]]). The project, the people, the
  folder (`~/acme/checkout`) and the times in the window are made up.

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

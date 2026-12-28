# Blockodile's website

The presentation site for Blockodile, at blockodile.app: one page that says what Blockodile is (a
free, local agent used from Herdr, the terminal or Chrome, under your rules) and how to install it.
A fully static Next.js site: every page is rendered at build time and served as plain files
(`output: "export"`). No analytics, no cookies, no third-party scripts.

## Develop

From the repository root, after `pnpm install`:

```sh
pnpm --filter @blockodile/web dev        # http://localhost:32569
pnpm --filter @blockodile/web build      # static export into apps/web/out/
pnpm --filter @blockodile/web start      # serve out/ the way a static host does (port 4569), no _headers
pnpm --filter @blockodile/web test       # the film's timeline
pnpm --filter @blockodile/web run deploy # build and publish to Cloudflare, by hand (`run` is required)
```

Lint, typecheck and test run with the rest of the monorepo (`pnpm quality:check`).

## Layout

```
app/(site)/          the home page, with the nav, footer and scroll reveals
app/                 icons, share image, manifest, robots, sitemap, the 404
components/scene/    the opening: the promise, then the film in Herdr's window
components/sections/ the sections after it: ways in, agents, decisions, the log, Autopilot, install, FAQ
lib/site.ts          facts more than one place states: the address, the GitHub repo, the contact
public/brand/        the crocodile, from docs/branding/blockodile
```

## How the opening works

The opening (`components/scene`) is one pinned section. Scrolling plays a film (`film.ts`): scroll
sets where the film should be, and the film eases toward it with a speed limit, so flicks glide and
no chapter is skipped. The film plays in Herdr's window, in Herdr's
default dark palette. Five chapters: a ticket added to the queue on the Board; the run working it in
the Queue; a Claude Code session of your own stopped at `.env`; the same session asking before
`git push`; the pull request in Reviews, ready for you to merge. What switches (the page in view, how
many beats have happened) is read from the film's clock as flags, so the page re-renders only when
one flips. Phones get a portrait frame without Herdr's sidebar.

The window is an HTML and CSS likeness with made-up content; the labels are the Herdr tab's own
(`integrations/herdr-app/blockodile`), and the hook's messages the CLI's (`apps/cli/rust`).

## Calls to action

"Install" goes to the Install section, whose commands are the root README's: change them together.

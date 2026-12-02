# Blockodile's website

The presentation site for Blockodile, at blockodile.app: one page that says what Blockodile is (a
free, local IDE where coding agents work under your rules) and sends people to the code on GitHub.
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
components/scene/    the opening: the promise, then the film in the desktop window
components/sections/ the sections after it: agents, decisions, the log, Autopilot, FAQ
lib/site.ts          facts more than one place states: the address, the GitHub repo, the contact
public/brand/        the crocodile, from docs/branding/blockodile
```

## How the opening works

The opening (`components/scene`) is one pinned section. Scrolling plays a film (`film.ts`): scroll
sets where the film should be, and the film eases toward it with a speed limit, so flicks glide and
no chapter is skipped. The film plays in Blockodile's desktop window, drawn from the product in its
own palette: the sessions, the selected agent's Chat over the shell in its folder, the Rules panel
and the rail. Five chapters: the agents side by side; `sudo blockodile apply` in the shell as the
Rules panel opens on the default rules and yours; then Claude Code stopped three times (a protected
file, a key in a command, a command that needs approval), each landing in the panel's Decisions.
What switches (the Rules panel, how many beats have happened) is read from the film's clock as
flags, so the page re-renders only when one flips. Phones get a portrait frame with the chat over
the shell.

The window is an HTML and CSS likeness with made-up content; the commands, file paths, rule names
and the hook's messages are the CLI's own (`apps/cli`, `packages/core`).

## Calls to action

Every call to action links to the GitHub repo in `lib/site.ts`.

# Log

Append-only. `## [YYYY-MM-DD HH:MM] <op> | <title>`

## [2026-12-03 09:00] init | Blockodile, a local agentic IDE

The repo holds the desktop window (`apps/desktop`), the policy hook and the `blockodile` CLI
(`apps/cli`, `packages/core`), Autopilot (`autopilot.sh`), and the website (`apps/web`).
Everything runs on your Mac. The vault starts from `index.md`.

## [2026-12-03 09:00] feature | The browser extension

`apps/extension`: the menu bar panel in Chrome, talking only to `blockodile` through Chrome's
native messaging. The owner dropped the AI-site guard the spec planned, and asked for heroui-vue at
HeroUI's own look with a lime accent. Settings → Browser extension shows how to load it,
and the app bundle carries it. [[wiki/architecture/extension|Browser extension]].

## [2026-12-06 03:30] feature | Install without sudo, with an opt-in Lock

`blockodile apply` runs as you into `~/Library/Application Support/Blockodile`, merging the hook into
each agent's own settings; Autopilot's runs carry it in `--settings`, and your sessions without it are
a warning, not a wait. The old root install is Settings → Safety → Lock with admin password.
[[wiki/decisions/2026-12-06-install-without-sudo|Install without sudo]].

## [2026-12-06 04:10] decision | What the hook can't parse is a warn in your own sessions

Installed on the owner's Mac, the hook prompted on every command it couldn't parse. In an attended
session such a command is now a warn (logged, no prompt); what may be a blocked command or a protected
file still asks, and runs still block all of it.
[[wiki/architecture/cli|the CLI]].


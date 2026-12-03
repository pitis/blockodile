# Log

Append-only. `## [YYYY-MM-DD HH:MM] <op> | <title>`

## [2026-12-03 09:00] init | Blockodile, a local agentic IDE

The repo holds the desktop window (`apps/desktop`), the policy hook and the `blockodile` CLI
(`apps/cli`, `packages/core`), Autopilot (`autopilot.sh`), and the website (`apps/web`).
Everything runs on your Mac. The vault starts from `index.md`.

## [2026-12-03 09:00] feature | The browser extension

`apps/extension`: the menu bar panel in Chrome and a guard on AI sites, talking only to
`blockodile` through Chrome's native messaging. Settings → Browser extension shows how to load it,
and the app bundle carries it. [[wiki/architecture/extension|Browser extension]].

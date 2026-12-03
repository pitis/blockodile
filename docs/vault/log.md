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

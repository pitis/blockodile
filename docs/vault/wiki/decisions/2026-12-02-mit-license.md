---
type: decision
project: blockodile
tags: [license, open-source]
created: 2026-12-02
updated: 2026-12-03
sources: [LICENSE, package.json, apps/desktop/Cargo.toml, apps/desktop/assets/icons/LICENSE, apps/desktop/assets/icons/agents/LICENSE]
---

# Blockodile is MIT-licensed

**Date:** 2026-12-02. **Status:** done: the `LICENSE` file.

The owner's choice (2026-12-02): "go with MIT". Blockodile is going to be public and free for anyone
to use. Without a license, public code stays "all rights reserved": GitHub's terms allow viewing and
forking it, nothing more.

- **MIT** was picked over Apache-2.0 (the same freedoms plus an explicit patent grant and a "say what
  you changed" rule) and GPL-3.0 (anyone who distributes a copy, changed or not, must license it
  under GPL-3.0 and give the people who receive it the source): a short permissive license that lets
  anyone use, change and sell the code, as long as the copyright notice and the license text stay
  with it.
- The copyright line names "Pitis", the name the owner uses in public. Every commit is the owner's,
  so no one else's consent was needed.
- Bundled third-party files keep their own licenses: the icons in `apps/desktop/assets/icons/`
  (Lucide, ISC; Feather, MIT) and `apps/desktop/assets/icons/agents/` (LobeHub, MIT).
- No `license` field was added to the `package.json` or `Cargo.toml` files: every `package.json` is
  `"private": true` and `apps/desktop/Cargo.toml` has `publish = false`, so nothing is published to
  npm or crates.io. Whoever removes one of those adds the `license` field.

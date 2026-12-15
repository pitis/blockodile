# The vault

The project's memory across sessions: how we know what the system does without re-deriving it.
Read `index.md` first.

## Conventions

- Frontmatter on every page: `type`, `project`, `tags`, `created`, `updated`, `sources`.
- Wikilinks with full paths (`[[wiki/architecture/x|alias]]`).
- Every factual claim traceable (a file, a PR, a measurement); anything uncertain marked
  **unverified**; never invented numbers.
- Architecture pages track the real code; when code moves, fix the page.
- Pages stay short (a 300-line page gets split).
- **Dated decision notes** `wiki/decisions/YYYY-MM-DD-<topic>.md`: date, status with PR numbers,
  what was decided and why.

## Updated with every ticket

Before opening the PR, on the PR's own branch (a note written in the main checkout is never
committed): **every PR adds a line to `log.md`** (`## [YYYY-MM-DD HH:MM] <op> | <title>`). Pages
change only when the change alters how the system works, settles a decision, records a
measurement, or documents a trap: then a feature page in `wiki/architecture/` or a dated decision
note, and its `[[wikilink]]` in `index.md`. Correct stale pages you notice. (The owner's ruling on
#37; theirs to change.)

A Stop hook (`scripts/vault-check.sh`) blocks once per branch when code changed and the vault
did not.

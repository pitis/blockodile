---
type: architecture
project: blockodile
tags: [desktop, wiki, autopilot]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    apps/desktop/src/wiki.rs,
    apps/desktop/src/wiki_view.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/chat_view.rs,
    apps/desktop/src/model.rs,
    "#49",
  ]
---

# The Wiki tab

The chat block's **Wiki** tab shows the project's wiki
([[wiki/architecture/project-wiki|A project's wiki]]), read from its folder in the project's
checkout. The owner approved the mock-up on #37 (Board, Wiki, Chat; pages left, page right, On
this page, a footer). Built on PR #49; **no screenshot was captured** and nobody has opened it
yet: it is checked by `cargo test` only.

## Where it is

- In the chat's header beside Board and Chat, before Chat (`ticket_board::wiki_at`), whenever
  there is a project's folder (`tickets.folder`, as the Board's). It takes the chat's place as
  the Changes tab does: `wiki.shown`, cleared by Board, Chat (`show_ticket_board`) and Changes.
- Its folder: `<project folder>/<wiki folder>`, the wiki folder by `wiki::dir_of` from the
  snapshot's `wikiDirByRepo` (the engine's `WIKI_DIR_BY_REPO`), else `docs/wiki`.
- Read off the UI thread each time the tab is picked, and again when the project or its
  repository changes under it (`asked`). At most 1000 pages of 1 MiB each; dot folders and
  symlinks left out.

## What it shows

- **Pages** (left): the tree. The index first, then the pages its links name in order (markdown
  `[t](x.md)`, relative to the page, and a vault's `[[path|alias]]`, from the root, a short one
  matching the one page it ends), a list item's indent its depth; pages not linked last, by path.
  Titles: frontmatter `title`, else the first `# `, else the file name.
- **The page** (right): headings, paragraphs, list items, fenced code, rules; inline code (lime),
  bold, links (blue; a page link opens that page, a web link the browser). A table is drawn as its
  rows in a code block (shortcut). Breadcrumbs above, from the tree.
- **On this page**: the page's `##` and lower headings; a click scrolls to it (`ScrollHandle`).
- **Search** (the box, or `/`): each line, frontmatter left out, holding every word typed, any
  case, as "page · line N" and the line; a click opens the page at that line's block. Esc clears.
- **Footer**: a dot, lime (the window's green) when the newest of the record's `generatedAt` and
  the pages' `updated` is within 7 days, red when older or none; "Updated by PR #N · 2 hours ago"
  (the PR from the newest-updated page's `sources`, `#N` or `…/pull/N`), "Updated 3 days ago"
  with none, "No date in its pages". **Refresh** and **Open in editor** (`open_with_system`, the
  page's file).
- **No wiki yet.** with its folder and **Write it**. A finished `wiki` run's PR shows as
  "Written in <url>: it shows here once merged and pulled": the tab reads the checkout, not the
  PR.
- Write it and Refresh run `autopilot.sh wiki <owner/repo>` (`cli.autopilot`) in the
  background, as `blockodile wiki` does, and flash its answer. While the project's `wiki` item
  is queued, running, paused or blocked, both say "Writing the wiki…". A folder whose repository
  isn't read: "Its folder has no repository to write it for".

## Traps

- The run writes its pages on a PR branch: the tab shows them only once that PR is merged and
  the checkout pulled.
- This repository's own vault reads as a tree only with its wikilinks (a test reads it:
  `wiki::tests::this_repos_own_vault_reads_as_a_tree`).

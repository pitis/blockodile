---
type: architecture
project: blockodile
tags: [desktop, wiki, autopilot]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    apps/desktop/src/main.rs,
    apps/desktop/src/wiki.rs,
    apps/desktop/src/wiki_view.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/project_page.rs,
    apps/desktop/src/chat_view.rs,
    apps/desktop/src/model.rs,
    "#49",
  ]
---

# The Wiki tab

The Wiki tab reads the project's checkout ([[wiki/architecture/project-wiki|A project's wiki]]).
It shows the page tree, search, the selected page, its headings and the wiki's freshness.

## Where it is

- On the project page, between Board and Readiness. This uses the open project's folder even
  with no session. Escape clears an active search, then returns to Board. The hidden Board
  receives neither keystrokes nor card commands (`ProjectTab`, `board_has_keys`).
- In a project session, Wiki changes the body under the existing tabs. A standalone session
  keeps Chat or Terminal beside Wiki. In split layouts the chat block hosts Wiki and the
  terminal remains visible. Wiki search takes the keys while the terminal is hidden.
  Selecting a session returns to its content. Switching projects resets the wiki search.
- Its folder: `<project folder>/<wiki folder>`, the wiki folder by `wiki::dir_of` from the
  snapshot's `wikiDirByRepo` (the engine's `WIKI_DIR_BY_REPO`), else `.blockodile/wiki`. Until the
  snapshot and the folder's repository are read it says "Reading…" (the folder may be another),
  never Write it; when the engine's snapshot never loaded, it says the snapshot's error instead
  (`wiki::waiting`).
- Read off the UI thread (`wiki::read`, each file as `specs::read` reads one: a plain file, its
  first 512 KiB, lossy UTF-8, a cut page saying so) each time the tab is picked, and again when the
  project or its repository changes under it (`asked`). A read that lands for a place no longer
  asked is dropped (`wiki::keep`): a slow read of the last project would cover the shown one's. At most 1000 pages and 8 MiB in all; dot
  folders skipped; links, unreadable files and what's past the caps are counted ("2 pages left
  out"). A wiki folder that leads out of the checkout (a link) or can't be read is an error on the
  tab ("Couldn't read .blockodile/wiki: …"); only a missing folder is "No wiki yet.".
- The tree, titles and dates are worked out once per read (`wiki::Wiki`), the page's blocks and
  headings when the page changes, the search's hits when the query changes; never on a draw.

## What it shows

- **Pages** (left): the tree, built from the index's blocks (`wiki::blocks`): the index first, then
  the pages its links name in order (markdown `[t](x.md)`, relative to the page, and a vault's
  `[[path|alias]]`, from the root, a short one matching the one page it ends), a list item under
  the linked item above it with less indent (an unlinked label, a heading or a paragraph closes
  what's above); pages not linked last, by path. A link that climbs out of the wiki, or to a file
  that isn't markdown, is plain text. Titles: frontmatter `title`, else the first `# `, else the
  file name.
- **The page** (right): headings, paragraphs, list items, fenced code, rules; inline code (lime),
  bold, links (blue; a page link opens that page; only http, https and mailto open the browser). A
  table is drawn as its rows in a code block (shortcut). Breadcrumbs above, from the tree.
- **On this page**: the page's `##` and lower headings; a click scrolls to it (`ScrollHandle`).
- **Search** (`wiki::search_key`): the box, `/`, or typing under the tab opens it (so nothing typed
  there reaches the chat's draft); each line, frontmatter left out, holding every word typed, any
  case, as "page · line N" and the line; a click opens the page at that line's block. Esc clears,
  ↵ leaves it.
- **Footer**: a dot, lime (the window's green) when the wiki last changed within 7 days (a day-only
  date to that day's end), red when older or none. Last changed: the record's `generatedAt`, or
  the newest `updated` of the pages (`log.md` left out) when that day is as new; dates more than
  a day ahead are left out. "Updated by PR #N · today" (the newest PR the newest-dated pages'
  `sources` name) only when a page is newest; "Updated 2 hours ago" for the record; "No date in
  its pages". **Refresh** and **Open in editor** (`open_with_system`, the page's file, checked to
  be a plain file just before).
- **No wiki yet.** with its folder and **Write it**. A finished `wiki` run's PR shows as "Written in
  <url>: it shows here once merged and pulled"; while it is still open (your open PRs in the
  snapshot) there is no Write it or Refresh: "Its PR is still open: merge or close it before
  writing it again", and the engine refuses one too.
- Write it and Refresh run `autopilot.sh wiki <owner/repo>` (`cli.autopilot`) in the background,
  as `blockodile wiki` does, and flash its answer. While the project's `wiki` item is queued,
  running, paused or blocked, both say "Writing the wiki…". A folder with no repository: "Its
  folder has no repository to write it for".

## Traps

- The run writes its pages on a PR branch: the tab shows them only once that PR is merged and
  the checkout pulled.
- This repository's own vault reads as a tree only with its wikilinks (a test reads it:
  `wiki::tests::this_repos_own_vault_reads_as_a_tree`).

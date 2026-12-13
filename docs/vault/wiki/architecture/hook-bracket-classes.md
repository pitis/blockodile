---
type: architecture
project: blockodile
tags: [cli, hooks, globs, traps]
created: 2026-12-13
updated: 2026-12-13
sources: [apps/cli/src/evaluate.ts, apps/cli/src/evaluate.test.ts, apps/cli/src/shell.ts]
---

# How the hook reads a bracket class

The hook judges every word of a command as a possible file pattern
([[wiki/architecture/cli|CLI and agent hooks]]). A word with a bracket class (`[…]`) names
different files in different readers, so `widenClasses` in `evaluate.ts` reads it every way a
reader may, each class the matchers could take differently turned into `?` (a superset), and each
reading is judged like any glob (#18, #23). Each line below was checked in zsh 5.9, bash 5.3,
/bin/bash 3.2, macOS `find` and git 2.54.

- A class may hold a `/` in zsh, `find -path` and git (`.s[/s]h/id_rsa` is `.ssh/id_rsa`);
  bash ends the class's part at the `/` and takes the `[` literally. zsh reads a `[^]` that no
  later `]` closes as any character (`a[^]b` is `axb`); with a later `]`, every reader takes the
  first `]` as a member. A reader takes every class of a word the same way, so the word is read
  twice (bash's way and the wide one), not each class twice.
- bash 5 and macOS's fnmatch know `[:…:]`, `[=…=]` and `[.….]` (`find -name '.e[[=n=]]v'`
  matches `.env`), zsh and git only `[:…:]`, and each finds an element's close its own way. An
  opener that never closes is plain characters in zsh, bash 5.3 and git (`k[[.y]` is `k.`, `k[`
  and `ky`), matches nothing in macOS's `find`, and in bash 3.2 depends on the opener
  (`k[[.y]` is `k[y`, `k[[:y]` is `k:` and `ky`, `k[[=y]` is `k[`, `k=` and `ky`). So a class
  with an opener, or an escaped `]`, before its first `]` is read as ending at each `]` after
  it and as a literal `[`, each reading judged like any glob: `.a[] | [.b]` (a jq filter) is
  allowed, `.ss[[.h.][.]/id_rsa` (bash 5.3's `.ss?/id_rsa`) blocks.
- A shell expands braces before it reads a class (`.ss[[.h{],]}/id_rsa` is `.ss[[.h]/id_rsa`
  twice); `find` and git expand none. A word with both is read as written and as each
  alternative.
- Past three such classes (`MAX_FORKS`) or 64 readings (`MAX_READINGS`) the word asks, and is
  still judged: as written, by the readings found, and once the single way the hook read before
  #18 (`[[...]][[.e.]][[.n.]][[.v.]]` is `????`, which finds `.env`: a block, not an ask).
- `compile` hands a part to Node's matcher only for a class that holds an element (a search's
  glob; a command word's are widened first). A class that only starts with `.`, `:` or `=`
  (`[..]ssh`) is the regex's, which matches a leading dot as `find` and git do.
- Measured for #23: 8,000 generated bracket words (two seeds) given to the five readers and to
  the built hook in one scratch home. A reader named a protected file with 924 of them; the hook
  of #20 allowed 134 of those. A shell named it with 808: 807 blocked, 1 asked, none allowed.
  Everyday commands (82 of sed, grep, awk, jq, gh, find, git): the same verdicts as before. Ten
  commands timed, the median of 8 runs each: 62 to 79 ms (62 to 89 before).
- **Not read: `find -path` and a git pathspec let `?`, `*` and a class stand for a `/`**
  (`.ssh?id_rsa` and `.ssh[/]id_rsa` name `.ssh/id_rsa` there; 56 of the 8,000 words). The hook
  reads a word as a shell expands it. A command that walks a folder above a protected one is
  the shortcut at `judge` in `evaluate.ts`.

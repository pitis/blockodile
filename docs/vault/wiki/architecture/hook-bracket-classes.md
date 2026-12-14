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

## What the readers do, and what the hook reads

- **A class may hold a `/`** in zsh, `find -path` and git (`.s[/s]h/id_rsa` is `.ssh/id_rsa`);
  bash ends the class's part at the `/` and takes the `[` literally. zsh reads a `[^]` that no
  later `]` closes as any character (`a[^]b` is `axb`); with a later `]`, every reader takes the
  first `]` as a member. A reader takes every class of a word the same way, so the word is read
  twice (bash's way and the wide one), not each class twice.
- **Element openers.** bash 5 and macOS's fnmatch know `[:…:]`, `[=…=]` and `[.….]`
  (`find -name '.e[[=n=]]v'` matches `.env`), zsh and git only `[:…:]`, and each finds an
  element's close its own way. An opener that never closes is plain characters in zsh, bash 5.3
  and git (`k[[.y]` is `k.`, `k[` and `ky`), matches nothing in macOS's `find`, and in bash 3.2
  depends on the opener (`k[[.y]` is `k[y`, `k[[:y]` is `k:` and `ky`, `k[[=y]` is `k[`, `k=` and
  `ky`). So a class with an opener before its first `]` forks: it is read as ending at each `]`
  after it in its part, and as a literal `[`. `.a[] | [.b]` (a jq filter) is allowed,
  `.ss[[.h.][.]/id_rsa` (bash 5.3's `.ss?/id_rsa`) blocks.
- **An escaped `]`** is a member to every reader (`a[x\]b]` is `a]`, `ab` and `ax`). The matchers
  here don't all take it so: a class that closes after one is `?`. macOS's fnmatch also ends the
  class at the escaped `]` once an earlier member has matched: `find -name '.[e\]n[v]'` matches
  `.env` (`e` matched, the class ends at the `\]`, `n[v]` follows). So such a class is read as
  ending there too, where a member comes before the `\]` and the class is not negated (a member
  matched: no match). A regex's `[^\]]` any number of times stays one reading; six classes like
  `[a-z\]]` are 64 readings, a seventh asks. A class that only an escaped `]` could close forks
  like an opener (`find -name '.en[v\]'` matches `.env`).
- **Braces.** A shell expands them before it reads a class (`.ss[[.h{],]}/id_rsa` is
  `.ss[[.h]/id_rsa` twice); `find` and git expand none. An unquoted word with both is read as
  written and as each alternative. Past 256 alternatives it asks: its readings can't be trusted to
  (a class widened to `?` takes a brace with it, `[^x{],]}` is `?,]}`, and they count half as
  many). A quoted word reaches a shell only another way round (`xargs -I% sh -c 'cat %'`): its
  alternatives are read where a brace or a comma sits between its first `[` and last `]`, which a
  regex's `[a-z]{2,}` has not; elsewhere the two orders give the same. An alternative no class
  changes is not counted: the word as written is judged with the rest, and its own braces name
  it (the prose of a JSON body).
- **The caps.** Past three forks (`MAX_FORKS`) or 64 readings (`MAX_READINGS`) the word asks,
  whatever was read, and is still judged: as written, by the readings found, and once the single
  way the hook read before #18 (`[[...]][[.e.]][[.n.]][[.v.]]` is `????`, which finds `.env`: a
  block, not an ask).
- **`compile`** (a part as a name test, for the walk on disk). A class that holds an element goes
  to Node's matcher, which knows `[:…:]` only (`matchesGlob('xenv', 'xe[[=n=]]v')` is false): a
  search's glob, or a command word as written past a cap (its other readings are widened first).
  An opener after a `[` that closes no class (`k[[.1.]`) is read both ways: bash 5's (a literal
  `[`, then a class) by the regex, and zsh's, git's and the search tools' (one of `[`, `.`, `1`)
  by Node. A class that only starts with `.`, `:` or `=` (`[..]ssh`) is the regex's, which matches
  a leading dot as `find` and git do. A range out of order is any character: git takes its start
  (`[n-a]` is `n`), bash 3.2 and `find` take `id[:_-:]rsa` as `id_rsa`, Node matches nothing.

## Measured (#23, the built hook, readers and hook in one scratch home)

- **One to three classes a word**: 8,000 generated words (two seeds), and 3,000 more from a
  fresh seed once the review's fixes were in. A reader named a protected file with 924 and 343.
  Allowed by the hook of #20: 134 and 48 with the two folders protected, 224 and 87 with the two
  files protected by name. Allowed now: 56 and 24 either way, all of the kind under "Not read".
  Where a shell named it (808 and 295): none allowed; 1 of the 808 asked (3 by name).
- **Four to six classes a word** (past the forks cap; the review's 1,200 words and 800 from a
  fresh seed): a reader named a protected file with 863 and 562. Allowed by the hook of #20: 41
  and 31 (63 and 48 by name). Now: none; 10 and 12 asked (22 and 19 by name), the rest blocked.
- **Classes with an escaped `]`** (1,500 words made for `find`'s early end): a reader named a
  protected file with 885. Allowed by the hook of #20: 70 (187 by name). Now: none, all blocked.
- No word of any set got a weaker verdict than before.
- 142 everyday commands (sed, grep, awk, jq, gh, find, git, curl, rg, perl): the same verdicts as
  before.
- **Time**, the median of 8 runs: 59 to 91 ms on 17 everyday commands (60 to 92 before); a 550 KB
  JSON body 322 ms (268 before). A word that asks for its readings costs up to 80 ms more, each
  of its 64 readings being judged: a 180 KB body with one 1.3 s (0.6 before). The hook stops at
  3 s and blocks: 500 such words in one command (0.9 s and an ask before), or 256 brace
  alternatives of a 200 KB word (0.6 s and an ask before).

## Not read, and what it costs

- **`find -path` and a git pathspec let `?`, `*` and a class stand for a `/`** (`.ssh?id_rsa`
  and `.ssh[/]id_rsa` name `.ssh/id_rsa` there; the 56 above). The hook reads a word as a shell
  expands it. A command that walks a folder above a protected one is the shortcut at `judge` in
  `evaluate.ts`.
- **A quoted regex that is a class holding a `/`, then `*`** (`grep -o '[^/]*' f`, `'[a-z/]*'`,
  `'[^/]*/'`) is `?*` in the wide reading, which names every file of the folder: a block where
  the folder holds a protected dotfile, as `grep -o '[^,]*' f` already was. `find . -name '[^/]*'`
  needs that reading. Unchanged: `'[^/]*$'`, `'[^/]+'`, `'s|[^/]*/||'`, `-F'[/]'`.
- **More than 64 brace alternatives beside a class that is widened**
  (`ls {a,b,c,d}{a,b,c,d}{a,b,c,d}{1,2}[!0-9].txt`) asks: each alternative is a reading. So does
  a quoted word like that with a brace or a comma between its brackets.
- **A command string handed to a program the parser doesn't know as a shell** (`watch '…'`,
  `fish -c`, `csh -c`, `su -c`) is one quoted word, not a command: `watch 'cat ~/.ssh/id_rsa'` is
  allowed, before #23 and after (#27).
- zsh with `extendedglob` was not checked.

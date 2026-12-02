# Example modules

blockodile.dev's examples that ship (/docs/modules/web-modules: "Copy one to start"). Each folder is
a module: copy it into `~/.config/blockodile/modules/` and it shows in ⌘K as Add <name> within a
second.

```sh
mkdir -p ~/.config/blockodile/modules && cp -R apps/desktop/examples/localhost ~/.config/blockodile/modules/
```

- `files`: a fuzzy file finder and a CodeMirror editor; ⌘S saves with `fs.write`, a new path makes
  the file. A file an agent changed shows its new text, or, over unsaved edits, asks before a save
  goes over it. Built: edit `src/files/page.html` or `editor.js`, then
  `pnpm --filter @blockodile/desktop bundle:files` writes `files/index.html` (the test checks they
  match). The page opens with every bundled package's LICENSE, which MIT asks for: CodeMirror's
  files carry no license comment of their own.
- `gitdiff`: the session folder's changes, a block a file with +n/-n (its diff read when opened), in
  Unstaged, Staged, Last commit, History and This turn (what changed since the agent last started
  working).
- `localhost`: the TCP listeners on this Mac (`lsof`); an http one opens in the browser on a click,
  and stop (then sure?) ends its process.

`examples.test.mjs` tests their pure parts (`make desktop-test`).

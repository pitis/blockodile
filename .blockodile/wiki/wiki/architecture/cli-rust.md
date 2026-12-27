---
type: architecture
project: blockodile
tags: [cli, hooks, rust, traps]
created: 2026-12-27
updated: 2026-12-27
sources: [apps/cli/rust/src, apps/cli/rust/examples/batch.rs, apps/cli/test/rust.ts, Makefile, hooks/update.sh]
---

# Why the CLI is Rust

Every `blockodile` command is one Rust program, `apps/cli/rust` (#85, PR #160). It replaced a TypeScript
bundle that `apply` installed with its own copy of Node. The engine stays Bash, the Herdr tab JavaScript.

The hook runs before every action of every agent: an ordinary call takes 4 ms, against 77 ms for the bundle
on Node 24 (median of 60, 2026-12-27, one Mac). The program is 4 MB, against 118 MB for Node.

## Installed

`bin/blockodile` is still the shell launcher that makes the hook fail closed ([[wiki/architecture/cli|CLI]]);
`lib/blockodile` is the program. `apply` removes an older install's `node` and `lib/blockodile.mjs` where
they are as it wrote them. The first update to this version runs in the old updater, which
knows nothing of the new files: it says once that they wait for your approval.

Building needs Cargo and nothing of Node. The mod's settings (`settings-store.mjs`, run by the installed
Node) are the command `blockodile settings <json>`.

## Tests

`apps/cli/test` runs the built program, as an agent, Chrome, Herdr or you would. Where a test asks one
function (a parser, an agent's answer), it goes through `examples/batch.rs`, which isn't shipped.
What only the inside can show (root's folders, the read limits) is in `cargo test`. `glob.test.ts` holds
`minimatch.rs` to the matcher in the Node that runs it.

Before the TypeScript was removed, both were run on the same input: the hook's own tests and 4,000 made-up calls
a round with no difference, 4,080 random `readiness` and `processes` runs, and 126 sequences of
`apply`, `--lock`, `--off`, `status` and `processes`. The answers in
`test/__snapshots__/hook-limits.test.ts.snap` are what the TypeScript hook says too.

## What differs from the TypeScript CLI, on purpose

The hook is as strict or stricter, but for the letters and the memory cap.

- JSON nested deeper than 128, or a number past the largest (`1e400`), is invalid JSON: exit 2.
- Half of a surrogate pair is U+FFFD in a message, and refused in a key.
- `ſ` and `ı` match `s` and `i` in a glob. Protected names match a little more; a word such as `!(ſ)`
  matches less. Of 400,000 generated globs, 3 differed, each for this.
- The memory cap is 1 GB for the whole program (Node's: 256 MB for its worker), so a few huge commands
  that Node gives up on, and blocks, are judged by their words instead.
- `hook --help` exits 2.
- Errors for bad options, invalid JSON, a wrong shape and a file that can't be read are one plain line in its own words.
- `apply --off` also removes the link in `~/.local/bin`. A damaged `applied.json` is moved to `.bak` and no longer
  stops `apply`. Numbers and key order in your agents' settings stay as you wrote them.

## Traps

- **Exit 2 has five guards** (`hook.rs`, `crash.rs`, `main.rs`): a panic is caught, the main thread keeps
  the 3 s, a crash's signal is handled on a stack of its own, the allocator has a cap, and an answer
  that can't be written is an error.
- **Never copy a build over a program that ran** (`cp`): macOS ends it. The Makefile's `put` and `apply`
  write beside it and rename.
- JavaScript's regular expressions come from `regress`, not `regex`: the rules use lookbehind, and
  JavaScript's `\s`, `\b` and case folding.
- Lengths are counted in UTF-16, as the rules were written. Counting from the start for each match made a 1 MB
  paste of secrets take 3 s (the watchdog blocked it); `secrets.rs` counts on from the last match.
- A tool named like a method of every JavaScript object (`constructor`) is blocked on purpose: the old CLI
  blocked it by accident.
- `serde_json` needs `preserve_order` and `float_roundtrip` to read as Node does.

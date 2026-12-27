---
type: architecture
project: blockodile
tags: [cli, hooks, rust, traps]
created: 2026-12-27
updated: 2026-12-27
sources: [apps/cli/rust/src, apps/cli/test/parity, apps/cli/vitest.parity.config.ts, Makefile]
---

# The Rust version of the CLI

`apps/cli/rust` is the first part of #85: `blockodile hook <agent> <event>` in Rust, beside the
TypeScript one, which is still the one `apply` installs. Any other command says it isn't in the Rust
version yet and exits 2.

**A rule changes in both** until the switch: `packages/core/src` and `apps/cli/src` are what it is a port
of, file by file (each module's first line names its source).

An ordinary call takes 4 ms, against 77 ms for the bundle on Node 24 (median of 60, 2026-12-27, one
Mac); the program is 2.7 MB, against 118 MB for Node.

## The comparison

`pnpm --filter @blockodile/cli test:rust` (in `make check`, after the workspace's checks) builds it and:

- runs the CLI's and core's own tests with their functions wrapped, so each call also goes to Rust and a
  different answer fails the test (`test/parity/setup.ts`);
- makes up 4,000 calls from all four agents, and as many commands for the parser alone, in a folder
  with protected files and links. `PARITY_CASES` and `PARITY_SEED` make other ones;
- sends raw text (equal keys, number-like keys, broken UTF-8) to both hooks;
- makes the Rust hook hang, panic, overflow its stack and run out of memory: each must exit 2.

## What differs, on purpose

Each is as strict as Node's or stricter, but for the letters and the memory cap.

- JSON nested deeper than 128, or a number past the largest (`1e400`), is invalid JSON: exit 2.
- Half of a surrogate pair is U+FFFD in a message.
- `ſ` and `ı` match `s` and `i` in a glob. Protected names match a little more; a word such as `!(ſ)`
  matches less. Of 400,000 generated globs, 3 differed, each for this.
- The memory cap is 1 GB for the whole program (Node's: 256 MB for its worker), so a few huge commands
  that Node gives up on, and blocks, are judged by their words instead.
- `hook --help` exits 2.

## Traps

- **Exit 2 has five guards** (`hook.rs`, `crash.rs`, `main.rs`): a panic is caught, the main thread keeps
  the 3 s, a crash's signal is handled on a stack of its own, the allocator has a cap, and an answer
  that can't be written is an error.
- JavaScript's regular expressions come from `regress`, not `regex`: the rules use lookbehind, and
  JavaScript's `\s`, `\b` and case folding.
- A JavaScript string is UTF-16. Counting its length from the start for each match made a 1 MB paste of
  secrets take 3 s (the watchdog blocked it); `secrets.rs` counts on from the last match.
- A tool named like a method of every object (`constructor`) is blocked by accident in TypeScript, and on
  purpose in Rust.
- `serde_json` needs `preserve_order` and `float_roundtrip` to read as Node does.

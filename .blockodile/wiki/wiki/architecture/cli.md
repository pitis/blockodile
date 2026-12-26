---
type: architecture
project: blockodile
tags: [cli, hooks, agents, apply, traps]
created: 2026-10-30
updated: 2026-12-21
sources:
  [
    apps/cli/src/main.ts,
    apps/cli/src/commands/hook.ts,
    apps/cli/src/local-rules.ts,
    apps/cli/src/decision-log.ts,
    apps/cli/src/commands/apply.ts,
    apps/cli/src/agents/user-hooks.ts,
    apps/cli/src/commands/status.ts,
    apps/cli/src/shell.ts,
    apps/cli/src/evaluate.ts,
    apps/cli/src/agents/input.ts,
    apps/cli/test/fixtures/README.md,
    packages/core/src/files.ts,
    packages/core/src/policy.ts,
  ]
---

# The `blockodile` CLI and agent hooks

Commands: `status [--json]`, `apply [--off]`, `sudo apply --lock | --unlock`, `hook <agent> <event>`, `readiness [<folder>] [--json] [--last]` ([[wiki/architecture/readiness|Readiness]]), and the agent's (`commands/agent.ts`): `start`, `approve`,
`reply`, `continue`, `retry`, `skip`, `cancel`, `pause`, `resume`, `tail`, `usage`, `wiki` ([[wiki/architecture/project-wiki|Project wiki]]), `automation` ([[wiki/architecture/automations|Automations]]), `update` ([[wiki/decisions/2026-12-26-update-from-main|main, with nothing to approve]]), each the installed engine's
own command (`start` is its `run`), run with argv and the terminal's stdio, and `agent install
[--from <folder>] | uninstall | doctor | trust` (`install` copies the `config.env`, the automations
and `.state/` of an Autopilot run from its folder into `~/.config/blockodile/config.env` and `~/.local/state/blockodile/`, never over
what's there, then `trust-guards` and `install`). `apply` copies the engine (what the guards hash,
and `config.example.env`) from beside the bundle (`lib/agent`, or the repo the bundle was built in)
into `<install dir>/lib/agent/`, plain files only: never through a symlink planted in the repo. `--off` removes them and the engine's
emptied folders. Without an engine it says the agent isn't installed. In a terminal (stdin a TTY), an
`apply` that changed the bundle or the engine asks at once: the engine's `trust-guards --ask` shows the changed
guard files in the approval dialog and trusts them only on Approve. Otherwise the next run waits for the
window's Approve ([[wiki/decisions/2026-12-14-own-text-and-install-approval|own text and install approval]]). The agent's commands refuse to
run as root (your config, state and tick would end up root's). `status`
lists the agent's queue (the engine's `status`); `--json` says only `agent.installed`, since the
engine asks for it before every run. `--json` also says `userHook` (`on`, `missing` or `off`: your
`~/.claude/settings.json` holds both of your install's hooks, or not, or turns every hook off with
`disableAllHooks`), `locked` and `lockCurrent` (the Lock's managed hook is the default's, and its
bundle's sha256 is your install's), and `applied` (rules readable, and your hook on or the Lock). Test overrides: `BLOCKODILE_HOME` (state dir, default
`~/.blockodile` under the passwd entry's home), `BLOCKODILE_ROOT` (prefix for every system path
`apply` writes). `BLOCKODILE_RUN` is a run label and the only "unattended" marker for agents with no headless signal; Autopilot sets it to the
item's id on every run. The installed wrapper gives the hook none of the overrides (below).

`status --json`'s `applied` is true when all of these hold:
- `rules.json` can be read, since otherwise the hook blocks every action;
- Claude Code's managed settings (`claudeSettingsPath`) are on this machine as `apply` wrote them:
  `applied.json` lists the file with a sha256, and the file (not a link) still has it
  (`claudeHookState()`, the same test `off` uses);
- and they are the default's, as `apply` writes them: managed settings with anything else in them
  (locked hooks, other knobs) read as not applied until `apply` runs again.

`hooksLocked` is that file's own `allowManagedHooksOnly`, which the default never sets.
Autopilot starts a run only when `applied` is true and `hooksLocked` is false. The text output says
`Claude Code hook: applied`, or how to apply it.

**The policy is core's `DEFAULT_POLICY`** (secrets blocked, an ask nobody can answer blocked,
`~/.blockodile/**` protected), with this Mac's rules on top
([[wiki/architecture/ai-governance|AI governance]]). The hook reads no other file to decide. Of
`applied.json`, `apply` reads only `files` (what `--off` removes or restores). An unknown option
to `apply` exits 1.

## How a hook call flows

1. The agent runs `<install dir>/bin/blockodile hook <agent> <event>` with the payload on stdin.
2. The **wrapper** (shell) runs the pinned `<install dir>/node` under `/usr/bin/env -i`, with
   `PATH=/usr/bin:/bin` and only what the CLI reads: `BLOCKODILE_RUN`,
   `CLAUDE_CODE_SESSION_ATTENDED`, `TMPDIR`, `LANG`, and the shell's `HOME` as
   `BLOCKODILE_SHELL_HOME` (no `HOME`: node takes the passwd entry's). For `hook` it maps every
   exit status except 0 and 2 to 2 and exits 2 if the bundle is missing. Other subcommands keep
   the user's env and statuses. Test the environment filter with library search paths. Injecting
   a missing library can abort the test shell itself on macOS. A variable an adapter starts to read must be added there.
3. The **worker** (`worker_threads`) decides; the main thread's 3 s watchdog terminates it and
   exits 2 ("blockodile: timed out"). Slowness becomes a block, never an agent-timeout allow.
4. `adapter.normalise` (payload + env) gives actions: shell command, file, search, `file:` URI,
   MCP call, or `unreadable` (a known file tool naming no path: blocked). A prompt has no
   action: it is the scanned `input`. Codex uses Claude Code's protocol (`hookPayload`,
   `hookAnswer`); the shared readers are in `agents/input.ts`.
5. Shell commands go through `parseCommand` (`shell.ts`): every simple command as written and
   **masked** (a run-time word `$X`, `$(…)`, a glob or a brace becomes core's sentinel), with
   wrapper tails (`sudo`, `timeout 5`, zsh's `noglob`, `nocorrect`, `-`, `coproc`, `builtin`,
   `repeat N`). It reads command strings passed to fish, csh, tcsh, su and script with the same
   parser as `sh -c`. Fish profile and feature flags consume their values. For macOS `script`,
   the command starts after the log file, including with a grouped timing option such as `-qt 0`.
   Known wrapper options distinguish `sudo -u me watch` from an argument in `sudo grep watch`. This covers common syntax, not every shell dialect. It joins watch operands
   as shell text unless `-x` or `--exec` selects direct execution. A written match blocks; a match through a run-time word asks. Unreadable input is
   `unparsable` (an ask). Each word is checked against `protectedFiles` from cwd and from every
   literal `cd`/`pushd` target and program's own folder option (`-C`, `--chdir`, `--directory`),
   and a symbolic `ln`'s own names also from where its link may go
   (the system reads a link's relative target from there), with `~`/`$HOME` read as both the passwd
   home and the shell's `HOME`, `~+` as the cwd and `~name` as the folder beside the home, through option values (`-Wl,@.env`, `-i!.env`, `-Fa=<.env`), brace expansion (quoted
   braces stay literal) and a bounded on-disk walk.
6. `decide`: the strictest check wins. **Two kinds of ask:** an ask rule matched as written
   follows `policy.agents.unattended.ask` in an unattended run (`BLOCKODILE_RUN`, or the agent's
   headless marker); the hook's own uncertainty (`shell:unparsable`, `files:glob`, a match that
   rests on a run-time word, a cap) blocks there. Where you are there, a command it can't parse
   (`shell:unparsable`) is a **warn** (logged, no prompt: your agent's own permissions decide; the
   owner, 2026-12-06, after a prompt on every such command made the hook unbearable). It is still
   read loosely (split on `; & | ( ) newline` and quotes, a rule matched at any word): a protected
   file or a blocked command anywhere in it asks, so `cat .env; case …` is no way around a block.
   What may be a blocked command or a protected file (a run-time word, `files:glob`) still asks. Where the agent has no working ask (`canAsk`:
   Codex, Gemini, Cursor's `preToolUse`, read and prompt hooks; Claude Code prompts) an ask rule is
   decided, logged and answered as a block, saying the agent can't ask for approval.
   **This Mac's rules** (`~/.blockodile/rules.json`, `local-rules.ts`): when it holds any, the
   action is decided again with them added to the policy's, and the stricter answer is kept, named
   `local:<rule>` and "local rule" in the message (a rule of the default's is just "rule"). Decided
   twice, not merged once, so the message names whose rule decided. A file that can't be read
   fails closed.
7. `adapter.respond` prints the answer. allow and warn print nothing and exit 0, so the agent's
   own confirmation still runs; **Cursor is the exception**: with `failClosed`, no output
   blocks, so it answers an explicit `{permission:"allow"}`.
8. Every non-allow decision is a line in `decisions.jsonl` (`decision-log.ts`), and so is a hook
   error: when, the
   agent, the kind, the decision and the rule, never the command, file or prompt. It also keeps
   `call`, the agent's id for the tool call (Claude Code's `tool_use_id`, only when it is
   id-shaped): an opaque id, still never what ran. The desktop window's rules feed reads it, and
   its chat puts each ask and warn under the call it was about.

## Where files live

- `~/.blockodile/`: `rules.json` (written by hand: `commands.block`,
  `commands.ask`, `mcp.block`, `protectedFiles`, nothing that loosens; strict keys; `status`
  counts them, or says a broken file blocks everything), `decisions.jsonl` (the last 1,000,
  trimmed once past 1,100). The hook reads nothing else there. `apply`'s managed settings carry the
  default policy only: local rules are the hook's alone. **Trap:** so a protected _name_ in `rules.json`
  (`.env.production`, no folder) gets no native `Read()`/`Edit()` deny, and the hook lets a folder
  search (Grep over `.`) past it: it can be read that way. A pattern anchored to a folder
  (`~/.aws/**`) is still caught for a search of a folder above it. Blocking such searches
  would block every Grep in a repo holding a matching file: the owner's call.
- **`blockodile apply` runs as you** (it refuses root: the install, its link and your settings
  would be root's). Your folder: `~/Library/Application Support/Blockodile/` (macOS) or
  `~/.local/share/blockodile/`: `bin/blockodile` wrapper, `node` (a copy of the running Node,
  smoke-run under its temp name and renamed into place only if it runs), `lib/` bundle and
  `lib/agent/` engine, `applied.json` (sha256 manifest: only files we wrote are removed by
  `--off`). A PATH link at `~/.local/bin/blockodile`, never over another install's. Every parent
  must be yours or root's and not group/world-writable; writes are temp + rename.
- **Each detected agent's own settings get the hook merged in** (`agents/user-hooks.ts`,
  `mergeInto`): Claude Code `~/.claude/settings.json` (and `disableAllHooks: true` taken out,
  said as `turned disableAllHooks off in <path>`), Codex `~/.codex/hooks.json` (Codex runs it
  only once you trust it in `/hooks`: `apply` says so), Gemini CLI `~/.gemini/settings.json`
  (timeout in ms), Cursor `~/.cursor/hooks.json` (flat, `failClosed`). Ours are found by their
  command (`isOurs`: `blockodile hook <agent> `, from any install folder), so a re-apply replaces
  them and `--off` takes out only them, never the file. A file that isn't a JSON object, or whose
  hooks aren't in a known shape, is left as it is (`not changed <path>: …`); a symlinked one
  (dotfiles) is written through, the link kept. No backups: the file stays yours.
- **The Lock** (`sudo blockodile apply --lock`, Settings → Safety): root-owned, in
  `/Library/Application Support/Blockodile/` (macOS) or `/opt/blockodile/`: the runtime, bundle
  and wrapper, and each detected agent's managed files below, recorded in its own `applied.json`
  (a foreign file backed up, never over an older `.bak`). No engine, link or Chrome host. Every
  parent must be root-owned; symlinks are refused. `--unlock` removes what it lists, which also
  removes a whole install from before Part 1 (engine, host, `/usr/local/bin` link). It writes no
  `allowManagedHooksOnly`.
- Managed files per agent (the Lock's, under `BLOCKODILE_ROOT`): Claude Code
  `…/ClaudeCode/managed-settings.json` (macOS) or `/etc/claude-code/`; Codex
  `/etc/codex/requirements.toml`; Gemini `…/GeminiCli/settings.json` and, always (so emptying
  the list removes old rules), `policies/blockodile.toml`; Cursor `…/Cursor/hooks.json` (macOS)
  or `/etc/cursor/`.
- Every hook command is shell-quoted (the macOS path has a space).

## Support per agent

- **Claude Code 2.1.314: recorded and dogfooded** (without sudo, `claude -p --settings`): force
  push blocked, Read `.env` blocked, a `sk_live` key in a prompt blocked (`UserPromptSubmit`),
  `BLOCKODILE_RUN` + an ask-rule command blocked as unattended (2026-10-30). **Not yet run:** the real `sudo blockodile apply --lock` / `--unlock` on system paths (owner).
- **Gemini CLI, Codex, Cursor: docs-only, untested.** Fixtures and adapters are written from the
  vendors' docs (`apps/cli/test/fixtures/README.md` lists what to record). Guessed: whether `BLOCKODILE_RUN` reaches them, Cursor's headless
  marker. Codex has no native file rule and no name-based MCP allowlist: protected files and MCP
  names are the hook's alone (commands, `apply_patch` headers, MCP inputs). Gemini `grep_search`
  takes `dir_path` and `include_pattern` (0.39.1 bundle); a Gemini search is judged from every
  root it may start at, and its include is walked at every depth (`sub/*.local` as
  `sub/**/*.local`, as git grep lets `*` cross `/`).

## Traps

- **Exit 1 is an allow in every agent**, and so is a hook that times out or is not found.
  Hence exit 2 for every failure, the watchdog, and the wrapper's mapping. Only the `Limit`
  class (a cap) becomes a `files:glob` ask; any other throw in a check is a bug and exits 2.
- **curl expands quoted URLs and uploads** (#32). The hook checks local `file:` paths
  and `-T` values as patterns. It expands URL and upload globs by curl's own rules
  (`expandCurlGlob`: any `{…}` is a set, `{h}` too, a `\` inside one escapes, `[a-z]` is a
  range) before decoding local paths. Output names and headers stay option values. For a
  direct curl with recognized options, repeated quoted inputs stay literal when every use has
  `-g` or `--globoff`.
  Ambiguous options keep the pattern checks.
- **A quoted word its program reads as no glob is not a pattern** (#25, `BODIES` and `bodyWords`
  in `evaluate.ts`): in a command made only of `BODIES` programs (`jq`, `grep`, `egrep`, `fgrep`,
  `rg`, `curl`, `gh` with one of its own commands) and `PLAIN` ones (`cat`, `head`, `sort`, …),
  each by its bare name, a quoted word whose only place is a text the program takes as a filter, a
  regex or a body (jq's and grep's words outside an option, `-e`; `curl -d` not itself another
  option's value, `--data*`, `--json`; `gh --jq`) is judged only as the path it may also be
  (`jq . '.env'` still blocks), not read as a glob. A long option the list doesn't name, and the
  word after it, stay patterns (grep reads `--incl` as `--include`), as do rg's `-g`, a redirect's
  target and every word of a jq with `--arg`/`--rawfile`. Anything else in the command (a shell, a
  builtin, an assignment, `env`, `xargs`, `./jq`, a `()`, a curl with an option but its body ones, `-H`, `-X`, `-o` and a few flags (`-K -` or `--variable x@-` read a body printed into it as curl's own options), a `PLAIN` program with any option (`sort --compress-program=sh`)) and no word is a body: each of those can
  change what `jq` runs (`BASH_ENV`, `BASH_FUNC_jq%%`, `ZDOTDIR`, `functions[jq]`, `autoload`,
  `read PATH`, a gh alias), and the two reviews of #30 found every one. Not bodies at all: `awk`
  and GNU `sed` (they hand text to sh: `system`, the `e` flag) and `find -regex` (it picks files).
  No size limit applies: a 108 KB `curl -d` body is
  allowed in about 6 ms. Before, a jq filter with four `[.x]` groups hit `MAX_FORKS`, and a JSON
  body of about 3 KB (or ten objects) asked with the neutral `files:glob` text (which cap: **unverified**).
  Still asking: more than 64 brace alternatives beside a negated class in an unquoted word
  (`ls {a,b,c,d}{a,b,c,d}{a,b,c,d}{1,2}[!0-9].txt`), the shell's own expansion.
- **`files:glob` is the hook's own ask, not a rule**: it can't tell which files a word names. One
  of them says so in plain words (`GLOB_ASK` in `evaluate.ts`): a quoted word with more bracket
  readings than the hook takes (below), when no other check of the command asks as
  strictly. "blockodile: confirmation needed: Blockodile can't tell which files this word names,
  and Yes runs the command whatever they are. It is safe to allow if the word isn't a file pattern
  (a jq filter, a regex): <word>". An unquoted word is the shell's to expand, so it never gets those
  words, and neither does a command the parser can't read (nothing says what was quoted). Every
  other `files:glob` ask keeps `confirmation needed for rule "files:glob"`: a cap (braces, a
  walk, `cd`, `ln`, a flag cluster), a `file:` URI that can't be decoded, a search glob the
  matchers can't read (`\`, `@(…)`), a `.*`, `.?` or `.[…]` part with more after it. A block (unattended,
  or an agent that can't ask) has the usual `blocked by rule` text.
- **Readers take a bracket class in different ways** (zsh, bash 5, bash 3.2, `find`, git), and a
  command word is read every way: [[wiki/architecture/hook-bracket-classes|How the hook reads a
  bracket class]] (what each reader does, the caps, what was measured, what is not read and what
  it costs). Past three classes the readers end differently, 64 readings or 256 brace
  alternatives, the word asks.
- **A glob word is walked on disk, on a budget**: each word walks 10,000 steps and entries of its
  own (`MAX_GLOB_VISITS`), then draws on 50,000 the decision spares (`MAX_SPARE_VISITS`), so a
  costly word never starves a cheap one after it. A folder's listing is kept for the decision: a
  word's alternatives and its `**` and `*` readings list it once, and reuse costs a sixteenth.
  Before, at 10,000 per word and a fresh read each time, `rg --glob '**/package.json'` asked in
  any repo over ~4,500 files. Measured 2026-12-07 on a 967,000-entry tree, where the walk is cut
  short: ~0.35 s for a decision, ~0.65 s with a `rules.json` (the hook then decides twice, each
  with its own budget), 1.1 s the first time, against the 3 s watchdog.
- **With one part after it, a shell word's `**` looks one level into `node_modules`,
  `.pnpm-store` and `.git` and no deeper** (`INSTALLS`): `**/package.json`, `**/*.ts`. zsh 5.9
  and bash 5.3 walk through no link there, so what it could find deeper is a file by its name.
  Not seen: a protected file deeper in an install that the word's text doesn't give away
  (`**/?env.local`), and a link planted there to a protected file (`node_modules/a/c ->
  ~/.ssh/config`, then `cat **/c`). An `ln -s` straight into the install is blocked: each of
  its names is a folder its link may go in, and so is that name's own folder, and the names
  before it are read from there by their text (`linkReads`; before, from the cwd alone, where
  `../../../.ssh/config` named nothing, and the two commands read a file a path rule protects:
  tried 2026-12-07 on PR #9's first build). A target comes before its link; where a `-t DIR` may
  be there (GNU's) or a name is said twice (`ln -s node_modules/a ../../../.ssh/config
  node_modules/a`, or first as an option's value), every name is read from every name's folders.
  An unquoted brace is expanded first, as the shell does before `ln` runs (`.ss{h,}/config`,
  `-{s,f}`, `node_modules/{a,b/c}/d`); a quoted one is a name. `-` is a name, and so is every
  word after `--` (a folder may be named like a flag). A flag may hide in a `$VAR` or a
  wildcard: with one among its words an `ln` is read as if `-s` and `-t` were there,
  and only one with no `s` in a flag is left as a hard link (its source is the cwd's). A
  wildcard in the folder is read as a name (part for part, the target's `..` climb
  the same, unless it matches a link to a folder at another depth). Each read is a text match from the folder's real paths, nothing looked up per word;
  past 32,768 of them a command asks (one `ln` of about 180 names; about 125 after a `cd`,
  behind `sudo`, with a `-t` or with a name said twice; about 90 with a `$VAR` or wildcard
  word and 60 with that behind `sudo`, since the parser lists such a command again; 280 names
  took 2.8 s when each read went to the disk). A deep folder counts for more, once for each 32
  folders of its depth, for each read and for itself (to resolve it): about 100 names 90 deep,
  32 at 500. So the rule adds at most about 0.15 s to a command; what the words cost without it
  is not capped (eight 500-deep words after five `cd` are read from 32 folders: 1.2 s in any
  command, a `cat` too). Still
  planted unseen: a link made elsewhere and moved in (`ln -s … c && mv c node_modules/a/c`, `cp
  -P`), one through a link in the target's path, made by this command or an earlier one (`ln -s
  ../../.. node_modules/a/h`, then `ln -s h/.ssh/config node_modules/a/c`: a read is by its
  text; a lookup for each was 361 ms at the cap against 47), a folder or target in a `$VAR`,
  `~-` or `~1`, a `**` in the folder, a wildcard folder that matches a link to a folder at another
  depth (`node_modules/a*/c` where pnpm links `a`), a folder named `~` (quoted) or like a flag
  after a `--` that a variable hides, a wildcard in the target that hides the name (`.ss*/config`,
  with a decoy it matches from the cwd), an `ln` behind a wrapper the hook does not know (`arch`),
  one whose names come from a pipe (`… | xargs ln -s T`; written out after `xargs -I{}` they are
  read) or that `find -execdir` runs in the match's folder, one named by a variable, `cp -s`,
  `install -l s`, a script, an archive, a repo that commits its `node_modules`.
  Over-read: a name may be a folder, so `ln -s ../../.ssh/config c` is blocked though `c` would
  be a link in the cwd, and `-t a/b` is read from `a` too; with a wildcard or a `$VAR` among its
  words a target's own folder counts (in a run, `ln -s ~/*.json .claude/settings.json`). With two parts or more (`**/h/.ssh/id_rsa`), under `***`, or when the
  word names the install, it is walked like any folder. Gemini's glob (`dot`) keeps its own two
  excludes, never entered. A `.` part is dropped (a chain of them was a stat each) unless it is
  the last.
- **`~+` and `~name` are the shell's to expand too** (tried 2026-12-08 on `main`'s build: `cat
  ~+/../.ssh/config` and `cat ~dev/.ssh/config` were allowed and read the key). `~+` is read as
  the cwd and `~name` as the folder beside the home (`/Users/name`), so a login whose home is
  elsewhere is not seen. `~-` and `~1` are the shell's own state, as a `$VAR`. Open (on `main`
  too): from a folder with a `$` in its name (`a$x`), `cat $PWD/../.ssh/config` is allowed, since
  the expanded word then reads as one with a run-time part.
- **A program's own change of folder is a `cd`** (tried 2026-12-08 on `main`'s build: `env -C ~
  cat .ssh/config` and `tar -C ~ -czf d.tgz .ssh` were allowed). `-C DIR`, `--chdir DIR` and
  `--directory DIR`, also joined (`-C/x`, `--chdir=x`), give a folder the command's words are
  read from too. Over-read: any program's `-C` counts (`grep -C 3` reads from `3/` too), and for
  every word of the command, as a `cd` does: in a run, `git -C .. status && cat
  ../.claude/settings.json` from `~/dev/project` is blocked. One with no word after it gives no
  folder (`git diff -C` is not home). Each relative one doubles the folders read from; past 32
  (six in a command, `cd`s counted) it asks. Not seen: a `C` inside a cluster (`tar -xzC DIR`),
  another option that moves a program (`npm --prefix`, `git --git-dir`, `find -execdir`).
- **A path rule is not held against a planted link** (tried 2026-12-07 on `main`'s build, with
  `src/c -> ../../secret/key` in place): `cat src/c` is blocked, but `grep -R key src` and `rg -L
  key src` are allowed and read the file (a folder is allowed past what it holds: the `shortcut:`
  on `file`). And `cd node_m*/a/b && cat ../../../../secret/key` is allowed: a `cd` to a wildcard
  folder leaves only the name checks, as one to a `$VAR` does. Open, both.
- **Still an ask**: a word that matches over 1,000 paths (`ls **/*.ts` in a repo with 1,200 of
  them, a prettier glob), a walk past the budget (a Rust `target`, a folder of many repos), and
  `**/**/x` (two parts after the first `**`).
- **An unquoted path with a space in the hook command is exit 127, which is allow.**
- **An agent can set env through project settings** (Claude Code's `env`, Gemini's `.env`):
  `NODE_OPTIONS`, `HOME`, `BLOCKODILE_HOME`. Hence the wrapper's allowlist and the passwd home.
- **The checks match dotfiles always** (`cat *` blocks in a folder with a protected `.env`):
  dotglob, globdots, GLOBIGNORE and option flags turn it on in too many ways to detect.
- **In an unattended run a cap blocks.** A `**` word over a big tree (a Rust `target`) or a
  brace-heavy quoted word (a JSON body with 256+ commas, whose braces are over-expanded) hits a
  cap: an ask attended, a block unattended.
- Node's `globSync` does not follow a symlinked folder matched by a wildcard; the CLI uses its
  own bounded walker, which compiles each part once (`**` is also read as bash's `*`, zsh `***`
  follows links, a class ends the bash way and never spans a `/`).
- `path.resolve` collapses `..` before symlinks resolve: `realpathSync.native` the raw path.
- Gemini CLI cannot sign in on an individuals account (`UNSUPPORTED_CLIENT`).
- Claude Code's payload has no headless flag: only env `CLAUDE_CODE_SESSION_ATTENDED=0`.

## Accepted limits

- **Run-time words in file paths pass** (`cat "$F"`, `cat $(ls | head -1)`): only a literal last
  part is checked. Native deny rules are the backstop; Cursor has none.
- **Ancestors of a protected folder stay allowed** (`tar -czf - ~`, `git add .`, a folder Grep),
  or every command over a repo with a `.env` would block. `tar -C dir` is not a base.
- **Codex, Gemini and Cursor are docs-only** until a payload is recorded.
- **Gemini's multi-folder workspaces** (`--include-directories`, `/directory add`) are not in
  the hook payload: the hook judges cwd and the call's own roots only.
- **Gemini is best effort**: `GEMINI_CLI_SYSTEM_SETTINGS_PATH` and users can disable its hooks.
- On Linux, `LD_PRELOAD` reaches `/bin/sh` before the wrapper strips it (macOS strips `DYLD_*`
  for system binaries).
- Usability: a long option cluster without path characters asks.

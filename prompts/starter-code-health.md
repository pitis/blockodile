name: Code health
schedule: every Monday at 9am
description: A weekly sweep for dead code, duplicated logic and stale TODOs, one small pull request at most

Sweep this project for code that costs more than it gives, and fix the clearest case.

1. Look for: code nothing calls (unused exports, files nothing imports, flags that are always one value), the same logic written twice, TODO and FIXME comments older than three months, dependencies nothing imports.
2. Check every candidate before you call it dead: search for its name in code, config, scripts and docs, and remember that some things are reached by name at run time (routes, CLI commands, reflection, templates).
3. Report what you found, the surest first, each with its file and why you think so. Say what you did not check.
4. Then fix one thing, the surest and smallest: one pull request, with the checks that cover it. If nothing is sure enough, open none and say so.

Leave in your memory what you reported, what you fixed (with its pull request) and what turned out to be in use after all, so the next sweep doesn't raise it again.

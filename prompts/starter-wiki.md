name: Wiki refresh
schedule: every Friday at 4pm
description: The project's docs checked against the code that changed this week, fixed in one pull request

Bring this project's documentation back in line with its code.

1. Find the docs the project keeps: its README, a `docs/` or wiki folder, `CLAUDE.md` or `AGENTS.md`, and the comments at the top of its main modules.
2. Read the commits that reached the default branch since the last refresh (your memory says when; the first time, take the last seven days).
3. For each change, find the docs that describe what it touched and check them against the code as it is now: commands, file paths, option names, defaults, what a feature does. Trust the code, not the doc.
4. Fix what is wrong or missing in one pull request: only what you checked against the code, in the docs' own words and layout. Don't rewrite pages that are right, and don't document plans.
5. Report what you fixed and what you found but could not settle from the code.

Leave in your memory the commit this refresh covers up to.

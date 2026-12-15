name: CI failure triage
schedule: weekdays at 8am
description: Why the default branch's CI is red, if it is: the failing job, the commit that broke it and what to do

Look at the CI of this project's default branch, and when it is red, say why.

1. Read the latest CI runs on the default branch. Green: say so in one line and stop there.
2. Red: for each failing job, read its log down to the first real error, not the last line.
3. Find the first commit it failed on, and the last one it passed on. Read what changed between them.
4. Tell which it is: a change that broke it (name the commit and its pull request), a flaky test (it also failed and passed without a change: show the runs), or something outside the code (a service down, an expired token, a runner out of disk).
5. Report, per failing job: what fails, since when, which of the three it is and how sure you are, and the smallest next step.
6. Change nothing and post nothing: the report is the whole output.

Leave in your memory the failures you saw and what you made of them, so one that is still red tomorrow is reported as still red, not as new.

name: Daily status digest
schedule: weekdays at 9am
description: What changed since the last digest: merged work, open pull requests, what is stuck

Write a status digest of this project for someone who was away since the last one.

1. Find when the last digest was written (your memory says; the first time, take the last 24 hours).
2. Since then, read: the commits that reached the default branch, the pull requests opened, merged and closed, and the issues opened and closed.
3. Report, in this order:
   - **Shipped**: what merged, one line each, by what it changes for a user, with its pull request.
   - **In review**: open pull requests, who is waited on, and any open for more than three days.
   - **Stuck**: failing CI on the default branch, pull requests with conflicts, issues with no owner that someone asked about twice.
   - **Nothing happened** is a fine digest: say so in one line.
4. Change nothing in the repository and post nothing: the report is the whole output.

Leave in your memory the time this digest covers up to.

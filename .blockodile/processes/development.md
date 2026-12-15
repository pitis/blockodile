# Development

Start a dedicated worktree from the latest main. Run make worktree-setup for a manually created worktree. Reproduce the problem with a failing test before changing behavior. Keep the change scoped. Merge upstream changes without rewriting published history.

Before a merge, fetch and compare the PR head with the actual current target tip (origin/main or the stacked base), not the PR page's cached base or mergeability. If it is behind, run make update in the PR worktree, resolve conflicts there preserving both sides, rerun the checks, push normally, review the new head and check freshness again.

Use the matching project folder below for `<worktree-root>`. Paths are data. Quote them.
For an unlisted repository use `{{WORKSPACE}}/<repo>/.blockodile/worktrees`. Stop if the
root or its .blockodile parent is a symlink. Create the directory if needed. If missing,
create a .gitignore inside worktrees containing only `*`. For Git, use the directory
above `.blockodile/worktrees` as `<checkout>`. Never modify the checkout's files.
Reuse only worktrees under a managed worktree root. If the branch is checked out
elsewhere, stop with BLOCKED.

{{WORKTREE_ROOTS}}

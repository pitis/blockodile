import { z } from 'zod';

const provider = z.enum(['claude', 'codex']).optional();
export const providers = z.strictObject({
  planning: provider,
  implementation: provider,
  fixing: provider,
  wiki: provider,
  processes: provider,
  automations: provider,
  chat: provider,
});

// Files, folders or patterns as git reads them: inside the repository, without its pathspec magic.
const paths = z
  .array(
    z
      .string()
      .regex(/^(?!(.*\/)?\.\.(\/|$))[^:\s/,][^,\p{Cc}]*$/u)
      .max(200),
  )
  .max(50);

export const config = z.strictObject({
  providers: providers.optional(),
  providerFallback: z.boolean().optional(),
  review: z
    .strictObject({
      enabled: z.boolean().optional(),
      provider: z.enum(['claude', 'codex', 'both']).optional(),
      claude: z.strictObject({ command: z.literal('/pr-review-toolkit:review-pr') }).optional(),
      codex: z.strictObject({ command: z.literal('/review') }).optional(),
      skills: z
        .array(z.string().regex(/^[A-Za-z0-9][A-Za-z0-9:._-]{0,99}$/))
        .max(20)
        .optional(),
      maxFixRounds: z.number().int().min(0).max(10).optional(),
      minimumPriority: z.enum(['P0', 'P1', 'P2']).optional(),
    })
    .optional(),
  wiki: z
    .strictObject({ enabled: z.boolean().optional(), updateOnPullRequest: z.boolean().optional() })
    .optional(),
  pullRequest: z
    .strictObject({
      screenshots: z.enum(['ui-changes', 'never']).optional(),
      requireHumanMerge: z.literal(true).optional(),
      required: z
        .strictObject({
          review: z.boolean().optional(),
          screenshots: paths.optional(),
          wiki: paths.optional(),
        })
        .optional(),
    })
    .optional(),
});

export const processes = {
  development:
    'Start from the current default branch in an isolated worktree. Reproduce the issue first and keep unrelated edits out of the change.',
  'pull-request':
    'Describe the change, why it is needed and what you verified. Link the ticket. Include before and after screenshots for visible changes.',
  review:
    'Trace callers and check for regressions and missing tests. Give the file, line, failure case and priority for each finding. Verify each finding before reporting it.',
  testing:
    'Run the relevant format, lint, type and test checks. Include a regression test for fixes. Report checks that could not run.',
  release:
    'A human approves merging and publishing. Record the version, deployment steps, verification and rollback procedure.',
  documentation:
    'Keep the project wiki, its index and log current in the same pull request. Link claims to their source files.',
};

export const processPaths = Object.keys(processes).map((key) => 'processes/' + key + '.md');

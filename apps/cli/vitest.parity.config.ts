import { defineConfig } from 'vitest/config';

// The comparison with the Rust version: `pnpm test:rust`, which builds it first.
export default defineConfig({
  root: '../..',
  test: {
    setupFiles: ['./apps/cli/test/home.ts', './apps/cli/test/parity/setup.ts'],
    include: [
      'apps/cli/src/{evaluate,shell,local-rules}.test.ts',
      'apps/cli/src/commands/hook.test.ts',
      'apps/cli/src/agents/{claude-code,codex,cursor,gemini-cli}.test.ts',
      'packages/core/src/{policy,secrets,files}.test.ts',
      'apps/cli/test/parity/*.test.ts',
    ],
    testTimeout: 60_000,
    hookTimeout: 60_000,
  },
});

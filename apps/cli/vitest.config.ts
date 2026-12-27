import { defineConfig } from 'vitest/config';

// Keep the watchdog timing tests off competing workers on small CI machines.
export default defineConfig({
  test: {
    setupFiles: ['./test/home.ts'],
    fileParallelism: !process.env.CI,
  },
});

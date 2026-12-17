import vue from '@vitejs/plugin-vue';
import { defineConfig } from 'vitest/config';
import { WxtVitest } from 'wxt/testing/vitest-plugin';

// `wxt/browser` becomes WXT's in-memory fake browser. WxtVitest leaves out the Vue plugin that
// wxt.config's module adds to builds.
// Vitest never starts a dev server. A fixed port avoids WXT probing localhost in offline checks.
export default defineConfig({
  plugins: [WxtVitest({ dev: { server: { port: 3000, strictPort: true } } }), vue()],
});

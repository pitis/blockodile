import vue from '@vitejs/plugin-vue';
import { defineConfig } from 'vitest/config';
import { WxtVitest } from 'wxt/testing/vitest-plugin';

// `wxt/browser` becomes WXT's in-memory fake browser. WxtVitest leaves out the Vue plugin that
// wxt.config's module adds to builds.
export default defineConfig({ plugins: [WxtVitest(), vue()] });

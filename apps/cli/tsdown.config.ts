import { defineConfig } from 'tsdown';

// One file with no runtime dependency. Workspace packages are bundled in even when listed in
// `dependencies` (tsdown leaves those external by default).
export default defineConfig({
  entry: { blockodile: 'src/bin.ts' },
  format: 'esm',
  platform: 'node',
  dts: false,
  deps: { alwaysBundle: [/^@blockodile\//] },
  outExtensions: () => ({ js: '.mjs' }),
  banner: '#!/usr/bin/env node',
});

// Builds the files example (`pnpm --filter @blockodile/desktop bundle:files`): CodeMirror bundled
// by esbuild and inlined into page.html, written to examples/files/index.html (a module is one
// file). Run it after changing page.html, editor.js or CodeMirror; the test builds it again and
// checks the committed page is the same, byte for byte.
import { build } from 'esbuild';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = new URL('./', import.meta.url);
export const out = new URL('../../files/index.html', here);

/**
 * The license of every package in the bundle, as one comment: MIT asks for each one's copyright and
 * permission notice in every copy, and CodeMirror's files carry none of their own for `legalComments`.
 * Packages sharing a text are named together; sorted, so the page builds the same every time.
 */
function notices(metafile) {
  const byText = new Map();
  for (const input of Object.keys(metafile.inputs)) {
    const m = resolve(fileURLToPath(here), input).match(
      /^(.*\/node_modules\/((?:@[^/]+\/)?[^/]+))\//,
    );
    if (!m) continue;
    const file = ['LICENSE', 'LICENSE.md', 'LICENSE.txt']
      .map((f) => join(m[1], f))
      .find(existsSync);
    if (!file) throw new Error(`${m[2]} has no LICENSE file to carry`);
    const text = readFileSync(file, 'utf8').trim().replaceAll('*/', '* /');
    byText.set(text, (byText.get(text) ?? new Set()).add(m[2]));
  }
  const blocks = [...byText]
    .map(([text, names]) => `${[...names].sort().join(', ')}:\n\n${text}`)
    .sort();
  return `/*! Bundled third-party code, and its licenses.\n\n${blocks.join('\n\n---\n\n')}\n*/\n`;
}

/** The built page. */
export async function page() {
  const bundled = await build({
    entryPoints: [fileURLToPath(new URL('editor.js', here))],
    bundle: true,
    minify: true,
    format: 'iife',
    target: 'safari16',
    write: false,
    legalComments: 'none',
    metafile: true,
    absWorkingDir: fileURLToPath(here),
  });
  // No `</script` inside the bundle's text can end its tag early.
  const bundle = (notices(bundled.metafile) + bundled.outputFiles[0].text).replace(
    /<\/script/gi,
    '<\\/script',
  );
  const template = readFileSync(new URL('page.html', here), 'utf8');
  if (!template.includes('/*CODEMIRROR*/')) throw new Error('page.html has no /*CODEMIRROR*/');
  // A function, never a string: a replacement string reads `$&` and `$1` in the bundle (the docs' trap).
  return template.replace('/*CODEMIRROR*/', () => bundle);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const html = await page();
  writeFileSync(out, html);
  console.log(`examples/files/index.html: ${(html.length / 1024).toFixed(0)} KB`);
}

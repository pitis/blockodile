import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  writeFileSync,
} from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { z } from 'zod';
import { config, processes } from '../project.js';
import { git, repositoryTop, setupEvidence } from '../readiness.js';

const defaults: Record<string, string> = {
  'instructions.md':
    '# Project instructions\n\nRead the relevant processes before starting work. Keep changes scoped to the ticket and document how to verify them.\n',
  'config.json':
    JSON.stringify(
      {
        review: { enabled: true },
        wiki: { enabled: true, updateOnPullRequest: true },
        pullRequest: { requireHumanMerge: true },
      },
      null,
      2,
    ) + '\n',
  ...Object.fromEntries(
    Object.entries(processes).map(([name, text]) => [
      'processes/' + name + '.md',
      '# ' + name.replace('-', ' ') + '\n\n' + text + '\n',
    ]),
  ),
};
const libraries = ['skills', 'automations'];
const template = /^(skills|automations)\/[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}\.md$/;
function catalog(folder: string) {
  const paths: string[] = [];
  for (const name of libraries) {
    const dir = join(folder, name);
    if (!lstatSync(dir, { throwIfNoEntry: false })) continue;
    for (const entry of readdirSync(dir).sort()) {
      const path = name + '/' + entry;
      if (template.test(path)) paths.push(path);
      if (paths.length > 100)
        throw new Error(
          'More than 100 project templates. Keep the active files in skills and automations.',
        );
    }
  }
  return paths;
}
const limit = 8000;
const legacy = ['AGENTS.md', 'CLAUDE.md', 'CONTRIBUTING.md'];

function read(root: string, file: string) {
  const full = join(root, file);
  const stat = lstatSync(full, { throwIfNoEntry: false });
  if (!stat) return null;
  if (!stat.isFile() || stat.size > 65536)
    throw new Error(file + ' must be a regular file of at most 64 KiB');
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(full));
  } catch (e) {
    if (e instanceof TypeError) throw new Error(file + ' is not UTF-8 text', { cause: e });
    throw e;
  }
}
function check(root: string) {
  for (const name of [
    '.blockodile',
    '.blockodile/processes',
    ...libraries.map((name) => '.blockodile/' + name),
  ]) {
    const stat = lstatSync(join(root, name), { throwIfNoEntry: false });
    if (stat && !stat.isDirectory()) throw new Error(name + ' must be a directory, not a link');
  }
}
function validate(file: string, text: string) {
  if (!text.trim() || Buffer.byteLength(text) > limit)
    throw new Error(file + ' needs 1–8000 bytes of text');
  if (file === 'config.json') config.parse(JSON.parse(text));
}
function guidance(root: string, files = legacy) {
  return files.flatMap((file) => {
    // The other name is imported on its own turn. Never read through a link.
    const peer = file === 'AGENTS.md' ? 'CLAUDE.md' : file === 'CLAUDE.md' ? 'AGENTS.md' : null;
    const path = join(root, file);
    if (peer && lstatSync(path, { throwIfNoEntry: false })?.isSymbolicLink()) {
      const target = readlinkSync(path);
      if (
        (target === peer || target === './' + peer) &&
        lstatSync(join(root, peer), { throwIfNoEntry: false })?.isFile()
      )
        return [];
    }
    const text = read(root, file);
    return text?.trim() ? [{ file, text: text.trim() }] : [];
  });
}

function instructions(imported: ReturnType<typeof guidance>) {
  const sections = imported.map(({ file, text }) => '## From ' + file + '\n\n' + text);
  return '# Project instructions\n\n' + sections.join('\n\n') + '\n';
}

export function inspect(
  dir: string,
  action = 'show',
): { path: string; text: string | null; issue?: string }[] {
  const root = repositoryTop(dir);
  check(root);
  const folder = join(root, '.blockodile');
  const files = [...Object.keys(defaults), ...catalog(folder)].map((path) => ({
    path,
    text: read(folder, path),
  }));
  if (action === 'init' || action === 'import') {
    const missing = files.filter((f) => f.text === null);
    const templates = { ...defaults };
    const old = read(folder, 'review.md');
    if (old?.trim()) templates['processes/review.md'] = old;
    if (action === 'import') {
      if (!missing.some((f) => f.path === 'instructions.md'))
        throw new Error('Existing instructions.md preserved. Edit it to add more guidance.');
      const imported = guidance(root);
      if (!imported.length)
        throw new Error(
          'No AGENTS.md, CLAUDE.md or CONTRIBUTING.md to import. Choose Set up instead.',
        );
      templates['instructions.md'] = instructions(imported);
    }
    for (const { path } of missing) validate(path, templates[path]);
    for (const name of ['processes', ...libraries])
      mkdirSync(join(folder, name), { recursive: true });
    for (const { path } of missing)
      writeFileSync(join(folder, path), templates[path], { flag: 'wx' });
    return inspect(dir);
  }
  return files.map(({ path, text }) => {
    let issue: string | undefined;
    if (text !== null)
      try {
        validate(path, text);
      } catch (e) {
        issue = String(e);
      }
    return { path, text, issue };
  });
}

// Publish only the previewed text. No checkout, staging, changing the user's branch or executing repo hooks.
type Api = (endpoint: string, body?: object) => unknown;
function github(endpoint: string, body?: object) {
  const r = spawnSync(
    'gh',
    [
      'api',
      '--hostname',
      'github.com',
      endpoint,
      ...(body ? ['--method', 'POST', '--input', '-'] : []),
    ],
    { encoding: 'utf8', timeout: 30000, input: body ? JSON.stringify(body) : '' },
  );
  if (r.status !== 0)
    throw new Error(r.stderr?.trim() || r.error?.message || 'GitHub request failed');
  return JSON.parse(r.stdout);
}
export function propose(
  repo: string,
  file: string,
  before: string | null,
  after: string,
  api: Api = github,
) {
  if (
    (!Object.hasOwn(defaults, file) && !template.test(file)) ||
    !/^[-A-Za-z0-9_.]+\/[-A-Za-z0-9_.]+$/.test(repo)
  )
    throw new Error('Unknown project or process');
  validate(file, after);
  if (before === after) throw new Error('No changes to propose');
  const path = '.blockodile/' + file;
  return publish(repo, [{ path, before, after }], 'Update ' + path, api);
}

type Change = { path: string; before: string | null; after: string };
/** `guards` makes it a setup: files that must still match, and one open setup PR at a time. */
function publish(
  repo: string,
  changes: Change[],
  title: string,
  api: Api,
  guards?: Pick<Change, 'path' | 'before'>[],
) {
  const root = 'repos/' + repo;
  const object = z.object({ sha: z.string() });
  const setups = guards
    ? z
        .array(z.object({ ref: z.string(), object }))
        .parse(api(root + '/git/matching-refs/heads/blockodile/setup-?per_page=100'))
    : [];
  for (const { ref } of setups) {
    const head = repo.split('/')[0] + ':' + ref.replace('refs/heads/', '');
    const [open] = z
      .array(z.object({ html_url: z.string().url() }))
      .parse(api(root + '/pulls?' + new URLSearchParams({ state: 'open', head })));
    if (open)
      throw new Error('A setup PR is already open. Merge or close it first · ' + open.html_url);
  }
  const base = z.object({ default_branch: z.string() }).parse(api(root)).default_branch;
  const ref = z
    .object({ object: z.object({ sha: z.string() }) })
    .parse(api(root + '/git/ref/heads/' + base.split('/').map(encodeURIComponent).join('/')));
  const head = z
    .object({ sha: z.string(), tree: z.object({ sha: z.string() }) })
    .parse(api(root + '/git/commits/' + ref.object.sha));
  const tree = z.object({
    truncated: z.literal(false),
    tree: z.array(z.object({ path: z.string(), sha: z.string(), mode: z.string() })),
  });
  const trees = new Map<string, z.infer<typeof tree>>();
  for (const { path, before } of [...changes, ...(guards ?? [])]) {
    let current: string | undefined = head.tree.sha;
    const parts = path.split('/');
    for (const [index, name] of parts.entries()) {
      if (current === undefined) break;
      const directory: z.infer<typeof tree> =
        trees.get(current) ?? tree.parse(api(root + '/git/trees/' + current));
      trees.set(current, directory);
      const entry: { path: string; sha: string; mode: string } | undefined = directory.tree.find(
        (item) => item.path === name,
      );
      current = entry?.sha;
      if (!entry) break;
      if (entry.mode !== (index === parts.length - 1 ? '100644' : '040000'))
        throw new Error('Unsupported file type in ' + path);
    }
    const expected =
      before === null
        ? undefined
        : createHash('sha1')
            .update('blob ' + Buffer.byteLength(before) + '\0' + before)
            .digest('hex');
    if (current !== expected)
      throw new Error(
        'Default branch differs from the preview at ' + path + '. Commit or sync it, then reload.',
      );
  }
  const next = object.parse(
    api(root + '/git/trees', {
      base_tree: head.tree.sha,
      tree: changes.map(({ path, after }) => ({
        path,
        mode: '100644',
        type: 'blob',
        content: after,
      })),
    }),
  );
  const branch =
    'blockodile/' +
    (guards
      ? 'setup-' + digest([head.sha, changes]).slice(0, 16)
      : 'process-' + randomUUID().slice(0, 12));
  // Left by a try whose PR failed to open or was closed: reuse it only as it was.
  const left = setups.find(({ ref }) => ref === 'refs/heads/' + branch);
  if (left) {
    const { tree } = z
      .object({ tree: object })
      .parse(api(root + '/git/commits/' + left.object.sha));
    if (tree.sha !== next.sha)
      throw new Error('Branch ' + branch + ' was changed. Delete it to set up again.');
  } else {
    const commit = object.parse(
      api(root + '/git/commits', { message: title, tree: next.sha, parents: [head.sha] }),
    );
    api(root + '/git/refs', { ref: 'refs/heads/' + branch, sha: commit.sha });
  }
  try {
    return z.object({ html_url: z.string().url() }).parse(
      api(root + '/pulls', {
        title,
        head: branch,
        base,
        draft: true,
        body: 'Review the proposed project changes before merging. Existing rules apply to this PR.',
      }),
    ).html_url;
  } catch (e) {
    throw new Error('Check branch ' + branch + ' before retrying. ' + String(e), { cause: e });
  }
}

const defaultWiki = '.blockodile/wiki';
const digest = (value: unknown) => createHash('sha256').update(JSON.stringify(value)).digest('hex');

export function setupPreview(dir: string, wiki = defaultWiki) {
  const root = repositoryTop(dir);
  check(root);
  const folder = join(root, '.blockodile');
  const { sources, files: listed, docs, commands } = setupEvidence(root);
  const templates = { ...defaults };
  const present = (path: string) => !!lstatSync(join(folder, path), { throwIfNoEntry: false });
  // A file Git ignores is private, and one that can't be copied must not stop the rest.
  const copy = <T>(file: string, load: () => T) => {
    if (!lstatSync(join(root, file), { throwIfNoEntry: false })) return;
    try {
      if (!listed.has(file)) throw new Error(file + ' is not in the files Git lists');
      return load();
    } catch (e) {
      sources.push('Not imported · ' + (e instanceof Error ? e.message : String(e)));
    }
  };
  const uncopied = (file: string) => listed.has(file) && existsSync(join(root, file));
  if (!present('instructions.md')) {
    const imported: ReturnType<typeof guidance> = [];
    const linked: string[] = [];
    for (const file of legacy) {
      const found = copy(file, () => guidance(root, [file]));
      if (found) imported.push(...found);
      else if (uncopied(file)) linked.push(file);
    }
    for (const { file } of imported) sources.push('Guidance · ' + file);
    const text = instructions(imported);
    if (linked.length || Buffer.byteLength(text) > limit)
      templates['instructions.md'] +=
        '\nRead the repository guidance in ' +
        [...imported.map((s) => s.file), ...linked].join(', ') +
        '.\n';
    else if (imported.length) templates['instructions.md'] = text;
  }
  if (!present('processes/review.md')) {
    const file = '.blockodile/review.md';
    const old = copy(file, () => read(root, file));
    if (old?.trim() || (old === undefined && uncopied(file))) {
      sources.push('Review guidance · ' + file);
      templates['processes/review.md'] =
        old && Buffer.byteLength(old) <= limit ? old : '# Review\n\nFollow ' + file + '.\n';
    }
  }
  if (commands.length) {
    const checks = commands.map(({ command, install }) => ({
      name: command.replace(/\s+.*/, '') + (command === 'make check' ? '-check' : '-test'),
      // QA runs in a fresh checkout, without dependencies.
      run: (install ? install + ' && ' : '') + command,
      needs: [command.split(' ')[0]],
      required: false,
      timeoutMinutes: 20,
    }));
    templates['qa.json'] = JSON.stringify({ checks }, null, 2) + '\n';
    templates['processes/testing.md'] +=
      '\nProject checks\n\n' + commands.map((c) => '- `' + c.command + '`').join('\n') + '\n';
  }
  const settings = wiki === defaultWiki ? read(folder, 'config.json') : null;
  let disabled: boolean;
  try {
    disabled = !!settings && JSON.parse(settings)?.wiki?.enabled === false;
  } catch (e) {
    throw new Error('Fix .blockodile/config.json, then reload. ' + String(e), { cause: e });
  }
  const other = present('wiki')
    ? undefined
    : [...listed].find(
        (f) =>
          !f.startsWith('.blockodile/') &&
          basename(f) === 'index.md' &&
          listed.has(join(dirname(f), 'log.md')),
      );
  if (wiki !== defaultWiki) sources.push('Keeping custom Wiki · ' + wiki);
  else if (disabled) sources.push('Wiki disabled · .blockodile/config.json');
  else if (other)
    sources.push('Existing Wiki · ' + dirname(other) + ' · Set wikiDirByRepo to use it');
  else {
    const stat = lstatSync(join(folder, 'wiki'), { throwIfNoEntry: false });
    if (stat && !stat.isDirectory()) throw new Error('Expected a Wiki directory, not a link');
    templates['wiki/index.md'] =
      '# Project Wiki\n\n' +
      (docs.length
        ? docs.map((file) => '- [' + file + '](../../' + file + ')').join('\n')
        : 'Add project documentation here.') +
      '\n';
    templates['wiki/log.md'] = '# Wiki log\n\n- Initialized project Wiki.\n';
  }
  const files = [];
  for (const [path, after] of Object.entries(templates)) {
    if (present(path)) {
      sources.push('Keeping .blockodile/' + path);
      continue;
    }
    validate(path, after);
    files.push({ path, after });
  }
  return { sources, files, version: digest({ root, wiki, files, settings }) };
}

const selection = z.object({
  repo: z.string().regex(/^[\w-]+\/[\w-][\w.-]*$/),
  wiki: z.string().optional(),
  version: z.string(),
  paths: z.array(z.string()).min(1),
});

export function proposeSetup(dir: string, input: z.infer<typeof selection>, api: Api = github) {
  const plan = setupPreview(dir, input.wiki);
  const selected = plan.files.filter((f) => input.paths.includes(f.path));
  if (!selected.length || plan.version !== input.version || selected.length !== input.paths.length)
    throw new Error('Setup changed. Reload the preview.');
  const changes = selected.map(({ path, after }) => ({
    path: '.blockodile/' + path,
    before: null,
    after,
  }));
  return publish(
    input.repo,
    changes,
    'Set up Blockodile',
    api,
    selected.some((f) => f.path.startsWith('wiki/'))
      ? [
          {
            path: '.blockodile/config.json',
            before: read(repositoryTop(dir), '.blockodile/config.json'),
          },
        ]
      : [],
  );
}

function verifyOrigin(dir: string, expected: string) {
  const origin = git(dir, ['remote', 'get-url', 'origin']).trim();
  const repo =
    /^(?:git@github\.com:|https:\/\/github\.com\/|ssh:\/\/git@github\.com\/)([\w.-]+\/[\w.-]+?)(?:\.git)?$/.exec(
      origin,
    )?.[1];
  if (!repo || repo.toLowerCase() !== expected.toLowerCase())
    throw new Error('Expected a matching github.com origin');
  return repo;
}

export function processesCommand(args: string[]) {
  try {
    const [action = 'show', dir = '.'] = args;
    if (action === 'preview' || action === 'setup') {
      const request = JSON.parse(args[2] ?? '{}');
      const input = selection.pick({ wiki: true }).parse(request);
      if (action === 'setup') verifyOrigin(dir, selection.parse(request).repo);
      const output =
        action === 'preview'
          ? setupPreview(dir, input.wiki)
          : proposeSetup(dir, selection.parse(request));
      process.stdout.write(JSON.stringify(output) + '\n');
      return 0;
    }
    if (args.length > 2 || !['show', 'init', 'import', 'propose'].includes(action))
      throw new Error(
        'usage: blockodile processes [show|init|import|propose|preview|setup] [folder]',
      );
    const files = inspect(dir, action);
    if (action === 'propose') {
      const input = z
        .object({
          path: z.string(),
          before: z.string().nullable(),
          after: z.string(),
          repo: z.string(),
        })
        .parse(JSON.parse(readFileSync(0, 'utf8')));
      const repo = verifyOrigin(dir, input.repo);
      if (files.find((f) => f.path === input.path)?.text !== input.before)
        throw new Error('File changed. Reload before proposing.');
      process.stdout.write(propose(repo, input.path, input.before, input.after) + '\n');
    } else process.stdout.write(JSON.stringify(files) + '\n');
    return 0;
  } catch (e) {
    process.stderr.write('Processes: ' + String(e) + '\n');
    return 1;
  }
}

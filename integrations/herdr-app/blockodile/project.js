import { exec, panes, spaces } from 'herdr';

const same = (a, b) => !!a && !!b && a.toLowerCase() === b.toLowerCase();

async function checkout(folder) {
  if (!folder?.startsWith('/')) return;
  const git = async (...args) => {
    const result = await exec('/usr/bin/git', ['-C', folder, ...args], { timeout: 5000 });
    return result.code === 0 ? result.stdout.trim() : '';
  };
  const root = await git('rev-parse', '--show-toplevel');
  if (!root) return;
  const origin = await git('config', '--local', '--get', 'remote.origin.url');
  const match =
    /^(?:git@github\.com:|(?:ssh:\/\/git@|https:\/\/)github\.com\/)([\w-]+\/[\w.-]+)$/i.exec(
      origin,
    );
  if (!match) throw Error('This checkout needs a GitHub origin to use Blockodile.');
  return { folder: root, repo: match[1].replace(/\.git$/i, '') };
}

// Bind to the hosting tab, even when another space has focus during restore.
export async function resolveProject(pane) {
  const all = panes();
  const tab = all.find((p) => p.pane === pane)?.tab;
  const space = spaces().find((s) => s.tabs.some((t) => t.id === tab));
  if (!space || space.machine !== null)
    throw Error('Open Blockodile in a local Herdr project space.');
  const project = await checkout(space.folder);
  if (project) return project;
  const folders = new Set(
    all.filter((p) => p.cwd && space.tabs.some((t) => t.id === p.tab)).map((p) => p.cwd),
  );
  folders.delete(space.folder);
  const found = new Map();
  for (const folder of folders) {
    const result = await checkout(folder);
    if (result) found.set(result.folder, result);
  }
  if (found.size > 1)
    throw Error('Multiple checkouts here. Open the project folder as a Herdr space.');
  if (found.size) return found.values().next().value;
  throw Error('Open a GitHub checkout in this space, then retry.');
}

export function belongs(row, repo) {
  const name =
    row.repo ||
    /^([\w-]+\/[\w.-]+)#/.exec(row.key)?.[1] ||
    /^https:\/\/github\.com\/([\w-]+\/[\w.-]+)\//i.exec(row.url)?.[1];
  return same(name, repo);
}

export function scoped(data, repo) {
  // Settings waiting for approval aren't applied, so the engine reports no projects until then.
  const unapproved = !data.repos && data.guards?.changed?.length;
  const name = unapproved
    ? repo
    : String(data.repos || '')
        .split(/\s+/)
        .find((r) => same(r, repo));
  if (!name) throw Error('Add ' + repo + ' to Blockodile projects, then retry.');
  const matches = (row) => belongs(row, name);
  return {
    ...data,
    repos: name,
    mergeSync:
      data.mergeSync &&
      Object.fromEntries(
        Object.entries(data.mergeSync).filter(([key]) => key === 'board' || matches({ key })),
      ),
    items: data.items.filter(matches),
    mine: (data.mine || []).filter(matches),
    queueOrder: data.items.filter((r) => r.status === 'queued').map((r) => r.id),
  };
}

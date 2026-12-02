/** The CLI keeps its token here: protected whatever the policy says. */
export const BUILT_IN_PROTECTED = '~/.blockodile/**';

const escape = (s: string) => s.replace(/[.+?^${}()|[\]\\]/g, '\\$&');

const compiled = new Map<string, RegExp>();

/** `toRegExp`, once per pattern: a hook checks every word of a command against every pattern. */
function globToRegExp(glob: string): RegExp {
  let re = compiled.get(glob);
  if (!re) {
    if (compiled.size > 1000) compiled.clear();
    compiled.set(glob, (re = toRegExp(glob)));
  }
  return re;
}

/** `*` within one name, `**` across folders (`**\/` also matches no folder). */
function toRegExp(glob: string): RegExp {
  // A folder pattern (`~/.ssh/`) means everything in it; repeated `**/` would backtrack.
  glob = (glob.endsWith('/') ? `${glob}**` : glob).replace(/(\*\*\/)+/g, '**/');
  // ...and the folder itself: `tar -czf - ~/.ssh` names no file inside it.
  const folder = glob.endsWith('/**');
  if (folder) glob = glob.slice(0, -3);
  let out = '';
  for (let i = 0; i < glob.length; i++) {
    if (glob.startsWith('**/', i)) {
      out += '(?:.*/)?';
      i += 2;
    } else if (glob.startsWith('**', i)) {
      out += '.*';
      i += 1;
    } else if (glob[i] === '*') out += '[^/]*';
    else out += escape(glob[i]!);
  }
  // Case-insensitive on every platform: macOS and Windows open `.ENV` as `.env`, and core can't know the OS.
  return new RegExp(`^${out}${folder ? '(?:/.*)?' : ''}$`, 'i');
}

/**
 * Does `path` (absolute, symlinks resolved by the caller) match `pattern`? A relative pattern with a
 * `/` (`config/master.key`) is a path suffix at any depth, as Claude Code's native rule reads it.
 */
export function fileMatches(pattern: string, path: string, home: string): boolean {
  if (!pattern.includes('/')) return globToRegExp(pattern).test(path.split('/').pop()!);
  const full = pattern.startsWith('~/')
    ? `${home.replace(/\/+$/, '')}/${pattern.slice(2)}`
    : pattern.startsWith('/')
      ? pattern
      : `**/${pattern.replace(/^\.\//, '')}`;
  return globToRegExp(full).test(path);
}

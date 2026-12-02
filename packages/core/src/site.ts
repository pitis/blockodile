const HOST =
  /^(?=.{1,253}$)([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*$/;

/** Without trailing dots. A loop: `/\.+$/` is quadratic on a long run of dots. */
function trimDots(s: string): string {
  let end = s.length;
  while (s[end - 1] === '.') end--;
  return s.slice(0, end);
}

/** What admins paste (`https://TikTok.com/foryou`, `*.roblox.com`) reduced to a bare host, or null. */
export function normalizeSite(raw: string): string | null {
  let site = raw.trim().toLowerCase();
  site = site.replace(/^[a-z][a-z0-9+.-]*:\/\//, ''); // scheme
  site = site.split(/[/?#]/, 1)[0] ?? ''; // path, query, fragment
  site = site.replace(/:\d+$/, ''); // port
  site = trimDots(site)
    .replace(/^\*\./, '')
    .replace(/^www\./, '');
  return HOST.test(site) ? site : null;
}

/** Rules cover subdomains: `youtube.com` matches `m.youtube.com` too. */
export function hostMatches(hostname: string, site: string): boolean {
  const host = trimDots(hostname.toLowerCase()).replace(/^www\./, '');
  return host === site || host.endsWith(`.${site}`);
}

// The extension's content-script matches: adding a host is a permission increase, which disables
// the installed extension until each user approves it again.
export const KNOWN_AI_HOSTS: readonly string[] = [
  'chatgpt.com',
  'claude.ai',
  'gemini.google.com',
  'aistudio.google.com',
  'copilot.microsoft.com',
  'perplexity.ai',
  'chat.deepseek.com',
  'chat.mistral.ai',
  'grok.com',
  'poe.com',
  'meta.ai',
];

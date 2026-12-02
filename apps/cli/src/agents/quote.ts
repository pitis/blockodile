/** One shell word: single quotes, with each inner quote written as `'\''`. For every generated hook command. */
export const shQuote = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`;

/** A TOML basic string: backslash, quote and control characters escaped, never raw policy text. */
const ESCAPES: Record<string, string> = {
  '\\': '\\\\',
  '"': '\\"',
  '\n': '\\n',
  '\t': '\\t',
  '\r': '\\r',
};
export const tomlStr = (s: string) =>
  // eslint-disable-next-line no-control-regex
  `"${s.replace(/[\\"\u0000-\u001f\u007f]/g, (c) => ESCAPES[c] ?? `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`)}"`;

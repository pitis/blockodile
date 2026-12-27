import { matchesGlob } from 'node:path';
import { expect, it } from 'vitest';
import { calls } from './rust.js';

// `minimatch.rs` is Node's own matcher, ported: whether a word names a protected file rests on it.
const PATTERNS = `* ** *.ts .* .env .env* **/.env **/*.ts a/** a/**/b a/*/b ?.ts ??? a? [ab].ts [!a].ts
  [^a].ts [a-c]x [[:alpha:]].ts [[:digit:]]* [z-a] [] [a {a,b}.ts {a..c}.ts {1..3} x{01..03} {a,{b,c}}/b
  !(a).ts !(.env) @(a|b).ts +(a|b) ?(a)b *(ab) *.!(ts) a/!(b) !a.ts #a \\* a\\*b x/../y ./a.ts a//b a/
  **/ssh/** ID_RSA id_[rd]sa .ssh/* ~/.ssh/id_rsa /a/b /** *(*(a))`.split(/\s+/);
const PATHS = `a b ab abab aa .env .env.local .ENV a.ts b.ts c.ts .a.ts 1 2 x02 x2 a/b a/.env a/x/b a/x/y/b a/b/c
  a/ y x/y ax cx * a*b aXb #a !a.ts id_rsa id_dsa ID_RSA .ssh/id_rsa ~/.ssh/id_rsa /a/b x/ssh/k [a é.ts`.split(
  /\s+/,
);

it('answers as the matcher in Node does', () => {
  const pairs = PATTERNS.flatMap((pattern) => PATHS.map((path) => [path, pattern] as const));
  const ours = calls(pairs.map((pair) => ['glob', ...pair]));
  expect(ours).toHaveLength(pairs.length);
  const differ = pairs.filter(([path, pattern], i) => ours[i] !== matchesGlob(path, pattern));
  expect(differ).toEqual([]);
});

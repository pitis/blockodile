/** What the guard tells the background to log: a rule name only, never the text or the file name. */
export type GuardMessage = {
  type: 'log';
  kind: 'secret' | 'file';
  decision: 'block';
  rule: string;
};

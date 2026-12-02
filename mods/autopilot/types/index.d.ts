export type AutopilotIssue = { number: number; title: string; url: string };

export type AutopilotRun = AutopilotIssue & {
  agentId: string;
  result?: { kind: 'DONE' | 'BLOCKED' | 'FAILED'; detail: string };
  answer?: string; // the end of its final message
};

declare module 'claude-code' {
  interface PluginState {
    autopilot: {
      on: boolean;
      runs: AutopilotRun[];
      issues: AutopilotIssue[];
      queued: AutopilotIssue[];
      unfolded: string | null;
      problem: string | null;
      opened: boolean;
      children: string[];
    };
  }
}

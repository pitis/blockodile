import { BlockodileLogo } from '@/components/brand';
import { CommandLineIcon, File02Icon, McpServerIcon, Tick02Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/react';
import { siClaude, siCursor, siGooglegemini } from 'simple-icons';
import styles from './card-visuals.module.css';

type Decision = 'allow' | 'ask' | 'warn' | 'block';

function Pill({ decision }: { decision: Decision }) {
  return (
    <span className={styles.pill} data-decision={decision}>
      {decision}
    </span>
  );
}

const RULES: { icon: IconSvgElement; rule: string; decision: Decision }[] = [
  { icon: CommandLineIcon, rule: 'git push --force', decision: 'block' },
  { icon: CommandLineIcon, rule: 'git push', decision: 'ask' },
  { icon: File02Icon, rule: '.env', decision: 'block' },
  { icon: File02Icon, rule: '~/.ssh/**', decision: 'block' },
  { icon: McpServerIcon, rule: 'puppeteer', decision: 'block' },
];

/** Your rules, one per line, each with its answer. */
export function RulesList() {
  return (
    <div className={styles.panel} aria-hidden="true">
      <p className={styles.panelHead}>
        <span>Your rules</span>
        <span>rules.json</span>
      </p>
      <ul className={styles.rows}>
        {RULES.map((item) => (
          <li key={item.rule}>
            <HugeiconsIcon icon={item.icon} size={16} strokeWidth={1.7} />
            <code>{item.rule}</code>
            <Pill decision={item.decision} />
          </li>
        ))}
      </ul>
    </div>
  );
}

function SimpleMark({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 24 24" className={styles.mark}>
      <path d={path} />
    </svg>
  );
}

const AGENTS = [
  { name: 'Claude Code', mark: <SimpleMark path={siClaude.path} />, status: 'Ready' },
  {
    name: 'Codex',
    mark: <HugeiconsIcon icon={CommandLineIcon} size={18} strokeWidth={1.7} />,
    status: 'Preview',
  },
  { name: 'Gemini CLI', mark: <SimpleMark path={siGooglegemini.path} />, status: 'Preview' },
  { name: 'Cursor', mark: <SimpleMark path={siCursor.path} />, status: 'Preview' },
];

/** The agents the hook guards, and how far along each one is. */
export function AgentList() {
  return (
    <div className={styles.panel} aria-hidden="true">
      <ul className={styles.rows}>
        {AGENTS.map((agent, index) => (
          <li key={agent.name}>
            {agent.mark}
            <span className={styles.name}>{agent.name}</span>
            <span className={styles.status} data-ready={index === 0 || undefined}>
              {agent.status}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** A key on its way into a command, stopped on your Mac, and the line the log keeps. */
export function SecretStopped() {
  return (
    <div className={styles.terminal} aria-hidden="true">
      <p className={styles.cmd}>
        <b>⏺</b> Bash(export STRIPE_KEY=<mark>sk_live_51Hx9QeLk2…</mark> &amp;&amp; npm run deploy)
      </p>
      <p className={styles.blocked}>
        <BlockodileLogo size={18} angry />
        blockodile: blocked by rule &quot;secrets:stripe-live-key&quot;
      </p>
      <div className={styles.stored}>
        <span>In your log</span>
        <code>block · secrets:stripe-live-key · secret · claude-code</code>
      </div>
    </div>
  );
}

/** What the log keeps: asks, warnings and blocks. Allows are never written. */
export function OnlyWhatMatters() {
  return (
    <div className={styles.panel} aria-hidden="true">
      <ul className={styles.counts}>
        <li>
          <Pill decision="block" />
          <b>18</b>
        </li>
        <li>
          <Pill decision="ask" />
          <b>7</b>
        </li>
        <li>
          <Pill decision="warn" />
          <b>3</b>
        </li>
        <li data-off>
          <Pill decision="allow" />
          <b>not logged</b>
        </li>
      </ul>
    </div>
  );
}

/** What a line of the log keeps, and what it leaves out. */
export function NeverTheCommand() {
  return (
    <div className={styles.panel} aria-hidden="true">
      <ol className={styles.steps}>
        <li>
          <span>Kept</span>
          <code>block · secrets:anthropic-key</code>
        </li>
        <li>
          <span>Left out</span>
          <code>
            <HugeiconsIcon icon={Tick02Icon} size={14} strokeWidth={2} />
            The command and its key
          </code>
        </li>
      </ol>
    </div>
  );
}

/** The log is a file of your own, beside your rules. */
export function PlainFile() {
  return (
    <div className={styles.panel} aria-hidden="true">
      <ul className={styles.rows}>
        <li>
          <code>local:git push --force</code>
          <Pill decision="block" />
        </li>
        <li>
          <code>local:git push</code>
          <Pill decision="ask" />
        </li>
      </ul>
      <p className={styles.csv}>
        <HugeiconsIcon icon={File02Icon} size={15} strokeWidth={1.8} />
        ~/.blockodile/decisions.jsonl
      </p>
    </div>
  );
}

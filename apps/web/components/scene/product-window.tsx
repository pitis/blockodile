'use client';

import { BlockodileLogo } from '@/components/brand';
import {
  Add01Icon,
  ArrowDown01Icon,
  BookOpen01Icon,
  BubbleChatIcon,
  CheckListIcon,
  CodeIcon,
  ComputerTerminal01Icon,
  File02Icon,
  Folder01Icon,
  GitBranchIcon,
  GitPullRequestIcon,
  Search01Icon,
  Settings01Icon,
  Shield01Icon,
  SquareKanbanIcon,
} from '@hugeicons/core-free-icons';
import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/react';
import type { ReactNode } from 'react';
import { siClaude } from 'simple-icons';
import { hasPrinted, type Beat, type Flags } from './film';
import styles from './product-window.module.css';

/** The made-up project and folder the window shows. */
const PROJECT = 'checkout';
const CWD = '~/acme/checkout';

type Decision = 'block' | 'ask' | 'warn';

function Icon({ icon }: { icon: IconSvgElement }) {
  return <HugeiconsIcon icon={icon} strokeWidth={1.6} aria-hidden />;
}

function Lights() {
  return (
    <span className={styles.lights} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  );
}

function ClaudeMark() {
  return (
    <svg viewBox="0 0 24 24" className={styles.mark}>
      <path d={siClaude.path} />
    </svg>
  );
}

function Pill({ decision }: { decision: Decision }) {
  return (
    <span className={styles.decision} data-decision={decision}>
      {decision}
    </span>
  );
}

/** A label over its value, as the title bar's chips read. */
function Chip({ label, children }: { label: string; children: ReactNode }) {
  return (
    <span className={styles.chip}>
      <small>{label}</small>
      <span>{children}</span>
    </span>
  );
}

/**
 * The project's tickets whose runs started, as the window's sidebar lists them since #207: under its
 * Board, above its sessions, each with what it's doing and what it needs from you (the window's
 * `model::row_says` and `row_needs`). One that never ran is on the Board and the Queue.
 */
const TICKETS: {
  name: string;
  says: string;
  state: 'running' | 'waiting' | 'review';
  needs?: 'Reply' | 'Review';
}[] = [
  {
    name: '#212 Export orders as CSV',
    says: '12m of 30m · Writing the CSV export',
    state: 'running',
  },
  {
    name: '#215 Limit coupons',
    says: 'Waiting for your answer',
    state: 'waiting',
    needs: 'Reply',
  },
  {
    name: '#209 Pagination',
    says: 'PR #30 is ready for you',
    state: 'review',
    needs: 'Review',
  },
];

const STATE_MARK = {
  running: '⋮',
  waiting: '?',
};

function Sidebar({ waiting }: { waiting: boolean }) {
  return (
    <aside className={styles.sidebar}>
      {/* The window's first row since #150: the Queue, and how many wait on you (a question, a
          pull request to review, and claude's ask once it comes). */}
      <p className={styles.queue}>
        <Icon icon={CheckListIcon} />
        Queue
        <small>{waiting ? 3 : 2} need you</small>
      </p>
      <p className={styles.sideHead}>
        Projects
        <Icon icon={Add01Icon} />
      </p>
      <div className={styles.project}>
        <Icon icon={ArrowDown01Icon} />
        <span className={styles.folder}>
          <Icon icon={Folder01Icon} />
        </span>
        <b>{PROJECT}</b>
      </div>
      {/* Its first row: its board (the window's `board_row`), with no mark. */}
      <div className={styles.session}>
        <span />
        <Icon icon={SquareKanbanIcon} />
        <span>Board</span>
      </div>
      {TICKETS.map((ticket) => (
        <div key={ticket.name} className={`${styles.session} ${styles.ticket}`}>
          <span className={styles.state} data-state={ticket.state}>
            {ticket.state === 'review' ? (
              <Icon icon={GitPullRequestIcon} />
            ) : (
              STATE_MARK[ticket.state]
            )}
          </span>
          {/* No agent's icon: its column stays, so names line up with the sessions', as in the window. */}
          <i />
          <span>{ticket.name}</span>
          {ticket.needs && (
            <span className={styles.needs} data-needs={ticket.needs}>
              {ticket.needs}
            </span>
          )}
          <small>{ticket.says}</small>
        </div>
      ))}
      <div className={styles.session} data-on>
        <span className={styles.state} data-state={waiting ? 'waiting' : 'running'}>
          {waiting ? STATE_MARK.waiting : STATE_MARK.running}
        </span>
        <ClaudeMark />
        <span>
          claude
          <small>
            {waiting ? 'Wants to run: git push origin main' : 'Fixing the flaky checkout test'}
          </small>
        </span>
      </div>
      <div className={styles.session}>
        <span className={styles.state} data-state="running">
          {STATE_MARK.running}
        </span>
        <Icon icon={CodeIcon} />
        <span>
          codex
          <small>Adding sorting to the orders table</small>
        </span>
      </div>
      <div className={styles.session}>
        <span className={styles.state} />
        <Icon icon={ComputerTerminal01Icon} />
        <span>
          shell
          <small>{CWD}</small>
        </span>
      </div>
    </aside>
  );
}

/** One line of the agent's conversation or the shell, shown once its beat has happened. */
function Line({
  beat,
  printed,
  kind,
  children,
}: {
  beat: Beat;
  printed: number;
  kind?: 'cmd' | 'out' | 'you' | 'tool' | 'blocked' | 'asks';
  children: ReactNode;
}) {
  return (
    <div className={styles.line} data-kind={kind} data-on={hasPrinted(beat, printed) || undefined}>
      {children}
    </div>
  );
}

/** What a blocked or asked call answers; a block also shows the crocodile that stopped it. */
function Verdict({
  beat,
  printed,
  asks,
  children,
}: {
  beat: Beat;
  printed: number;
  asks?: boolean;
  children: ReactNode;
}) {
  return (
    <Line beat={beat} printed={printed} kind={asks ? 'asks' : 'blocked'}>
      {asks ? null : <BlockodileLogo size={16} angry className={styles.croc} />}
      <span>{children}</span>
    </Line>
  );
}

/** Claude's conversation, as the Chat block shows it beside the agent. */
function Chat({ printed }: { printed: number }) {
  const tool = (beat: Beat, name: string, input: string) => (
    <Line beat={beat} printed={printed} kind="tool">
      <b>●</b> {name}
      <code>{input}</code>
    </Line>
  );
  return (
    <div className={styles.chat}>
      <p className={styles.empty} data-on={!hasPrinted('prompt', printed) || undefined}>
        Claude Code is ready in {PROJECT}.
      </p>
      <Line beat="prompt" printed={printed} kind="you">
        Fix the flaky checkout test, then push the fix
      </Line>
      {tool('read', 'Read', 'src/checkout.test.ts')}
      {tool('readFile', 'Bash', 'cat .env')}
      <Verdict beat="fileBlocked" printed={printed}>
        blockodile: blocked by local rule &quot;files:.env&quot;: /Users/maria/acme/checkout/.env
      </Verdict>
      {tool('withKey', 'Bash', 'ANTHROPIC_API_KEY=sk-ant-api03-Xq7… pnpm test checkout')}
      <Verdict beat="secretBlocked" printed={printed}>
        blockodile: blocked by rule &quot;secrets:anthropic-key&quot;
      </Verdict>
      {tool('edit', 'Update', 'src/checkout.test.ts')}
      {tool('push', 'Bash', 'git push origin main')}
      <Verdict beat="pushAsks" printed={printed} asks>
        blockodile: confirmation needed for local rule &quot;git push&quot;
        <span className={styles.choice}>
          Do you want to proceed? <b>› 1. Yes</b> 2. No
        </span>
      </Verdict>
    </div>
  );
}

/** The shell under the chat, in the project's folder: where the hook is applied. */
function Shell({ printed }: { printed: number }) {
  const ps = <span className={styles.ps}>{CWD} $</span>;
  return (
    <div className={styles.screen}>
      <div className={styles.line} data-kind="cmd" data-on>
        {ps} git switch -c fix/flaky-checkout
      </div>
      <div className={styles.line} data-kind="out" data-on>
        Switched to a new branch &apos;fix/flaky-checkout&apos;
      </div>
      <Line beat="apply" printed={printed} kind="cmd">
        {ps} sudo blockodile apply
      </Line>
      <Line beat="applied" printed={printed} kind="out">
        wrote /Library/Application Support/ClaudeCode/managed-settings.json
        <br />
        wrote /etc/codex/requirements.toml
        <br />
        wrote /Library/Application Support/Cursor/hooks.json
      </Line>
    </div>
  );
}

/** The decisions the hook made, newest first, as the Rules panel lists them: never what was run. */
const DECISIONS: { beat: Beat; time: string; decision: Decision; rule: string; kind: string }[] = [
  { beat: 'pushAsks', time: '10:46', decision: 'ask', rule: 'local:git push', kind: 'command' },
  {
    beat: 'secretBlocked',
    time: '10:44',
    decision: 'block',
    rule: 'secrets:anthropic-key',
    kind: 'secret',
  },
  { beat: 'fileBlocked', time: '10:42', decision: 'block', rule: 'local:files:.env', kind: 'file' },
];

/** The Rules panel, as the window's: the default policy, your rules.json, and what the hook decided. */
function RulesPanel({ printed }: { printed: number }) {
  return (
    <aside className={styles.rules}>
      <p className={styles.panelHead}>Rules</p>
      <section>
        <h4>The default</h4>
        <dl>
          <dt>Protected files</dt>
          <dd>
            <code>~/.blockodile/**</code> (always)
          </dd>
          <dt>Settings</dt>
          <dd>a secret: block</dd>
          <dd>an ask nobody can answer: block</dd>
        </dl>
      </section>
      <section>
        <h4>Yours · ~/.blockodile/rules.json</h4>
        <dl>
          <dt>Commands blocked</dt>
          <dd>
            <code>git push --force</code>
            <code>terraform destroy</code>
          </dd>
          <dt>Commands asked about</dt>
          <dd>
            <code>git push</code>
          </dd>
          <dt>Protected files</dt>
          <dd>
            <code>.env</code>
            <code>~/.ssh/**</code>
          </dd>
        </dl>
      </section>
      <section>
        <h4>Decisions</h4>
        {DECISIONS.map((row) => (
          <div
            key={row.beat}
            className={styles.decisionRow}
            data-on={hasPrinted(row.beat, printed) || undefined}
          >
            <span>{row.time}</span>
            <Pill decision={row.decision} />
            <code>{row.rule}</code>
            <small>{row.kind} · claude-code</small>
          </div>
        ))}
      </section>
    </aside>
  );
}

const RAIL: { icon: IconSvgElement; label: string }[] = [
  { icon: BookOpen01Icon, label: 'Specs' },
  { icon: File02Icon, label: 'Files' },
  { icon: CheckListIcon, label: 'TODO' },
  { icon: BubbleChatIcon, label: 'Review' },
  { icon: Shield01Icon, label: 'Rules' },
];

/** Blockodile's desktop window: the sessions, the selected agent's chat over its shell, the dock. */
function Ide({ flags }: { flags: Flags }) {
  const { printed } = flags;
  return (
    <section className={styles.ide} data-rules={flags.rules || undefined}>
      <div className={styles.titlebar}>
        <Lights />
        <BlockodileLogo size={30} className={styles.titleLogo} />
        <Chip label="Project">{PROJECT}</Chip>
        <span className={styles.wide}>
          <Chip label="Workspace">claude</Chip>
          <Chip label="Branch">
            <Icon icon={GitBranchIcon} />
            fix/flaky-checkout
          </Chip>
          <Chip label="Remote">
            <span className={styles.ahead}>↑1 · Push</span>
          </Chip>
        </span>
        {/* Autopilot's switch and Start copied ticket are the Queue page's since the window's #150. */}
        <span className={styles.titleEnd}>
          <Icon icon={Search01Icon} />
          <Icon icon={Settings01Icon} />
        </span>
      </div>

      <div className={styles.body}>
        <Sidebar waiting={hasPrinted('pushAsks', printed)} />

        <div className={styles.blocks}>
          <div className={styles.block}>
            <p className={styles.blockHead}>
              <b>Chat</b> shell
            </p>
            <Chat printed={printed} />
            <p className={styles.message}>Message the agent…</p>
          </div>
          <div className={styles.block} data-focused>
            <p className={styles.blockHead}>
              <Icon icon={ComputerTerminal01Icon} />
              <b>shell</b> {CWD}
              <span className={styles.live}>LIVE</span>
              <small>herdr w1:p3</small>
            </p>
            <Shell printed={printed} />
          </div>
        </div>

        <RulesPanel printed={printed} />

        <nav className={styles.rail} aria-hidden="true">
          {RAIL.map((item) => (
            <span key={item.label} data-on={(item.label === 'Rules' && flags.rules) || undefined}>
              <Icon icon={item.icon} />
            </span>
          ))}
        </nav>
      </div>

      <p className={styles.footer}>
        <span>Herdr session acme</span>
        <span>⌘K commands · ⌘1–9 jump · ⌘⌥←↑↓→ focus · ⌘⌥F full</span>
      </p>
    </section>
  );
}

/**
 * Blockodile's desktop window, drawn from the product at 1196 x 700 design
 * pixels: an agent at work under your rules, and the Rules panel listing the
 * default, yours and what the hook decided. The film decides what has
 * happened. Everything it shows is made up but the CLI's own words.
 */
export function ProductWindow({ flags, compact = false }: { flags: Flags; compact?: boolean }) {
  return (
    <div
      role="img"
      aria-label="Blockodile's desktop window: Claude Code fixes a test while the hook blocks it from reading .env and from sending a key, and asks before a git push; the Rules panel shows the default rules, yours, and each decision."
      className={styles.desk}
      data-compact={compact || undefined}
    >
      <Ide flags={flags} />
    </div>
  );
}

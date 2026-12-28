'use client';

import { BlockodileLogo } from '@/components/brand';
import {
  Add01Icon,
  ArrowDown01Icon,
  Cancel01Icon,
  Clock01Icon,
  ComputerIcon,
  File02Icon,
  GitBranchIcon,
  Loading03Icon,
  Search01Icon,
  Settings01Icon,
  SidebarLeft01Icon,
} from '@hugeicons/core-free-icons';
import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/react';
import type { ReactNode } from 'react';
import { siClaude } from 'simple-icons';
import { hasPrinted, type Beat, type Flags, type View } from './film';
import styles from './product-window.module.css';

/** The made-up project the window shows. */
const REPO = 'fernhill/shop';
const PROJECT = 'shop';

function Icon({ icon }: { icon: IconSvgElement }) {
  return <HugeiconsIcon icon={icon} strokeWidth={1.6} aria-hidden />;
}

function Spinner() {
  return (
    <span className={styles.spinner}>
      <Icon icon={Loading03Icon} />
    </span>
  );
}

function ClaudeMark() {
  return (
    <svg viewBox="0 0 24 24" className={styles.claude}>
      <path d={siClaude.path} />
    </svg>
  );
}

function Button({ children, primary }: { children: ReactNode; primary?: boolean }) {
  return (
    <span className={styles.button} data-primary={primary || undefined}>
      {children}
    </span>
  );
}

/** Text in columns, spaced as the tab spaces it. */
function Meta({ items }: { items: string[] }) {
  return (
    <span className={styles.meta}>
      {items.map((item) => (
        <span key={item}>{item}</span>
      ))}
    </span>
  );
}

/** Herdr's own sidebar: search, your spaces, and the agents that run in them. */
function Sidebar({ claude }: { claude: 'idle' | 'working' | 'blocked' }) {
  return (
    <aside className={styles.sidebar}>
      <div className={styles.windowBar}>
        <span className={styles.lights}>
          <i />
          <i />
          <i />
        </span>
        <Icon icon={SidebarLeft01Icon} />
      </div>
      <p className={styles.search}>
        <Icon icon={Search01Icon} />
        Search or run
        <small>⇧⌘P</small>
      </p>
      <p className={styles.sideHead}>
        Spaces
        <Icon icon={Add01Icon} />
      </p>
      <p className={styles.space} data-on>
        <i data-state={claude} />
        {PROJECT}
      </p>
      <p className={styles.space}>
        <i />
        docs
      </p>
      <p className={styles.space}>
        <i />~
      </p>
      <div className={styles.agents}>
        <p className={styles.sideHead}>
          Agents
          <Icon icon={Clock01Icon} />
        </p>
        <p className={styles.agent} data-on={claude !== 'idle' || undefined}>
          <ClaudeMark />
          Claude Code
          <i data-state={claude} />
        </p>
      </div>
      <p className={styles.computer}>
        <Icon icon={ComputerIcon} />
        This computer
        <Icon icon={ArrowDown01Icon} />
        <span />
        <Icon icon={Settings01Icon} />
      </p>
    </aside>
  );
}

/** The search box and what stands before it, over a page's content. */
function Toolbar({ children, action }: { children: ReactNode; action?: string }) {
  return (
    <div className={styles.toolbar}>
      {children}
      <span className={styles.input}>Search by title, repo or ID</span>
      {action ? <Button>{action}</Button> : null}
    </div>
  );
}

type Ticket = { key: number; title: string; who?: string; tags?: string[]; pr?: number };

const LANES: { name: string; tone: string; tickets: Ticket[] }[] = [
  {
    name: 'Todo',
    tone: 'accent',
    tickets: [
      { key: 212, title: 'Export orders as CSV', who: 'Me', tags: ['enhancement'] },
      { key: 215, title: 'Limit coupons to one per order', who: 'Me', tags: ['bug', 'P1'] },
      { key: 219, title: 'Show the refund reason in the order email' },
    ],
  },
  {
    name: 'In Progress',
    tone: 'amber',
    tickets: [{ key: 204, title: 'Move webhooks to the new queue', who: 'ines' }],
  },
  {
    name: 'In Review',
    tone: 'purple',
    tickets: [{ key: 198, title: 'Round coupon totals down', who: 'Me', pr: 208 }],
  },
];

/** The Board: the tracker's own columns, with the picked ticket open beside them. */
function Board({ queued }: { queued: boolean }) {
  return (
    <>
      <Toolbar>
        <span className={styles.muted}>5 tickets</span>
      </Toolbar>
      <div className={styles.board}>
        {LANES.map((lane) => (
          <div key={lane.name} className={styles.lane}>
            <p className={styles.laneHead}>
              <i data-tone={lane.tone} />
              <b>{lane.name}</b>
              <small>{lane.tickets.length}</small>
            </p>
            {lane.tickets.map((ticket) => {
              const picked = ticket.key === 212;
              return (
                <div key={ticket.key} className={styles.card} data-on={picked || undefined}>
                  <p>
                    <small>
                      {PROJECT}#{ticket.key}
                    </small>
                    {picked && queued ? <em>queued</em> : <small>{ticket.who}</small>}
                  </p>
                  <b>{ticket.title}</b>
                  {ticket.tags || ticket.pr ? (
                    <p className={styles.tags}>
                      {ticket.tags?.map((tag) => (
                        <span key={tag} data-tag={tag}>
                          {tag}
                        </span>
                      ))}
                      {ticket.pr ? <span data-tag="pr">PR #{ticket.pr}</span> : null}
                    </p>
                  ) : null}
                  {picked && !queued ? <Button primary>Add to queue</Button> : null}
                </div>
              );
            })}
          </div>
        ))}
        <div className={styles.ticket}>
          <p>
            <span className={styles.accent}>{REPO}#212</span>
            <Button>Reload</Button>
            <Button>Close</Button>
          </p>
          <h4>Export orders as CSV</h4>
          <b>Description</b>
          <span>
            Add an Export button to the orders table. It downloads the rows the filters show, with
            the same columns.
          </span>
          <hr />
          <b>Comments · 1</b>
          <span className={styles.muted}>Dates in the shop&apos;s own time zone, please.</span>
        </div>
      </div>
    </>
  );
}

/** One row on the Queue's line of time. */
function Moment({
  when,
  mark,
  children,
}: {
  when: string;
  mark?: 'done' | 'live';
  children: ReactNode;
}) {
  return (
    <div className={styles.moment} data-mark={mark}>
      <span>{when}</span>
      <i>{mark === 'done' ? '✓' : null}</i>
      <div>{children}</div>
    </div>
  );
}

const UP_NEXT = [
  { title: 'Limit coupons to one per order', meta: ['Ticket implementation', 'shop #215'] },
  { title: 'Retry failed webhook deliveries', meta: ['PR review', 'shop PR #207'] },
];

/** The Queue: what finished, the run at work now, and what starts next. */
function Queue({ writes }: { writes: boolean }) {
  return (
    <>
      <Toolbar action="Check GitHub">
        <span className={styles.toggle} />
        <b>Autopilot on</b>
        <span className={styles.muted}>All projects</span>
      </Toolbar>
      <div className={styles.queue}>
        <Moment when="09:41" mark="done">
          <b>Round coupon totals down</b>
          <Meta items={['Ticket implementation', 'shop #198', 'done']} />
        </Moment>
        <Moment when="10:12" mark="done">
          <b>Fix the empty cart on Safari</b>
          <Meta items={['PR review', 'shop PR #205', 'done']} />
        </Moment>
        <Moment when="Now" mark="live">
          <p className={styles.now}>{writes ? '10:52' : '10:43'}</p>
        </Moment>
        <Moment when="10:43" mark="live">
          <div className={styles.run}>
            <p>
              <Meta items={['Ticket implementation', 'shop #212']} />
              <small>{writes ? 9 : 1} of 30 min</small>
            </p>
            <b>Export orders as CSV</b>
            <small>autopilot/212-export-orders-as-csv</small>
            <p className={styles.flow}>
              <span data-on>
                <Spinner />
                Implement
              </span>
              › <span>Review</span> › <span>QA</span> › <span>Merge</span>
            </p>
            <span>{writes ? 'Writing the CSV export and its tests' : 'Reading the ticket'}</span>
            <i className={styles.bar} data-far={writes || undefined} />
            <p className={styles.actions}>
              <Button>Open session</Button>
              <Button>Pause</Button>
            </p>
          </div>
        </Moment>
        <Moment when="Next">
          <small>Drag a handle to change what starts first</small>
        </Moment>
        {UP_NEXT.map((item, index) => (
          <Moment key={item.title} when={String(index + 1)}>
            <div className={styles.waiting}>
              <span className={styles.grip} />
              <span>
                <b>{item.title}</b>
                <Meta items={item.meta} />
              </span>
              <Button primary={index === 0}>Start</Button>
            </div>
          </Moment>
        ))}
      </div>
      <p className={styles.totals}>
        <Meta items={['1 running', '2 waiting']} />
      </p>
    </>
  );
}

/** Your own Claude Code session in the next tab, under the same hook. */
function Session({ printed }: { printed: number }) {
  const line = (beat: Beat, children: ReactNode, kind?: 'blocked' | 'ask') => (
    <div className={styles.line} data-kind={kind} data-on={hasPrinted(beat, printed) || undefined}>
      {children}
    </div>
  );
  const tool = (beat: Beat, name: string, input: string) =>
    line(
      beat,
      <>
        <b>⏺</b> <strong>{name}</strong>({input})
      </>,
    );
  return (
    <div className={styles.terminal}>
      <p className={styles.said}>&gt; Fix the flaky checkout test, then push the fix</p>
      {tool('read', 'Read', 'src/checkout.test.ts')}
      {tool('readFile', 'Bash', 'cat .env')}
      {line(
        'fileBlocked',
        <>
          <BlockodileLogo size={18} angry className={styles.croc} />
          <span>
            blockodile: blocked by local rule &quot;files:.env&quot;: /Users/maria/shop/.env
          </span>
        </>,
        'blocked',
      )}
      {tool('edit', 'Update', 'src/checkout.test.ts')}
      {tool('push', 'Bash', 'git push origin fix/flaky-checkout')}
      {line(
        'pushAsks',
        <>
          <span>blockodile: confirmation needed for local rule &quot;git push&quot;</span>
          <span>Do you want to proceed?</span>
          <span>
            <b>❯ 1. Yes</b>
          </span>
          <span>&nbsp; 2. No</span>
        </>,
        'ask',
      )}
      <p className={styles.prompt}>
        &gt; <i />
      </p>
    </div>
  );
}

const PULLS = [
  { number: 231, title: 'Export orders as CSV' },
  { number: 229, title: 'Limit coupons to one per order' },
  { number: 208, title: 'Round coupon totals down' },
];

const FILES = [
  { name: 'export.ts', folder: 'src/orders', plus: 64, minus: 0 },
  { name: 'table.tsx', folder: 'src/orders', plus: 18, minus: 3 },
  { name: 'export.test.ts', folder: 'src/orders', plus: 71, minus: 0 },
];

const DIFF = [
  '@@ -0,0 +1,64 @@',
  "+import { columns } from './columns';",
  '+',
  '+/** The rows the filters show, as CSV. */',
  '+export function toCsv(orders: Order[], zone: string) {',
  '+  const head = columns.map((c) => quote(c.label));',
  '+  const rows = orders.map((order) =>',
  '+    columns.map((c) => quote(c.text(order, zone))),',
  '+  );',
  "+  return [head, ...rows].map((r) => r.join(',')).join('\\r\\n');",
  '+}',
];

/** Reviews: the pull request the run opened, its QA, its diff, and your merge. */
function Reviews({ checked, merge }: { checked: boolean; merge: boolean }) {
  return (
    <>
      <Toolbar>
        <span className={styles.muted}>3 pull requests</span>
      </Toolbar>
      <div className={styles.reviews}>
        <div className={styles.pulls}>
          {PULLS.map((pull, index) => (
            <div key={pull.number} data-on={index === 0 || undefined}>
              <p>
                <small>
                  {REPO}#{pull.number}
                </small>
                <em>OPEN</em>
              </p>
              <b>{pull.title}</b>
            </div>
          ))}
        </div>
        <div className={styles.pull}>
          <h4>Export orders as CSV</h4>
          <p className={styles.branch}>
            <Meta items={['maria', 'autopilot/212-export-orders-as-csv → main', '4be1c09a']} />
            <span data-plus>+153</span>
            <span data-minus>−3</span>
          </p>
          <div className={styles.qa}>
            {checked ? (
              <>
                <p>
                  <b>tests</b>
                  <small>Required</small>
                  <em>passed</em>
                  <small>41 s</small>
                </p>
                <p>
                  <b>typecheck</b>
                  <small>Required</small>
                  <em>passed</em>
                  <small>12 s</small>
                </p>
              </>
            ) : (
              <p>
                <Spinner />
                QA · Awaiting approval or running checks on 4be1c09a
              </p>
            )}
          </div>
          <p className={styles.actions}>
            {merge ? (
              <>
                <Meta items={[`Merge ${REPO}#231 into main?`, '4be1c09a']} />
                <Button>Cancel</Button>
                <Button primary>Merge PR</Button>
              </>
            ) : (
              <>
                <Button>Review PR</Button>
                {checked ? (
                  <>
                    <Button>Run QA</Button>
                    <Button primary>Merge PR</Button>
                  </>
                ) : null}
              </>
            )}
          </p>
          <p className={styles.actions}>
            <Button primary>Diff&ensp;3</Button>
            <Button>Comments&ensp;1</Button>
            <Button>Findings&ensp;0</Button>
          </p>
          <div className={styles.diff}>
            <div className={styles.files}>
              {FILES.map((file, index) => (
                <p key={file.name} data-on={index === 0 || undefined}>
                  <span>
                    {file.name}
                    <small>{file.folder}</small>
                  </span>
                  <span data-plus>+{file.plus}</span>
                  <span data-minus>−{file.minus}</span>
                </p>
              ))}
            </div>
            <div className={styles.code}>
              <p>src/orders/export.ts</p>
              {DIFF.map((text, index) => (
                <code key={text} data-hunk={index === 0 || undefined}>
                  <i>{index || null}</i>
                  {text}
                </code>
              ))}
            </div>
          </div>
        </div>
      </div>
    </>
  );
}

const PAGES: { name: string; view?: View }[] = [
  { name: 'Queue', view: 'queue' },
  { name: 'Board', view: 'board' },
  { name: 'Reviews', view: 'reviews' },
  { name: 'Readiness' },
  { name: 'Wiki' },
  { name: 'Settings' },
];

/**
 * Herdr with the Blockodile tab open, at 1196 x 700 design pixels. It is drawn from the tab's own
 * code (integrations/herdr-app/blockodile: main.js, board.js, timeline.js, reviews.js) and Herdr's
 * default dark theme. The project, the people and the times are made up; the labels are the tab's.
 */
export function ProductWindow({ flags, compact = false }: { flags: Flags; compact?: boolean }) {
  const { view, printed } = flags;
  const has = (beat: Beat) => hasPrinted(beat, printed);
  const session = view === 'session';
  const claude = !session ? 'idle' : has('pushAsks') ? 'blocked' : 'working';
  return (
    <div
      role="img"
      aria-label="Herdr with the Blockodile tab: a ticket goes from the Board to the Queue, an agent implements it, the hook blocks a session from reading .env and asks before a git push, and the pull request waits in Reviews for you to merge."
      className={styles.desk}
      data-compact={compact || undefined}
    >
      <div className={styles.herdr}>
        <Sidebar claude={claude} />
        <div className={styles.work}>
          <div className={styles.tabs}>
            <span data-on={session || undefined}>
              <ClaudeMark />
              claude
            </span>
            <span data-on={!session || undefined}>
              Blockodile
              <Icon icon={Cancel01Icon} />
            </span>
            <Icon icon={Add01Icon} />
            <span className={styles.tools}>
              <Icon icon={File02Icon} />
              Files
              <Icon icon={GitBranchIcon} />
              Changes
            </span>
          </div>
          <div className={styles.panel}>
            {session ? (
              <Session printed={printed} />
            ) : (
              <>
                <div className={styles.pages}>
                  {PAGES.map((page) => (
                    <span key={page.name} data-on={page.view === view || undefined}>
                      {page.name}
                    </span>
                  ))}
                  <small>{REPO}</small>
                  <Button>Refresh</Button>
                </div>
                {/* Keyed, so each page comes in as it opens. */}
                <div key={view} className={styles.page}>
                  {view === 'board' ? <Board queued={has('add')} /> : null}
                  {view === 'queue' ? <Queue writes={has('writes')} /> : null}
                  {view === 'reviews' ? (
                    <Reviews checked={has('checked')} merge={has('merge')} />
                  ) : null}
                </div>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

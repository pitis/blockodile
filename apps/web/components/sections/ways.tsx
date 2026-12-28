import { BlockodileLogo } from '@/components/brand';
import { Search01Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import type { CSSProperties } from 'react';
import { Card } from './cards';
import cards from './cards.module.css';
import styles from './ways.module.css';

/** The extension's popup, from its own markup (apps/extension/entrypoints/popup). */
function Popup() {
  return (
    <div className={styles.popup} aria-hidden="true">
      <div className={styles.popupHead}>
        <BlockodileLogo size={34} />
        <p>
          <b>Blockodile</b>
          <small>Working on 1 · 1 needs you</small>
        </p>
        <small>Picking up work</small>
        <i />
      </div>
      <div className={styles.popupTabs}>
        <span data-on>
          Queue <small>3</small>
        </span>
        <span>Projects</span>
      </div>
      <div className={styles.group} data-live>
        <p>
          <b>Now</b>
          <small>10:52</small>
        </p>
        <div>
          <p>
            <span data-tone="lime">Running</span>
            <em>#212</em> <strong>Export orders as CSV</strong>
          </p>
          <small>started 10:43 · 9 of 30 min</small>
        </div>
        <div>
          <p>
            <span data-tone="red">Flagged</span>
            <em>#219</em> <strong>Refund reason in emails</strong>
          </p>
          <p>
            <span className={styles.act} data-primary>
              Approve
            </span>
            <span className={styles.act}>Skip</span>
          </p>
        </div>
      </div>
      <div className={styles.group}>
        <p>
          <b>Up next</b>
          <small>1</small>
        </p>
        <div>
          <p>
            <span>Queued</span>
            <em>#215</em> <strong>Limit coupons to one</strong>
          </p>
        </div>
      </div>
      <div className={styles.popupFoot}>
        <span>Open in Herdr</span>
        <span>Check GitHub</span>
      </div>
    </div>
  );
}

/** Commands and what each does, in the CLI's own help. */
const COMMANDS = [
  ['start', 'Start a ticket now'],
  ['tail', "Follow an item's run"],
  ['reply', 'Answer what an item asked'],
  ['usage', 'Runs, PRs and cost per project'],
] as const;

function Terminal() {
  return (
    <dl className={styles.commands}>
      {COMMANDS.map(([name, does]) => (
        <div key={name}>
          <dt>blockodile {name}</dt>
          <dd>{does}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Herdr's own search, finding the tab. */
function Palette() {
  return (
    <div className={styles.palette} aria-hidden="true">
      <p>
        <HugeiconsIcon icon={Search01Icon} size={17} strokeWidth={1.7} />
        blockodile
        <kbd>⇧⌘P</kbd>
      </p>
      <p data-on>Blockodile Queue</p>
    </div>
  );
}

/** One installation, and the three places you use it from. */
export function Ways() {
  return (
    <section id="ways" className={`container-page ${cards.section}`} aria-labelledby="ways-title">
      <header className={cards.head}>
        <h2 id="ways-title" data-reveal>
          One agent. Three ways in.
        </h2>
        <p data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          They share one installation and one queue, so what you start in one shows in the others.
        </p>
      </header>

      <div className={`${cards.grid} ${styles.ways}`}>
        <Card className={styles.herdr} title="In Herdr." visual={<Palette />} desk="20% 90%">
          Board, Queue and Reviews in a tab beside your sessions, with each project&apos;s wiki and
          settings.
        </Card>
        <Card
          className={styles.chrome}
          title="In Chrome."
          visual={<Popup />}
          desk="60% 10%"
          delay={0.08}
        >
          The queue in your toolbar. Its badge counts what needs you.
        </Card>
        <Card className={styles.cli} title="In the terminal." visual={<Terminal />} desk="90% 80%">
          Every action is a command, and blockodile herdr opens the same pages without the app.
        </Card>
      </div>
    </section>
  );
}

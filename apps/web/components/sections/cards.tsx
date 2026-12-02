import type { CSSProperties, ReactNode } from 'react';
import {
  AgentList,
  NeverTheCommand,
  OnlyWhatMatters,
  PlainFile,
  RulesList,
  SecretStopped,
} from './card-visuals';
import styles from './cards.module.css';

/** A feature card: a piece of the product on its desk, above one line about it. */
function Card({
  title,
  children,
  visual,
  desk,
  className,
  delay = 0,
}: {
  title: string;
  children: ReactNode;
  visual: ReactNode;
  /** Where the desk's light falls from. */
  desk: string;
  className?: string;
  delay?: number;
}) {
  return (
    <article
      className={`${styles.card} ${className ?? ''}`}
      data-reveal="fade"
      style={{ '--delay': `${delay}s` } as CSSProperties}
    >
      <div className={styles.visual} data-desk style={{ '--at': desk } as CSSProperties}>
        {visual}
      </div>
      <div className={styles.foot}>
        <p className={styles.line}>
          <b>{title}</b> {children}
        </p>
      </div>
    </article>
  );
}

const SECRET_KINDS = [
  'AWS access keys',
  'GitHub tokens',
  'Stripe live keys',
  'Slack tokens',
  'Anthropic keys',
  'OpenAI keys',
  'Google keys',
  'Private keys',
  'JWTs',
];

/** What your rules cover, and the agents they reach. */
export function Agents() {
  return (
    <section
      id="agents"
      className={`container-page ${styles.section}`}
      aria-labelledby="agents-title"
    >
      <header className={styles.head}>
        <h2 id="agents-title" data-reveal>
          Every agent, one window.
        </h2>
        <p data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          Agents run in terminals, grouped by project and session. One hook, written into each
          agent&apos;s own settings, checks them all against the same rules.
        </p>
      </header>

      <div className={styles.grid}>
        <Card
          className={styles.seven}
          title="Commands, files and MCP servers."
          visual={<RulesList />}
          desk="15% 85%"
        >
          Block a command or ask before it, keep files like .env out of reach, and turn off MCP
          servers you don&apos;t trust.
        </Card>

        <Card
          className={styles.five}
          title="The agents you already run."
          visual={<AgentList />}
          desk="90% 25%"
          delay={0.08}
        >
          Each gets the rules the way it reads them. Claude Code is ready; Codex, Gemini CLI and
          Cursor are in preview.
        </Card>

        <article className={`${styles.card} ${styles.wide} ${styles.split}`} data-reveal="fade">
          <div className={styles.splitText}>
            <h3>Secrets stay on your Mac.</h3>
            <p>
              Keys and tokens are caught in prompts and commands, and blocked before they reach a
              model.
            </p>
            <ul className={styles.kinds} aria-label="Secrets Blockodile finds">
              {SECRET_KINDS.map((kind) => (
                <li key={kind}>{kind}</li>
              ))}
            </ul>
          </div>
          <div
            className={`${styles.visual} ${styles.splitVisual}`}
            data-desk
            style={{ '--at': '70% 40%' } as CSSProperties}
          >
            <SecretStopped />
          </div>
        </article>
      </div>
    </section>
  );
}

/** The hook's log: what it keeps, what it leaves out, and where it is. */
export function Log() {
  return (
    <section
      id="log"
      className={`container-page ${styles.section} ${styles.later}`}
      aria-labelledby="log-title"
    >
      <header className={styles.head}>
        <h2 id="log-title" data-reveal>
          Every stop, written down.
        </h2>
        <p data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          Each ask, warning and block lands in a log on your Mac, and the latest show in the Rules
          panel.
        </p>
      </header>

      <div className={styles.grid}>
        <Card
          className={styles.four}
          title="Only what matters."
          visual={<OnlyWhatMatters />}
          desk="0% 100%"
        >
          Asks, warnings and blocks are kept. What was allowed is never written down.
        </Card>

        <Card
          className={styles.four}
          title="Never the command."
          visual={<NeverTheCommand />}
          desk="50% 100%"
          delay={0.08}
        >
          Each line keeps the time, the agent and the rule. Not what ran, and never a key.
        </Card>

        <Card
          className={styles.four}
          title="A plain file."
          visual={<PlainFile />}
          desk="100% 100%"
          delay={0.16}
        >
          JSON lines in ~/.blockodile, yours to read, search and keep.
        </Card>
      </div>
    </section>
  );
}

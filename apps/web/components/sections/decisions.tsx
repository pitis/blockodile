import { Alert02Icon, SquareLock02Icon, UnavailableIcon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import type { CSSProperties } from 'react';
import styles from './decisions.module.css';
import { AnswerWheel } from './wheel';

/**
 * What a rule can answer, shown as the wheel itself, beside what holds
 * whichever answer it gives.
 */
export function Decisions() {
  return (
    <section
      id="decisions"
      className={`container-page ${styles.section}`}
      aria-labelledby="decisions-title"
    >
      <div className={styles.head}>
        <h2 id="decisions-title" data-reveal>
          Allow. Ask.
          <br />
          Warn. Block.
        </h2>
        <p data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          Every action an agent takes gets one of four answers, on your Mac, before it runs.
        </p>
      </div>

      <div
        className={styles.wheel}
        data-reveal="fade"
        style={{ '--delay': '0.12s' } as CSSProperties}
      >
        <AnswerWheel />
      </div>

      <dl className={styles.facts} data-reveal style={{ '--delay': '0.16s' } as CSSProperties}>
        <div>
          <dt>
            <HugeiconsIcon icon={Alert02Icon} size={18} strokeWidth={1.6} aria-hidden />
            Fails closed
          </dt>
          <dd>
            If a check can&apos;t read a command, it asks. If it crashes or times out, the agent is
            blocked.
          </dd>
        </div>
        <div>
          <dt>
            <HugeiconsIcon icon={SquareLock02Icon} size={18} strokeWidth={1.6} aria-hidden />
            Out of the agent&apos;s reach
          </dt>
          <dd>
            Your rules in ~/.blockodile are always off limits to agents. With the optional lock,
            only an administrator can change the hook.
          </dd>
        </div>
        <div>
          <dt>
            <HugeiconsIcon icon={UnavailableIcon} size={18} strokeWidth={1.6} aria-hidden />
            Nothing sent anywhere
          </dt>
          <dd>
            Every check runs on your Mac. No code, prompt or command leaves it for Blockodile.
          </dd>
        </div>
      </dl>
    </section>
  );
}

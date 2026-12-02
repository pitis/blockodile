'use client';

import { site } from '@/lib/site';
import { ArrowDown01Icon, ArrowRight01Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import {
  Fragment,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
} from 'react';
import {
  CHAPTERS,
  MAX_RATE,
  SCENE_SCREENS,
  SCROLL,
  clockAt,
  flagsAt,
  restAt,
  sameFlags,
} from './film';
import { ProductWindow } from './product-window';
import styles from './scene.module.css';

const COMPACT = '(max-width: 720px)';

const TITLE = 'Every coding agent, in one window on your Mac.';
/** The last word of the first clause; the light in the title changes after it. */
const COMMA = TITLE.split(' ').findIndex((word) => word.endsWith(','));

/** One line of story per chapter, under the window. */
const CAPTIONS = [
  'Every agent you run, side by side.',
  'One hook guards every one of them.',
  'An agent reaches for .env. It never gets there.',
  'A key in a command never leaves your Mac.',
  'Risky commands wait for you.',
];

/** Whether the screen is narrow enough for the portrait window. */
function useCompact() {
  return useSyncExternalStore(
    (change) => {
      const query = window.matchMedia(COMPACT);
      query.addEventListener('change', change);
      return () => query.removeEventListener('change', change);
    },
    () => window.matchMedia(COMPACT).matches,
    () => false,
  );
}

/**
 * The opening of the site: the promise, then Blockodile's desktop window
 * rising into view, an agent at work in it under your rules and stopped by
 * them, each stop landing in the Rules panel.
 *
 * The page scrolls natively; nothing scroll-jacks or snaps. Scroll sets where
 * the film should be; the film eases toward it, so a flick glides instead of
 * jumping, and never plays faster than MAX_RATE, so a hard flick still shows
 * every chapter. Each chapter ends in a short hold, where the picture rests
 * while the page moves on.
 */
export function Scene() {
  const sectionRef = useRef<HTMLElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const compact = useCompact();
  const [flags, setFlags] = useState(() => flagsAt(0));

  useEffect(() => {
    const section = sectionRef.current;
    const stage = stageRef.current;
    if (!section || !stage) return;
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    // Each value is written only to the pieces that read it, and only when it
    // changed. Set on the stage, a value would be inherited by every element
    // of the window and restyle all of them on each frame.
    const intros = stage.querySelectorAll<HTMLElement>('[data-intro]');
    const under = stage.querySelector<HTMLElement>('[data-under]');
    const exits = stage.querySelectorAll<HTMLElement>('[data-exit]');
    const written = new Map<string, string>();
    const put = (key: string, value: string, targets: Iterable<HTMLElement | null>) => {
      if (written.get(key) === value) return;
      written.set(key, value);
      for (const target of targets) target?.style.setProperty(key, value);
    };

    // Where scroll says the film should be, and where it is.
    const goal = { p: 0, intro: 0, exit: 0 };
    const now = { p: -1, intro: 0, exit: 0 };
    let shown = flagsAt(0);
    let settled = '';
    let frame = 0;
    let last = 0;

    const write = () => {
      put('--intro', now.intro.toFixed(4), intros);
      put('--exit', now.exit.toFixed(4), exits);
      const ready = now.intro > 0.98 ? 'true' : 'false';
      if (ready !== settled) {
        settled = ready;
        stage.dataset.settled = settled;
        // The steps can't be reached by Tab while they are still invisible.
        if (under) under.inert = ready !== 'true';
      }
      const next = flagsAt(now.p);
      if (!sameFlags(next, shown)) {
        shown = next;
        setFlags(next);
      }
    };

    const tick = (time: number) => {
      const dt = last ? Math.min(0.05, (time - last) / 1000) : 1 / 60;
      last = time;
      if (still || now.p < 0) {
        Object.assign(now, goal);
      } else {
        // An exponential ease toward the goal, capped in speed for the film.
        const step = (goal.p - now.p) * (1 - Math.exp(-dt * 7));
        const cap = MAX_RATE * dt;
        now.p += Math.max(-cap, Math.min(cap, step));
        now.intro += (goal.intro - now.intro) * (1 - Math.exp(-dt * 9));
        now.exit += (goal.exit - now.exit) * (1 - Math.exp(-dt * 9));
      }
      const moving =
        Math.abs(goal.p - now.p) > 0.0005 ||
        Math.abs(goal.intro - now.intro) > 0.0005 ||
        Math.abs(goal.exit - now.exit) > 0.0005;
      if (!moving) {
        Object.assign(now, goal);
        last = 0;
      }
      write();
      frame = moving ? requestAnimationFrame(tick) : 0;
    };

    // The navigation sits on the opening without a material of its own, and
    // takes one on as the scene gives way to the page.
    let opening: boolean | null = null;
    let screen = stage.clientHeight || window.innerHeight;
    const read = () => {
      const screens = Math.max(0, -section.getBoundingClientRect().top) / screen;
      goal.intro = Math.min(1, screens / SCROLL.intro);
      goal.p = clockAt(screens);
      const exitFrom = SCENE_SCREENS - 1 - SCROLL.exit;
      goal.exit = Math.min(1, Math.max(0, (screens - exitFrom) / SCROLL.exit));
      const onOpening = goal.exit < 0.3;
      if (onOpening !== opening) {
        opening = onOpening;
        document.documentElement.toggleAttribute('data-opening', onOpening);
      }
      if (!frame) frame = requestAnimationFrame(tick);
    };

    // The stage is sized in small-viewport units, so a phone's address bar
    // growing and shrinking leaves it alone; any real resize changes it.
    const resize = () => {
      const height = stage.clientHeight || window.innerHeight;
      if (height === screen) return;
      screen = height;
      read();
    };

    // Animations rest while the stage is out of sight, so the page below pays for none of them.
    const sight = new IntersectionObserver(([entry]) => {
      stage.toggleAttribute('data-paused', !entry?.isIntersecting);
    });
    sight.observe(stage);

    read();
    window.addEventListener('scroll', read, { passive: true });
    window.addEventListener('resize', resize);
    return () => {
      sight.disconnect();
      cancelAnimationFrame(frame);
      document.documentElement.removeAttribute('data-opening');
      window.removeEventListener('scroll', read);
      window.removeEventListener('resize', resize);
    };
  }, []);

  /** Scrolls the page to where a chapter rests. */
  const go = useCallback((chapter: number) => {
    const section = sectionRef.current;
    const stage = stageRef.current;
    if (!section || !stage) return;
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    window.scrollTo({
      top: section.offsetTop + stage.clientHeight * restAt(chapter),
      behavior: reduce ? 'auto' : 'smooth',
    });
  }, []);

  return (
    <section
      ref={sectionRef}
      className={styles.scene}
      style={{ '--screens': SCENE_SCREENS } as CSSProperties}
      aria-labelledby="hero-title"
    >
      <div ref={stageRef} className={styles.stage}>
        <div className={styles.ground} aria-hidden="true" />

        <div className={styles.copy} data-intro>
          <a href={site.repo} className={styles.chip}>
            Free and open source
            <HugeiconsIcon icon={ArrowRight01Icon} size={13} strokeWidth={2} aria-hidden />
          </a>
          <h1 id="hero-title" className={styles.title} aria-label={TITLE}>
            {TITLE.split(' ').map((word, index) => (
              <Fragment key={`${word}-${index}`}>
                <span
                  className={styles.word}
                  style={{ '--i': index } as CSSProperties}
                  data-line={index <= COMMA ? 1 : 2}
                  aria-hidden="true"
                >
                  {word}{' '}
                </span>
                {word.endsWith(',') ? <br className={styles.break} /> : null}
              </Fragment>
            ))}
          </h1>
          <p className={styles.lede}>
            Run Claude Code, Codex and Gemini CLI side by side. A hook checks every action against
            your rules, and Autopilot turns tickets into pull requests.
          </p>
          <div className={styles.actions}>
            <a href={site.repo} className={styles.primary}>
              Get it on GitHub
            </a>
            <button type="button" className={styles.secondary} onClick={() => go(0)}>
              See it work
              <HugeiconsIcon icon={ArrowDown01Icon} size={16} strokeWidth={1.8} aria-hidden />
            </button>
          </div>
        </div>

        <div className={styles.frame} data-intro>
          <ProductWindow flags={flags} compact={compact} />
        </div>

        <div className={styles.under} data-intro data-under>
          <p className={styles.caption} aria-live="polite">
            {CAPTIONS.map((text, index) => (
              <span
                key={text}
                data-on={index === flags.chapter || undefined}
                aria-hidden={index !== flags.chapter || undefined}
              >
                {text}
              </span>
            ))}
          </p>
          <nav className={styles.steps} aria-label="Chapters of the demo">
            {CHAPTERS.map((chapter, index) => (
              <button
                key={chapter}
                type="button"
                data-on={index === flags.chapter || undefined}
                data-past={index < flags.chapter || undefined}
                aria-label={CAPTIONS[index]}
                aria-current={index === flags.chapter ? 'step' : undefined}
                onClick={() => go(index)}
              />
            ))}
          </nav>
        </div>

        <span className={styles.dusk} aria-hidden="true" data-exit />
      </div>
    </section>
  );
}

import { GitMergeIcon, GitPullRequestIcon, Ticket01Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/react';
import type { CSSProperties } from 'react';
import styles from './unattended.module.css';

const STEPS: { icon: IconSvgElement; title: string; text: string }[] = [
  {
    icon: Ticket01Icon,
    title: 'Takes your tickets',
    text: 'From Jira, Linear or GitHub, each worked in its own worktree, with tests, and ending in a pull request.',
  },
  {
    icon: GitPullRequestIcon,
    title: 'Reviews for you',
    text: 'It reviews the pull requests people ask of you, and flags anything that needs a person.',
  },
  {
    icon: GitMergeIcon,
    title: 'You merge',
    text: 'Runs never merge or deploy. You approve what it flags, then merge yourself.',
  },
];

const FIGURES = [
  { value: '4', label: 'coding agents' },
  { value: '9', label: 'kinds of secrets caught' },
  { value: '4', label: 'answers to every action' },
  { value: '0', label: 'allowed actions logged' },
];

/** Autopilot: the runs with nobody at the keyboard, under the same rules. */
export function Unattended() {
  return (
    <section
      id="unattended"
      className={`container-page ${styles.section}`}
      aria-labelledby="unattended-title"
    >
      <div className={styles.top}>
        <h2 id="unattended-title" data-reveal>
          Unattended runs, same rules.
        </h2>
        <p data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          Autopilot works your GitHub, Jira and Linear tickets into pull requests in headless Claude
          Code runs, under the same hook. With nobody at the keyboard, a rule that would ask blocks
          instead.
        </p>
      </div>

      <ul className={styles.stack}>
        {STEPS.map((step, index) => (
          <li
            key={step.title}
            data-reveal
            style={{ '--delay': `${index * 0.06}s` } as CSSProperties}
          >
            <HugeiconsIcon icon={step.icon} strokeWidth={1.5} aria-hidden />
            <b>{step.title}</b>
            <span>{step.text}</span>
          </li>
        ))}
      </ul>

      <dl className={styles.figures}>
        {FIGURES.map((figure, index) => (
          <div
            key={figure.label}
            data-reveal
            style={{ '--delay': `${index * 0.06}s` } as CSSProperties}
          >
            <dt>{figure.value}</dt>
            <dd>{figure.label}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

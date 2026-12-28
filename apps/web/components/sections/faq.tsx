import { site } from '@/lib/site';
import { Add01Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import type { CSSProperties } from 'react';
import styles from './faq.module.css';

export type Question = {
  q: string;
  /** Plain text, which is also what search engines read. */
  a: string;
  /** A page that says more, shown after the answer. */
  more?: { href: string; label: string };
};

export const QUESTIONS: Question[] = [
  {
    q: 'How do I set up Blockodile?',
    a: 'On a Mac, clone the repository, run make herdr-app and fill in one config file. The commands are in Install, above, and the README has the details.',
    more: { href: site.repo + '#run-in-herdr', label: 'Read the README' },
  },
  {
    q: 'Do I need the Herdr app?',
    a: 'No. make terminal installs Blockodile without the tab, and blockodile herdr opens the same Board, Queue and Reviews in a terminal. You do need the herdr command: runs open in its tabs. The Chrome extension is optional too.',
  },
  {
    q: 'How do I update it?',
    a: 'Run blockodile update. It downloads what is merged on main, builds it and installs it, unless something is running or waiting for your approval. Then reload Herdr. The Chrome extension is separate: run git pull in your checkout, build it again with the commands in Install, and click Reload in chrome://extensions.',
  },
  {
    q: 'Does my code leave my Mac?',
    a: 'Not through Blockodile. Herdr, the hook and Autopilot all run on your Mac, and nothing is sent to us. When the hook asks or blocks, it writes the time, the agent and the rule to a log in ~/.blockodile, never the command.',
  },
  {
    q: 'Which agents does it work with?',
    a: "The hook guards Claude Code, which we use under it every day. Codex, Gemini CLI and Cursor are in preview: their hooks follow each vendor's documentation.",
  },
  {
    q: 'Can an agent turn it off?',
    a: "With the optional administrator lock, the hook is installed where only an administrator can change it, in each agent's managed settings, which win over the agent's own. Your rules in ~/.blockodile are always out of an agent's reach, and if the check can't run, the agent is blocked. Gemini CLI is the exception for now: you can still switch its hooks off.",
  },
  {
    q: 'What happens when nobody is at the keyboard?',
    a: "An unattended run, such as Autopilot's, can't answer a question. So a rule that would ask blocks instead.",
  },
  {
    q: 'Which secrets does it catch?',
    a: 'AWS access keys, GitHub tokens, Stripe live keys, Slack tokens, Anthropic, OpenAI and Google keys, private keys and JWTs, in prompts and commands. Each one is blocked before it reaches a model.',
  },
  {
    q: 'Where do my rules live?',
    a: 'In ~/.blockodile/rules.json. The hook starts from a built-in default that blocks secrets and keeps ~/.blockodile itself out of reach. Yours add commands to block or ask about, MCP servers to block and files to protect. They can only make it stricter.',
  },
  {
    q: 'What does it cost?',
    a: 'Nothing. Blockodile is free and MIT-licensed, and there is nothing to register.',
    more: { href: site.repo, label: 'See the code' },
  },
];

/** A list of questions that open to their answers. */
export function FaqList({ items }: { items: readonly Question[] }) {
  return (
    <div className={styles.list}>
      {items.map((item, index) => (
        <details
          key={item.q}
          data-reveal
          style={{ '--delay': `${index * 0.04}s` } as CSSProperties}
        >
          <summary>
            {item.q}
            <HugeiconsIcon icon={Add01Icon} size={18} strokeWidth={1.7} aria-hidden />
          </summary>
          <p>
            {item.a}
            {item.more ? (
              <>
                {' '}
                <a href={item.more.href}>{item.more.label}</a>.
              </>
            ) : null}
          </p>
        </details>
      ))}
    </div>
  );
}

/** Short answers to the questions people ask first. */
export function Faq() {
  return (
    <section id="faq" className={`container-page ${styles.section}`} aria-labelledby="faq-title">
      <h2 id="faq-title" data-reveal>
        Questions, answered.
      </h2>
      <FaqList items={QUESTIONS} />
    </section>
  );
}

import { site } from '@/lib/site';
import type { CSSProperties, ReactNode } from 'react';
import { Command } from './command';
import styles from './install.module.css';

/** Each command is the README's; change them together. */
const STEPS: { title: string; text: ReactNode; command?: string; after?: ReactNode }[] = [
  {
    title: 'Get the tools',
    text: (
      <>
        With <a href="https://brew.sh">Homebrew</a>, <a href="https://rustup.rs">Rust</a> and the{' '}
        <a href="https://herdr.dev/download/">Herdr app</a> on your Mac, add the rest. Sign in to
        Claude Code and GitHub if you haven&apos;t.
      </>
    ),
    command: 'brew install git bash jq gh herdr',
  },
  {
    title: 'Build and install Blockodile',
    text: "This builds the CLI, adds the Herdr tab, and puts the hook in your agents' settings. It needs no sudo.",
    command: `git clone ${site.repo}.git\ncd blockodile\nmake herdr-app`,
    after: (
      <>
        Only want the terminal? Run <code>make terminal</code> instead. If <code>blockodile</code>{' '}
        isn&apos;t found afterwards, add <code>~/.local/bin</code> to your PATH.
      </>
    ),
  },
  {
    title: 'Tell it where your work is',
    text: (
      <>
        Copy the config, then set <code>REPOS</code> to the repositories it may work in. It reads
        GitHub issues unless you choose Jira or Linear.
      </>
    ),
    command:
      'mkdir -p ~/.config/blockodile\ncp -n config.example.env ~/.config/blockodile/config.env\nchmod 600 ~/.config/blockodile/config.env\nopen -t ~/.config/blockodile/config.env',
  },
  {
    title: 'Turn it on',
    text: 'Once the config is saved, trust it, check it and fetch your repositories.',
    command: 'blockodile agent install\nblockodile herdr doctor\nblockodile herdr clone',
    after: (
      <>
        Reload Herdr, press <kbd>⇧⌘P</kbd> in a project and choose <b>Blockodile Queue</b>. Without
        the app, run <code>blockodile herdr</code>.
      </>
    ),
  },
  {
    title: 'Add it to Chrome, if you like',
    text: "The extension isn't in the Chrome Web Store yet, so you build it. That needs Node 24 and pnpm.",
    command: 'pnpm install --frozen-lockfile\npnpm --filter @blockodile/extension build',
    after: (
      <>
        In <code>chrome://extensions</code>, turn on Developer mode, choose <b>Load unpacked</b> and
        pick <code>apps/extension/.output/chrome-mv3</code>.
      </>
    ),
  },
];

/** How to install it: what to know first, beside the commands in order. */
export function Install() {
  return (
    <section
      id="install"
      className={`container-page ${styles.section}`}
      aria-labelledby="install-title"
    >
      <header className={styles.head}>
        <h2 id="install-title" data-reveal>
          Install it from source.
        </h2>
        <p data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          Blockodile is for macOS and builds on your Mac. There is no account to make.
        </p>
        <p data-reveal style={{ '--delay': '0.12s' } as CSSProperties}>
          Later, <code>blockodile update</code> brings you what is new.
        </p>
      </header>

      <ol className={styles.steps}>
        {STEPS.map((step) => (
          <li key={step.title} data-reveal>
            <h3>{step.title}</h3>
            <p>{step.text}</p>
            {step.command ? <Command label={step.title}>{step.command}</Command> : null}
            {step.after ? <p>{step.after}</p> : null}
          </li>
        ))}
      </ol>
    </section>
  );
}

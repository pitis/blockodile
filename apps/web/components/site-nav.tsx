'use client';

import { BlockodileLockup } from '@/components/brand';
import { site } from '@/lib/site';
import { Cancel01Icon, GithubIcon, Menu01Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import Link from 'next/link';
import { useEffect, useState } from 'react';
import styles from './site-nav.module.css';

const links = [
  { href: '/#ways', label: 'Ways in' },
  { href: '/#agents', label: 'Agents' },
  { href: '/#decisions', label: 'Decisions' },
  { href: '/#log', label: 'Log' },
  { href: '/#unattended', label: 'Autopilot' },
  { href: '/#faq', label: 'FAQ' },
];

/**
 * The bar across the top. Over the opening it has no material at all; over
 * the page it becomes a thin layer of vibrancy with a hairline under it.
 */
export function SiteNav() {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (!open) return;
    const close = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setOpen(false);
    };
    window.addEventListener('keydown', close);
    return () => window.removeEventListener('keydown', close);
  }, [open]);

  return (
    <header className={styles.nav} data-open={open || undefined}>
      <div className={styles.bar}>
        <Link
          href="/"
          aria-label="Blockodile home"
          className={styles.home}
          onClick={() => setOpen(false)}
        >
          <BlockodileLockup />
        </Link>

        <nav aria-label="Primary" className={styles.links}>
          {links.map((link) => (
            <Link key={link.href} href={link.href} className={styles.link}>
              {link.label}
            </Link>
          ))}
        </nav>

        <div className={styles.actions}>
          <Link href="/#install" className={styles.cta} onClick={() => setOpen(false)}>
            Install
          </Link>
          <button
            type="button"
            className={styles.menu}
            aria-expanded={open}
            aria-controls="site-menu"
            aria-label={open ? 'Close menu' : 'Open menu'}
            onClick={() => setOpen((value) => !value)}
          >
            <HugeiconsIcon
              icon={open ? Cancel01Icon : Menu01Icon}
              size={18}
              strokeWidth={1.7}
              aria-hidden
            />
          </button>
        </div>
      </div>

      <nav id="site-menu" aria-label="Menu" className={styles.sheet} inert={!open}>
        {links.map((link) => (
          <Link key={link.href} href={link.href} onClick={() => setOpen(false)}>
            {link.label}
          </Link>
        ))}
        <div className={styles.access}>
          <a href={site.repo} onClick={() => setOpen(false)}>
            <HugeiconsIcon icon={GithubIcon} size={18} strokeWidth={1.8} aria-hidden />
            GitHub
          </a>
        </div>
      </nav>
    </header>
  );
}

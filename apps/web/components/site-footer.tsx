import { BlockodileLockup } from '@/components/brand';
import { FooterCta } from '@/components/footer-cta';
import { FooterMark } from '@/components/footer-mark';
import { site } from '@/lib/site';
import { ArrowRight01Icon } from '@hugeicons/core-free-icons';
import { HugeiconsIcon } from '@hugeicons/react';
import { DateTime } from 'luxon';
import Link from 'next/link';
import type { CSSProperties } from 'react';
import styles from './site-footer.module.css';

const columns = [
  {
    title: 'Product',
    links: [
      { href: '/#ways', label: 'Ways in' },
      { href: '/#agents', label: 'Agents' },
      { href: '/#decisions', label: 'Decisions' },
      { href: '/#log', label: 'Log' },
      { href: '/#unattended', label: 'Autopilot' },
      { href: '/#install', label: 'Install' },
      { href: '/#faq', label: 'FAQ' },
    ],
  },
  {
    title: 'Open source',
    links: [
      { href: site.repo, label: 'GitHub' },
      { href: `${site.repo}/issues`, label: 'Issues' },
      { href: `mailto:${site.contact}`, label: site.contact },
    ],
  },
];

/** The end of every page: the last word and the way in, above the wordmark, then the links. */
export function SiteFooter() {
  return (
    <footer className={styles.footer}>
      <FooterCta>
        <h2 id="cta-title" data-reveal>
          Your agents.
          <span> Your rules.</span>
        </h2>
        <div className={styles.get} data-reveal style={{ '--delay': '0.08s' } as CSSProperties}>
          <Link href="/#install" className={styles.access}>
            Install
            <HugeiconsIcon icon={ArrowRight01Icon} size={16} strokeWidth={1.8} aria-hidden />
          </Link>
          <p className={styles.note}>Free and MIT-licensed, for macOS. Nothing to register.</p>
        </div>
      </FooterCta>

      <FooterMark />

      <div className={`container-page ${styles.top}`}>
        <div className={styles.brand}>
          <BlockodileLockup />
          <p>{site.tagline}</p>
        </div>
        {columns.map((column) => (
          <nav key={column.title} aria-label={column.title} className={styles.column}>
            <h2>{column.title}</h2>
            <ul>
              {column.links.map((link) => (
                <li key={link.label}>
                  {link.href.startsWith('/') ? (
                    <Link href={link.href}>{link.label}</Link>
                  ) : (
                    <a href={link.href}>{link.label}</a>
                  )}
                </li>
              ))}
            </ul>
          </nav>
        ))}
      </div>

      <div className={`container-page ${styles.base}`}>
        <p>
          © {DateTime.now().year} {site.name}
        </p>
      </div>
    </footer>
  );
}

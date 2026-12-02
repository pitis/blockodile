import type { ReactNode } from 'react';
import styles from './site-footer.module.css';

/** The call to action that ends every page. */
export function FooterCta({ children }: { children: ReactNode }) {
  return (
    <section className={`container-page ${styles.cta}`} aria-labelledby="cta-title">
      {children}
    </section>
  );
}

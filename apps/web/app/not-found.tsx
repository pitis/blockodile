import { BlockodileLogo } from '@/components/brand';
import { SiteFooter } from '@/components/site-footer';
import { SiteNav } from '@/components/site-nav';
import type { Metadata } from 'next';
import Link from 'next/link';

export const metadata: Metadata = {
  title: 'Page not found',
  description:
    'There is nothing at this address. The page may have moved, or the link was mistyped.',
  robots: { index: false },
};

/** Sits outside the site layout, so it brings its own navigation and footer. */
export default function NotFound() {
  return (
    <>
      <SiteNav />
      <main id="main">
        <section className="container-page flex min-h-[80svh] flex-col items-center justify-center pt-[var(--nav-height)] text-center">
          <BlockodileLogo size={56} angry />
          <h1 className="mt-8 text-headline font-semibold">Nothing at this address.</h1>
          <p className="mt-4 max-w-md text-lede text-muted">
            The page may have moved, or the link was mistyped.
          </p>
          <Link
            href="/"
            className="mt-10 inline-flex h-11 items-center rounded-capsule bg-lit px-5 text-[15px] font-medium text-on-lit transition-colors hover:bg-white"
          >
            Back to Blockodile
          </Link>
        </section>
      </main>
      <SiteFooter />
    </>
  );
}

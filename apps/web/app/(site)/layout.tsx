import { Reveals } from '@/components/reveals';
import { SiteFooter } from '@/components/site-footer';
import { SiteNav } from '@/components/site-nav';

/** The home page's frame: navigation, footer and scroll reveals. No analytics, no cookies. */
export default function SiteLayout({ children }: LayoutProps<'/'>) {
  return (
    <>
      <SiteNav />
      <main id="main">{children}</main>
      <SiteFooter />
      <Reveals />
    </>
  );
}

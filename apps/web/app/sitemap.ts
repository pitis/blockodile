import { site } from '@/lib/site';
import type { MetadataRoute } from 'next';

export const dynamic = 'force-static';

/** Set by hand when the page's words change: a date that moves on every build tells a crawler nothing. */
const edited = '2026-11-05';

export default function sitemap(): MetadataRoute.Sitemap {
  return [{ url: new URL('/', site.url).toString(), lastModified: edited, priority: 1 }];
}

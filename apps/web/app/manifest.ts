import { site } from '@/lib/site';
import type { MetadataRoute } from 'next';

export const dynamic = 'force-static';

export default function manifest(): MetadataRoute.Manifest {
  return {
    name: site.name,
    short_name: site.name,
    description: site.description,
    start_url: '/',
    display: 'browser',
    background_color: '#09090b',
    theme_color: '#09090b',
    icons: [
      { src: '/brand/blockodile-192.png', sizes: '192x192', type: 'image/png' },
      { src: '/brand/blockodile-512.png', sizes: '512x512', type: 'image/png' },
    ],
  };
}

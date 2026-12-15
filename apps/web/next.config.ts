import type { NextConfig } from 'next';

const nextConfig: NextConfig = {
  // Fully static (out/), for any static host; see .blockodile/wiki/wiki/architecture/website.md.
  output: 'export',
  // A static host has no image optimizer. Images are prepared at their
  // display sizes before they are committed.
  images: { unoptimized: true },
  reactStrictMode: true,
  poweredByHeader: false,
};

export default nextConfig;

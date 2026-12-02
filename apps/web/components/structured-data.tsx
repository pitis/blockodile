import { site } from '@/lib/site';

/** One block of structured data for search engines, escaped for a script tag. */
export function JsonLd({ data }: { data: object }) {
  return (
    <script
      type="application/ld+json"
      dangerouslySetInnerHTML={{ __html: JSON.stringify(data).replace(/</g, '\\u003c') }}
    />
  );
}

/** What the home page tells search engines: the product and the site itself. */
export function HomeStructuredData() {
  return (
    <JsonLd
      data={{
        '@context': 'https://schema.org',
        '@type': 'SoftwareApplication',
        name: site.name,
        url: site.url,
        description: site.description,
        applicationCategory: 'DeveloperApplication',
        operatingSystem: 'macOS',
        license: 'https://opensource.org/licenses/MIT',
        offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
      }}
    />
  );
}

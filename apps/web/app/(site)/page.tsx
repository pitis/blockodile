import { Scene } from '@/components/scene/scene';
import { Agents, Log } from '@/components/sections/cards';
import { Decisions } from '@/components/sections/decisions';
import { Faq, QUESTIONS } from '@/components/sections/faq';
import { Unattended } from '@/components/sections/unattended';
import { HomeStructuredData, JsonLd } from '@/components/structured-data';

const faqLd = {
  '@context': 'https://schema.org',
  '@type': 'FAQPage',
  mainEntity: QUESTIONS.map((item) => ({
    '@type': 'Question',
    name: item.q,
    acceptedAnswer: { '@type': 'Answer', text: item.a },
  })),
};

export default function Home() {
  return (
    <>
      <HomeStructuredData />
      <Scene />
      <Agents />
      <Decisions />
      <Log />
      <Unattended />
      <Faq />
      <JsonLd data={faqLd} />
    </>
  );
}

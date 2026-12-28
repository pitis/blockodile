import { Scene } from '@/components/scene/scene';
import { Agents, Log } from '@/components/sections/cards';
import { Decisions } from '@/components/sections/decisions';
import { Faq, QUESTIONS } from '@/components/sections/faq';
import { Install } from '@/components/sections/install';
import { Unattended } from '@/components/sections/unattended';
import { Ways } from '@/components/sections/ways';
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
      <Ways />
      <Agents />
      <Decisions />
      <Log />
      <Unattended />
      <Install />
      <Faq />
      <JsonLd data={faqLd} />
    </>
  );
}

import { describe, expect, it } from 'vitest';
import { hostMatches, KNOWN_AI_HOSTS, normalizeSite } from './site.js';
import { fastestMs } from './timing.test-helper.js';

describe('normalizeSite', () => {
  it('reduces what admins paste to a bare host', () => {
    expect(normalizeSite('https://TikTok.com/foryou')).toBe('tiktok.com');
    expect(normalizeSite('*.roblox.com')).toBe('roblox.com');
    expect(normalizeSite('www.reddit.com')).toBe('reddit.com');
  });
  it('rejects non-hosts', () => {
    expect(normalizeSite('not a host')).toBeNull();
  });
});

describe('trailing dots', () => {
  it('are the same host', () => {
    expect(normalizeSite('chatgpt.com.')).toBe('chatgpt.com');
    expect(hostMatches('chatgpt.com.', 'chatgpt.com')).toBe(true);
    expect(hostMatches('WWW.ChatGPT.com..', 'chatgpt.com')).toBe(true);
  });
});

describe('hostMatches', () => {
  it('covers subdomains but not lookalikes', () => {
    expect(hostMatches('m.youtube.com', 'youtube.com')).toBe(true);
    expect(hostMatches('notyoutube.com', 'youtube.com')).toBe(false);
  });
});

describe('KNOWN_AI_HOSTS', () => {
  it('lists the chat products and is already normalised', () => {
    for (const h of [
      'chatgpt.com',
      'claude.ai',
      'gemini.google.com',
      'aistudio.google.com',
      'copilot.microsoft.com',
      'perplexity.ai',
      'chat.deepseek.com',
      'chat.mistral.ai',
      'grok.com',
      'poe.com',
      'meta.ai',
    ]) {
      expect(KNOWN_AI_HOSTS).toContain(h);
    }
    for (const h of KNOWN_AI_HOSTS) expect(normalizeSite(h)).toBe(h);
  });
});

describe('a long run of dots', () => {
  it('is handled in linear time', () => {
    for (const host of ['.'.repeat(40_000) + 'a', 'a' + '.'.repeat(40_000)]) {
      expect(fastestMs(() => normalizeSite(host))).toBeLessThan(250);
      expect(fastestMs(() => hostMatches(host, 'chatgpt.com'))).toBeLessThan(250);
    }
  });
});

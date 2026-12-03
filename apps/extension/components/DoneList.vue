<script setup lang="ts">
import type { PanelItem } from '@blockodile/core';
import { Card, EmptyState, Link, Separator } from 'heroui-vue';
import { DateTime } from 'luxon';
import { computed } from 'vue';
import { browser } from 'wxt/browser';
import { done, isWebLink, summary } from '../lib/panel';
import ItemRow from './ItemRow.vue';

const props = defineProps<{ items: PanelItem[]; todaySays: string | null }>();

const finished = (i: PanelItem) => (i.finished ? DateTime.fromISO(i.finished) : null);
const today = (i: PanelItem) => finished(i)?.hasSame(DateTime.local(), 'day') ?? false;

// `bar_done` in the window: what finished today, then earlier, newest first.
const sections = computed(() => {
  const list = done(props.items);
  return [
    { title: 'Today', items: list.filter(today) },
    { title: 'Earlier', items: list.filter((i) => !today(i)) },
  ].filter((s) => s.items.length);
});

/** When (`21:05` today, else `2 Nov 21:05`), what it cost, and its summary. */
function meta(i: PanelItem) {
  const at = finished(i);
  const when = at && at.toFormat(today(i) ? 'HH:mm' : 'd LLL HH:mm');
  const cost = i.cost != null && `$${i.cost.toFixed(2)}`;
  return [when, cost, summary(i) ?? i.status].filter(Boolean).join(' · ');
}

/** "shop #55" for https://github.com/acme/shop/pull/55. */
const prName = (url: string) => {
  const [repo, , n] = url.split('/').slice(-3);
  return `${repo} #${n}`;
};
</script>

<template>
  <div class="flex flex-col gap-3">
    <!-- Always, as in the window: what finished or failed today counts even when nothing is listed. -->
    <p v-if="todaySays" class="px-1 text-xs text-muted">{{ todaySays }}</p>
    <EmptyState v-if="!sections.length" class="py-8">Nothing finished yet</EmptyState>
    <Card v-for="s in sections" :key="s.title">
      <Card.Header class="flex-row items-baseline gap-2">
        <Card.Title class="flex-none">{{ s.title }}</Card.Title>
        <Card.Description class="ml-auto text-xs">{{ s.items.length }}</Card.Description>
      </Card.Header>
      <Card.Content class="gap-0">
        <template v-for="(i, n) in s.items" :key="i.id">
          <Separator v-if="n" />
          <ItemRow :item="i" :detail="meta(i)">
            <div v-if="i.prs?.length" class="flex flex-wrap gap-3 text-xs">
              <template v-for="url in i.prs" :key="url">
                <Link
                  v-if="isWebLink(url)"
                  :href="url"
                  @click.prevent="browser.tabs.create({ url })"
                  >{{ prName(url) }}</Link
                >
              </template>
            </div>
          </ItemRow>
        </template>
      </Card.Content>
    </Card>
  </div>
</template>

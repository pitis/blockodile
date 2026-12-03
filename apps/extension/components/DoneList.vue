<script setup lang="ts">
import type { PanelItem } from '@blockodile/core';
import { Card } from 'heroui-vue';
import { DateTime } from 'luxon';
import { computed } from 'vue';
import { browser } from 'wxt/browser';
import { done, isWebLink, summary } from '../lib/panel';
import ItemRow from './ItemRow.vue';

const props = defineProps<{ items: PanelItem[] }>();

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
  <p v-if="!sections.length" class="px-3 py-3.5 text-center text-muted">Nothing finished yet</p>
  <div v-else class="flex flex-col gap-2.5">
    <section v-for="s in sections" :key="s.title">
      <h3 class="mb-[5px] flex items-center gap-2 px-0.5">
        <span class="font-semibold text-bright">{{ s.title }}</span>
        <span class="ml-auto text-[11px] text-muted">{{ s.items.length }}</span>
      </h3>
      <Card>
        <ItemRow v-for="i in s.items" :key="i.id" :item="i" :detail="meta(i)">
          <div v-if="i.prs?.length" class="mt-1 flex flex-wrap gap-2 text-[11px]">
            <template v-for="url in i.prs" :key="url">
              <a
                v-if="isWebLink(url)"
                :href="url"
                class="text-accent hover:underline"
                @click.prevent="browser.tabs.create({ url })"
                >{{ prName(url) }}</a
              >
            </template>
          </div>
        </ItemRow>
      </Card>
    </section>
  </div>
</template>

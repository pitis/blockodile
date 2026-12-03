<script setup lang="ts">
import type { ItemAction, PanelItem } from '@blockodile/core';
import { Button, Chip, Link } from 'heroui-vue';
import { computed } from 'vue';
import { browser } from 'wxt/browser';
import { type Act, isWebLink, label } from '../lib/panel';

const props = withDefaults(
  defineProps<{
    item: PanelItem;
    detail?: string | null;
    actions?: ItemAction[];
    busy?: (act: Act) => boolean;
  }>(),
  { detail: null, actions: () => [], busy: () => false },
);
defineEmits<{ act: [act: Act] }>();

type Color = 'accent' | 'warning' | 'danger' | 'success' | 'default';
// A word per status, after the window's marks (model.rs `Item::mark`).
const MARKS: Record<string, [string, Color]> = {
  running: ['Running', 'accent'],
  blocked: ['Waiting', 'warning'],
  behind: ['Waiting', 'warning'],
  paused: ['Paused', 'warning'],
  failed: ['Failed', 'danger'],
  flagged: ['Flagged', 'danger'],
  done: ['Done', 'success'],
  queued: ['Queued', 'default'],
  cancelled: ['Cancelled', 'default'],
  skipped: ['Skipped', 'default'],
};

const LABELS: Record<ItemAction, string> = {
  approve: 'Approve',
  continue: 'Continue',
  retry: 'Retry',
  skip: 'Skip',
  run: 'Start now',
  unpause: 'Unpause',
  pause: 'Pause',
};

const mark = computed(() => MARKS[props.item.status]);
const act = (action: ItemAction): Act => ({ type: 'act', action, id: props.item.id });
</script>

<template>
  <div class="flex flex-col gap-1.5 py-2.5">
    <div class="flex min-w-0 items-center gap-2 text-sm">
      <Chip v-if="mark" size="sm" variant="soft" :color="mark[1]" class="flex-none">
        {{ mark[0] }}
      </Chip>
      <Link
        v-if="isWebLink(item.url)"
        :href="item.url"
        class="flex-none font-medium"
        @click.prevent="browser.tabs.create({ url: item.url })"
        >{{ label(item) }}</Link
      >
      <span v-else class="flex-none font-medium">{{ label(item) }}</span>
      <span class="min-w-0 truncate text-muted">{{ item.title }}</span>
    </div>
    <p v-if="detail" class="text-xs text-muted">{{ detail }}</p>
    <slot />
    <div v-if="actions.length" class="flex flex-wrap gap-2">
      <Button
        v-for="a in actions"
        :key="a"
        size="sm"
        :variant="a === 'skip' || a === 'pause' ? 'tertiary' : 'primary'"
        :is-disabled="busy(act(a))"
        @click="$emit('act', act(a))"
        >{{ LABELS[a] }}</Button
      >
    </div>
  </div>
</template>

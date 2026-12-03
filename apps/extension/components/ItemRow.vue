<script setup lang="ts">
import type { ItemAction, PanelItem } from '@blockodile/core';
import { Button } from 'heroui-vue';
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

// The window's marks (main.rs `mark`): what state an item is in, at a glance.
const MARKS: Record<string, [string, string]> = {
  running: ['●', 'text-accent animate-pulse'],
  blocked: ['?', 'text-warning'],
  behind: ['?', 'text-warning'],
  paused: ['‖', 'text-warning'],
  failed: ['✕', 'text-danger'],
  flagged: ['!', 'text-danger'],
  done: ['●', 'text-accent'],
  queued: ['○', 'text-muted'],
  cancelled: ['–', 'text-muted'],
  skipped: ['–', 'text-muted'],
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

const mark = computed(() => MARKS[props.item.status] ?? ['', '']);
const act = (action: ItemAction): Act => ({ type: 'act', action, id: props.item.id });
</script>

<template>
  <div class="flex flex-col border-b border-border py-[7px] last:border-b-0">
    <div class="flex items-center gap-2">
      <span class="w-3 flex-none text-center font-bold" :class="mark[1]">{{ mark[0] }}</span>
      <a
        v-if="isWebLink(item.url)"
        :href="item.url"
        class="flex-none text-bright hover:underline"
        @click.prevent="browser.tabs.create({ url: item.url })"
        >{{ label(item) }}</a
      >
      <span v-else class="flex-none text-bright">{{ label(item) }}</span>
      <span class="min-w-0 truncate text-muted">{{ item.title }}</span>
    </div>
    <div v-if="detail" class="text-[11px] text-muted">{{ detail }}</div>
    <slot />
    <div v-if="actions.length" class="mt-[5px] flex flex-wrap gap-1.5">
      <Button
        v-for="a in actions"
        :key="a"
        size="sm"
        :variant="a === 'skip' || a === 'pause' ? 'outline' : 'primary'"
        class="h-[22px] px-2.5 text-xs"
        :is-disabled="busy(act(a))"
        @click="$emit('act', act(a))"
        >{{ LABELS[a] }}</Button
      >
    </div>
  </div>
</template>

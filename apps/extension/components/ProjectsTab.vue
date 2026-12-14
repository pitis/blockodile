<script setup lang="ts">
import type { PanelBoard, PanelItem } from '@blockodile/core';
import {
  Accordion,
  Alert,
  Button,
  Chip,
  Link,
  SearchField,
  Skeleton,
  Spinner,
  Tabs,
} from 'heroui-vue';
import { computed, onMounted, ref, watch } from 'vue';
import { browser } from 'wxt/browser';
import {
  type Act,
  heldStatus,
  inWords,
  isWebLink,
  MARKS,
  projectRows,
  type ProjectView,
  readAt,
  ticketShort,
  trackerLabel,
  viewCount,
} from '../lib/panel';

const props = defineProps<{
  /** The last read and when it landed (ISO). */
  board: { data: PanelBoard; at: string } | null;
  error: string | null;
  reading: boolean;
  items: PanelItem[];
  busy: (act: Act) => boolean;
}>();
defineEmits<{ act: [act: Act] }>();

const VIEWS = [
  { id: 'start', name: 'Can start', empty: 'Nothing to start here.' },
  { id: 'mine', name: 'Mine', empty: 'None assigned to you here.' },
] as const;
const view = ref<ProjectView>('start');
const find = ref('');
// Which projects are open: remembered, and every one with a match while searching.
const open = ref<string[]>([]);

const rows = computed(() =>
  props.board ? projectRows(props.board.data, view.value, find.value, props.items) : [],
);
const expanded = computed(() =>
  find.value.trim() ? rows.value.map((r) => r.project.repo) : open.value,
);
// The top alert already explains a missing host.
const errorText = computed(() =>
  props.error && props.error !== 'not-installed' ? inWords(props.error) : null,
);
const queue = (url: string): Act => ({ type: 'act', action: 'queue', url });

function setOpen(keys: string[]) {
  if (find.value.trim()) return;
  open.value = keys;
  void browser.storage.local.set({ openProjects: keys });
}

watch(view, (v) => void browser.storage.local.set({ projectsView: v }));
onMounted(async () => {
  const saved = await browser.storage.local.get(['openProjects', 'projectsView']);
  if (Array.isArray(saved.openProjects)) open.value = saved.openProjects as string[];
  if (saved.projectsView === 'mine') view.value = 'mine';
});
</script>

<template>
  <div class="flex flex-col gap-3">
    <div class="flex items-center gap-2">
      <Tabs v-model="view" variant="secondary" class="min-w-0 flex-1">
        <Tabs.ListContainer>
          <Tabs.List aria-label="Projects' tickets">
            <Tabs.Tab v-for="v in VIEWS" :id="v.id" :key="v.id" class="gap-1.5">
              {{ v.name }}
              <Chip v-if="board" size="sm" variant="soft">{{
                viewCount(board.data, v.id, items)
              }}</Chip>
              <Tabs.Indicator />
            </Tabs.Tab>
          </Tabs.List>
        </Tabs.ListContainer>
      </Tabs>
      <span class="flex flex-none items-center gap-1.5 text-xs text-muted">
        <template v-if="reading"><Spinner size="sm" />reading</template>
        <template v-else-if="board">{{ readAt(board.at) }}</template>
      </span>
    </div>

    <Alert
      v-for="e in new Set([errorText, ...(board?.data.failed ?? [])].filter(Boolean))"
      :key="e!"
      status="danger"
    >
      <Alert.Indicator />
      <Alert.Content>
        <Alert.Description>{{ e }}</Alert.Description>
      </Alert.Content>
    </Alert>

    <SearchField v-model="find" aria-label="Find a ticket">
      <SearchField.Group>
        <SearchField.SearchIcon />
        <SearchField.Input placeholder="Find a ticket" />
        <SearchField.ClearButton />
      </SearchField.Group>
    </SearchField>

    <template v-if="board">
      <p v-if="find.trim() && !rows.length" class="py-6 text-center text-sm text-muted">
        No ticket matches.
      </p>
      <Accordion
        v-else
        allows-multiple-expanded
        :expanded-keys="expanded"
        @update:expanded-keys="setOpen"
      >
        <Accordion.Item v-for="r in rows" :id="r.project.repo" :key="r.project.repo">
          <Accordion.Heading>
            <Accordion.Trigger>
              <!-- It takes the free space, so the count sits beside the chevron. -->
              <span class="flex min-w-0 flex-1 items-baseline gap-2">
                <span class="min-w-0 truncate font-medium">{{
                  r.project.repo.split('/').pop()
                }}</span>
                <span class="flex-none text-xs text-muted">{{
                  trackerLabel(r.project.tracker)
                }}</span>
              </span>
              <span class="flex-none px-2 text-xs text-muted">{{ r.tickets.length }}</span>
              <Accordion.Indicator />
            </Accordion.Trigger>
          </Accordion.Heading>
          <Accordion.Panel>
            <Accordion.Body>
              <p v-if="!r.tickets.length" class="text-sm text-muted">
                {{ VIEWS.find((v) => v.id === view)!.empty }}
              </p>
              <div
                v-for="t in r.tickets"
                :key="t.key"
                class="flex min-w-0 items-center gap-2 py-1.5 text-sm"
              >
                <Chip v-if="view === 'mine'" size="sm" variant="soft" class="flex-none">{{
                  t.status
                }}</Chip>
                <Link
                  v-if="isWebLink(t.url)"
                  :href="t.url"
                  class="flex-none font-medium"
                  @click.prevent="browser.tabs.create({ url: t.url })"
                  >{{ ticketShort(t.key) }}</Link
                >
                <span v-else class="flex-none font-medium">{{ ticketShort(t.key) }}</span>
                <span class="min-w-0 flex-1 truncate text-muted" :title="t.title">{{
                  t.title
                }}</span>
                <span v-if="view === 'start' && t.mine" class="flex-none text-xs text-muted"
                  >Yours</span
                >
                <Chip
                  v-if="heldStatus(items, t)"
                  size="sm"
                  variant="soft"
                  class="flex-none"
                  :color="MARKS[heldStatus(items, t)!]?.[1] ?? 'default'"
                  >{{ MARKS[heldStatus(items, t)!]?.[0] ?? heldStatus(items, t) }}</Chip
                >
                <Button
                  v-else-if="t.ready && isWebLink(t.url)"
                  size="sm"
                  variant="secondary"
                  class="flex-none"
                  :is-disabled="busy(queue(t.url))"
                  @click="$emit('act', queue(t.url))"
                  >Queue</Button
                >
              </div>
            </Accordion.Body>
          </Accordion.Panel>
        </Accordion.Item>
      </Accordion>
    </template>
    <div v-else-if="!error" class="flex flex-col gap-2">
      <p class="text-xs text-muted">Reading your boards. Jira takes a few seconds.</p>
      <Skeleton v-for="n in 3" :key="n" class="h-8 w-full rounded-lg" />
    </div>
  </div>
</template>

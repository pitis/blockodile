<script setup lang="ts">
import type { PanelState } from '@blockodile/core';
import { Alert, Avatar, Button, Chip, ScrollShadow, Spinner, Switch, Tabs } from 'heroui-vue';
import { DateTime, Duration } from 'luxon';
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue';
import { browser } from 'wxt/browser';
import DoneList from '../../components/DoneList.vue';
import LaneBody from '../../components/LaneBody.vue';
import { host } from '../../lib/host';
import { type Act, done, FINISHED, inLane, stateText, todayDone } from '../../lib/panel';

const TABS = [
  { id: 'tickets', name: 'Tickets', lane: 0 },
  { id: 'reviews', name: 'Reviews', lane: 1 },
  { id: 'done', name: 'Done' },
] as const;
const POLL = Duration.fromObject({ seconds: 3 });
const NOT_INSTALLED =
  "Blockodile isn't installed on this Mac yet. Open Blockodile from Applications and click Install.";
const NO_ANSWER = "Blockodile's helper sent no answer";

const state = ref<PanelState | null>(null);
const error = ref<string | null>(null);
// The last action's failure, until the next one.
const said = ref<string | null>(null);
const tab = ref<string>('tickets');

// The window's `Pending`: an action stays in flight until a state read that started after it
// finished lands, so its button never comes back before the change it made shows.
const pending = reactive(new Map<string, number | null>());
const key = (a: Act) => `${a.action} ${'id' in a ? a.id : ''}`;
const busy = (a: Act) => pending.has(key(a));
let reads = 0;
let shown = 0;
let reading = 0;

async function read() {
  const n = ++reads;
  reading++;
  const reply = await host<PanelState>({ type: 'state' });
  reading--;
  // An older read landing late doesn't undo a newer one.
  if (n > shown) {
    shown = n;
    if (reply?.ok) [state.value, error.value] = [reply.data, null];
    else error.value = reply?.error ?? NO_ANSWER;
  }
  for (const [k, wait] of pending) if (wait != null && wait <= n) pending.delete(k);
}

/** Runs `a` once however often it's clicked; whether it worked. */
async function act(a: Act) {
  if (busy(a)) return false;
  pending.set(key(a), null);
  said.value = null;
  const reply = await host(a);
  if (!reply?.ok) said.value = reply?.error ?? NO_ANSWER;
  pending.set(key(a), reads + 1);
  // The background never replies; the badge catches up at its next poll anyway.
  browser.runtime.sendMessage({ type: 'refresh-badge' }).catch(() => {});
  void read();
  return !!reply?.ok;
}

// A failure stays on screen: closing would hide it.
async function openWindow() {
  if (await act({ type: 'act', action: 'window' })) window.close();
}

const problems = computed(() => [
  ...new Set(
    [error.value, said.value]
      .filter((e) => e != null)
      .map((e) => (e === 'not-installed' ? NOT_INSTALLED : e)),
  ),
]);
const counts = computed(() => {
  const items = state.value?.items ?? [];
  const open = (lane: 0 | 1) =>
    items.filter((i) => inLane(i, lane) && !FINISHED.includes(i.status)).length;
  return { tickets: open(0), reviews: open(1), done: done(items).length };
});
const today = computed(() => {
  const { n, cost } = todayDone(state.value?.items ?? [], DateTime.local().toISODate()!);
  return `Today: ${n} done, $${cost.toFixed(2)}`;
});

watch(tab, (t) => void browser.storage.local.set({ tab: t }));

let timer: ReturnType<typeof setInterval> | undefined;
onMounted(async () => {
  void read();
  // A slow read isn't stacked on: one host at a time while the popup is open.
  timer = setInterval(() => {
    if (!reading) void read();
  }, POLL.toMillis());
  const { tab: saved } = await browser.storage.local.get('tab');
  tab.value = TABS.find((t) => t.id === saved)?.id ?? tab.value;
});
onUnmounted(() => clearInterval(timer));
</script>

<template>
  <!-- Chrome cuts a popup off at 600px: the list gives way first, the header and buttons stay. -->
  <div class="flex max-h-[600px] w-[400px] flex-col gap-3 bg-background p-4 text-foreground">
    <header class="flex items-center gap-3">
      <Avatar size="sm" class="flex-none">
        <Avatar.Image src="/icon/128.png" alt="" />
        <Avatar.Fallback>B</Avatar.Fallback>
      </Avatar>
      <div class="min-w-0 flex-1">
        <p class="text-sm font-medium">Blockodile</p>
        <p class="text-xs text-muted">{{ stateText(state, error != null) }}</p>
      </div>
      <Switch
        v-if="state"
        size="sm"
        class="flex-none"
        :model-value="!state.paused"
        :is-disabled="
          busy({ type: 'act', action: 'stop' }) || busy({ type: 'act', action: 'start' })
        "
        @update:model-value="(on) => act({ type: 'act', action: on ? 'start' : 'stop' })"
      >
        <Switch.Content class="text-xs">
          {{ state.paused ? 'Stopped' : 'Picking up work' }}
          <Switch.Control><Switch.Thumb /></Switch.Control>
        </Switch.Content>
      </Switch>
    </header>

    <Alert v-for="p in problems" :key="p" status="danger">
      <Alert.Indicator />
      <Alert.Content>
        <Alert.Description>{{ p }}</Alert.Description>
      </Alert.Content>
    </Alert>

    <Alert v-if="state?.guardsWaiting" status="warning">
      <Alert.Indicator />
      <Alert.Content>
        <Alert.Title>Autopilot needs your approval</Alert.Title>
        <Button
          size="sm"
          variant="secondary"
          class="mt-2 self-start"
          :is-disabled="busy({ type: 'act', action: 'window' })"
          @click="act({ type: 'act', action: 'window' })"
          >Open the window to approve</Button
        >
      </Alert.Content>
    </Alert>

    <Tabs v-model="tab" class="min-h-0">
      <Tabs.ListContainer>
        <Tabs.List aria-label="Lists" class="w-full">
          <Tabs.Tab v-for="t in TABS" :id="t.id" :key="t.id" class="gap-1.5">
            {{ t.name }}
            <Chip size="sm" variant="soft">{{ counts[t.id] }}</Chip>
            <Tabs.Indicator />
          </Tabs.Tab>
        </Tabs.List>
      </Tabs.ListContainer>

      <ScrollShadow class="min-h-0">
        <Tabs.Panel v-for="t in TABS" :id="t.id" :key="t.id" class="p-0">
          <DoneList
            v-if="t.id === 'done'"
            :items="state?.items ?? []"
            :today-says="state ? today : null"
          />
          <LaneBody v-else-if="state" :lane="t.lane" :state="state" :busy="busy" @act="act" />
          <p v-else-if="error" class="py-8 text-center text-sm text-muted">No status to show</p>
          <div v-else class="flex justify-center py-8"><Spinner size="sm" /></div>
        </Tabs.Panel>
      </ScrollShadow>
    </Tabs>

    <footer class="grid flex-none grid-cols-2 gap-2">
      <Button
        variant="secondary"
        full-width
        :is-disabled="busy({ type: 'act', action: 'window' })"
        @click="openWindow"
        >Open</Button
      >
      <Button
        variant="secondary"
        full-width
        :is-pending="busy({ type: 'act', action: 'refresh' })"
        @click="act({ type: 'act', action: 'refresh' })"
      >
        <Spinner v-if="busy({ type: 'act', action: 'refresh' })" size="sm" color="current" />
        {{ busy({ type: 'act', action: 'refresh' }) ? 'Checking…' : 'Check GitHub' }}
      </Button>
    </footer>
  </div>
</template>

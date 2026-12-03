<script setup lang="ts">
import type { PanelState, PolicyReply } from '@blockodile/core';
import { Button, Card, Switch, Tabs } from 'heroui-vue';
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
  "Blockodile isn't installed on this Mac yet. Open the window and click Install.";
const NO_ANSWER = "Blockodile's helper sent no answer";

const state = ref<PanelState | null>(null);
const error = ref<string | null>(null);
// The last action's failure, until the next one.
const said = ref<string | null>(null);
// A rules file the host couldn't read: the background stores the host's reason with the policy.
const rules = ref<string | null>(null);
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
    [error.value, said.value, rules.value]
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
  const { tab: saved, policy } = await browser.storage.local.get(['tab', 'policy']);
  tab.value = TABS.find((t) => t.id === saved)?.id ?? tab.value;
  const unread = (policy as PolicyReply | undefined)?.error;
  if (unread)
    rules.value = `This Mac's rules can't be read (${unread}). The guard uses the default rules until they're fixed.`;
});
onUnmounted(() => clearInterval(timer));
</script>

<template>
  <!-- Chrome cuts a popup off at 600px: the list gives way first, the header and buttons stay. -->
  <Tabs
    v-model="tab"
    class="max-h-[600px] w-[400px] gap-2.5 bg-background p-3 text-xs text-foreground"
  >
    <header class="flex flex-col items-center gap-1.5 pt-1">
      <img src="/icon/128.png" alt="" class="size-[34px]" />
      <div class="text-[13px] text-bright">{{ stateText(state, error != null) }}</div>
    </header>

    <Tabs.ListContainer class="rounded-[10px] border border-border">
      <Tabs.List aria-label="Lists" class="gap-1">
        <Tabs.Tab
          v-for="t in TABS"
          :id="t.id"
          :key="t.id"
          class="h-7 gap-1.5 px-2 text-xs text-foreground data-[selected=true]:text-accent"
        >
          {{ t.name }}
          <span class="text-muted">{{ counts[t.id] }}</span>
          <Tabs.Indicator />
        </Tabs.Tab>
      </Tabs.List>
    </Tabs.ListContainer>

    <p v-for="p in problems" :key="p" class="px-0.5 text-[11px] text-danger">{{ p }}</p>

    <Card v-if="state">
      <div class="flex items-center gap-2.5 py-2">
        <Switch
          size="sm"
          :model-value="!state.paused"
          :is-disabled="
            busy({ type: 'act', action: 'stop' }) || busy({ type: 'act', action: 'start' })
          "
          @update:model-value="(on) => act({ type: 'act', action: on ? 'start' : 'stop' })"
        >
          <Switch.Content class="gap-2.5 text-xs font-normal text-bright">
            <Switch.Control><Switch.Thumb /></Switch.Control>
            {{ state.paused ? 'Stopped' : 'Picking up work' }}
          </Switch.Content>
        </Switch>
        <span v-if="tab === 'done'" class="ml-auto text-muted">{{ today }}</span>
      </div>
      <div
        v-if="state.guardsWaiting"
        class="flex flex-col items-start gap-[5px] border-t border-border py-2"
      >
        <span class="text-bright">Autopilot needs your approval</span>
        <Button
          size="sm"
          class="h-[22px] px-2.5 text-xs"
          :is-disabled="busy({ type: 'act', action: 'window' })"
          @click="act({ type: 'act', action: 'window' })"
          >Open the window to approve</Button
        >
      </div>
    </Card>

    <div class="max-h-[360px] min-h-0 overflow-y-auto">
      <Tabs.Panel v-for="t in TABS" :id="t.id" :key="t.id" class="mt-0 p-0">
        <DoneList v-if="t.id === 'done'" :items="state?.items ?? []" />
        <LaneBody v-else-if="state" :lane="t.lane" :state="state" :busy="busy" @act="act" />
        <p v-else class="px-3 py-3.5 text-center text-muted">
          {{ error ? 'No status to show' : 'Loading…' }}
        </p>
      </Tabs.Panel>
    </div>

    <footer class="flex gap-2">
      <Button
        variant="outline"
        class="h-8 flex-1 bg-surface text-xs text-bright"
        :is-disabled="busy({ type: 'act', action: 'window' })"
        @click="openWindow"
        >Open</Button
      >
      <Button
        variant="outline"
        class="h-8 flex-1 bg-surface text-xs text-bright"
        :is-disabled="busy({ type: 'act', action: 'refresh' })"
        @click="act({ type: 'act', action: 'refresh' })"
        >{{ busy({ type: 'act', action: 'refresh' }) ? 'Checking…' : 'Check GitHub' }}</Button
      >
    </footer>
  </Tabs>
</template>

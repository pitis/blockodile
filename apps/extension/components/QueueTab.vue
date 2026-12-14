<script setup lang="ts">
import type { MyPr, PanelItem, PanelState } from '@blockodile/core';
import { Button, Card, Chip, Link, Separator } from 'heroui-vue';
import { DateTime } from 'luxon';
import { computed, ref } from 'vue';
import { browser } from 'wxt/browser';
import {
  type Act,
  done,
  isWebLink,
  needsYou,
  needsYouActions,
  placesTo,
  queueActions,
  runDetail,
  summary,
  upNext,
} from '../lib/panel';
import ItemRow from './ItemRow.vue';

const props = defineProps<{ state: PanelState; busy: (act: Act) => boolean; todaySays: string }>();
const emit = defineEmits<{ act: [act: Act] }>();

/** Earlier shows this many of the newest; "Show N earlier" opens the rest. */
const EARLIER = 3;
const allEarlier = ref(false);

// Oldest at the top: time runs down the line.
const past = computed(() => done(props.state.items).reverse());
const hidden = computed(() => (allEarlier.value ? [] : past.value.slice(0, -EARLIER)));
const shownPast = computed(() => past.value.slice(hidden.value.length));
const finished = (i: PanelItem) => DateTime.fromISO(i.finished ?? '');
const isToday = (i: PanelItem) =>
  finished(i).isValid && finished(i).hasSame(DateTime.local(), 'day');
const showMore = computed(() => {
  const n = hidden.value.length;
  return `Show ${n} earlier${hidden.value.every(isToday) ? ' today' : ''}`;
});

/** When (`21:05` today, else `2 Nov 21:05`), what it cost, and its result. */
function pastDetail(i: PanelItem) {
  const at = finished(i).isValid && finished(i).toFormat(isToday(i) ? 'HH:mm' : 'd LLL HH:mm');
  const cost = i.cost != null && `$${i.cost.toFixed(2)}`;
  return [at, cost, summary(i) ?? i.status].filter(Boolean).join(' · ');
}

/** "shop #55" for https://github.com/acme/shop/pull/55. */
const prName = (url: string) => {
  const [repo, , n] = url.split('/').slice(-3);
  return `${repo} #${n}`;
};

const running = computed(() => props.state.items.filter((i) => i.status === 'running'));
const waitsOnYou = computed(() => needsYou(props.state.items));
const next = computed(() => upNext(props.state.items));
const queued = computed(() => next.value.filter((i) => i.status === 'queued'));

const order = (i: PanelItem, to: 'up' | 'down', places = 1): Act => ({
  type: 'act',
  action: 'order',
  id: i.id,
  to,
  ...(places > 1 ? { places } : {}),
});
const first = (i: PanelItem) => queued.value[0]?.id === i.id;
const last = (i: PanelItem) => queued.value.at(-1)?.id === i.id;
function move(i: PanelItem, to: 'up' | 'down') {
  if (i.status === 'queued' && !(to === 'up' ? first(i) : last(i))) emit('act', order(i, to));
}

// A drag: the row lands where it's dropped, as one move of that many places.
const dragging = ref<string | null>(null);
function drop(target: PanelItem) {
  const from = next.value.find((i) => i.id === dragging.value);
  dragging.value = null;
  // Not while that row's last move runs: it would move from the order that one changes.
  if (!from || props.busy(order(from, 'up')) || props.busy(order(from, 'down'))) return;
  const n = placesTo(next.value, from.id, target.id);
  if (n) emit('act', order(from, n < 0 ? 'up' : 'down', Math.abs(n)));
}

// The window's PR states (model.rs `pr_state`), from what the engine sends of each PR.
function prState(pr: MyPr): [string, 'accent' | 'danger' | 'warning' | 'default'] {
  if (pr.isDraft) return ['Draft', 'default'];
  if (pr.decision === 'CHANGES_REQUESTED') return ['Changes requested', 'danger'];
  if (pr.decision === 'APPROVED') return ['Approved', 'accent'];
  if (pr.decision === 'REVIEW_REQUIRED') return ['Waiting for review', 'warning'];
  return ['No review yet', 'default'];
}
const ciNote = (pr: MyPr) =>
  ['FAILURE', 'ERROR'].includes(pr.ci)
    ? 'CI failing'
    : ['PENDING', 'EXPECTED'].includes(pr.ci)
      ? 'CI running'
      : null;
</script>

<template>
  <div class="flex flex-col gap-3">
    <Card>
      <Card.Header class="flex-row items-baseline gap-2">
        <Card.Title class="flex-none">Earlier</Card.Title>
        <Card.Description class="ml-auto min-w-0 truncate text-xs">{{
          todaySays
        }}</Card.Description>
      </Card.Header>
      <Card.Content class="gap-0 border-l-2 border-separator pl-3">
        <Button
          v-if="hidden.length"
          size="sm"
          variant="tertiary"
          class="self-start"
          @click="allEarlier = true"
          >{{ showMore }}</Button
        >
        <p v-if="!past.length" class="py-2 text-xs text-muted">Nothing finished yet</p>
        <template v-for="(i, n) in shownPast" :key="i.id">
          <Separator v-if="n" />
          <ItemRow :item="i" :detail="pastDetail(i)">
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

    <Card>
      <Card.Header class="flex-row items-baseline gap-2">
        <Card.Title class="flex-none">Now</Card.Title>
        <Card.Description class="ml-auto text-xs">{{
          DateTime.local().toFormat('HH:mm')
        }}</Card.Description>
      </Card.Header>
      <Card.Content class="gap-0 border-l-2 border-accent pl-3">
        <p v-if="!running.length && !waitsOnYou.length" class="py-2 text-xs text-muted">
          Nothing running
        </p>
        <template v-for="(i, n) in running" :key="i.id">
          <Separator v-if="n" />
          <ItemRow
            :item="i"
            :detail="runDetail(i)"
            :actions="['pause']"
            :busy="busy"
            @act="$emit('act', $event)"
          />
        </template>
        <template v-for="(i, n) in waitsOnYou" :key="i.id">
          <Separator v-if="n || running.length" />
          <ItemRow
            :item="i"
            :detail="summary(i) ?? (i.status === 'failed' ? 'Failed without a result' : null)"
            :actions="needsYouActions(i)"
            :busy="busy"
            @act="$emit('act', $event)"
          />
        </template>
      </Card.Content>
    </Card>

    <Card>
      <Card.Header class="flex-row items-baseline gap-2">
        <Card.Title class="flex-none">Up next</Card.Title>
        <Card.Description class="ml-auto text-xs">{{ next.length }}</Card.Description>
      </Card.Header>
      <Card.Content class="gap-0 border-l-2 border-dashed border-separator pl-3">
        <p v-if="!next.length" class="py-2 text-xs text-muted">Nothing queued</p>
        <ol aria-label="Up next, in the order Autopilot starts them">
          <li
            v-for="(i, n) in next"
            :key="i.id"
            class="group flex items-start gap-2 rounded outline-none focus-visible:ring-2 focus-visible:ring-focus"
            :class="{ 'border-t border-separator': n }"
            tabindex="0"
            :draggable="i.status === 'queued'"
            :aria-label="`${n + 1}. ${i.key || i.id}${i.status === 'queued' ? ': Alt+Up or Alt+Down moves it' : ''}`"
            @keydown.alt.up.prevent="move(i, 'up')"
            @keydown.alt.down.prevent="move(i, 'down')"
            @dragstart="dragging = i.id"
            @dragend="dragging = null"
            @dragover.prevent
            @drop.prevent="drop(i)"
          >
            <span class="w-4 flex-none py-2.5 text-right text-xs text-muted">{{ n + 1 }}</span>
            <ItemRow
              class="min-w-0 flex-1"
              :item="i"
              :detail="i.session ? 'Resumes where it stopped' : null"
              :actions="queueActions(i)"
              :busy="busy"
              @act="$emit('act', $event)"
            />
            <div
              v-if="i.status === 'queued'"
              class="flex flex-none flex-col py-2 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
            >
              <Button
                size="sm"
                variant="ghost"
                is-icon-only
                aria-label="Move up"
                :is-disabled="first(i) || busy(order(i, 'up'))"
                @click="move(i, 'up')"
                >↑</Button
              >
              <Button
                size="sm"
                variant="ghost"
                is-icon-only
                aria-label="Move down"
                :is-disabled="last(i) || busy(order(i, 'down'))"
                @click="move(i, 'down')"
                >↓</Button
              >
            </div>
          </li>
        </ol>
      </Card.Content>
    </Card>

    <Card v-if="state.mine.length || state.mineFailed">
      <Card.Header class="flex-row items-baseline gap-2">
        <Card.Title class="flex-none">My open PRs</Card.Title>
        <Card.Description class="ml-auto min-w-0 truncate text-xs"
          >{{ state.mine.length }} open,
          {{ state.mine.filter((p) => prState(p)[0] === 'Changes requested').length }} need
          changes{{ state.mineAt ? ` · ${state.mineAt}` : '' }}</Card.Description
        >
      </Card.Header>
      <Card.Content class="gap-0">
        <p v-if="state.mineFailed" class="py-2.5 text-xs text-danger">
          Couldn't read GitHub at {{ state.mineFailed }}: Autopilot's log says why
        </p>
        <template v-for="(pr, n) in state.mine" :key="pr.url">
          <Separator v-if="n || state.mineFailed" />
          <div class="flex flex-col gap-1.5 py-2.5 text-sm">
            <Link
              v-if="isWebLink(pr.url)"
              :href="pr.url"
              class="max-w-full font-medium"
              @click.prevent="browser.tabs.create({ url: pr.url })"
              ><!-- HeroUI's link is inline-flex: the ellipsis needs a block inside it. -->
              <span class="truncate">{{ pr.title }}</span></Link
            >
            <span v-else class="truncate font-medium">{{ pr.title }}</span>
            <div class="flex items-center gap-2 text-xs text-muted">
              <span>{{ pr.repo.split('/').pop() }} #{{ pr.number }}</span>
              <Chip size="sm" variant="soft" :color="prState(pr)[1]">{{ prState(pr)[0] }}</Chip>
              <Chip
                v-if="ciNote(pr)"
                size="sm"
                variant="soft"
                :color="ciNote(pr) === 'CI failing' ? 'danger' : 'default'"
                >{{ ciNote(pr) }}</Chip
              >
            </div>
          </div>
        </template>
      </Card.Content>
    </Card>
  </div>
</template>

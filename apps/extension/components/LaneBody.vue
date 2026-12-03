<script setup lang="ts">
import type { ItemAction, MyPr, PanelItem, PanelState } from '@blockodile/core';
import { Card, Chip, Link, Separator } from 'heroui-vue';
import { computed } from 'vue';
import { browser } from 'wxt/browser';
import {
  type Act,
  inLane,
  isWebLink,
  label,
  needsYou,
  needsYouActions,
  queueActions,
  summary,
  upNext,
} from '../lib/panel';
import ItemRow from './ItemRow.vue';

const props = defineProps<{ lane: 0 | 1; state: PanelState; busy: (act: Act) => boolean }>();
defineEmits<{ act: [act: Act] }>();

type Row = { item: PanelItem; actions: ItemAction[]; detail?: string | null };
type Section = { title: string; says: string; rows: Row[]; mine?: boolean };

/** A run: which step of how many it's on, and what it's doing. */
function run(i: PanelItem): Row {
  const m = i.steps?.length;
  const step = m ? `${Math.min(i.step ?? 0, m)}/${m}` : null;
  return { item: i, actions: ['pause'], detail: [step, i.doing].filter(Boolean).join(' · ') };
}
const waiting = (i: PanelItem): Row => ({ item: i, actions: queueActions(i) });

// `bar_lane` in the window: its sections in its order, less what stays in the window.
const sections = computed(() => {
  const { items, mine, mineAt, mineFailed } = props.state;
  const ours = (list: PanelItem[]) => list.filter((i) => inLane(i, props.lane));
  const now = ours(items.filter((i) => i.status === 'running'));
  const queued = ours(upNext(items).filter((i) => i.status === 'queued'));
  // Autopilot takes the lane's first queued item next, which may be an unfinished one.
  const next = queued[0] && label(queued[0]);
  const fresh = queued.filter((i) => i.session == null);
  const out: Section[] = [];
  const add = (title: string, rows: Row[], says = String(rows.length)) => {
    if (rows.length) out.push({ title, says, rows });
  };
  // Running and not started yet, with which comes next when it's one of them.
  const working = (title: string, list: PanelItem[]) =>
    add(
      title,
      list.map((i) => (i.status === 'running' ? run(i) : waiting(i))),
      list.some((i) => i.status === 'queued' && label(i) === next)
        ? `${list.length} · next ${next}`
        : String(list.length),
    );

  add(
    'Needs you',
    ours(needsYou(items)).map((i) => ({
      item: i,
      actions: needsYouActions(i),
      detail: summary(i) ?? (i.status === 'failed' ? 'Failed without a result' : null),
    })),
  );
  if (props.lane === 0) add('Now', now.map(run), '');
  add('Paused', ours(items.filter((i) => i.status === 'paused')).map(waiting));
  if (props.lane === 1) {
    const work = [...now, ...fresh];
    working(
      'Reviewing for others',
      work.filter((i) => i.kind !== 'fix'),
    );
    working(
      'My PRs · autopilot fixing',
      work.filter((i) => i.kind === 'fix'),
    );
    if (mine.length || mineFailed) {
      const changes = mine.filter((p) => prState(p)[0] === 'Changes requested').length;
      const says = `${mine.length} open, ${changes} need changes${mineAt ? ` · ${mineAt}` : ''}`;
      out.push({ title: 'My open PRs', says, rows: [], mine: true });
    }
  }
  add(
    'Unfinished · resumes where it stopped',
    queued.filter((i) => i.session != null).map(waiting),
  );
  if (props.lane === 0 && next)
    add('Queue', fresh.map(waiting), `${fresh.length} not started · next ${next}`);
  return out;
});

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
    <Card v-for="s in sections" :key="s.title">
      <Card.Header class="flex-row items-baseline gap-2">
        <Card.Title class="flex-none">{{ s.title }}</Card.Title>
        <Card.Description class="ml-auto min-w-0 truncate text-xs">{{ s.says }}</Card.Description>
      </Card.Header>
      <Card.Content class="gap-0">
        <template v-for="(r, n) in s.rows" :key="r.item.id">
          <Separator v-if="n" />
          <ItemRow v-bind="r" :busy="busy" @act="$emit('act', $event)" />
        </template>
        <template v-if="s.mine">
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
        </template>
      </Card.Content>
    </Card>
  </div>
</template>

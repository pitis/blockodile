import {
  Input,
  InputState,
  ScrollHandle,
  VirtualListScrollHandle,
  h_flex,
  v_flex,
} from 'gpui-base';
import { View, div, svg } from 'gpui-kit';
import { checking, exec, focused, home, panes, props, run, spaces, theme, window } from 'herdr';
import { kanban, loadingBoard, statusOf } from './board.js';
import { belongs, resolveProject, scoped } from './project.js';
import { Readiness } from './readiness.js';
import {
  details,
  gh,
  launch,
  pollQA,
  key as prKey,
  prList,
  requirements,
  reviews,
  wikiPages,
} from './reviews.js';
import { Preferences, providers, store } from './settings.js';
import { openTicket, refreshEvidence } from './ticket.js';
import {
  annotate,
  archived,
  byFinish,
  lime,
  runningBar,
  ticketLimit,
  timeline,
} from './timeline.js';
import { Wiki } from './wiki.js';

import { qaRecords, stepDetails, ticketFlows } from './workflow.js';

function queueWork(r) {
  switch (r.kind) {
    case 'workflow':
      return [r.flow.labels[r.flow.index], r.doing];
    case 'ticket':
      return ['Ticket implementation', 'Working on the ticket'];
    case 'findings':
    case 'review':
      return r.since
        ? ['PR re-review', 'Checking changes since ' + r.since.slice(0, 7)]
        : ['PR review', 'Reviewing the pull request'];
    case 'fix':
      switch (r.followup) {
        case 'qa':
          return ['QA failed', 'Fixing failed acceptance points'];
        case 'ci':
          return ['CI fix', 'Fixing failing checks'];
        case 'conflict':
          return ['Conflict resolution', 'Resolving merge conflicts'];
        case 'sync':
          return ['Branch sync', 'Updating the PR branch'];
        default:
          return ['PR fixes', 'Addressing review comments'];
      }
    case 'mention':
      return ['Mention', 'Responding to a mention'];
    case 'wiki':
      return ['AutoWiki', 'Updating project documentation'];
    case 'automation':
      return ['Automation', 'Running the automation'];
    default:
      return [r.kind || 'Task', 'Waiting for a progress update'];
  }
}

function inside(point, bounds) {
  return (
    bounds &&
    point.x >= bounds.x &&
    point.x < bounds.x + bounds.width &&
    point.y >= bounds.y &&
    point.y < bounds.y + bounds.height
  );
}

const priorities = ['running', 'queued', 'paused', 'blocked', 'flagged', 'failed', 'handoff'];
const clean = (value) => String(value ?? '').replace(/\p{Cc}/gu, ' ');
const rank = (row) => (priorities.includes(row.status) ? priorities.indexOf(row.status) : 99);
function order(a, b) {
  return (
    rank(a) - rank(b) ||
    (a.status === 'queued'
      ? String(a.queued).localeCompare(String(b.queued)) ||
        (a.rank || 0) - (b.rank || 0) ||
        a.id.localeCompare(b.id)
      : 0)
  );
}
const queuedIds = (items) => items.filter((r) => r.status === 'queued').map((r) => r.id);
export default class Blockodile extends View {
  init(_, cx) {
    this.page = 'Queue';
    this.queueScroll = ScrollHandle.new();
    this.earlier = false;
    this.query = '';
    this.input = InputState.new({ placeholder: 'Search by title, repo or ID' });
    this.input.on('change', (_, cx) => {
      if (this.page === 'Queue') this.resetTimeline();
      if (this.page === 'Board')
        for (const handle of this.boardHandles.values()) handle.scroll_to_item(0);
      this.drag = null;
      this.query = this.input.value().trim().toLowerCase();
      this.globalAction = this.pending = null;
      if (this.page !== 'Reviews') this.selected = null;
      if (this.query) this.target = null;
      cx.notify();
    });
    this.input.on('submit', (_, cx) => {
      if (this.page === 'Board' && !this.busy && !this.pending && this.enterRun)
        this.visit(cx, 'Queue', this.enterRun);
    });
    this.preferences = new Preferences(this);
    this.readiness = new Readiness();
    this.wiki = new Wiki();
    this.board = [];
    this.boardHandles = new Map();
    this.boardRequest = 0;
    this.pulls = [];
    this.gh = gh;
    this.commentDrafts = new Map();
    this.request = 0;
    this.qaRuns = new Map();
    this.data = { items: [], mine: [] };
    if (checking()) return;
    // Palette tabs have no props. Wait until the panel is laid out so an
    // inactive tab restored in the background cannot bind to the visible space.
    this.pane = props()?.pane;
    if (this.pane) this.load(cx);
    cx.timer.every(2000, (cx) => {
      if (this.boardFreshMs > 0) this.boardFreshMs -= 2000;
      if (
        this.scope &&
        !this.boardRequested &&
        this.page === 'Queue' &&
        !this.busy &&
        window()?.visible &&
        panes().some((p) => p.pane === this.pane && p.tab === focused()?.tab)
      )
        this.fetchBoard(cx);
      for (const [id, job] of this.qaRuns) {
        if (!job.pid || job.polling) continue;
        job.polling = true;
        cx.spawn(async (cx) => {
          try {
            const result = await pollQA(job);
            if (!result) return;
            this.qaRuns.set(id, result);
            this.recheck(cx);
          } catch (e) {
            this.qaRuns.set(id, { error: clean(e) });
          } finally {
            job.polling = false;
          }
          cx.notify();
        });
      }
    });
    cx.timer.every(60000, (cx) => this.reconcile(cx));
    cx.timer.every(10000, (cx) => {
      if (this.page === 'Settings' && this.preferences.deferred && !this.busy)
        this.preferences.run(cx, () => this.preferences.save());
      if (
        this.scope &&
        this.page === 'Queue' &&
        !this.drag &&
        !this.globalAction &&
        !this.pending &&
        (focused()?.pane === this.pane ||
          (window()?.visible &&
            panes().some((p) => p.pane === this.pane && p.tab === focused()?.tab)))
      )
        this.load(cx, null, true);
    });
  }
  openReview(cx, pr) {
    const request = ++this.request;
    this.selected = prKey(pr);
    this.pending = this.review = null;
    this.error = this.message = '';
    this.section = 'Diff';
    this.highlight = null;
    this.fileIndex = this.offset = 0;
    this.fetching = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        const result = await details(this, pr);
        const wikiDirByRepo = this.data.wikiDirByRepo;
        result.pages = wikiPages(result, wikiDirByRepo);
        if (result.pages.size && this.request === request) {
          const local = await store({
            section: 'wiki',
            repo: pr.repo,
            folder: this.scope.folder,
            wikiDirByRepo,
            listOnly: true,
          }).catch(() => null);
          result.localPages = new Set(local?.pages || []);
        }
        if (this.request === request) {
          this.review = result;
          if (
            this.reviewRequest === prKey(pr) &&
            pr.state === 'OPEN' &&
            !pr.isDraft &&
            !pr.isCrossRepository
          )
            this.pending = ['findings'];
          this.reviewRequest = null;
        }
      } catch (e) {
        if (this.request === request) this.error = clean(e);
      } finally {
        if (this.request === request) {
          this.fetching = false;
          cx.notify();
        }
      }
    });
  }
  // A review or QA run that ended changes what the shown PR still needs.
  recheck(cx) {
    const { review } = this;
    if (!review?.pr) return;
    cx.spawn(async (cx) => {
      review.rules = await requirements(review.pr);
      cx.notify();
    });
  }
  prepareBuild(cx, action, ask = false) {
    this.pending = action;
    this.message = '';
    this.globalAction = null;
    this.buildPreview = { action, checking: true };
    cx.spawn(async (cx) => {
      let result;
      try {
        result = JSON.parse(await this.cli(['build-space', this.scope.folder, action[0]]));
      } catch {
        /* Keep the decision available even if the CLI is offline. */
      }
      if (this.pending !== action) return;
      const bytes = (n) => (Number.isFinite(n) && n >= 0 ? n : null);
      const available = bytes(result?.available);
      const estimated = bytes(result?.estimated);
      const gib = 2 ** 30;
      const size = (n) =>
        n < gib ? Math.ceil(n / 2 ** 20) + ' MiB' : (n / gib).toFixed(1) + ' GiB';
      const low = available !== null && available < (estimated ?? 0) + gib;
      this.buildPreview = {
        action,
        low,
        label: [
          low ? 'Low disk space' : 'Build space',
          available === null ? 'Free space unavailable' : size(available) + ' available',
          estimated === null
            ? 'Estimate unavailable'
            : size(estimated) + ' estimated from local outputs',
        ].join(' · '),
      };
      // The click was the go. Only low disk space, or saved work at stake, still asks.
      if (!low && !ask) {
        if (action[0] === 'qa') this.deliver(cx, this.review.pr, 'qa');
        else this.load(cx, action);
      }
      cx.notify();
    });
  }
  deliver(cx, pr, action) {
    if (action === 'qa' && this.buildPreview?.checking) return;
    if (this.busy || this.delivering || this.selected !== prKey(pr)) return;
    this.delivering = action;
    this.busy = true;
    this.pending = null;
    this.error = this.message = '';
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        if (action === 'findings') {
          this.message = clean(await this.cli([action, prKey(pr)])) || 'Review requested';
        } else {
          const result = await launch(this, pr, action);
          if (action === 'qa') {
            const id = prKey(pr) + '@' + pr.headRefOid;
            this.qaRuns.set(id, result);
          } else {
            this.message = clean(result);
            if (action === 'merge') {
              this.flowTTL = 0;
              pr.state = 'MERGED';
              this.reconcile(cx);
              const entry = this.pulls.find((p) => prKey(p) === prKey(pr));
              if (entry) entry.state = 'MERGED';
            } else {
              pr.isDraft = false;
              const entry = this.pulls.find((p) => prKey(p) === prKey(pr));
              if (entry) entry.isDraft = false;
            }
          }
        }
      } catch (e) {
        this.error = clean(e);
      } finally {
        this.busy = false;
        this.delivering = null;
        cx.notify();
      }
    });
  }
  openSession(output) {
    // Engine focus selects the worker inside the TUI. Show its client in this Mac space too.
    if (!output.trim()) throw Error('Update the Blockodile engine to open sessions in Herdr.');
    const { bin, session } = JSON.parse(output);
    const tab = panes().find((p) => p.pane === this.pane)?.tab;
    const space = spaces().find((s) => s.tabs.some((t) => t.id === tab));
    if (!space || space.machine !== null || !bin?.endsWith('/herdr') || !session)
      throw Error('Unable to attach to the local Herdr session.');
    const name = 'Runs · ' + session;
    const client = space.tabs.find((t) => t.name === name);
    if (client) run('tab.select', { id: client.id });
    else
      run('tab.new', {
        space: space.id,
        folder: this.scope.folder,
        name,
        argv: [bin, '--session', session],
      });
  }
  async cli(args) {
    const result = await exec(
      home() + '/Library/Application Support/Blockodile/bin/blockodile',
      ['herdr', ...args],
      // The approval dialog waits two minutes for an answer.
      { timeout: args[0] === 'guards' ? 130000 : 50000 },
    );
    if (result.code !== 0)
      throw Error(clean(result.stderr || result.stdout || 'Engine unavailable'));
    return result.stdout;
  }
  async snapshot(repo = this.scope.repo) {
    const data = JSON.parse(await this.cli(['queue', '--json']));
    data.items.sort(order);
    const project = scoped(data, repo);
    if (this.page === 'Queue') {
      const records = await qaRecords(project.repos).catch(() => []);
      if (project.items.some((r) => r.kind === 'ticket' && r.prs?.length)) {
        if (
          !this.flowTTL ||
          this.flowRepo !== project.repos ||
          records.some((q) => q.in_progress !== this.qaProgress?.get(q.url))
        ) {
          this.flowRepo = project.repos;
          this.flowTTL = 6;
          this.flowPulls = await this.gh([
            'pr',
            'list',
            '-R',
            project.repos,
            '--state',
            'all',
            '--limit',
            '100',
            '--json',
            'number,state,isDraft,headRefOid,baseRefOid,mergedAt',
          ]).catch(() => []);
        }
        this.qaProgress = new Map(records.map((q) => [q.url, q.in_progress]));
        this.flowTTL--;
      }
      ticketFlows(project, records, this.flowPulls || []);
      await stepDetails(project);
      project.items.sort(order);
      // Without local times the Queue still loads and its actions still work.
      await annotate(project).catch(() => {
        project.clock = '';
      });
    }
    return project;
  }
  setBoard(rows) {
    this.board = rows.filter((row) => belongs(row, this.scope.repo));
    rows = this.board;
    this.boardFreshMs = 60000;
    const statuses = new Set(rows.map(statusOf));
    for (const [status, handle] of this.boardHandles) {
      if (!statuses.has(status)) {
        handle.release();
        this.boardHandles.delete(status);
      }
    }
    for (const status of statuses) {
      if (!this.boardHandles.has(status))
        this.boardHandles.set(status, VirtualListScrollHandle.new());
    }
  }
  // Tracker calls may take seconds. Never lock navigation or replace a ticket
  // under the pointer while a drag or confirmation is in progress.
  fetchBoard(cx) {
    if (this.boardLoading) return;
    this.boardRequested = true;
    const token = ++this.boardRequest;
    this.boardLoading = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        const rows = JSON.parse(await this.cli(['board']));
        if (token !== this.boardRequest) return;
        if (this.page === 'Board' && (this.drag || this.pending)) {
          this.boardFreshMs = 0;
          return;
        }
        this.setBoard(rows);
      } catch (e) {
        if (token === this.boardRequest && this.page === 'Board') this.error = clean(e);
      } finally {
        if (token === this.boardRequest) {
          this.boardLoading = false;
          if (this.page === 'Board') cx.notify();
        }
      }
    });
  }
  reconcile(cx) {
    if (!this.data.mergeSync || this.syncing || this.data.guards?.changed?.length) return;
    this.syncing = true;
    cx.spawn(async (cx) => {
      try {
        await this.cli(['reconcile']);
        this.flowTTL = this.boardFreshMs = 0;
        if (
          !this.globalAction &&
          !this.pending &&
          !this.busy &&
          !this.drag &&
          ['Queue', 'Board', 'Reviews'].includes(this.page) &&
          !this.delivering &&
          !this.fetching
        ) {
          if (this.page === 'Reviews') {
            // Loading the page again would send the reader back to the first file.
            const request = this.request;
            const data = await this.snapshot();
            if (this.request === request) this.data = data;
            this.recheck(cx);
          } else this.load(cx, null, true);
        }
      } catch {
        this.message = 'Session or merge sync unavailable. Refresh to retry.';
      } finally {
        this.syncing = false;
        cx.notify();
      }
    });
  }
  resetTimeline() {
    this.earlier = false;
    this.queueScroll.scroll_to_item(0);
  }
  visit(cx, page, job, pr, requestReview = false) {
    if (this.busy || this.pending) return;
    this.returnTo = {
      page: this.page,
      key: job?.key,
      query: this.input.value() || '',
      ticket: this.ticket,
      selected: this.selected,
    };
    this.page = page;
    if (page === 'Queue') this.resetTimeline();
    this.input.set_value('');
    this.query = '';
    this.pending = this.drag = this.ticket = null;
    this.selected = pr || job?.id;
    this.reviewRequest = requestReview ? pr : null;
    this.target = job;
    if (page === 'Settings') {
      this.preferences.section = requestReview ? 'review' : 'providers';
      this.preferences.scope = requestReview ? 'project' : 'local';
    }
    this.load(cx);
  }
  back(cx) {
    if (this.busy || !this.returnTo) return;
    if (this.page === 'Settings' && this.preferences.dirty()) {
      this.preferences.error = 'Save or discard your edits before switching.';
      return;
    }
    const saved = this.returnTo;
    this.request++;
    this.reviewRequest = null;
    this.fetching = false;
    this.input.set_value(saved.query);
    this.query = saved.query.trim().toLowerCase();
    this.page = saved.page || 'Board';
    this.ticket = saved.ticket;
    this.selected = saved.selected;
    this.target = this.returnTo = this.pending = this.globalAction = null;
    this.error = this.reviewWarning = this.message = '';
    if (this.page === 'Reviews' || !this.boardFreshMs) this.load(cx, null, true);
    else refreshEvidence(this, cx);
  }
  localTicket(key) {
    return this.data.items
      .filter((item) => item.kind === 'ticket' && item.key === key)
      .sort((a, b) =>
        String(b.started || b.queued || '').localeCompare(a.started || a.queued || ''),
      )[0];
  }
  previewRemoval(cx, ticket) {
    if (ticket && !this.busy) this.load(cx, ['remove', ticket.id]);
  }
  load(cx, action, background = false) {
    if (this.busy || checking()) return;
    if (action && this.buildPreview?.action === action && this.buildPreview.checking) return;
    this.drag = null;
    if (this.page === 'Board') {
      if (!action) {
        const request = ++this.request;
        this.fetching = false;
        this.error = this.reviewWarning = this.message = '';
        this.pending = this.globalAction = null;
        if (!background || !this.boardFreshMs) {
          cx.spawn(async (cx) => {
            try {
              const data = await this.snapshot();
              if (this.request === request && this.page === 'Board') {
                this.data = data;
                refreshEvidence(this, cx);
                cx.notify();
              }
            } catch (e) {
              if (this.request === request && this.page === 'Board') {
                this.error = clean(e);
                cx.notify();
              }
            }
          });
          this.fetchBoard(cx);
        }
        return;
      }
      this.boardRequest++;
      this.boardLoading = false;
      this.boardFreshMs = 0;
    }
    this.busy = true;
    this.background = background;
    this.request++;
    this.message = '';
    this.fetching = false;
    this.review = null;
    this.reviewWarning = '';
    this.error = '';
    this.globalAction = this.pending = null;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        if (!this.scope) {
          this.localProject = null;
          const scope = await resolveProject(this.pane);
          if (!scope.repo) {
            this.localProject = scope;
            this.preferences.section = 'setup';
            this.preferences.plan = null;
            return;
          }
          this.data = await this.snapshot(scope.repo);
          const guards = this.data.guards;
          if (guards && !guards.fresh && !guards.changed.length) this.startupGuards = guards.sum;
          this.scope = scope;
          scope.repo = this.data.repos;
          this.preferences.folders.set(scope.repo, scope.folder);
          this.reconcile(cx);
          return;
        }
        if (action) {
          if (action.length === 1 && ['pause', 'resume', 'refresh'].includes(action[0])) {
            const [cmd] = action;
            this.data = await this.snapshot();
            if (cmd !== 'refresh' && this.data.paused !== (cmd === 'resume'))
              throw Error('Autopilot changed. Check its current state.');
          } else if (action[0] === 'move') {
            const before = this.board.find((r) => r.key === action[1]);
            this.setBoard(JSON.parse(await this.cli(['board'])));
            const after = this.board.find((r) => r.key === action[1]);
            if (!before || !after || statusOf(before) !== statusOf(after))
              throw Error('Ticket changed. Check its current status.');
          } else if (this.page === 'Queue' && action[0] !== 'guards') {
            // A confirmation can stay open while another client changes the ticket.
            const id = action[1];
            const previous = this.data.items;
            const orderBefore = this.data.queueOrder;
            const before = previous.find((item) => item.id === id);
            this.data = await this.snapshot();
            const current = this.data.items.find((item) => item.id === id);
            if (
              !id ||
              !current ||
              (action[0] === 'order' && orderBefore.join(',') !== this.data.queueOrder.join(',')) ||
              !before ||
              current.status !== before.status ||
              current.started !== before.started
            )
              throw Error('Queue changed. Select the ticket again.');
          }
          const send = (args) =>
            this.cli(args).catch((e) => {
              // Cancel in the approval dialog: the files keep waiting, and the line stays.
              if (args[0] === 'guards' && /not trusted/.test(e.message)) return '';
              // Another run has the slot: it starts after that one, which is no error.
              if (args[0] === 'start' && / queued: \d+\/\d+ /.test(e.message)) return e.message;
              throw e;
            });
          const output = await send(action);
          // Both only queue it, and with Autopilot off it would wait for one more click.
          if (this.data?.paused && ['retry', 'approve'].includes(action[0]))
            await send(['start', action[1]]);
          if (action[0] === 'remove') {
            if (action.length === 2) {
              const plan = JSON.parse(output);
              if (!plan.token || plan.id !== action[1]) throw Error('Invalid removal preview');
              this.pending = ['remove', plan.id, plan.token];
              this.removal = plan;
              return;
            }
            this.selected = this.ticket = null;
            this.target = null;
            if (this.returnTo) this.returnTo.ticket = null;
          }
          if (
            action[0] === 'recover' &&
            this.data.items.find((row) => row.id === action[1])?.recovery?.action === 'resume'
          )
            this.openSession(await this.cli(['focus', action[1], '--attach-info']));
          if (action[0] === 'focus') {
            this.openSession(output);
            return;
          }
          this.message = action.length === 1 ? '' : clean(output).trim() || 'Updated';
        }
        this.data = await this.snapshot();
        if (this.page === 'Wiki') await this.wiki.open(this);
        if (this.page === 'Readiness') await this.readiness.open(this);
        if (this.page === 'Settings') await this.preferences.open();
        if (this.page === 'Reviews') {
          const { rows, warning } = await prList(this, this.data);
          this.pulls = rows;
          this.reviewWarning = warning;
          const preferred =
            rows.find((p) => prKey(p) === this.selected) ||
            (this.returnTo && this.selected ? null : rows[0]);
          if (!preferred && this.returnTo)
            this.reviewWarning = 'Linked PR unavailable. Open its GitHub link from the ticket.';
          if (preferred) this.openReview(cx, preferred);
        }
        if (this.page === 'Board') this.fetchBoard(cx);
      } catch (e) {
        this.error = clean(e);
      } finally {
        this.readiness.fresh = false;
        if (this.page === 'Queue' && !this.localProject) {
          this.limit = await ticketLimit().catch(() => null);
        }
        this.busy = false;
        cx.notify();
      }
    });
  }
  finishDrag(point, cx) {
    const drag = this.drag;
    if (!drag) return;
    this.drag = null;
    cx.notify();
    if (!point || !drag.to || !inside(point, drag.bounds)) return;
    if (drag.ticket) {
      if (Math.abs(point.x - drag.origin.x) < 5) return;
      this.selected = drag.ticket.key;
      this.pending = ['move', drag.ticket.key, drag.to];
      return;
    }
    // Engine moves count every queued ticket, including other projects.
    const ids = queuedIds(this.data.items);
    const order = this.data.queueOrder;
    const distance = order.indexOf(ids[drag.to - 1]) - order.indexOf(drag.id);
    if (distance)
      this.load(cx, ['order', drag.id, distance < 0 ? 'up' : 'down', String(Math.abs(distance))]);
  }
  close() {
    this.boardRequest++;
    this.queueScroll.release();
    for (const handle of this.boardHandles.values()) handle.release();
    for (const draft of this.commentDrafts.values()) draft.field.release();
    this.commentDrafts.clear();
    this.preferences.release();
    this.wiki.search?.release();
    this.wiki.question?.release();
    this.input.release();
  }

  render() {
    const t = theme(),
      s = this.data;
    const queue = this.page === 'Queue',
      board = this.page === 'Board';
    const rows = queue ? s.items : board ? this.board : this.pulls;
    const positions = new Map(queuedIds(s.items).map((id, i) => [id, i + 1]));
    const keyOf = (r) => (queue ? r.id : board ? r.key : r.repo + '#' + r.number);
    const everything = this.earlier || this.query || this.target;
    const visible = rows.filter(
      (r) =>
        (!queue ||
          (this.target
            ? r.id === this.target.id
            : !everything || !archived(r) || r.kind !== 'workflow')) &&
        (!this.query ||
          [
            keyOf(r),
            r.title,
            r.key,
            r.repo,
            r.number,
            r.model,
            r.status,
            r.kind,
            r.assignee,
            r.type,
            r.state,
            r.author?.login,
            r.headRefName,
          ]
            .join(' ')
            .toLowerCase()
            .includes(this.query)),
    );
    this.enterRun =
      board && this.localTicket(this.selected || (visible.length === 1 && visible[0].key));
    if (this.enterRun?.status !== 'failed') this.enterRun = null;
    const text = (value, color = t.foreground, size = 13) =>
      div().text_size(size).text_color(color).child(clean(value));
    const track = timeline(t, text);
    const line = () => h_flex().items_center().gap(8);
    const click = (id, fn) =>
      line()
        .id(id)
        .cursor_pointer()
        .on_click((_, cx) => {
          if (this.busy) return;
          fn(cx);
          cx.notify();
        });
    const button = (id, label, fn, primary = false) =>
      click(id, fn)
        .h(28)
        .px(10)
        .rounded(6)
        .justify_center()
        .bg(primary ? t.accent : t.raised)
        .hover((st) =>
          st
            .bg(primary ? t.solid : t.selected)
            .text_color(primary ? t.solid_foreground : t.foreground),
        )
        .text_color(primary ? t.accent_foreground : t.foreground)
        .text_size(12.5)
        .font_medium()
        .child(label);
    const reset = () => {
      this.globalAction = this.selected = this.pending = null;
      this.ticket = null;
      this.message = '';
    };
    const root = v_flex()
      .id('panel')
      .on_window_mouse_up('left', (e, cx) => this.finishDrag(e.position, cx))
      .on_window_mouse_move((e, cx) => {
        if (!this.drag) return;
        if (e.pressed_button !== 'left') this.finishDrag(null, cx);
        else if (this.drag.bounds && !inside(e.position, this.drag.bounds)) {
          this.drag.to = null;
          this.drag.bounds = null;
          cx.notify();
        }
      })
      .size_full()
      .p(20)
      .gap(16)
      .bg(t.background);
    if (!this.scope) {
      const mount = (cx) => {
        if (checking() || this.busy) return;
        this.pane ??= panes().find(
          (p) => p.mod === 'blockodile' && p.pane === focused()?.pane,
        )?.pane;
        this.load(cx);
      };
      if (this.localProject) {
        const spinner = () => svg('mods/workspace-chrome/spinner.svg').size(16).spin(850);
        return root
          .child(
            line()
              .child(text('Settings · Local preview only. Add a GitHub origin to publish.'))
              .child(button('retry', 'Retry', mount)),
          )
          .child(this.preferences.render({ line, button, text, t, spinner }));
      }
      if (!this.pane) root.on_size_change((_, cx) => mount(cx));
      if (this.error) return root.child(text(this.error)).child(button('retry', 'Retry', mount));
      return root.child(
        line()
          .child(svg('mods/workspace-chrome/spinner.svg').size(16).spin(850))
          .child(text('Opening project…')),
      );
    }
    const nav = line().gap(18).border_b(1).border_color(t.border).flex_wrap();
    for (const page of ['Queue', 'Board', 'Reviews', 'Readiness', 'Wiki', 'Settings']) {
      const active = page === this.page;
      nav.child(
        click(page, (cx) => {
          if (this.page === 'Settings' && this.preferences.dirty()) {
            this.preferences.error = 'Save or discard your edits before switching.';
            return;
          }
          if (page === 'Board' && this.returnTo) {
            if ((this.returnTo.page || 'Board') === 'Board') return this.back(cx);
            this.returnTo = null;
          }
          if (this.page === 'Board' && this.ticket && !this.pending && page !== 'Board')
            return this.visit(cx, page);
          this.target = null;
          this.readiness.confirm = false;
          reset();
          this.page = page;
          if (page === 'Queue') this.resetTimeline();
          this.query = '';
          this.input.set_value('');
          this.load(cx, null, page === 'Board');
        })
          .h(42)
          .border_b(2)
          .border_color(active ? t.accent : t.background)
          .hover((st) => st.border_color(t.accent))
          .child(text(page, active ? t.foreground : t.muted, 15).font_semibold()),
      );
    }
    nav.child(div().flex_1()).child(text(this.scope.repo, t.muted, 12).tooltip(this.scope.folder));
    const loading = (this.busy && !this.background) || (board && this.boardLoading);
    const spinner = () =>
      svg('mods/workspace-chrome/spinner.svg').size(16).text_color(lime(t)).spin(850);
    if (loading && rows.length)
      nav.child(
        line()
          .h(28)
          .child(spinner())
          .child(text('Updating…', t.muted, 12)),
      );
    else if (!loading && !(this.page === 'Settings' && this.preferences.dirty()))
      nav.child(
        button('refresh', 'Refresh', (cx) => {
          this.load(cx);
          this.reconcile(cx);
        }),
      );
    if (this.returnTo)
      nav.child(
        button(
          'back-ticket',
          this.returnTo.page === 'Reviews'
            ? 'Back to Reviews'
            : this.returnTo.ticket
              ? 'Back to ticket'
              : 'Back to Board',
          (cx) => this.back(cx),
        ),
      );
    if (this.returnTo?.key && !this.returnTo.ticket && queue)
      nav.child(
        button('open-ticket', 'Ticket details', (cx) => {
          const key = this.returnTo.key;
          this.back(cx);
          this.selected = key;
          openTicket(this, key, cx);
        }),
      );
    root.child(nav);
    const preview = this.buildPreview;
    if (this.pending && preview?.action === this.pending) {
      const space = line()
        .flex_wrap()
        .py(8)
        .child(
          text(
            preview.checking ? 'Checking build space…' : preview.label,
            preview.low ? t.blocked : t.foreground,
            13,
          ).font_medium(),
        );
      if (preview.low)
        space
          .child(
            button('build-postpone', 'Postpone', () => {
              this.pending = null;
            }),
          )
          .child(
            button('build-cleanup', 'Review cleanup', (cx) => {
              this.pending = null;
              this.page = 'Settings';
              this.preferences.section = 'cleanup';
              this.load(cx);
            }),
          );
      root.child(space);
    }
    const ui = { line, button, text, t, spinner, click };
    if (this.page === 'Readiness') return root.child(this.readiness.render(ui, this));
    if (this.page === 'Wiki') return root.child(this.wiki.render(ui, this));
    if (this.page === 'Settings') return root.child(this.preferences.render(ui));
    if (loading && !rows.length) {
      const what = board ? 'tickets' : queue ? 'queue' : 'reviews';
      root.child(
        line()
          .h(32)
          .child(spinner())
          .child(text('Loading ' + what + '…', t.muted)),
      );
      if (board) return root.child(loadingBoard(t));
      const placeholders = v_flex()
        .flex_1()
        .min_h(0)
        .overflow_hidden()
        .loop('opacity', { from: 0.38, to: 0.95, period: 1450 });
      for (const width of [310, 430, 250, 375, 290, 400]) {
        const bar = (w, h) => div().w(w).max_w_full().h(h).rounded(4).bg(t.raised);
        placeholders.child(
          line()
            .flex_none()
            .h(64)
            .gap(18)
            .px(10)
            .border_b(1)
            .border_color(t.border)
            .child(bar(60, 10))
            .child(v_flex().flex_1().min_w(0).gap(9).child(bar(width, 12)).child(bar(125, 9))),
        );
      }
      return root.child(placeholders);
    }
    const toolbar = line().flex_wrap();
    const addSearch = () => {
      toolbar
        .child(div().flex_1())
        .child(
          Input.new(this.input)
            .w(240)
            .h(31)
            .px(10)
            .rounded(6)
            .border_1()
            .border_color(t.border)
            .bg(t.canvas)
            .text_size(13)
            .text_color(t.foreground),
        );
      if (this.query)
        toolbar.child(
          button('clear', 'Clear', () => {
            this.input.set_value('');
            this.query = '';
            reset();
          }),
        );
    };
    if (queue) {
      const on = s.paused === false;
      const ask = (cmd) => {
        if (typeof s.paused !== 'boolean' || this.error) return;
        reset();
        this.globalAction = cmd;
      };
      const toggle = click('autopilot', () => ask(on ? 'pause' : 'resume'))
        .w(34)
        .h(20)
        .p(3)
        .rounded(10)
        .bg(on ? lime(t) : t.muted)
        .tooltip(on ? 'Turn Autopilot off' : 'Turn Autopilot on');
      if (on) toggle.justify_end();
      toggle.child(div().size(14).rounded(7).bg('#ffffff'));
      toolbar
        .child(toggle)
        .child(
          text('Autopilot ' + (s.paused === undefined ? '…' : on ? 'on' : 'off')).font_medium(),
        )
        .child(text(on ? 'All projects' : 'All projects · automatic starts paused', t.muted, 12));
      if (this.limit != null) toolbar.child(text('·   ' + this.limit + ' at once', t.muted, 12));
      addSearch();
      toolbar.child(button('check-tracker', 'Check GitHub', () => ask('refresh')));
      root.child(toolbar);
      if (this.globalAction) {
        const cmd = this.globalAction;
        const prompt = {
          resume: 'Turn on Autopilot for all projects? Queued work can start immediately.',
          pause:
            'Turn off Autopilot for all projects? Running jobs finish. Manual requests can still start.',
          refresh:
            'Check trackers for all projects? This can queue work and start jobs if Autopilot is on.',
        }[cmd];
        root.child(
          line()
            .flex_wrap()
            .child(text(prompt).flex_1())
            .child(button('cancel-global', 'Cancel', reset))
            .child(button('confirm-global', 'Confirm', (cx) => this.load(cx, [cmd]), true)),
        );
      }
    } else {
      if (board) {
        toolbar.child(text(visible.length + ' tickets', t.muted, 12));
      } else
        toolbar.child(
          text(
            visible.length + (visible.length === 1 ? ' pull request' : ' pull requests'),
            t.muted,
          ),
        );
      addSearch();
      root.child(toolbar);
    }
    const changed = s.guards?.changed || [];
    if (changed.length && !s.guards.fresh)
      root.child(
        line()
          .child(
            text(
              'Nothing starts until you approve ' +
                changed.length +
                (changed.length === 1 ? ' changed file' : ' changed files'),
            )
              .flex_none()
              .font_medium(),
          )
          .child(
            text(
              changed.map((f) => (f[0] === '/' ? f.split('/').pop() : f)).join(' · '),
              t.muted,
              12,
            )
              .flex_1()
              .min_w(0)
              .truncate()
              .tooltip(clean(changed.join('\n'))),
          )
          .child(button('approve-guards', 'Approve', (cx) => this.load(cx, ['guards']), true)),
      );
    const note =
      this.error ||
      this.reviewWarning ||
      (s.guards?.fresh
        ? 'First install: review your configuration and run blockodile agent install'
        : !changed.length && s.warn) ||
      this.message ||
      Object.entries(s.mergeSync || {})
        .filter(([, state]) => state.pending)
        .map(([key, state]) => key + ' · ' + state.pending)
        .join(', ');
    if (note)
      root.child(
        text(note, this.error ? t.blocked : t.accent)
          .truncate()
          .tooltip(clean(note)),
      );
    if (this.pending?.[0] === 'remove') {
      const plan = this.removal;
      const preview = v_flex()
        .id('remove-preview')
        .flex_1()
        .min_h(0)
        .overflow_y_scrollbar()
        .p(16)
        .gap(10);
      preview.child(
        text('Remove ' + plan.id + ' from Queue and Chrome?', t.foreground, 16).font_semibold(),
      );
      if (plan.takeover)
        preview.child(
          text('Your takeover tab will close. Save your work before removing this run.', t.blocked),
        );
      else if (plan.status === 'running')
        preview.child(text('The running job will stop and its tab will close.', t.blocked));
      preview.child(
        text(
          'The tracker ticket stays on Board. Open pull requests stay open. Branches are kept.',
          t.muted,
        ),
      );
      const risk = plan.trees.some((tree) => tree.mode === 'risk');
      for (const tree of plan.trees) {
        const remove = tree.mode === 'clean' || (plan.discard && tree.mode === 'risk');
        preview.child(
          v_flex()
            .flex_none()
            .bg(t.raised)
            .rounded(6)
            .p(10)
            .gap(4)
            .child(
              text(
                tree.repo + '   ·   ' + (remove ? 'Remove worktree' : 'Keep worktree'),
              ).font_medium(),
            )
            .child(text(tree.path, t.muted, 12))
            .child(
              text(
                tree.why ||
                  `${tree.changes} local change${tree.changes === 1 ? '' : 's'}   ·   ${tree.unpushed} unpushed commit${tree.unpushed === 1 ? '' : 's'}`,
                tree.mode === 'clean' ? t.muted : t.blocked,
              ),
            ),
        );
      }
      const actions = line().flex_wrap();
      const confirm = (choice) => (cx) => this.load(cx, [...this.pending, choice]);
      actions.child(
        button('cancel-remove', 'Cancel', () => {
          this.pending = null;
        }),
      );
      if (plan.discard) {
        preview.child(
          text(
            'This discards local changes in the marked worktrees. Unpushed commits on detached heads may be lost.',
            t.blocked,
          ),
        );
        actions.child(
          button('confirm-delete', 'Discard changes and remove', confirm('delete-anyway')),
        );
      } else {
        const cleanTrees = plan.trees.some((tree) => tree.mode === 'clean');
        if (risk)
          actions.child(
            button('delete-anyway', 'Delete anyway…', () => {
              plan.discard = true;
            }),
          );
        if (plan.trees.length)
          actions.child(
            button(
              'keep-worktrees',
              plan.trees.length === 1 ? 'Keep worktree' : 'Keep all worktrees',
              confirm('keep'),
              !cleanTrees,
            ),
          );
        if (!plan.trees.length || cleanTrees)
          actions.child(
            button(
              'confirm-remove',
              cleanTrees ? 'Remove run and clean worktrees' : 'Remove run',
              confirm('safe'),
              true,
            ),
          );
      }
      return root.child(preview.child(actions));
    }
    if (this.page === 'Reviews')
      return root.child(reviews(this, visible, { t, text, line, button, click, spinner }));
    if (board && rows.length)
      return root.child(kanban(this, rows, visible, { t, text, line, button, reset, spinner }));
    if (queue && this.target && !rows.some((r) => r.id === this.target.id))
      return root.child(
        text(
          'Run unavailable · ' +
            (this.target.note || this.target.id) +
            ' · Return to Board to view the ticket.',
          t.blocked,
        ),
      );
    const list = v_flex()
      .id(this.page + '-' + (this.target?.id || ''))
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar();
    if (queue) list.track_scroll(this.queueScroll);
    if ((!queue || this.query) && !visible.length && !this.busy && !this.error)
      list.child(text(this.query ? 'No matches in this view' : 'No entries', t.muted).py(20));

    const finished = queue ? visible.filter(archived).sort(byFinish) : [];
    // An open ticket's card stands for its finished steps, and a merged one's row for its own.
    // A skipped run has no result to show.
    const past = everything
      ? finished
      : finished.filter((r) => !r.inFlow && r.status !== 'skipped').slice(-3);
    const runs = queue
      ? rows.filter((r) => archived(r) && r.kind !== 'workflow').sort(byFinish)
      : [];
    const hidden = runs.filter((r) => !past.includes(r));
    const queued = visible.filter((r) => r.status === 'queued');
    const current = visible.filter((r) => !archived(r) && r.status !== 'queued');
    if ((this.earlier || hidden.length) && !this.query && !this.target)
      root.child(
        click('earlier', () => {
          this.earlier = !this.earlier;
          this.queueScroll.scroll_to_item(this.earlier ? runs.indexOf(hidden.at(-1)) : 0);
        })
          .flex_none()
          .pl(82)
          .py(6)
          .child(
            text(
              this.earlier
                ? 'Hide earlier runs'
                : 'Show ' + hidden.length + ' earlier run' + (hidden.length === 1 ? '' : 's'),
              t.muted,
              12,
            ),
          ),
      );
    const display = queue ? [...past, ...current, ...queued] : visible;
    const reorderable =
      queue && !this.error && !this.globalAction && !this.pending && queued.length > 1;
    display.forEach((r, index) => {
      if (queue && index === past.length) list.child(track.now(s.clock));
      if (queue && r === queued[0]) list.child(track.next(reorderable));
      const key = keyOf(r);
      const status =
        r.status || (board ? (r.ready ? 'ready' : 'open') : r.isDraft ? 'draft' : 'open');
      const color =
        status === 'queued'
          ? t.accent
          : status === 'paused'
            ? t.ansi3
            : status === 'running'
              ? t.working
              : ['failed', 'blocked', 'flagged'].includes(status)
                ? t.blocked
                : t.muted;
      const selected = this.selected === key;
      const pos = queue && positions.get(key);
      const card = queue && !pos && !archived(r);
      const running = queue && status === 'running';
      const interrupted =
        status === 'failed' &&
        (r.recovery ||
          (r.note === 'worker died' && ['ticket', 'findings', 'review', 'fix'].includes(r.kind)));
      const row = v_flex()
        .flex_none()
        .border_b(queue ? 0 : 1)
        .border_color(t.border)
        .bg(selected ? t.raised : t.background);
      const top = line()
        .pr(10)
        .hover((st) => st.bg(t.hover))
        .gap(5);
      if (pos && reorderable) {
        const dragging = this.drag?.id === key;
        const grip = v_flex()
          .id('grip-' + key)
          .w(28)
          .h(40)
          .items_center()
          .justify_center()
          .gap(2)
          .rounded(5)
          .cursor_grab()
          .hover((st) => st.bg(t.selected))
          .on_mouse_down('left', (_, cx) => {
            if (this.busy) return;
            this.drag = { id: key, from: pos, to: null };
            cx.notify();
          });
        for (let i = 0; i < 3; i++) {
          const dot = () =>
            div()
              .size(3)
              .rounded(2)
              .bg(dragging ? t.accent : t.muted);
          grip.child(line().gap(2).child(dot()).child(dot()));
        }
        top.child(grip);
        row
          .relative()
          .id('drop-' + key)
          .on_mouse_move((e, cx) => {
            if (!this.drag || e.pressed_button !== 'left') return;
            this.drag.bounds = e.bounds;
            if (this.drag.to !== pos) {
              this.drag.to = pos;
              cx.notify();
            }
          });
        if (dragging) row.opacity(0.55);
        else if (this.drag?.to === pos) {
          const marker = div().absolute().left(0).right(0).h(2).bg(t.accent);
          row.child(this.drag.from < pos ? marker.bottom(0) : marker.top(0));
        }
      }
      const local = r.kind === 'ticket' ? r : r.flow?.key && this.localTicket(r.flow.key);
      if (local) row.on_mouse_down('right', (_, cx) => this.previewRemoval(cx, local));
      const title = click('row-' + index, () => {
        reset();
        if (!selected) this.selected = key;
      })
        .flex_1()
        .min_w(0)
        .gap(12)
        .px(10)
        .py(10);
      if (!queue) title.child(text(status, color, 12).w(78).truncate());
      const ref = r.key || (r.repo && r.number ? r.repo + '#' + r.number : key);
      const shortRef = String(ref).replace(/^([^/]+\/)?([^/#]+)#(\d+)$/, '$2 #$3');
      const [work, fallback] = queueWork(r);
      const pr = ['review', 'findings', 'fix', 'workflow'].includes(r.kind);
      const target = r.flow?.number
        ? r.flow.key.split('/').pop() + '  →  PR #' + r.flow.number
        : pr && r.number
          ? (r.repo || '').split('/').pop() + ' PR #' + r.number
          : shortRef;
      const paired = ['review', 'findings'].includes(r.kind) && r.project?.review?.paired;
      const meta = [
        queue && !card && (r.kind === 'workflow' ? 'Merged' : work),
        !card && (queue ? target : ref),
        queue && !pos && !running && status,
        card && r.branch,
        card && r.sha?.slice(0, 7),
        card && paired && 'PR Review Toolkit + Ponytail',
        r.model,
        r.ci,
        r.decision,
        pos && r.manual && 'Manual start requested',
      ]
        .filter(Boolean)
        .join('   ·   ');
      const heading = v_flex().flex_1().min_w(0).gap(3);
      if (card)
        heading.child(
          text(work + '   ·   ' + target, running ? lime(t) : color, 12)
            .font_medium()
            .truncate(),
        );
      heading.child(
        text(r.title || key, t.foreground, 14)
          .font_medium()
          .truncate(),
      );
      if (meta) heading.child(text(meta, t.muted, 12).truncate().tooltip(clean(meta)));
      title.child(heading);
      top.child(title);
      if (running && r.elapsed != null)
        top.child(text(r.elapsed + (r.limit > 0 ? ' of ' + r.limit : '') + ' min', t.muted, 12));
      const request = (...args) => {
        this.globalAction = null;
        this.selected = key;
        this.pending = args;
        this.message = '';
      };
      if (queue && !this.error && !this.pending && !this.globalAction) {
        if (pos || status === 'paused')
          top.child(
            button(
              'quick-' + key,
              pos ? 'Start' : 'Resume',
              (cx) => {
                this.selected = key;
                this.prepareBuild(cx, [pos ? 'start' : 'unpause', key]);
              },
              pos === 1,
            ).w(78),
          );
      }
      row.child(top);
      if (card || r.kind === 'workflow' || (r.flow?.number && pos)) {
        const content = v_flex().px(12).pb(12).gap(10);
        if (r.flow) {
          const steps = line().flex_wrap().gap(6);
          r.flow.labels.forEach((name, i) => {
            const complete = r.flow.done.includes(i);
            const here = i === r.flow.index;
            // A clean first pass skips both optional steps.
            if ((i === 2 || i === 3) && !complete && !here && !(i === 3 && r.flow.index === 2))
              return;
            if (i) steps.child(text('›', t.muted, 12));
            const chip = line().gap(4).px(6).py(3).rounded(5);
            if (here) chip.bg(t.selected);
            if (here && running) chip.child(spinner());
            chip.child(
              text(
                (complete ? '✓ ' : '') + name,
                here ? (running ? lime(t) : t.foreground) : complete ? t.accent : t.muted,
                12,
              ).font_medium(),
            );
            steps.child(chip);
          });
          content.child(steps);
          if (r.flow.open > 0)
            content.child(
              text(
                r.flow.open + ' open review finding' + (r.flow.open === 1 ? '' : 's'),
                t.ansi3,
                12,
              ),
            );
        }
        const activity =
          [
            interrupted && 'Interrupted · ' + (r.recovery?.reason || 'Refresh to check recovery'),
            r.doing,
            r.wait,
            r.note,
          ].find((value) => value && !/^running[. …]*$/i.test(value)) ||
          (running ? fallback : status);
        if (!(selected && status === 'failed'))
          content.child(
            text(activity, running ? t.foreground : r.status === 'failed' ? t.ansi1 : t.ansi3)
              .truncate()
              .tooltip(clean(activity)),
          );
        if (running && r.limit > 0 && r.elapsed != null)
          content.child(runningBar(t, r.elapsed, r.limit));
        if (!this.error && !this.pending && !this.globalAction) {
          const actions = line().flex_wrap();
          if (r.flow?.number)
            actions.child(
              button('review-' + key, 'View PR #' + r.flow.number, (cx) => {
                reset();
                this.page = 'Reviews';
                this.selected = r.repo + '#' + r.flow.number;
                this.query = '';
                this.input.set_value('');
                this.load(cx);
              }),
            );
          if (r.pid && r.tabUnavailable)
            actions.child(
              text('Original tab unavailable. Inspect the active session in Herdr.', t.blocked, 12),
            );
          else if ((running || r.pid) && r.kind !== 'workflow')
            actions.child(
              button('focus-' + key, 'Open session', (cx) =>
                this.load(cx, ['focus', key, '--attach-info']),
              ),
            );
          if (running && r.kind !== 'workflow')
            actions.child(button('pause-' + key, 'Pause', (cx) => this.load(cx, ['pause', key])));
          if (status === 'flagged')
            actions
              .child(
                // Its macOS dialog is the question.
                button('approve-' + key, 'Approve', (cx) => this.load(cx, ['approve', key]), true),
              )
              .child(button('skip-' + key, 'Skip', () => request('skip', key)));
          if (
            interrupted &&
            !r.pid &&
            !r.prEnded &&
            ['retry', 'resume'].includes(r.recovery?.action)
          ) {
            const resume = r.recovery.action === 'resume';
            actions.child(
              button('recover-' + key, resume ? 'Resume session' : 'Retry step', (cx) => {
                this.selected = key;
                const action = ['recover', key, r.recovery.token];
                if (resume) this.pending = action;
                else this.prepareBuild(cx, action);
              }),
            );
          }
          if (status === 'failed' && !r.pid && !r.prEnded) {
            const ask = (name, label, ...action) =>
              actions.child(
                button(name + '-' + key, label, (cx) => {
                  this.selected = key;
                  this.prepareBuild(cx, action);
                }),
              );
            if (r.failure?.resume) ask('continue', 'Continue', 'continue', key);
            for (const name of r.failure?.switch || [])
              ask('switch', 'Retry with ' + providers[name], 'retry', key, '--with', name);
          }
          if (status === 'failed' && r.recovery?.action !== 'retry' && !r.pid && !r.prEnded)
            actions.child(
              button('retry-' + key, 'Retry', (cx) => {
                this.selected = key;
                this.prepareBuild(cx, ['retry', key], !!(interrupted || r.failure?.resume));
              }),
            );
          if (status === 'failed' && local)
            actions.child(
              button('remove-' + key, 'Remove', (cx) => this.previewRemoval(cx, local)),
            );
          if (r.flow?.number || running || ['flagged', 'failed'].includes(status))
            content.child(actions);
        }
        row.child(content);
      }
      if (selected && !this.globalAction) {
        const detail = v_flex().pl(46).pr(14).pb(12).gap(10);
        if (!queue) detail.child(text(r.title || key).font_medium());
        const info = [!card && (r.wait || r.doing || r.note), r.url || key]
          .filter(Boolean)
          .join('   ·   ');
        detail.child(text(info, t.muted, 12));
        if (queue && status === 'failed') {
          if (interrupted) {
            detail.child(
              text(
                'Interrupted · ' + (r.recovery?.reason || 'Refresh to check recovery'),
                t.blocked,
              ),
            );
            if (r.worktree) detail.child(text(r.worktree, t.muted, 12).tooltip(r.worktree));
          } else detail.child(text(r.note || 'Failure reason unavailable', t.blocked));
          const stage = r.stage || r.reviewProgress?.stages?.at(-1)?.name;
          if (stage) detail.child(text('Stage · ' + stage));
          const folder = home() + '/.local/state/blockodile/logs/';
          if (r.log?.startsWith(folder) && /^[\w.-]+\.jsonl$/.test(r.log.slice(folder.length)))
            detail.child(
              button('log-' + key, 'Reveal log', (cx) =>
                cx.spawn(async (cx) => {
                  const result = await exec('/usr/bin/open', ['-R', r.log]);
                  if (result.code !== 0) this.message = 'Log unavailable';
                  cx.notify();
                }),
              ),
            );
          else detail.child(text('Log unavailable', t.muted));
        }
        const actions = line().flex_wrap();
        if (this.pending) {
          const action = this.pending;
          const [cmd, target] = action;
          const verb = {
            start: 'Start',
            unpause: 'Resume',
            retry: 'Retry',
            continue: 'Continue',
            recover:
              r.recovery?.action === 'resume'
                ? 'Open saved session for'
                : 'Retry interrupted step for',
            pause: 'Pause',
            approve: 'Approve',
            skip: 'Skip',
          }[cmd];
          detail.child(
            text(
              verb +
                ' ' +
                target +
                (action[2] === '--with' ? ' with ' + providers[action[3]] : '') +
                '?' +
                (['start', 'unpause', 'recover', 'continue'].includes(cmd)
                  ? ' This can run even with Autopilot off.'
                  : action[2] === '--with'
                    ? ' This queues it again, for this step only.'
                    : cmd === 'retry' && r.failure?.resume
                      ? ' This starts over. Check its saved work and the PR first.'
                      : cmd === 'retry' && interrupted
                        ? ' This queues it again. Check the saved edits and the PR first.'
                        : ''),
            ),
          );
          actions
            .child(
              button('cancel', 'Cancel', () => {
                this.pending = null;
              }),
            )
            .child(button('confirm', 'Confirm', (cx) => this.load(cx, action), true));
        } else if (!this.error) {
          if (queue) {
            if (pos)
              actions.child(button('act-Pause', 'Pause', (cx) => this.load(cx, ['pause', key])));
            if (local && !(card && status === 'failed'))
              actions.child(button('act-Remove', 'Remove', (cx) => this.previewRemoval(cx, local)));
          }
        }
        row.child(detail.child(actions));
      }
      list.child(queue ? track.wrap(r, pos, row) : row);
    });
    if (
      queue &&
      display.length === past.length &&
      !this.target &&
      !this.busy &&
      !this.error &&
      !this.query
    )
      list.child(track.now(s.clock)).child(text('Queue clear', t.muted).pl(82));
    root.child(list);
    if (queue)
      root.child(
        line()
          .border_t(1)
          .border_color(t.border)
          .pt(10)
          .justify_end()
          .child(
            text(
              rows.filter((r) => r.status === 'running').length +
                ' running   ·   ' +
                positions.size +
                ' waiting',
              t.muted,
              12,
            ),
          ),
      );
    return root;
  }
}

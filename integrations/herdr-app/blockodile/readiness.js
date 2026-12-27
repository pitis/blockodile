import { v_flex } from 'gpui-base';
import { div } from 'gpui-kit';
import { exec, home } from 'herdr';
import { store } from './settings.js';
import { runningBar } from './timeline.js';

export class Readiness {
  async open(panel) {
    this.confirm = false;
    this.report = this.project = null;
    this.repo = panel.scope.repo;
    this.project = await store({
      section: 'readiness',
      repo: this.repo,
      folder: panel.preferences.folders.get(this.repo),
      active: panel.scope.folder,
    });
    const args = ['readiness', this.project.folder, '--json'];
    if (!this.fresh) args.push('--last');
    const result = await exec(
      home() + '/Library/Application Support/Blockodile/bin/blockodile',
      args,
      { timeout: 60000 },
    );
    if (result.code !== 0) throw Error(result.stderr || 'Readiness check failed.');
    this.report = JSON.parse(result.stdout);
  }

  render({ line, button, text, t, spinner }, panel) {
    const box = v_flex().flex_1().min_h(0).gap(12);
    const note = (s, color = t.muted) => text(s, color, 12);
    const title = (s) => text(s, t.foreground, 14).font_semibold();
    if (panel.busy)
      return box.child(
        line()
          .child(spinner())
          .child(note(this.fresh ? 'Checking repository…' : 'Loading readiness…')),
      );
    const chooser = line().flex_wrap();
    chooser.child(div().flex_1());
    if (this.project)
      chooser.child(
        button(
          'ready-run',
          'Run check',
          (cx) => {
            this.fresh = true;
            panel.load(cx);
          },
          true,
        ),
      );
    box.child(chooser);
    if (panel.error) box.child(note(panel.error, t.blocked));
    if (panel.message) box.child(note(panel.message, t.ansi2));
    if (!this.project) return box;
    const body = v_flex()
      .id('readiness-' + this.repo)
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar()
      .gap(14);
    const card = () =>
      v_flex().flex_none().gap(9).p(15).rounded(8).border_1().border_color(t.border);
    const r = this.report;
    if (r) {
      const summary = card()
        .child(
          line()
            .flex_wrap()
            .child(text('Level ' + r.level + ' · ' + r.name, t.foreground, 20).font_semibold())
            .child(div().flex_1())
            .child(title(r.passed + ' / ' + r.total + ' passed')),
        )
        .child(runningBar(t, r.passed, r.total || 1))
        .child(
          note(
            this.project.folder +
              '   ·   Checked ' +
              r.at.slice(0, 10) +
              (r.stale ? ' · Over 30 days old' : ''),
            r.stale ? t.blocked : t.muted,
          ),
        );
      if (r.note) summary.child(note(r.note, t.blocked));
      if (r.next)
        summary
          .child(title('Next · Level ' + r.next.level + ' · ' + r.next.name))
          .child(
            text(
              r.next.why ||
                'Pass ' +
                  r.next.need +
                  ' more · ' +
                  r.next.criteria
                    .map((id) => r.criteria.find((c) => c.id === id)?.name || id)
                    .join('  /  '),
            ),
          );
      if (r.history.length > 1)
        summary.child(
          note(
            'Recent checks   ' +
              r.history
                .slice(-5)
                .map((h) => h.at.slice(5, 10) + '  L' + h.level + '  ' + h.passed + '/' + h.total)
                .join('     →     '),
          ),
        );
      body.child(summary);
    }
    const wiki = this.project.wiki;
    const job = panel.data.items.find(
      (i) => i.kind === 'wiki' && i.repo?.toLowerCase() === this.repo.toLowerCase(),
    );
    const warning =
      wiki.error ||
      (['failed', 'blocked', 'flagged'].includes(job?.status) ? job.note || job.status : '');
    const status = wiki.error
      ? 'Check configuration'
      : !wiki.enabled
        ? 'Disabled'
        : wiki.updateOnPullRequest
          ? 'PR updates enabled'
          : 'Manual updates';
    const folded = card().child(
      line()
        .flex_wrap()
        .child(
          button('ready-wiki', (this.wikiOpen ? '▾ ' : '› ') + 'AutoWiki', () => {
            this.wikiOpen = !this.wikiOpen;
            this.confirm = false;
          }),
        )
        .child(note(status))
        .child(div().flex_1())
        .child(note(job ? 'Last run · ' + job.status : '', warning ? t.blocked : t.muted)),
    );
    if (warning) folded.child(note(warning, t.blocked));
    if (this.wikiOpen) {
      folded.child(
        note(
          'These settings come from this checkout. Runs follow the project configuration on the default branch.',
        ),
      );
      if (job?.prs?.[0]) folded.child(text(job.prs[0]));
      if (wiki.enabled && !['queued', 'running', 'paused', 'blocked'].includes(job?.status)) {
        if (this.confirm)
          folded
            .child(
              note(
                'Start a wiki agent for ' +
                  this.repo +
                  '? It can use model allowance and open a PR even with Autopilot off. Review the Wiki diff in Reviews before merging.',
                t.blocked,
              ),
            )
            .child(
              line()
                .child(
                  button('wiki-cancel', 'Cancel', () => {
                    this.confirm = false;
                  }),
                )
                .child(
                  button(
                    'wiki-confirm',
                    'Queue wiki run',
                    (cx) => {
                      this.confirm = false;
                      panel.load(cx, ['wiki', this.repo]);
                    },
                    true,
                  ),
                ),
            );
        else
          folded.child(
            line().child(
              button('wiki-prepare', 'Generate or update wiki…', () => {
                this.confirm = true;
              }),
            ),
          );
      }
    }
    body.child(folded);
    if (r) {
      const filters = line()
        .flex_wrap()
        .child(
          button(
            'ready-gaps',
            'Needs attention',
            () => {
              this.filter = null;
            },
            !this.filter,
          ),
        );
      for (const p of r.pillars)
        filters.child(
          button(
            'ready-' + p.pillar,
            p.pillar + '  ' + p.passed + '/' + p.total,
            () => {
              this.filter = p.pillar;
            },
            this.filter === p.pillar,
          ),
        );
      body.child(filters);
      const rows = r.criteria.filter((c) =>
        this.filter ? c.pillar === this.filter : c.result === 'failed',
      );
      if (!rows.length) body.child(note('All applicable checks passed.', t.ansi2));
      for (const c of rows) {
        const item = card()
          .child(
            line()
              .flex_wrap()
              .child(title(c.name))
              .child(note('L' + c.level + ' · ' + c.pillar))
              .child(div().flex_1())
              .child(note(c.result, c.result === 'failed' ? t.blocked : t.muted)),
          )
          .child(note(c.reason));
        if (c.fix && c.result === 'failed') item.child(text(c.fix));
        body.child(item);
      }
    }
    return box.child(body);
  }
}

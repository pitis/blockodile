import { Input, InputState, Popup, Textarea, TextareaState, v_flex } from 'gpui-base';
import { div } from 'gpui-kit';
import { exec, home, spaces } from 'herdr';

const sections = {
  setup: 'Project setup',
  session: 'This Mac',
  models: 'Models',
  providers: 'Providers',
  review: 'Reviews',
  qa: 'QA checks',
  cleanup: 'Cleanup',
};
const tickets = {
  '': 'Inherit',
  claude: 'Claude',
  codex: 'Codex',
  'gpt-6.3-astra': 'GPT-6.3 Astra',
};
const models = {
  '': 'CLI default',
  'claude-opus-5-5': 'Opus 5.5',
  fable: 'Fable',
  opus: 'Opus',
  sonnet: 'Sonnet',
  haiku: 'Haiku',
};
const efforts = {
  '': 'CLI default',
  low: 'Low',
  medium: 'Medium',
  high: 'High',
  xhigh: 'Extra high',
  max: 'Max',
};
export const providers = { claude: 'Claude', codex: 'Codex', both: 'Both' };
const list = (value) =>
  value
    .split(',')
    .map((x) => x.trim())
    .filter(Boolean);
// Text from others never loads a picture. A backslash before the bracket could be undone by one already in the text.
export const withoutImages = (markdown) => markdown.replace(/!\[/g, '!\u200b[');
export async function store(request) {
  if (!spaces().some((s) => s.active && s.machine === null))
    throw Error('Open a local Herdr space to access Blockodile.');
  const result = await exec(
    home() + '/Library/Application Support/Blockodile/node',
    [home() + '/.config/herdr-app/mods/blockodile/settings-store.mjs', JSON.stringify(request)],
    { timeout: request.section === 'wiki' && request.question ? 135000 : 10000 },
  );
  if (result.code !== 0) throw Error(result.stderr || 'Unable to open settings.');
  return JSON.parse(result.stdout);
}

export class Preferences {
  constructor(panel) {
    this.panel = panel;
    this.section = 'models';
    this.scope = 'local';
    this.folders = new Map();
    this.fields = [];
  }
  release() {
    for (const field of this.fields) field.release();
    this.fields = [];
  }
  field(value, placeholder, multi = false) {
    const state = multi
      ? TextareaState.new({ value, placeholder, rows: 2 })
      : InputState.new({ value, placeholder });
    state.on('change', (_, cx) => {
      this.error = this.message = '';
      cx.notify();
    });
    this.fields.push(state);
    return state;
  }
  row(c) {
    return {
      name: this.field(c.name, 'Check name'),
      run: this.field(c.run, 'Command to run from the project root', true),
      needs: this.field(c.needs.join(', '), 'Tools, separated by commas'),
      minutes: this.field(String(c.timeoutMinutes), 'Minutes'),
      required: c.required,
    };
  }
  draft() {
    if (this.section === 'session') return { name: this.session.value() };
    if (this.section === 'providers') return { providers: this.choices };
    if (this.section === 'models')
      return { model: this.model.value().trim(), effort: this.effort, ticket: this.ticket };
    if (this.section === 'cleanup') return { automatic: this.automatic };
    if (this.section === 'review')
      return this.scope === 'local'
        ? { rules: this.rules.value() }
        : {
            provider: this.provider,
            required: {
              review: this.required,
              screenshots: list(this.shots.value()),
              wiki: list(this.pages.value()),
            },
          };
    return {
      checks: this.rows.map((c) => ({
        name: c.name.value().trim(),
        run: c.run.value(),
        needs: list(c.needs.value()),
        timeoutMinutes: Number(c.minutes.value()),
        required: c.required,
      })),
    };
  }
  dirty() {
    return !!this.doc && JSON.stringify(this.draft()) !== this.saved;
  }
  async open(
    repo = this.repo,
    section = this.section,
    folder = this.folders.get(repo),
    scope = this.scope,
  ) {
    if (section === 'cleanup' || section === 'session') scope = 'local';
    this.deferred = false;
    this.scope = scope;
    this.menu = null;
    this.release();
    this.doc = null;
    this.error = this.message = '';
    this.section = section;
    const project = this.panel.scope || this.panel.localProject;
    this.repo = project.repo;
    this.folder = folder || project.folder;
    this.plan = null;
    if (section === 'setup') {
      this.plan = await this.setupCommand('preview');
      this.selected = new Set(this.plan.files.map((f) => f.path));
      return;
    }
    this.location = this.field(this.folder, 'Absolute checkout path');
    const doc = await store(this.request());
    if (section === 'session') {
      this.panel.data = await this.panel.snapshot();
      this.session = this.field(
        typeof doc.name === 'string' ? doc.name : (this.panel.data.herdrSession ?? ''),
        'autopilot',
      );
    } else if (section === 'providers') {
      this.choices = doc.providers;
      if (scope === 'local') await this.loadSkills();
      this.effective = {};
      try {
        this.effective = JSON.parse(await this.panel.cli(['providers', this.repo]));
      } catch (error) {
        this.error = 'Active providers unavailable. ' + error.message;
      }
    } else if (section === 'models') {
      this.model = this.field(doc.model, 'Claude model ID or alias');
      this.ticket = doc.ticket;
      this.effort = doc.effort ?? '';
      this.custom = false;
      this.models = {
        ...models,
        ...(doc.model ? { [doc.model]: models[doc.model] || doc.model } : {}),
        custom: 'Custom model…',
      };
    } else if (section === 'cleanup') {
      this.automatic = doc.automatic === true;
      this.cleanup = null;
      this.confirmTree = null;
      try {
        await this.previewCleanup();
      } catch (error) {
        this.error = error.message;
      }
    } else if (section === 'review') {
      this.provider = doc.provider;
      if (scope === 'local') {
        this.rules = this.field(doc.rules || '', 'What should reviewers look for?');
      } else {
        const { review = false, screenshots = [], wiki = [] } = doc.required || {};
        this.required = review;
        this.shots = this.field(screenshots.join(', '), 'Files or folders, separated by commas');
        this.pages = this.field(wiki.join(', '), 'Files or folders, separated by commas');
      }
    } else this.rows = doc.checks.map((c) => this.row(c));
    this.doc = doc;
    this.saved = JSON.stringify(this.draft());
    if (section !== 'models' && scope === 'project') this.folders.set(this.repo, this.folder);
  }
  async setupCommand(action, selection = {}) {
    if (
      !spaces().some((s) => s.active && s.machine === null) ||
      this.repo !== this.panel.scope?.repo
    )
      throw Error('Reopen setup in the local project.');
    const prefix = this.repo + '=';
    const wiki = (this.panel.data.wikiDirByRepo || '')
      .split(/\s+/)
      .filter((pair) => pair.startsWith(prefix))
      .at(-1)
      ?.slice(prefix.length);
    const result = await exec(
      home() + '/Library/Application Support/Blockodile/bin/blockodile',
      ['processes', action, this.folder, JSON.stringify({ repo: this.repo, wiki, ...selection })],
      { timeout: 120000 },
    );
    if (result.code !== 0)
      throw Error(result.stderr || 'Project setup did not finish. Try again to continue.');
    return JSON.parse(result.stdout);
  }
  async loadSkills(change) {
    const request = { section: 'skills', scope: 'local' };
    this.skills = [];
    try {
      this.skills = await store({ ...request, change });
      if (change)
        this.message = providers[change.provider] + ' skill · ' + change.action + ' complete';
    } catch (error) {
      this.error = error.message;
      if (change) this.skills = await store(request);
    }
  }
  async previewCleanup() {
    this.confirmTree = null;
    this.cleanup = null;
    const preview = JSON.parse(await this.panel.cli(['cleanup', this.repo]));
    if (!Array.isArray(preview.trees) || !Array.isArray(preview.sessions))
      throw Error('Cleanup preview unavailable.');
    this.cleanup = preview;
  }
  request() {
    return { scope: this.scope, repo: this.repo, folder: this.folder, section: this.section };
  }
  run(cx, fn) {
    this.panel.busy = true;
    this.panel.background = false;
    this.panel.error = this.error = this.message = '';
    cx.spawn(async (cx) => {
      try {
        await fn();
      } catch (e) {
        this.error = e.message || String(e);
      } finally {
        this.panel.busy = false;
        cx.notify();
      }
    });
  }
  async save() {
    if (
      this.section !== 'models' &&
      this.scope === 'project' &&
      this.location.value().trim() !== this.folder
    )
      throw Error(
        'The checkout path changed. Restore it before saving or discard and load the other checkout.',
      );
    const change = this.draft();
    if (this.section === 'session') {
      this.deferred = false;
      if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(change.name))
        throw Error(
          'Invalid Herdr session name. Start with a letter or digit and use up to 64 characters.',
        );
      this.panel.data = await this.panel.snapshot();
      if (!this.panel.data.herdrSession)
        throw Error('Engine session unavailable. Refresh before saving.');
      if (this.panel.data.activeRuns) {
        this.deferred = true;
        return;
      }
    }
    const result = await store({ ...this.request(), version: this.doc.version, change });
    if (this.section === 'session') this.doc.name = change.name;
    this.doc.version = result.version;
    this.saved = JSON.stringify(change);
    this.message =
      this.section === 'models' || this.scope === 'local'
        ? 'Saved locally. Review the changed settings before new runs.'
        : 'Saved in this checkout. Merge the changes into the default branch to activate them.';
    if (this.section === 'models' || this.scope === 'local')
      this.panel.data = await this.panel.snapshot();
  }

  render({ line, button, text, t, spinner }) {
    const box = v_flex().flex_1().min_h(0).gap(12);
    if (this.panel.busy)
      return box.child(line().child(spinner()).child(text('Updating settings…', t.muted)));
    const note = (msg, color = t.muted) => text(msg, color, 12);
    const input = (state, multi = false) =>
      (multi ? Textarea : Input)
        .new(state)
        .flex_1()
        .min_w(0)
        .h(multi ? 60 : 32)
        .px(10)
        .rounded(6)
        .border_1()
        .border_color(t.border)
        .bg(t.canvas)
        .text_size(13)
        .text_color(t.foreground);
    const group = (id, choices, selected, fn) => {
      const row = line().flex_wrap();
      for (const [key, label] of Object.entries(choices))
        row.child(
          button(
            id + '-' + key,
            label,
            () => {
              fn(key);
              this.message = '';
            },
            selected === key,
          ),
        );
      return row;
    };
    const dropdown = (id, label, options, selected, choose) => {
      const trigger = button(id, (options[selected] || selected) + '   ▾', () => {
        this.menu = this.menu === id ? null : id;
      })
        .w(200)
        .justify_between();
      const popup = Popup.new(id + '-menu', trigger).anchor('top_left');
      if (this.menu === id) {
        const list = v_flex()
          .w(210)
          .gap(2)
          .p(4)
          .rounded(7)
          .border_1()
          .border_color(t.border)
          .bg(t.canvas)
          .on_mouse_down_out((_, cx) => {
            if (this.menu === id) {
              this.menu = null;
              cx.notify();
            }
          });
        for (const [key, name] of Object.entries(options)) {
          list.child(
            button(
              id + '-' + key,
              name,
              () => {
                this.menu = null;
                choose(key);
                this.message = '';
              },
              selected === key,
            ).justify_start(),
          );
        }
        popup.content(list);
      }
      return v_flex().gap(6).child(note(label)).child(popup);
    };
    const dirty = this.dirty();
    const switchTo = (cx, repo, section, folder, scope = this.scope) => {
      if (dirty) {
        this.error = 'Save or discard your edits before switching.';
        return;
      }
      this.run(cx, () => this.open(repo, section, folder, scope));
    };
    const tabs = line().flex_wrap();
    for (const [key, label] of Object.entries(
      this.panel.localProject ? { setup: sections.setup } : sections,
    ))
      tabs.child(
        button(
          'settings-' + key,
          label,
          (cx) => switchTo(cx, this.repo, key),
          key === this.section,
        ),
      );
    tabs.child(div().flex_1());
    if (this.deferred)
      tabs.child(
        button('cancel-defer', 'Cancel deferred save', () => {
          this.deferred = false;
        }),
      );
    else if (dirty)
      tabs
        .child(note('Unsaved changes', t.blocked))
        .child(
          button('discard', 'Discard', (cx) =>
            this.run(cx, () => this.open(this.repo, this.section, this.folder)),
          ),
        )
        .child(
          button(
            'save',
            this.section === 'session' ? 'Save when idle' : 'Save changes',
            (cx) => this.run(cx, () => this.save()),
            true,
          ),
        );
    box.child(tabs);
    if (this.section === 'setup') {
      const plan = this.plan;
      const actions = line()
        .flex_wrap()
        .child(note(this.panel.localProject?.folder || this.repo + ' · ' + this.folder));
      box.child(actions);
      if (this.error || this.panel.error)
        box.child(note(this.error || this.panel.error, t.blocked));
      if (this.message) box.child(note(this.message, t.ansi2));
      if (!plan) {
        actions.child(
          button('setup-preview', 'Preview setup', (cx) => switchTo(cx, this.repo, 'setup')),
        );
        return box;
      }
      actions.child(
        button('setup-cancel', 'Cancel', () => {
          this.plan = null;
          this.error = '';
        }),
      );
      if (this.repo && this.selected.size)
        actions.child(
          button(
            'setup-publish',
            'Open draft setup PR',
            (cx) =>
              this.run(cx, async () => {
                const url = await this.setupCommand('setup', {
                  version: plan.version,
                  paths: [...this.selected],
                });
                this.plan = null;
                this.message = 'Draft PR opened · ' + url;
              }),
            true,
          ),
        );
      const body = v_flex()
        .id('setup-preview-body')
        .flex_1()
        .min_h(0)
        .overflow_y_scrollbar()
        .gap(6);
      for (const source of plan.sources) body.child(note(source));
      if (!plan.files.length) body.child(note('No missing files in this checkout.'));
      else body.child(text('Select files to include in the draft. Existing files are preserved.'));
      for (const [i, file] of plan.files.entries()) {
        const selected = this.selected.has(file.path);
        body.child(
          button(
            'setup-file-' + i,
            (selected ? '✓ ' : '+ ') + file.path,
            () => {
              if (selected) this.selected.delete(file.path);
              else this.selected.add(file.path);
            },
            selected,
          ).flex_none(),
        );
      }
      for (const { path, after } of plan.files) {
        if (!this.selected.has(path)) continue;
        body.child(text('--- /dev/null')).child(text('+++ b/.blockodile/' + path));
        for (const row of after.replace(/\n$/, '').split('\n'))
          body.child(note('+' + row, t.ansi2).flex_none());
      }
      return box.child(body);
    }
    const local = this.section === 'models' || this.scope === 'local';
    if (!['models', 'cleanup', 'session'].includes(this.section)) {
      const scope = line().flex_wrap().child(note('Save to'));
      for (const [key, label] of Object.entries({ local: 'This Mac', project: 'Repository' }))
        scope.child(
          button(
            'scope-' + key,
            label,
            (cx) => switchTo(cx, this.repo, this.section, undefined, key),
            key === this.scope,
          ),
        );
      if (local && this.section === 'providers') scope.child(note('Defaults for all projects'));
      else if (local) scope.child(note('Only for ' + this.repo + ' · No commit needed'));
      box.child(scope);
    }
    if (!local && this.location) {
      box.child(
        line()
          .child(note('Local checkout'))
          .child(input(this.location))
          .child(
            button('load-folder', 'Load checkout', (cx) =>
              switchTo(cx, this.repo, this.section, this.location.value().trim()),
            ),
          ),
      );
      box.child(
        note(
          'Editing ' +
            this.folder +
            '/.blockodile/' +
            (this.section === 'qa' ? 'qa.json' : 'config.json') +
            ' · Takes effect on the default branch.',
        ),
      );
    }
    const error = this.error || this.panel.error;
    if (error) box.child(note(error, t.blocked));
    else if (this.message) box.child(note(this.message, t.ansi2));
    if (local) {
      const changes = this.panel.data.guards?.changed || [];
      if (changes.length)
        box.child(
          line()
            .flex_wrap()
            .child(note('Pending approval · ' + changes.join(', '), t.blocked))
            .child(
              button('approve', 'Review changes', (cx) =>
                this.run(cx, async () => {
                  this.message = await this.panel.cli(['guards']);
                  this.panel.data = await this.panel.snapshot();
                  if (!this.doc && this.panel.data.repos) await this.open();
                }),
              ),
            ),
        );
      else box.child(note('Local changes require approval before new runs can start.'));
    }
    if (!this.doc) return box;
    const body = v_flex()
      .id('settings-body-' + this.section)
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar()
      .gap(14);

    const card = (title) =>
      v_flex()
        .flex_none()
        .gap(10)
        .p(16)
        .rounded(9)
        .border_1()
        .border_color(t.border)
        .child(text(title, t.foreground, 14).font_semibold());
    if (this.section === 'session') {
      const { herdrSession, activeRuns, guards } = this.panel.data;
      const session = card('Herdr engine session · All projects')
        .child(text('Current engine session · ' + (herdrSession || 'Unavailable')))
        .child(
          note(
            'Default · autopilot. Use 1–64 letters, digits, dots, underscores or dashes. Start with a letter or digit.',
          ),
        )
        .child(
          note(
            activeRuns +
              ' active across all projects. Switching during a run can leave its tab unreachable.',
          ),
        )
        .child(note('Old sessions and tabs stay in Herdr. New runs use the approved session.'));
      if (this.deferred)
        session.child(
          note(
            'Waiting to save “' +
              this.session.value() +
              '”. Keep this page open until all runs finish.',
            t.blocked,
          ),
        );
      else session.child(line().child(input(this.session)));
      session.child(
        note(
          'Use Review changes to trust the settings when idle. Restart the Blockodile tab and reopen This Mac to verify.',
        ),
      );
      if (this.doc.name)
        session.child(
          guards?.sum && !guards.changed.length && !guards.fresh && herdrSession === this.doc.name
            ? this.panel.startupGuards === guards.sum
              ? note('Verified by the engine · ' + herdrSession, t.ansi2)
              : note('Approved · Restart the Blockodile tab to verify ' + herdrSession)
            : note('Saved session awaiting verification · ' + this.doc.name, t.blocked),
        );
      body.child(session);
    } else if (this.section === 'providers') {
      if (local) {
        const skills = card('Blockodile agent skill').child(
          note(
            'Each action changes only the file shown. Reviewer and operation choices stay unchanged.',
          ),
        );
        for (const { provider, available, path, status, actions, version } of this.skills) {
          const row = line()
            .flex_wrap()
            .child(text(providers[provider]))
            .child(note(available ? 'Detected' : 'Executable missing'))
            .child(note(status, status.startsWith('Conflict') ? t.blocked : t.muted));
          for (const action of actions)
            row.child(
              button('skill-' + provider + '-' + action, action, (cx) =>
                this.run(cx, () => this.loadSkills({ provider, action, version, path })),
              ),
            );
          skills.child(row).child(note(path));
        }
        skills.child(
          line().child(
            button('refresh-skills', 'Refresh skills', (cx) =>
              this.run(cx, () => this.loadSkills()),
            ),
          ),
        );
        body.child(skills);
      }
      body.child(
        note('Active choices for ' + this.repo + ' · Changes take effect after approval or merge.'),
      );
      for (const [op, title] of Object.entries({
        planning: 'Planning',
        implementation: 'Implementation',
        review: 'Review',
        fixing: 'Fixing',
        wiki: 'Wiki',
        processes: 'Process editing',
        automations: 'Automations',
        chat: 'Chat',
      })) {
        const active = this.effective[op];
        const choices = {
          '': local ? 'Default' : 'Inherit',
          claude: 'Claude',
          codex: 'Codex',
          ...(op === 'review' ? { both: 'Both' } : {}),
        };
        body.child(
          card(title).child(
            line()
              .flex_wrap()
              .child(
                group('provider-' + op, choices, this.choices[op] || '', (value) => {
                  if (value) this.choices[op] = value;
                  else delete this.choices[op];
                }),
              )
              .child(
                note(
                  active
                    ? providers[active.provider] +
                        ' · ' +
                        active.model +
                        ' · ' +
                        (active.available ? 'Installed' : 'Missing ' + active.missing.join(', ')) +
                        (active.reason ? ' · ' + active.reason : '')
                    : 'Preview unavailable',
                  active?.available ? t.muted : t.blocked,
                ),
              ),
          ),
        );
      }
    } else if (this.section === 'models') {
      const defaults = card('Claude defaults').child(
        line()
          .flex_wrap()
          .gap(16)
          .child(
            dropdown(
              'model',
              'Model',
              this.models,
              this.custom ? 'custom' : this.model.value(),
              (key) => {
                this.custom = key === 'custom';
                if (!this.custom) this.model.set_value(key);
              },
            ),
          )
          .child(
            dropdown('effort', 'Effort', efforts, this.effort, (key) => {
              this.effort = key;
            }),
          ),
      );
      if (this.custom) defaults.child(line().child(input(this.model)));
      body.child(
        defaults.child(
          note('Applies across projects. Per-run overrides and Codex settings take precedence.'),
        ),
      );
      body.child(
        card('Tickets · ' + this.repo)
          .child(
            dropdown('ticket', 'Ticket model', tickets, this.ticket, (key) => {
              this.ticket = key;
            }),
          )
          .child(
            note(
              'Inherit uses the engine default. Changing models can prevent paused Codex tickets from resuming.',
            ),
          ),
      );
    } else if (this.section === 'cleanup') {
      body.child(
        card('After merge · ' + this.repo)
          .child(
            note('This Mac only. Keep branches, tickets and any work that cannot be verified.'),
          )
          .child(
            group(
              'cleanup-mode',
              { preview: 'Preview only', auto: 'Automatically remove safe worktrees' },
              this.automatic ? 'auto' : 'preview',
              (key) => {
                this.automatic = key === 'auto';
                this.confirmTree = null;
              },
            ),
          ),
      );
      body.child(
        line()
          .child(text('Worktree preview', t.foreground, 14).font_semibold())
          .child(
            button('cleanup-refresh', 'Refresh preview', (cx) =>
              this.run(cx, () => this.previewCleanup()),
            ),
          ),
      );
      if (this.cleanup) {
        const { sessions, trees } = this.cleanup;
        if (!trees.length) body.child(note('No managed worktrees found.'));
        trees.forEach(({ id, path, why, token }, i) => {
          const row = card(id || 'Unidentified worktree')
            .child(note(path))
            .child(
              note(
                why ? 'Kept · ' + why : 'Merged · No local changes or unpushed commits',
                why ? t.blocked : t.muted,
              ),
            );
          if (!dirty && !why && token) {
            if (this.confirmTree === token)
              row.child(
                line()
                  .flex_wrap()
                  .child(note('Remove this local checkout?', t.blocked))
                  .child(
                    button('cleanup-cancel', 'Cancel', () => {
                      this.confirmTree = null;
                    }),
                  )
                  .child(
                    button('cleanup-confirm-' + i, 'Confirm removal', (cx) =>
                      this.run(cx, async () => {
                        this.confirmTree = null;
                        this.cleanup = null;
                        await this.panel.cli(['cleanup', this.repo, token]);
                        this.message = 'Removed the local worktree for ' + id;
                        await this.previewCleanup();
                      }),
                    ),
                  ),
              );
            else
              row.child(
                line().child(
                  button('cleanup-remove-' + i, 'Remove worktree', () => {
                    this.confirmTree = token;
                  }),
                ),
              );
          }
          body.child(row);
        });
        body.child(text('Abandoned sessions', t.foreground, 14).font_semibold());
        if (!sessions.length) body.child(note('No abandoned sessions.'));
        for (const job of sessions) {
          const row = card(job.title || job.id).child(note(job.why + ' · ' + job.id));
          if (!dirty)
            row.child(
              line().child(
                button('cleanup-recover-' + job.id, 'Open in Queue', (cx) => {
                  this.panel.input.set_value('');
                  this.panel.query = '';
                  this.panel.page = 'Queue';
                  this.panel.target = job;
                  this.panel.selected = job.id;
                  this.panel.load(cx);
                }),
              ),
            );
          body.child(row);
        }
      }
    } else if (this.section === 'review') {
      if (!local)
        body
          .child(
            card('Pull request reviews')
              .child(
                group('provider', { '': 'Inherit', ...providers }, this.provider, (key) => {
                  this.provider = key;
                }),
              )
              .child(
                note(
                  this.doc.enabled
                    ? 'Uses the signed-in CLIs. Merge approval stays unchanged.'
                    : 'Review is disabled in this project. Saving a provider leaves it disabled.',
                ),
              ),
          )
          .child(
            card('Required before merge')
              .child(
                line()
                  .child(note('Finished review of the latest commit'))
                  .child(
                    button(
                      'require-review',
                      this.required ? 'Required' : 'Optional',
                      () => {
                        this.required = !this.required;
                      },
                      this.required,
                    ),
                  ),
              )
              .child(line().child(note('Screenshots for changes in')).child(input(this.shots)))
              .child(line().child(note('Wiki update for changes in')).child(input(this.pages)))
              .child(note('Choose required tests in QA checks. You still approve every merge.')),
          );
      if (local)
        body.child(
          card('Review instructions for ' + this.repo)
            .child(line().child(input(this.rules)))
            .child(
              note(
                'These instructions guide PR reviews on this Mac. Choose Repository to set the review provider.',
              ),
            ),
        );
    } else {
      body.child(
        line()
          .flex_none()
          .child(
            note(
              local
                ? 'Local checks run in Herdr alongside project checks. Use unique names for required checks.'
                : 'Required checks must pass before merge. Saving never runs commands.',
            ),
          )
          .child(div().flex_1())
          .child(
            button('add-check', 'Add check', () => {
              if (this.rows.length < 20)
                this.rows.push(
                  this.row({ name: '', run: '', needs: [], required: false, timeoutMinutes: 20 }),
                );
              else this.error = 'At most 20 checks.';
            }),
          ),
      );
      if (local && !this.rows.length)
        body.child(note('No local checks. Herdr will use the repository checks.'));
      this.rows.forEach((c, i) => {
        const id = 'check-' + i;
        body.child(
          v_flex()
            .flex_none()
            .gap(10)
            .p(14)
            .rounded(8)
            .border_1()
            .border_color(t.border)
            .child(
              line()
                .child(note('Name'))
                .child(input(c.name))
                .child(
                  button(
                    id + '-required',
                    c.required ? 'Required' : 'Optional',
                    () => {
                      c.required = !c.required;
                    },
                    c.required,
                  ),
                )
                .child(
                  button(id + '-remove', 'Remove', () => {
                    if (!local && this.rows.length === 1 && this.doc.version !== 'missing') {
                      this.error = 'Keep at least one QA check.';
                      return;
                    }
                    this.rows.splice(i, 1);
                    for (const state of [c.name, c.run, c.minutes, c.needs]) {
                      this.fields.splice(this.fields.indexOf(state), 1);
                      state.release();
                    }
                  }),
                ),
            )
            .child(line().child(input(c.run, true)))
            .child(
              line()
                .child(note('Tools'))
                .child(input(c.needs))
                .child(note('Timeout'))
                .child(line().w(74).child(input(c.minutes)))
                .child(note('min')),
            ),
        );
      });
    }
    return box.child(body);
  }
}

import { Input, InputState, TextView, v_flex } from 'gpui-base';
import { div } from 'gpui-kit';
import { store } from './settings.js';

const label = (path) => path.split('/').pop().slice(0, -3).replace(/[-_]/g, ' ');

export class Wiki {
  constructor() {
    this.search = InputState.new({ placeholder: 'Find a page', value: '' });
    this.search.on('change', (_, cx) => cx.notify());
  }

  async open(panel) {
    const { repo, folder } = panel.scope;
    this.doc = await store({
      section: 'wiki',
      repo,
      folder,
      wikiDirByRepo: panel.data.wikiDirByRepo,
      page: this.page,
    });
    this.page = this.doc.page;
  }

  render({ line, button, click, text, t, spinner }, panel) {
    const box = v_flex().flex_1().min_h(0).gap(12);
    const select = (page, cx) => {
      if (panel.busy) return;
      this.page = page;
      panel.load(cx);
    };
    if (panel.busy) return box.child(line().child(spinner()).child(text('Loading wiki…', t.muted)));
    if (panel.error || !this.doc)
      return box
        .child(text(panel.error || 'Wiki unavailable. Retry from the index.', t.blocked))
        .child(button('wiki-home', 'Open index', (cx) => select(undefined, cx)));
    const { pages, page, body, freshness } = this.doc;
    if (!page)
      return box
        .child(text('No Markdown pages in this wiki yet. Open AutoWiki to generate them.', t.muted))
        .child(this.auto(button, panel));
    const query = this.search.value().trim().toLowerCase();
    const matches = pages.filter((path) =>
      (path + ' ' + label(path)).toLowerCase().includes(query),
    );
    box.child(
      line()
        .child(
          Input.new(this.search)
            .w(225)
            .h(31)
            .px(10)
            .rounded(6)
            .border_1()
            .border_color(t.border)
            .bg(t.canvas)
            .text_color(t.foreground),
        )
        .child(text(matches.length + ' of ' + pages.length, t.muted, 12))
        .child(div().flex_1())
        .child(button('wiki-home', 'Index', (cx) => select(undefined, cx)))
        .child(this.auto(button, panel)),
    );
    const list = v_flex()
      .id('wiki-pages-' + query)
      .w(240)
      .h_full()
      .overflow_y_scrollbar()
      .gap(3);
    for (const path of matches) {
      const group = path
        .slice(0, path.lastIndexOf('/') + 1)
        .replace(/^wiki\//, '')
        .slice(0, -1);
      list.child(
        click('page-' + path, (cx) => select(path, cx))
          .flex_none()
          .rounded(6)
          .px(10)
          .h(34)
          .bg(path === page ? t.selected : t.background)
          .hover((s) => s.bg(t.raised))
          .tooltip(path)
          .child(
            text(
              (group ? group + ' / ' : '') + label(path),
              path === page ? t.accent : t.foreground,
            ).truncate(),
          ),
      );
    }
    if (!matches.length) list.child(text('No matching pages', t.muted));
    const content = body
      .replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n/, '')
      .replace(/\[\[([^|\]\n]+)(?:\|([^\]\n]+))?\]\]/g, (_, target, title) => {
        const path = target.split('#')[0].replace(/\.md$/, '') + '.md';
        const i = pages.indexOf(path);
        return i < 0 ? title || target : '[' + (title || label(path)) + '](wiki:' + i + ')';
      })
      .replace(/!\[/g, '\\![');
    const article = v_flex()
      .id('article-' + page)
      .flex_1()
      .min_w(0)
      .h_full()
      .overflow_y_scrollbar()
      .gap(12)
      .px(14)
      .child(text(page, t.muted, 12));
    if (freshness) {
      const { state, commit, changes } = freshness;
      const status = { current: 'Current', stale: 'Stale', unknown: 'Unknown' }[state];
      article.child(
        text(
          status + (commit ? ' · Documented at ' + commit.slice(0, 12) : ' · No documented commit'),
          state === 'stale' ? t.blocked : t.muted,
          12,
        ).tooltip(commit || 'No generatedCommit in page or index'),
      );
      if (changes.length) {
        article.child(text('Source changes through HEAD', t.muted, 12));
        for (const path of changes) article.child(text(path, t.foreground, 12));
      }
    }
    article.child(
      TextView.markdown('wiki-' + page, content)
        .raw_html(false)
        .selectable(true)
        .scrollable(false)
        .on_link_click((url, cx) => {
          const link = /^wiki:(\d+)$/.exec(url);
          if (link && pages[link[1]]) select(pages[link[1]], cx);
          else if (/^https?:\/\//i.test(url)) cx.open_url(url);
        }),
    );
    return box.child(line().flex_1().min_h(0).child(list).child(article));
  }

  auto(button, panel) {
    return button('wiki-auto', 'Refresh with AutoWiki…', (cx) => {
      panel.page = 'Readiness';
      panel.readiness.wikiOpen = true;
      panel.load(cx);
    });
  }
}

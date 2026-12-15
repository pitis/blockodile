//! The Wiki tab (#37): the project's wiki, read from its folder in the project's checkout
//! (`wiki.rs`), in the chat block's place beside Board and Chat. Left the pages as its index orders
//! them, and the search; right the page drawn, its breadcrumbs and On this page; below how fresh it
//! is, Refresh and Open in editor. With no wiki yet, Write it. Both buttons start the engine's own
//! `wiki <owner/repo>`, as `blockodile wiki` does.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, HighlightStyle, InteractiveElement,
    InteractiveText, IntoElement, Keystroke, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, StyledText, UnderlineStyle, Window, div, px,
};

use crate::wiki::{self, Block, Href, Mark, Page};
use crate::{BLUE, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, RED, SEL, button, c, empty, model};

#[derive(Default)]
pub(crate) struct WikiTab {
    /// The tab is picked, in place of the chat.
    pub shown: bool,
    /// The wiki's folder as last read, and its pages (none: it has no wiki yet).
    read: Option<(PathBuf, Vec<Page>)>,
    /// The page shown, by its path.
    page: Option<String>,
    /// What the search has typed, and whether it takes the keys.
    query: String,
    pub finding: bool,
    /// The page's blocks, scrolled to a heading or a search hit.
    scroll: ScrollHandle,
    /// Write it or Refresh is waiting for the engine's answer.
    starting: bool,
    /// The folder last asked to be read: drawing asks once for another (the project, or its
    /// repository and so its folder, changed under the tab).
    asked: std::cell::RefCell<Option<PathBuf>>,
}

impl Desktop {
    /// The shown project's wiki folder and its repository (none: its remote isn't read, or it has
    /// none, and the engine can't be asked to write it).
    fn wiki_place(&self) -> Option<(PathBuf, Option<String>)> {
        let folder = self.tickets.folder.as_ref()?;
        let repo = self.repo_of(folder).map(|(r, _)| r.clone());
        let by = self
            .autopilot
            .as_ref()
            .and_then(|s| s.wiki_dir_by_repo.as_deref());
        let dir = wiki::dir_of(by, repo.as_deref().unwrap_or(""));
        Some((PathBuf::from(folder).join(dir), repo))
    }

    /// The Wiki tab's place in the header: only for a project's folder.
    pub(crate) fn has_wiki_tab(&self) -> bool {
        self.tickets.folder.is_some()
    }

    /// Pick the Wiki tab, and read the pages again: the checkout may have moved since.
    pub(crate) fn show_wiki(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_page(cx);
        if self.task_board.is_some() {
            self.close_board(window, cx);
        }
        self.show_tab(Some(false), window, cx);
        self.wiki.shown = true;
        self.read_wiki(cx);
    }

    fn read_wiki(&self, cx: &mut Context<Self>) {
        let Some((dir, _)) = self.wiki_place() else {
            return;
        };
        self.wiki.asked.replace(Some(dir.clone()));
        cx.spawn(async move |this, cx| {
            let at = dir.clone();
            let pages = (cx.background_executor())
                .spawn(async move { wiki::read(&at) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The first page shown: the index, as the tree's root.
                let keep =
                    (this.wiki.page.as_ref()).filter(|p| pages.iter().any(|g| g.path == **p));
                if keep.is_none() {
                    this.wiki.page = wiki::tree(&pages)
                        .first()
                        .map(|&(i, _)| pages[i].path.clone());
                }
                this.wiki.read = Some((dir, pages));
                cx.notify();
            });
        })
        .detach();
    }

    /// Write it and Refresh: the engine's `wiki <owner/repo>`, which queues the run and says so.
    fn write_wiki(&mut self, repo: String, cx: &mut Context<Self>) {
        if self.wiki.starting {
            return;
        }
        self.wiki.starting = true;
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot(&["wiki".to_string(), repo]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.wiki.starting = false;
                match r {
                    Ok(said) => this.show(said.trim().to_string(), false, cx),
                    Err(e) => this.show(format!("Couldn't start the wiki's run: {e}"), true, cx),
                }
                this.read_wiki(cx);
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn open_wiki_page(&mut self, path: String, line: Option<usize>, cx: &mut Context<Self>) {
        let Some((_, pages)) = &self.wiki.read else {
            return;
        };
        let Some(i) = wiki::find(pages, &path) else {
            return self.show(format!("{path} isn't a page of the wiki"), true, cx);
        };
        let at = line.map_or(0, |l| wiki::block_at(&wiki::blocks(&pages[i].text), l));
        self.wiki.page = Some(pages[i].path.clone());
        self.wiki.scroll.scroll_to_item(at);
        cx.notify();
    }

    /// The search's keys while it's picked: typed text, ⌫, Esc clears, ↵ leaves it. `/` picks it.
    pub(crate) fn wiki_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        if !(self.wiki.shown && !self.tickets.shown && self.page.is_none() && self.chat_focused()) {
            return false;
        }
        let m = &k.modifiers;
        let plain = !m.platform && !m.control && !m.alt;
        if !self.wiki.finding {
            if k.key == "/" && plain {
                self.wiki.finding = true;
                cx.notify();
                return true;
            }
            return false;
        }
        match k.key.as_str() {
            "escape" => {
                self.wiki.query.clear();
                self.wiki.finding = false;
            }
            "enter" => self.wiki.finding = false,
            "backspace" => _ = self.wiki.query.pop(),
            _ if plain => {
                if let Some(ch) = (k.key_char.as_ref()).filter(|c| !c.chars().any(char::is_control))
                {
                    self.wiki.query.push_str(ch);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn wiki_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let says = |t: &str| empty(t).into_any_element();
        let Some((dir, repo)) = self.wiki_place() else {
            return says("Pick a project: the wiki is its own");
        };
        let items = self.autopilot.as_ref().map_or(&[][..], |s| &s.items[..]);
        let going = repo.as_deref().is_some_and(|r| wiki::writing(items, r)) || self.wiki.starting;
        let pages = match &self.wiki.read {
            Some((at, pages)) if *at == dir => pages,
            _ => {
                if self.wiki.asked.borrow().as_ref() != Some(&dir) {
                    self.read_wiki(cx);
                }
                return says("Reading the wiki…");
            }
        };
        if pages.is_empty() {
            return self.no_wiki(&dir, repo, going, items, cx);
        }
        let tree = wiki::tree(pages);
        let shown = (self.wiki.page.as_ref())
            .and_then(|p| pages.iter().position(|g| g.path == *p))
            .unwrap_or(tree[0].0);
        let page = &pages[shown];
        let blocks = wiki::blocks(&page.text);
        let left = self.wiki_left(pages, &tree, shown, cx);
        let crumbs = wiki::crumbs(&tree, shown)
            .into_iter()
            .enumerate()
            .flat_map(|(n, i)| {
                let path = pages[i].path.clone();
                let crumb = div()
                    .id(("wiki-crumb", n))
                    .cursor_pointer()
                    .text_color(c(if i == shown { BRIGHT } else { DIM }))
                    .child(wiki::title(&pages[i]))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_wiki_page(path.clone(), None, cx)
                    }));
                let sep = (n > 0).then(|| div().text_color(c(DIM)).child("›"));
                sep.map(IntoElement::into_any_element)
                    .into_iter()
                    .chain([crumb.into_any_element()])
            })
            .collect::<Vec<_>>();
        let body = div()
            .id(("wiki-page", shown))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.wiki.scroll)
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .children(
                (blocks.iter().enumerate())
                    .map(|(n, (_, b))| self.wiki_block(&page.path, n, b, cx)),
            );
        let heads = wiki::headings(&blocks);
        let toc = div()
            .id("wiki-toc")
            .w(px(180.))
            .flex_none()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(10.))
            .py(px(10.))
            .text_size(px(12.))
            .when(!heads.is_empty(), |d| {
                d.child(div().text_color(c(DIM)).child("On this page"))
            })
            .children(heads.into_iter().map(|(at, level, h)| {
                div()
                    .id(("wiki-toc", at))
                    .pl(px(8. * f32::from(level.saturating_sub(2))))
                    .cursor_pointer()
                    .truncate()
                    .text_color(c(FG))
                    .hover(|d| d.text_color(c(BRIGHT)))
                    .child(h)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.wiki.scroll.scroll_to_item(at);
                        cx.notify()
                    }))
            }));
        let right = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.))
                    .px(px(16.))
                    .pt(px(8.))
                    .text_size(px(12.))
                    .children(crumbs),
            )
            .child(div().flex().flex_1().min_h_0().child(body).child(toc));
        let file = dir.join(&page.path);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().flex().flex_1().min_h_0().child(left).child(right))
            .child(self.wiki_footer(pages, file, repo, going, cx))
            .into_any_element()
    }

    /// No wiki in the folder: say so, and Write it, or that its run is going.
    fn no_wiki(
        &self,
        dir: &std::path::Path,
        repo: Option<String>,
        going: bool,
        items: &[model::Item],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let written = repo.as_deref().and_then(|r| wiki::written_in(items, r));
        let mut d = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .p(px(24.))
            .child(div().text_color(c(BRIGHT)).child("No wiki yet."))
            .child(
                div()
                    .text_color(c(DIM))
                    .text_size(px(12.))
                    .child(format!("Its folder: {}", dir.display())),
            );
        if let Some(url) = written {
            d = d.child(
                div()
                    .id("wiki-pr")
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(c(BLUE))
                    .child(format!(
                        "Written in {url}: it shows here once merged and pulled"
                    ))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        d = match (going, repo) {
            (true, _) => d.child(div().text_color(c(LIME)).child("Writing the wiki…")),
            (false, Some(r)) => d.child(button("wiki-write", "Write it", true, true).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.write_wiki(r.clone(), cx)),
            )),
            (false, None) => d.child(
                div()
                    .text_color(c(DIM))
                    .child("Its folder has no repository to write it for"),
            ),
        };
        d.into_any_element()
    }

    /// The left column: Pages, the search box, then the tree, or the search's hits.
    fn wiki_left(
        &self,
        pages: &[Page],
        tree: &[(usize, usize)],
        shown: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let w = &self.wiki;
        let says = match (w.query.is_empty(), w.finding) {
            (true, false) => div().text_color(c(DIM)).child("Search the wiki"),
            (_, on) => div().text_color(c(BRIGHT)).child(format!(
                "{}{}",
                w.query,
                if on { "▏" } else { "" }
            )),
        };
        let find = div()
            .id("wiki-find")
            .flex()
            .items_center()
            .gap(px(6.))
            .mx(px(8.))
            .px(px(8.))
            .border_1()
            .border_color(if w.finding {
                gpui::rgba(crate::FOCUS)
            } else {
                c(LINE)
            })
            .rounded(px(crate::bar_panel::RADIUS))
            .cursor_pointer()
            .child(crate::dock::icon("icons/search.svg", 12., DIM).flex_none())
            .child(div().min_w_0().truncate().child(says))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.wiki.finding = true;
                this.focus_block(window, cx);
                cx.notify()
            }));
        let row = |id: (&'static str, usize), on: bool| {
            div()
                .id(id)
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .cursor_pointer()
                .when(on, |d| d.bg(c(SEL)))
                .hover(|d| d.bg(c(HOVER)))
        };
        let list: Vec<AnyElement> = if w.query.trim().is_empty() {
            (tree.iter())
                .map(|&(i, depth)| {
                    let path = pages[i].path.clone();
                    row(("wiki-tree", i), i == shown)
                        .pl(px(8. + 12. * depth.saturating_sub(1) as f32))
                        .truncate()
                        .text_color(c(if i == shown { BRIGHT } else { FG }))
                        .child(wiki::title(&pages[i]))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_wiki_page(path.clone(), None, cx)
                        }))
                        .into_any_element()
                })
                .collect()
        } else {
            let hits = wiki::search(pages, &w.query);
            if hits.is_empty() {
                vec![empty("Nothing matches").into_any_element()]
            } else {
                (hits.into_iter().enumerate())
                    .map(|(n, (i, line, text))| {
                        let path = pages[i].path.clone();
                        row(("wiki-hit", n), false)
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(11.)).text_color(c(DIM)).child(format!(
                                "{} · line {}",
                                wiki::title(&pages[i]),
                                line + 1
                            )))
                            .child(div().truncate().text_color(c(FG)).child(text))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_wiki_page(path.clone(), Some(line), cx)
                            }))
                            .into_any_element()
                    })
                    .collect()
            }
        };
        div()
            .w(px(220.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .py(px(8.))
            .border_r_1()
            .border_color(c(LINE))
            .text_size(px(12.5))
            .child(div().px(px(16.)).text_color(c(DIM)).child("Pages"))
            .child(find)
            .child(
                div()
                    .id("wiki-pages")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .flex()
                    .flex_col()
                    .children(list),
            )
            .into_any_element()
    }

    /// A block of the page: a heading, a paragraph, a list item, code, or a rule.
    fn wiki_block(&self, from: &str, n: usize, b: &Block, cx: &mut Context<Self>) -> AnyElement {
        match b {
            Block::Heading(level, h) => {
                let size = match level {
                    1 => 20.,
                    2 => 16.,
                    3 => 14.,
                    _ => 13.,
                };
                div()
                    .pt(px(if *level <= 2 { 8. } else { 4. }))
                    .text_size(px(size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(BRIGHT))
                    .child(self.wiki_text(from, n, h, cx))
                    .into_any_element()
            }
            Block::Para(p) => div()
                .text_color(c(FG))
                .child(self.wiki_text(from, n, p, cx))
                .into_any_element(),
            Block::Item(depth, marker, t) => div()
                .flex()
                .gap(px(6.))
                .pl(px(4. + 16. * *depth as f32))
                .text_color(c(FG))
                .child(div().flex_none().text_color(c(DIM)).child(marker.clone()))
                .child(div().min_w_0().child(self.wiki_text(from, n, t, cx)))
                .into_any_element(),
            Block::Code(code) => div()
                .font_family(self.font.clone())
                .text_size(px(11.5))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(c(crate::SIDE))
                .border_1()
                .border_color(c(LINE))
                .text_color(c(FG))
                .children(code.lines().map(|l| {
                    div().child(if l.is_empty() {
                        " ".to_string()
                    } else {
                        l.to_string()
                    })
                }))
                .into_any_element(),
            Block::Rule => div().h(px(1.)).bg(c(LINE)).into_any_element(),
        }
    }

    /// A line's inline markdown drawn: code in lime, bold, and links in blue that open their page
    /// (or the web page) on click.
    fn wiki_text(&self, from: &str, n: usize, s: &str, cx: &mut Context<Self>) -> AnyElement {
        let i = wiki::inline(from, s);
        let style = |m: &Mark| match m {
            Mark::Code => HighlightStyle {
                color: Some(c(LIME).into()),
                ..Default::default()
            },
            Mark::Bold => HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
            Mark::Link(_) => HighlightStyle {
                color: Some(c(BLUE).into()),
                underline: Some(UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                ..Default::default()
            },
        };
        let text = StyledText::new(i.text.clone())
            .with_highlights(i.marks.iter().map(|(r, m)| (r.clone(), style(m))));
        let links: Vec<_> = (i.marks.into_iter())
            .filter_map(|(r, m)| match m {
                Mark::Link(h) => Some((r, h)),
                _ => None,
            })
            .collect();
        if links.is_empty() {
            return text.into_any_element();
        }
        let ranges = links.iter().map(|(r, _)| r.clone()).collect();
        let me = cx.entity().downgrade();
        InteractiveText::new(("wiki-text", n), text)
            .on_click(ranges, move |ix, _, cx| match &links[ix].1 {
                Href::Web(url) => cx.open_url(url),
                Href::Page(path) => {
                    let path = path.clone();
                    let _ = me.update(cx, |this, cx| this.open_wiki_page(path, None, cx));
                }
            })
            .into_any_element()
    }

    /// The footer: the dot (green within 7 days), which pull request last updated it and when, then
    /// Refresh and Open in editor.
    fn wiki_footer(
        &self,
        pages: &[Page],
        file: PathBuf,
        repo: Option<String>,
        going: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = model::now();
        let last = wiki::last(pages);
        let green = last.is_some_and(|(at, _)| wiki::fresh(at, now));
        let refresh = match (going, repo) {
            (true, _) => div()
                .text_color(c(LIME))
                .child("Writing the wiki…")
                .into_any_element(),
            (false, Some(r)) => button("wiki-refresh", "Refresh", false, true)
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.write_wiki(r.clone(), cx)),
                )
                .into_any_element(),
            (false, None) => div().into_any_element(),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(6.))
            .border_t_1()
            .border_color(c(LINE))
            .text_size(px(12.))
            .child(
                div()
                    .size(px(8.))
                    .rounded(px(4.))
                    .bg(c(if green { LIME } else { RED })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c(DIM))
                    .child(wiki::footer(last, now)),
            )
            .child(refresh)
            .child(
                button("wiki-open", "Open in editor", false, true)
                    .on_click(move |_, _, cx| cx.open_with_system(&file)),
            )
            .into_any_element()
    }
}

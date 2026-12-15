//! The Wiki tab (#37): the project's wiki, read from its folder in the project's checkout
//! (`wiki.rs`), inside the block whose header owns the tab. Left the pages as its index orders
//! them, and the search; right the page drawn, its breadcrumbs and On this page; below how fresh it
//! is, Refresh and Open in editor. With no wiki yet, Write it. Both buttons start the engine's own
//! `wiki <owner/repo>`, as `blockodile wiki` does. What a draw needs is worked out when the wiki,
//! the page or the search changes, never on a draw.

use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, HighlightStyle, InteractiveElement,
    InteractiveText, IntoElement, Keystroke, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, StyledText, UnderlineStyle, Window, div, px,
};

use crate::wiki::{self, Block, Href, Mark, Wiki};
use crate::{BLUE, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, RED, SEL, button, c, empty, model};

/// Where the shown project's wiki is: (its folder, the wiki's folder in it).
type Place = (PathBuf, String);

#[derive(Default)]
pub(crate) struct WikiTab {
    /// Only the body of the block that owns these tabs changes.
    pub shown: bool,
    pub from_board: bool,
    /// The place last read, and its wiki, or why it couldn't be read.
    read: Option<(Place, Result<Wiki, String>)>,
    /// The page shown, and its blocks and headings.
    page: Option<usize>,
    blocks: Vec<(usize, Block)>,
    heads: Vec<(usize, u8, String)>,
    /// What the search has typed, whether it takes the keys, and what it found.
    query: String,
    pub finding: bool,
    hits: Vec<(usize, usize, String)>,
    /// The page's blocks, scrolled to a heading or a search hit.
    scroll: ScrollHandle,
    /// Write it or Refresh is waiting for the engine's answer.
    starting: bool,
    /// The place last asked to be read: drawing asks once for another (the project, or its
    /// repository and so its folder, changed under the tab).
    asked: std::cell::RefCell<Option<Place>>,
}

// In a split layout the chat block owns the tabs. A standalone session keeps its terminal.
fn wiki_host(grid: &crate::Grid<crate::Block>) -> Option<usize> {
    let index = |kind| grid.blocks.iter().position(|(b, _)| *b == kind);
    index(crate::Block::Chat).or_else(|| index(crate::Block::Session))
}

impl WikiTab {
    fn select(&mut self, grid: &mut crate::Grid<crate::Block>, board: bool) -> bool {
        let Some(i) = wiki_host(grid) else {
            return false;
        };
        if !self.shown {
            self.from_board = board;
        }
        self.shown = true;
        self.finding = false;
        grid.focus_at(i)
    }

    /// Show page `i` of the wiki read: its blocks and headings, worked out now.
    fn open(&mut self, i: usize) {
        let Some((_, Ok(w))) = &self.read else {
            return;
        };
        self.blocks = wiki::blocks(&w.pages[i].text);
        self.heads = wiki::headings(&self.blocks);
        self.page = Some(i);
    }

    fn find(&mut self) {
        self.hits = match &self.read {
            Some((_, Ok(w))) => wiki::search(&w.pages, &self.query),
            _ => vec![],
        };
    }
}

/// Where the shown project's wiki is, as far as is known yet.
enum Where {
    NoProject,
    /// The engine's snapshot or the folder's repository isn't read yet: its wiki folder may be
    /// another than `.blockodile/wiki`.
    Unknown,
    Known(Place, Option<String>),
}

impl Desktop {
    fn wiki_place(&self) -> Where {
        let Some(folder) = self.tickets.folder.as_ref() else {
            return Where::NoProject;
        };
        let Some(snap) = self.autopilot.as_ref().filter(|_| self.repo_known(folder)) else {
            return Where::Unknown;
        };
        let repo = self.repo_of(folder).map(|(r, _)| r.clone());
        let dir = wiki::dir_of(
            snap.wiki_dir_by_repo.as_deref(),
            repo.as_deref().unwrap_or(""),
        );
        Where::Known((PathBuf::from(folder), dir), repo)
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
        if !self.wiki.select(&mut self.grid, self.tickets.shown) {
            return;
        }
        self.tickets.shown = false;
        self.tickets.finding = false;
        self.changes.shown = false;
        self.focus_block(window, cx);
        self.read_wiki(cx);
    }

    pub(crate) fn terminal_wiki(&self) -> bool {
        self.wiki.shown
            && self.has_wiki_tab()
            && !self
                .grid
                .blocks
                .iter()
                .any(|(b, _)| *b == crate::Block::Chat)
    }

    pub(crate) fn read_wiki(&self, cx: &mut Context<Self>) {
        let Where::Known(place, _) = self.wiki_place() else {
            return;
        };
        self.wiki.asked.replace(Some(place.clone()));
        cx.spawn(async move |this, cx| {
            let (folder, dir) = place.clone();
            let read = (cx.background_executor())
                .spawn(async move { wiki::read(&folder, &dir).map(|r| Wiki::new(r, model::now())) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let w = &mut this.wiki;
                if !wiki::keep(w.asked.borrow().as_ref(), &place) {
                    return;
                }
                // The page shown stays when it's still there; else the index, the tree's root.
                let same_project = w.read.as_ref().is_some_and(|(at, _)| at == &place);
                if !same_project {
                    w.query.clear();
                    w.finding = false;
                    w.scroll.scroll_to_item(0);
                }
                let was = (w.read.as_ref())
                    .filter(|_| same_project)
                    .and_then(|(_, r)| r.as_ref().ok())
                    .zip(w.page);
                let was = was.map(|(old, i)| old.pages[i].path.clone());
                let at = read.as_ref().ok().and_then(|n| {
                    (was.and_then(|p| n.pages.iter().position(|g| g.path == p)))
                        .or(n.tree.first().map(|&(i, _)| i))
                });
                w.read = Some((place, read));
                w.page = None;
                if let Some(i) = at {
                    w.open(i);
                }
                w.find();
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
        let Some((_, Ok(w))) = &self.wiki.read else {
            return;
        };
        let Some(i) = wiki::find(&w.pages, &path) else {
            return self.show(format!("{path} isn't a page of the wiki"), true, cx);
        };
        self.wiki.open(i);
        let at = line.map_or(0, |l| wiki::block_at(&self.wiki.blocks, l));
        self.wiki.scroll.scroll_to_item(at);
        cx.notify();
    }

    /// The search's keys under the tab (`wiki::search_key`).
    pub(crate) fn wiki_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let shown = if self.page.is_some() {
            self.page_project().is_some() && self.start.tab == crate::project_page::ProjectTab::Wiki
        } else {
            self.wiki.shown
                && self.has_wiki_tab()
                && !self.tickets.shown
                && wiki_host(&self.grid) == Some(self.grid.focus)
        };
        // The empty state and loading screen have no search field.
        if !shown || self.wiki.page.is_none() {
            return false;
        }
        let m = &k.modifiers;
        let plain = !m.platform && !m.control && !m.alt;
        let w = &mut self.wiki;
        let before = w.query.clone();
        if !wiki::search_key(
            shown,
            &mut w.query,
            &mut w.finding,
            &k.key,
            k.key_char.as_deref(),
            plain,
        ) {
            return false;
        }
        if w.query != before {
            w.find();
        }
        cx.notify();
        true
    }

    /// Open in editor: the page's file, if it's still a plain file (it was read a while ago).
    fn open_wiki_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        match std::fs::symlink_metadata(&file) {
            Ok(m) if m.is_file() => cx.open_with_system(&file),
            _ => self.show(
                format!("{} isn't a plain file now: not opened", file.display()),
                true,
                cx,
            ),
        }
    }

    pub(crate) fn wiki_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let says = |t: &str| empty(t).into_any_element();
        let ((folder, dir), repo) = match self.wiki_place() {
            Where::NoProject => return says("Pick a project: the wiki is its own"),
            Where::Unknown => {
                let error = self.autopilot_error.as_deref();
                return says(wiki::waiting(self.autopilot.is_some(), error));
            }
            Where::Known(place, repo) => (place, repo),
        };
        let snap = self.autopilot.as_ref();
        let items = snap.map_or(&[][..], |s| &s.items[..]);
        let going = repo.as_deref().is_some_and(|r| wiki::writing(items, r)) || self.wiki.starting;
        let open: Vec<&str> =
            snap.map_or(vec![], |s| s.mine.iter().map(|p| p.url.as_str()).collect());
        let written = repo
            .as_deref()
            .and_then(|r| wiki::written_in(items, &open, r));
        let w = match &self.wiki.read {
            Some((at, read)) if *at == (folder.clone(), dir.clone()) => match read {
                Ok(w) => w,
                Err(why) => {
                    return div()
                        .p(px(24.))
                        .text_color(c(RED))
                        .child(why.clone())
                        .into_any_element();
                }
            },
            _ => {
                if self.wiki.asked.borrow().as_ref() != Some(&(folder.clone(), dir.clone())) {
                    self.read_wiki(cx);
                }
                return says("Reading the wiki…");
            }
        };
        if w.pages.is_empty() {
            return self.no_wiki(&folder.join(&dir), w.left_out, repo, going, written, cx);
        }
        let Some(shown) = self.wiki.page else {
            return says("Reading the wiki…");
        };
        let page = &w.pages[shown];
        let left = self.wiki_left(w, shown, cx);
        let crumbs = wiki::crumbs(&w.tree, shown)
            .into_iter()
            .enumerate()
            .flat_map(|(n, i)| {
                let path = w.pages[i].path.clone();
                let crumb = div()
                    .id(("wiki-crumb", n))
                    .cursor_pointer()
                    .text_color(c(if i == shown { BRIGHT } else { DIM }))
                    .child(w.titles[i].clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_wiki_page(path.clone(), None, cx)
                    }));
                let sep = (n > 0).then(|| div().text_color(c(DIM)).child("›"));
                sep.map(IntoElement::into_any_element)
                    .into_iter()
                    .chain([crumb.into_any_element()])
            })
            .collect::<Vec<_>>();
        let cut = page.cut.then(|| {
            div()
                .text_color(c(DIM))
                .child("— cut here: the page goes on; Open in editor for the rest —")
        });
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
                (self.wiki.blocks.iter().enumerate())
                    .map(|(n, (_, b))| self.wiki_block(&page.path, n, b, cx)),
            )
            .children(cut);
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
            .when(!self.wiki.heads.is_empty(), |d| {
                d.child(div().text_color(c(DIM)).child("On this page"))
            })
            .children(self.wiki.heads.iter().map(|(at, level, h)| {
                let at = *at;
                div()
                    .id(("wiki-toc", at))
                    .pl(px(8. * f32::from(level.saturating_sub(2))))
                    .cursor_pointer()
                    .truncate()
                    .text_color(c(FG))
                    .hover(|d| d.text_color(c(BRIGHT)))
                    .child(h.clone())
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
        let file = folder.join(&dir).join(&page.path);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().flex().flex_1().min_h_0().child(left).child(right))
            .child(self.wiki_footer(w, file, repo, going, written, cx))
            .into_any_element()
    }

    /// No wiki in the folder: say so, and Write it, or that its run is going, or that its last PR
    /// is still open.
    fn no_wiki(
        &self,
        at: &Path,
        left_out: usize,
        repo: Option<String>,
        going: bool,
        written: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let still_open = written.as_ref().is_some_and(|(_, open)| *open);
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
                    .child(format!("Its folder: {}", at.display())),
            )
            .when(left_out > 0, |d| {
                d.child(div().text_color(c(RED)).child(wiki::left_words(left_out)))
            });
        if let Some((url, _)) = written {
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
        d = match (going, still_open, repo) {
            (true, ..) => d.child(div().text_color(c(LIME)).child("Writing the wiki…")),
            (_, true, _) => d.child(
                div()
                    .text_color(c(DIM))
                    .child("Its PR is still open: merge or close it before writing it again"),
            ),
            (_, _, Some(r)) => d.child(button("wiki-write", "Write it", true, true).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.write_wiki(r.clone(), cx)),
            )),
            (_, _, None) => d.child(
                div()
                    .text_color(c(DIM))
                    .child("Its folder has no repository to write it for"),
            ),
        };
        d.into_any_element()
    }

    /// The left column: Pages, the search box, then the tree, or the search's hits.
    fn wiki_left(&self, wk: &Wiki, shown: usize, cx: &mut Context<Self>) -> AnyElement {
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
            (wk.tree.iter())
                .map(|&(i, depth)| {
                    let path = wk.pages[i].path.clone();
                    row(("wiki-tree", i), i == shown)
                        .pl(px(8. + 12. * depth.saturating_sub(1) as f32))
                        .truncate()
                        .text_color(c(if i == shown { BRIGHT } else { FG }))
                        .child(wk.titles[i].clone())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_wiki_page(path.clone(), None, cx)
                        }))
                        .into_any_element()
                })
                .collect()
        } else {
            if w.hits.is_empty() {
                vec![empty("Nothing matches").into_any_element()]
            } else {
                (w.hits.iter().enumerate())
                    .map(|(n, &(i, line, ref text))| {
                        let path = wk.pages[i].path.clone();
                        row(("wiki-hit", n), false)
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(11.)).text_color(c(DIM)).child(format!(
                                "{} · line {}",
                                wk.titles[i],
                                line + 1
                            )))
                            .child(div().truncate().text_color(c(FG)).child(text.clone()))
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

    /// The footer: the dot (green within 7 days), which pull request last updated it and when, the
    /// pages left out, then Refresh (or that its last PR is still open) and Open in editor.
    fn wiki_footer(
        &self,
        wk: &Wiki,
        file: PathBuf,
        repo: Option<String>,
        going: bool,
        written: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = model::now();
        let green = wk.last.as_ref().is_some_and(|l| wiki::fresh(l, now));
        let refresh = match (going, written, repo) {
            (true, ..) => div()
                .text_color(c(LIME))
                .child("Writing the wiki…")
                .into_any_element(),
            (_, Some((url, true)), _) => div()
                .id("wiki-open-pr")
                .cursor_pointer()
                .text_color(c(BLUE))
                .child("Its PR is still open")
                .on_click(move |_, _, cx| cx.open_url(&url))
                .into_any_element(),
            (_, _, Some(r)) => button("wiki-refresh", "Refresh", false, true)
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.write_wiki(r.clone(), cx)),
                )
                .into_any_element(),
            (_, _, None) => div().into_any_element(),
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
                    .child(wiki::footer(wk.last, now)),
            )
            .when(wk.left_out > 0, |d| {
                d.child(
                    div()
                        .text_color(c(RED))
                        .child(wiki::left_words(wk.left_out)),
                )
            })
            .child(refresh)
            .child(
                button("wiki-open", "Open in editor", false, true).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.open_wiki_file(file.clone(), cx),
                )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod host_tests {
    use super::WikiTab;
    use crate::{Block, Grid};

    #[test]
    fn wiki_uses_the_existing_header_without_swapping_or_splitting_blocks() {
        for mut grid in [
            Grid::new(Block::Session),
            Grid::new(Block::Chat),
            crate::chat_terminal_grid(),
        ] {
            let before = grid.blocks.clone();
            let mut wiki = WikiTab::default();
            let board = before[0].0 == Block::Chat;
            assert!(wiki.select(&mut grid, board));
            assert!(wiki.select(&mut grid, false));
            assert!(wiki.shown);
            assert_eq!(wiki.from_board, board);
            assert_eq!(grid.focus, 0);
            assert!(grid.blocks == before);
        }
    }
}

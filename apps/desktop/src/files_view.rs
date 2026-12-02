//! The Files panel on screen (`files.rs` reads the folder and git): the shown session's project
//! as a tree (a click opens a folder or a file), All or Changed, git's marks, a dot on folders
//! holding changes, and the file open read-only with line numbers (a changed one as its diff).

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};

use crate::dock::{Panel, icon};
use crate::files::{self, Kind};
use crate::{AMBER, BLUE, BRIGHT, DIM, Desktop, FG, HOVER, LIME, LINE, RED, SEL, c, empty};

/// How often the Files panel reads git and the open folders again while it's open.
const FILES_EVERY: Duration = Duration::from_secs(5);
/// The rows the tree and the Changed list draw at most (the rest said), and the changed files ⌘K
/// lists.
const MAX_ROWS: usize = 2000;
const MAX_PALETTE: usize = 50;

fn mark_color(m: char) -> u32 {
    match m {
        'M' => AMBER,
        'D' => RED,
        'R' => BLUE,
        _ => LIME,
    }
}

impl Desktop {
    /// Reads the shown project's marks, its open folders (and what git ignores in them) and the open
    /// file again, off the UI
    /// thread: when the panel opens (`force`), when the project changes, and every 5 s while it's
    /// open. A result for a project no longer shown is dropped.
    pub(crate) fn sync_files(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.dock.contains(&Panel::Files) {
            return;
        }
        let Some(root) = self.panel_root() else {
            self.files = None;
            return cx.notify();
        };
        let same = self.files.as_ref().filter(|s| s.root == root);
        let fresh = self.files_at.is_some_and(|at| at.elapsed() < FILES_EVERY);
        if self.files_reading || (same.is_some() && fresh && !force) {
            return;
        }
        self.files_reading = true;
        let dirs: Vec<String> = std::iter::once(String::new())
            .chain(same.iter().flat_map(|s| s.open_dirs.iter().cloned()))
            .collect();
        let open = same.and_then(|s| s.view.as_ref().map(|v| v.path.clone()));
        let known = same.map(|s| s.ignored.clone()).unwrap_or_default();
        let asked = open.clone();
        let folder = root.clone();
        cx.spawn(async move |this, cx| {
            let (marks, listings, ignored, view) = (cx.background_executor())
                .spawn(async move {
                    let at = Path::new(&folder);
                    let marks = files::status(at);
                    let listings: HashMap<String, _> = (dirs.into_iter())
                        .map(|d| {
                            let read = files::list(&at.join(&d)).map_err(|e| e.to_string());
                            (d, read)
                        })
                        .collect();
                    let ignored = files::ignored(at, &listings, &known);
                    let empty = Default::default();
                    let view = open.map(|p| files::view(at, &p, marks.as_ref().unwrap_or(&empty)));
                    (marks, listings, ignored, view)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.files_reading = false;
                if this.panel_root().as_ref() != Some(&root) {
                    return this.sync_files(true, cx);
                }
                this.files_at = Some(Instant::now());
                let fresh = files::Shown {
                    root,
                    marks,
                    listings,
                    ignored,
                    open_dirs: Default::default(),
                    changed_only: false,
                    view,
                };
                this.files = Some(files::land(this.files.take(), fresh, asked.as_deref()));
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a folder (read now: it's one folder) or closes it.
    pub(crate) fn toggle_dir(&mut self, dir: String, cx: &mut Context<Self>) {
        if let Some(s) = self.files.as_mut()
            && !s.open_dirs.remove(&dir)
        {
            let read = files::list(&Path::new(&s.root).join(&dir)).map_err(|e| e.to_string());
            s.listings.insert(dir.clone(), read);
            s.open_dirs.insert(dir);
        }
        cx.notify();
    }

    /// Opens file `path` of the shown project (read off the UI thread: a diff can be big), or
    /// (none) goes back to the tree.
    pub(crate) fn open_file(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let Some(s) = self.files.as_mut() else {
            return;
        };
        let Some(path) = path else {
            s.view = None;
            return cx.notify();
        };
        s.view = Some(files::View {
            path: path.clone(),
            diff: false,
            lines: Err("Reading…".into()),
            pick: None,
        });
        let (root, marks) = (s.root.clone(), s.marks.clone().unwrap_or_default());
        cx.spawn(async move |this, cx| {
            let at = path.clone();
            let view = (cx.background_executor())
                .spawn(async move { files::view(Path::new(&root), &at, &marks) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(v) = (this.files.as_mut()).and_then(|s| s.view.as_mut())
                    && v.path == path
                {
                    *v = view;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// All files, or the changed ones only.
    pub(crate) fn show_changed(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(s) = self.files.as_mut() {
            (s.changed_only, s.view) = (on, None);
        }
        cx.notify();
    }

    /// The panel's state while it shows the shown project (⌘K's rows).
    pub(crate) fn files_shown(&self) -> Option<&files::Shown> {
        let open = self.dock.contains(&Panel::Files);
        (self.files.as_ref()).filter(|s| open && self.panel_root().as_ref() == Some(&s.root))
    }

    /// What the tree shows, in its order, from folder `dir` down: (path, a folder, open).
    pub(crate) fn tree_items(s: &files::Shown, dir: &str, out: &mut Vec<(String, bool, bool)>) {
        let Some(Ok(entries)) = s.listings.get(dir) else {
            return;
        };
        for e in entries {
            if out.len() >= MAX_ROWS {
                return;
            }
            let path = if dir.is_empty() {
                e.name.clone()
            } else {
                format!("{dir}/{}", e.name)
            };
            let open = e.dir && s.open_dirs.contains(&path);
            out.push((path.clone(), e.dir, open));
            if open {
                Self::tree_items(s, &path, out);
            }
        }
    }

    /// ⌘K's Files rows: All / Changed, what the tree shows (or the changed files, at most 50),
    /// and Back (the docs: every action has a keyboard path).
    pub(crate) fn files_palette(&self) -> Vec<(String, crate::Cmd)> {
        use crate::Cmd;
        let Some(s) = self.files_shown() else {
            return Vec::new();
        };
        let mut rows = vec![match s.changed_only {
            true => ("Show all files".to_string(), Cmd::Changed(false)),
            false => ("Show changed files".to_string(), Cmd::Changed(true)),
        }];
        if s.view.is_some() {
            rows.push(("Back to files".into(), Cmd::File(None)));
        }
        if s.changed_only {
            let marks = s.marks.iter().flat_map(|m| m.iter()).take(MAX_PALETTE);
            rows.extend(
                marks.map(|(p, m)| (format!("Changed: {p} ({m})"), Cmd::File(Some(p.clone())))),
            );
        } else {
            let mut items = Vec::new();
            Self::tree_items(s, "", &mut items);
            rows.extend(items.into_iter().map(|(p, dir, open)| match (dir, open) {
                (true, false) => (format!("Open folder: {p}"), Cmd::Dir(p)),
                (true, true) => (format!("Close folder: {p}"), Cmd::Dir(p)),
                (false, _) => (format!("Open file: {p}"), Cmd::File(Some(p))),
            }));
        }
        rows
    }

    /// A tree or Changed row (ThinkRail's): a folder's chevron (a file's slot empty), its folder or
    /// file icon, its name in `color`, all at half opacity when git ignores it (`dim`: its contents,
    /// not the row, so its hover shows whole). A level in sits its chevron under the folder's icon.
    fn file_row(
        &self,
        id: String,
        depth: usize,
        name: String,
        dir: Option<bool>,
        color: u32,
        dim: bool,
    ) -> gpui::Stateful<Div> {
        let faint = if dim { 0.5 } else { 1. };
        let chevron = dir.map(|open| match open {
            true => "icons/chevron-down.svg",
            false => "icons/chevron-right.svg",
        });
        let kind = match dir {
            Some(_) => "icons/folder.svg",
            None => "icons/file.svg",
        };
        div()
            .id(SharedString::from(id))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(10. + 18. * depth as f32))
            .pr(px(10.))
            .py(px(3.))
            .cursor_pointer()
            .hover(|d| d.bg(c(HOVER)))
            .child(
                div()
                    .flex_none()
                    .size(px(12.))
                    .opacity(faint)
                    .children(chevron.map(|p| icon(p, 12., DIM))),
            )
            .child(div().flex_none().opacity(faint).child(icon(kind, 14., FG)))
            .child(
                div()
                    .opacity(faint)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c(color))
                    .child(name),
            )
    }

    /// The tree's rows, through the folders open, at most `MAX_ROWS` (said when more).
    fn tree(&self, s: &files::Shown, cx: &mut Context<Self>, out: &mut Vec<AnyElement>) {
        let none = Default::default();
        let marks = s.marks.as_ref().unwrap_or(&none);
        let mut items = Vec::new();
        Self::tree_items(s, "", &mut items);
        let errors = s
            .listings
            .iter()
            .filter_map(|(d, r)| r.as_ref().err().map(|e| (d, e)));
        out.extend(errors.map(|(d, e)| empty_row(&format!("{d}: {e}"))));
        let full = items.len() >= MAX_ROWS;
        for (path, dir, open) in items {
            let depth = path.matches('/').count();
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            let p = path.clone();
            let dim = files::is_ignored(&s.ignored, &path);
            let row = if dir {
                let changed = files::holds_change(marks, &path);
                let color = if changed { AMBER } else { FG };
                self.file_row(format!("dir-{path}"), depth, name, Some(open), color, dim)
                    .when(changed, |d| d.child(div().text_color(c(AMBER)).child("●")))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_dir(p.clone(), cx)
                    }))
            } else {
                let mark = marks.get(&path).copied();
                let color = mark.map_or(FG, mark_color);
                self.file_row(format!("file-{path}"), depth, name, None, color, dim)
                    .children(mark.map(|m| div().text_color(c(mark_color(m))).child(m.to_string())))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_file(Some(p.clone()), cx)
                    }))
            };
            out.push(row.into_any_element());
        }
        if full {
            out.push(empty_row(
                "More than 2,000 rows: close a folder to see the rest",
            ));
        }
    }

    /// The Files panel: All or Changed, the tree or the changed list, or the file open.
    pub(crate) fn files_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel =
            (div().flex().flex_col().flex_1().min_h_0()).child(self.panel_header(Panel::Files, cx));
        let root = self.panel_root();
        let Some(s) = self.files_shown() else {
            let why = match root {
                None => "Pick a session: its project's files show here",
                Some(_) => "Reading…",
            };
            return panel.child(empty(why));
        };
        if let Some(v) = &s.view {
            let back = div()
                .id("file-back")
                .flex()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .border_b_1()
                .border_color(c(LINE))
                .cursor_pointer()
                .hover(|d| d.bg(c(HOVER)))
                .text_color(c(FG))
                .child("←")
                .child(div().min_w_0().truncate().child(v.path.clone()))
                .children(v.diff.then(|| div().text_color(c(DIM)).child("diff")))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_file(None, cx)));
            let body = match &v.lines {
                Err(e) => empty(e).into_any_element(),
                Ok(lines) => div()
                    .id("file-text")
                    .font_family(self.font.clone())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py(px(4.))
                    .flex()
                    .flex_col()
                    .text_size(px(11.5))
                    .children(lines.iter().enumerate().map(|(i, (kind, line))| {
                        let picked = v.picked().is_some_and(|(lo, hi)| (lo..=hi).contains(&i));
                        // A diff's lines aren't the file's: no numbers.
                        let number = if v.diff {
                            String::new()
                        } else {
                            (i + 1).to_string()
                        };
                        let color = match kind {
                            Kind::Added => LIME,
                            Kind::Removed => RED,
                            Kind::Hunk => BLUE,
                            Kind::Plain => FG,
                        };
                        // A click picks the line for a comment (the Review panel), ⇧ extends.
                        div()
                            .id(SharedString::from(format!("line-{i}")))
                            .flex()
                            .min_h(px(16.))
                            .cursor_pointer()
                            .when(picked, |d| d.bg(c(SEL)))
                            .hover(|d| d.bg(c(HOVER)))
                            .when(line.as_ref() != files::CUT, |d| {
                                d.on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                                    this.pick_line(i, e.modifiers().shift, cx)
                                }))
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(40.))
                                    .pr(px(8.))
                                    .flex()
                                    .justify_end()
                                    .text_color(c(DIM))
                                    .child(number),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(c(color))
                                    .child(line.clone()),
                            )
                    }))
                    .into_any_element(),
            };
            return panel.child(back).child(body).children(self.comment_bar(cx));
        }
        let empty_marks = Default::default();
        let marks = s.marks.as_ref().unwrap_or(&empty_marks);
        let tab = |label: String, on: bool, changed: bool| {
            div()
                .id(SharedString::from(format!("files-tab-{changed}")))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(3.))
                .cursor_pointer()
                .when(on, |d| d.bg(c(0x1c1c1c)).text_color(c(BRIGHT)))
                .when(!on, |d| d.text_color(c(DIM)))
                .child(label)
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.show_changed(changed, cx)),
                )
        };
        let tabs = div()
            .flex()
            .gap(px(4.))
            .px(px(10.))
            .py(px(5.))
            .border_b_1()
            .border_color(c(LINE))
            .child(tab("All".into(), !s.changed_only, false))
            .child(tab(
                format!("Changed {}", marks.len()),
                s.changed_only,
                true,
            ));
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Err(e) = &s.marks {
            rows.push(empty_row(e));
        }
        if s.changed_only {
            if marks.is_empty() && s.marks.is_ok() {
                rows.push(empty("No changes").into_any_element());
            }
            if marks.len() > MAX_ROWS {
                rows.push(empty_row(&format!(
                    "{} changes: the first 2,000 shown",
                    marks.len()
                )));
            }
            for (path, m) in marks.iter().take(MAX_ROWS) {
                let p = path.clone();
                rows.push(
                    (self.file_row(
                        format!("changed-{path}"),
                        0,
                        path.clone(),
                        None,
                        mark_color(*m),
                        false,
                    ))
                    .child(div().text_color(c(mark_color(*m))).child(m.to_string()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_file(Some(p.clone()), cx)
                    }))
                    .into_any_element(),
                );
            }
        } else {
            self.tree(s, cx, &mut rows);
        }
        panel.child(tabs).child(
            div()
                .id("files-tree")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .py(px(4.))
                .children(rows),
        )
    }
}

fn empty_row(why: &str) -> AnyElement {
    div()
        .px(px(10.))
        .py(px(4.))
        .text_size(px(11.))
        .text_color(c(RED))
        .child(why.to_string())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Entry;

    #[test]
    fn the_tree_lists_what_is_open_in_order() {
        let entry = |name: &str, dir| Entry {
            name: name.into(),
            dir,
        };
        let s = files::Shown {
            root: "/r".into(),
            marks: Ok(Default::default()),
            listings: [
                (
                    String::new(),
                    Ok(vec![
                        entry("a", true),
                        entry("z", true),
                        entry("b.rs", false),
                    ]),
                ),
                ("a".to_string(), Ok(vec![entry("c.rs", false)])),
            ]
            .into(),
            ignored: Default::default(),
            open_dirs: ["a".to_string()].into(),
            changed_only: false,
            view: None,
        };
        let mut items = Vec::new();
        Desktop::tree_items(&s, "", &mut items);
        let got: Vec<(&str, bool, bool)> =
            items.iter().map(|(p, d, o)| (p.as_str(), *d, *o)).collect();
        assert_eq!(
            got,
            [
                ("a", true, true),
                ("a/c.rs", false, false),
                ("z", true, false),
                ("b.rs", false, false)
            ]
        );
    }
}

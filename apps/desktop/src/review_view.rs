//! The Review panel on screen (`review.rs` keeps the comments): pick lines in a file or diff open
//! in the Files panel (click, ⇧-click to extend), "Comment on lines …" types a comment for them,
//! and the panel lists the project's comments and sends them to the session's agent in one message.

use gpui::{
    ClickEvent, Context, Div, InteractiveElement, Keystroke, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::dock::Panel;
use crate::review::{self, Comment, Reviews};
use crate::{BRIGHT, DIM, Desktop, FG, HOVER, INK, LIME, LINE, LINE2, c, empty};

/// The lines a comment quotes to the agent at most, each cut at 300 characters, and a comment's
/// own length at most (a paste can be anything).
const MAX_QUOTED: usize = 30;
const MAX_QUOTE_CHARS: usize = 300;
const MAX_TEXT: usize = 8 << 10;

impl Desktop {
    /// Picks line `i` of the file open in the Files panel, or (⇧) extends the pick to it.
    // shortcut: picking needs the mouse (⌘K comments on what's picked); add keys to move a pick
    // if the owner wants it keyboard-only.
    pub(crate) fn pick_line(&mut self, i: usize, extend: bool, cx: &mut Context<Self>) {
        if let Some(v) = self.files.as_mut().and_then(|s| s.view.as_mut()) {
            v.pick = crate::files::pick(v.pick, i, extend);
        }
        cx.notify();
    }

    /// The comment the lines picked would get (no text yet), with the project it belongs to.
    pub(crate) fn comment_draft(&self) -> Option<(String, Comment)> {
        let s = self.files_shown()?;
        let v = s.view.as_ref()?;
        let (lo, hi) = v.picked()?;
        let lines = v.lines.as_ref().ok()?;
        let picked = lines.get(lo..=hi)?;
        // The cut note isn't the file's: nothing to comment on.
        if picked.iter().any(|(_, l)| l.as_ref() == crate::files::CUT) {
            return None;
        }
        let excerpt = (picked.iter().take(MAX_QUOTED))
            .map(|(_, l)| l.chars().take(MAX_QUOTE_CHARS).collect())
            .collect();
        let draft = Comment {
            path: v.path.clone(),
            from: lo + 1,
            to: hi + 1,
            diff: v.diff,
            excerpt,
            text: String::new(),
        };
        Some((s.root.clone(), draft))
    }

    /// Comment on lines …: the comment's line, ready for typing; the window takes the keys.
    pub(crate) fn start_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.comment_draft() else {
            return self.show("Pick lines in a file first (Files panel)".into(), true, cx);
        };
        // One line types at a time: the TODO one closes.
        (self.review_typing, self.queue_typing) = (Some(draft), None);
        if let Some(w) = self.webs.values().flatten().next() {
            w.release_keys();
        }
        self.focus.focus(window);
        cx.notify();
    }

    /// Changes review.json as it is now, never over a file with a problem; false when nothing was
    /// saved (said).
    fn change_reviews(&mut self, f: impl FnOnce(&mut Reviews), cx: &mut Context<Self>) -> bool {
        let path = review::path(&self.cli.state);
        let (mut r, why) = review::read(&path);
        if let Some(why) = why {
            self.show(format!("{why}: fix it first"), true, cx);
            return false;
        }
        f(&mut r);
        match review::write(&path, &r) {
            Ok(()) => {
                self.reviews = r;
                cx.notify();
                true
            }
            Err(e) => {
                self.show(e, true, cx);
                false
            }
        }
    }

    /// Reads review.json again (the panel opening), saying what's wrong with it.
    pub(crate) fn read_reviews(&mut self, cx: &mut Context<Self>) {
        let (r, why) = review::read(&review::path(&self.cli.state));
        self.reviews = r;
        if let Some(why) = why {
            self.show(why, true, cx);
        }
    }

    /// The comment line's keys: typing, ↵ adds the comment, Escape drops it.
    pub(crate) fn review_key(
        &mut self,
        k: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paste = (k.modifiers.platform && k.key == "v")
            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
            .flatten();
        let Some((_, draft)) = self.review_typing.as_mut() else {
            return;
        };
        match k.key.as_str() {
            "escape" => {
                self.review_typing = None;
                self.focus_view(window, cx);
            }
            "enter" => {
                let Some((root, mut c)) = self.review_typing.clone() else {
                    return;
                };
                c.text = c.text.trim().to_string();
                if c.text.is_empty() {
                    return;
                }
                let place = review::place(&c);
                if self.change_reviews(|r| r.comments.entry(root).or_default().push(c), cx) {
                    self.review_typing = None;
                    if let Some(v) = self.files.as_mut().and_then(|s| s.view.as_mut()) {
                        v.pick = None;
                    }
                    self.show(
                        format!("Comment on {place}: in the Review panel"),
                        false,
                        cx,
                    );
                    self.focus_view(window, cx);
                }
            }
            "backspace" => _ = draft.text.pop(),
            "v" if k.modifiers.platform => {
                let room = MAX_TEXT.saturating_sub(draft.text.len());
                let p: String = paste
                    .as_deref()
                    .unwrap_or_default()
                    .chars()
                    .take(room)
                    .collect();
                draft.text.push_str(&p);
            }
            // gpui gives Tab a "\t" to type.
            "tab" => {}
            _ if !k.modifiers.platform && !k.modifiers.control => {
                if let Some(ch) = &k.key_char {
                    draft.text.push_str(ch);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// The shown project's comments, and that project.
    pub(crate) fn project_comments(&self) -> Option<(String, &[Comment])> {
        let root = self.panel_root()?;
        let comments = self
            .reviews
            .comments
            .get(&root)
            .map_or(&[][..], Vec::as_slice);
        Some((root, comments))
    }

    /// Removes the shown project's comment `i`, if it is still `c` there.
    fn remove_comment(&mut self, i: usize, c: Comment, cx: &mut Context<Self>) {
        let Some(root) = self.panel_root() else {
            return;
        };
        self.change_reviews(
            |r| {
                if let Some(v) = r.comments.get_mut(&root).filter(|v| v.get(i) == Some(&c)) {
                    v.remove(i);
                }
            },
            cx,
        );
    }

    /// The comment line is drawn under the file open in the Files panel: with none open (← pressed,
    /// the panel closed, another project), it closes, so keys don't go into a line no longer drawn.
    pub(crate) fn drop_stale_comment(&mut self) {
        let shown = self.files_shown().and_then(|s| s.view.as_ref()).is_some();
        if !shown {
            self.review_typing = None;
        }
    }

    /// Sends the shown project's comments to the session's agent in one message (herdr's
    /// `agent.prompt`); once it took them, they go (only those sent: one added meanwhile stays). One
    /// send at a time: a second press while one is out does nothing.
    pub(crate) fn send_review(&mut self, cx: &mut Context<Self>) {
        if self.review_sending {
            return;
        }
        let Some((root, comments)) = self.project_comments().map(|(r, c)| (r, c.to_vec())) else {
            return;
        };
        if comments.is_empty() {
            return self.show("No comments to send".into(), true, cx);
        }
        let pane = (self.session_pane()).filter(|p| {
            self.herdr
                .panes
                .iter()
                .any(|x| x.pane_id == *p && x.agent.is_some())
        });
        let Some(pane) = pane else {
            return self.show("No agent in this session to send them to".into(), true, cx);
        };
        self.review_sending = true;
        let cli = self.cli.clone();
        let params = serde_json::json!({"target": pane, "text": review::message(&comments)});
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr_request("agent.prompt", params) })
                .await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(_) => {
                    this.review_sending = false;
                    let n = comments.len();
                    let sent = |r: &mut Reviews| {
                        if let Some(v) = r.comments.get_mut(&root) {
                            v.retain(|c| !comments.contains(c));
                        }
                        r.comments.retain(|_, v| !v.is_empty());
                    };
                    if this.change_reviews(sent, cx) {
                        this.show(format!("Sent {n} comment(s) to the agent"), false, cx);
                    } else {
                        let why = format!(
                            "Sent {n} comment(s), but review.json couldn't drop them: fix it, don't send again"
                        );
                        this.show(why, true, cx);
                    }
                }
                Err(e) => {
                    this.review_sending = false;
                    this.show(format!("Couldn't send the review: {e}"), true, cx);
                }
            });
        })
        .detach();
    }

    /// Under the file open: the lines picked, and the button (or the line) to comment on them.
    pub(crate) fn comment_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .border_t_1()
            .border_color(c(LINE));
        if let Some((_, draft)) = &self.review_typing {
            let text = match draft.text.is_empty() {
                true => format!("▏Comment on {}: ↵ adds it", review::place(draft)),
                false => format!("{}▏", draft.text),
            };
            return Some(
                bar.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(6.))
                        .py(px(3.))
                        .border_1()
                        .border_color(c(LIME))
                        .rounded(px(3.))
                        .text_color(c(if draft.text.is_empty() { DIM } else { BRIGHT }))
                        .child(text),
                ),
            );
        }
        let (_, draft) = self.comment_draft()?;
        Some(
            bar.child(
                div()
                    .flex_1()
                    .text_color(c(DIM))
                    .child(review::place(&draft)),
            )
            .child(
                div()
                    .id("comment-start")
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .bg(c(LIME))
                    .text_color(c(INK))
                    .child("Comment")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.start_comment(window, cx)
                    })),
            ),
        )
    }

    /// The Review panel: the shown project's comments, and Send to agent.
    pub(crate) fn review_panel(&self, cx: &mut Context<Self>) -> Div {
        let panel = (div().flex().flex_col().flex_1().min_h_0())
            .child(self.panel_header(Panel::Review, cx));
        let Some((_, comments)) = self.project_comments() else {
            return panel.child(empty("Pick a session: its project's review shows here"));
        };
        if comments.is_empty() {
            return panel.child(empty(
                "No review comments yet. Pick lines in a file or diff (Files panel) and comment on them.",
            ));
        }
        let rows = comments.iter().enumerate().map(|(i, cm)| {
            let gone = cm.clone();
            div()
                .id(SharedString::from(format!("comment-{i}")))
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .border_b_1()
                .border_color(c(LINE))
                .hover(|d| d.bg(c(HOVER)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(DIM))
                                .truncate()
                                .child(review::place(cm)),
                        )
                        .child(div().text_color(c(FG)).child(cm.text.clone())),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("comment-x-{i}")))
                        .cursor_pointer()
                        .text_color(c(DIM))
                        .hover(|d| d.text_color(c(BRIGHT)))
                        .child("×")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_comment(i, gone.clone(), cx)
                        })),
                )
        });
        let send = div()
            .id("review-send")
            .m(px(10.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(3.))
            .border_1()
            .border_color(c(LINE2))
            .cursor_pointer()
            .bg(c(LIME))
            .text_color(c(INK))
            .flex()
            .justify_center()
            .child(format!("Send {} to the agent", comments.len()))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_review(cx)));
        panel
            .child(
                div()
                    .id("comments")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(send)
    }
}

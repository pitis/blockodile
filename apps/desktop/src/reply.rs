//! A run's reply box (#148), under its page in the terminal block: what a run asked, and a box whose
//! words become the next message of the run's own session (`autopilot.sh reply`, read from stdin).
//! Before it, a blocked run offered Retry, Skip and Open: Continue resumes with a stock message, so an
//! answer never reached the agent, and answering meant taking the session over in a terminal. The
//! owner, 2026-11-11, on where they give up: "if something happened or the AI wanted more
//! clarifications".

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, IntoElement, Keystroke, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgba,
};

use crate::model::{self, Action, Item};
use crate::project_page::{Typed, type_key};
use crate::{AMBER, BRIGHT, Block, DIM, Desktop, FOCUS, LINE2, SIDE, button, c};

impl Desktop {
    /// The ticket whose reply box has the keys: its page shows in the focused terminal block (no
    /// terminal of its own to type into), a reply can reach it, and nothing over the window is typed
    /// in.
    fn reply_to(&self) -> Option<&Item> {
        let focused =
            (self.grid.blocks.get(self.grid.focus)).is_some_and(|b| b.0 == Block::Session);
        let free = self.page.is_none() && self.palette.is_none() && self.settings.is_none();
        let item = self.selected_item().filter(|_| focused && free)?;
        (self.terminal.is_none() && model::reply_closed(item).is_none()).then_some(item)
    }

    /// The reply box's keys (`type_key`): typing, ⇧↵ a new line, ↵ sends, Escape empties it, ⌘V
    /// pastes. Tab and an Escape with nothing typed aren't its own: there is nowhere to leave to.
    pub(crate) fn reply_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.reply_to().map(|i| i.id.clone()) else {
            return false;
        };
        let draft = self.chat_drafts.entry(id.clone()).or_default();
        match type_key(draft, k) {
            Typed::Send => self.send_reply(id, cx),
            Typed::Paste => {
                let text = cx.read_from_clipboard().and_then(|c| c.text());
                draft.push_str(text.as_deref().unwrap_or_default());
            }
            Typed::Edited => {}
            Typed::Leave | Typed::NotMine => return false,
        }
        cx.notify();
        true
    }

    /// Sends what's typed for ticket `id` as its run's next message: its draft empties at once, and
    /// gets the words back (`model::restored`) if they couldn't be sent. The run then waits for its
    /// slot as one you started. Not while something else is in flight on the ticket.
    pub(crate) fn send_reply(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(why) = self.item(&id).and_then(model::reply_closed) {
            return self.show(why.into(), true, cx);
        }
        // Something is in flight on it (its session opening, a Continue just pressed): a reply beside
        // it would race it.
        if self.pending.busy(&id) {
            let why = "Something is already on its way for this ticket: try again in a moment";
            return self.show(why.into(), false, cx);
        }
        if self.approval().is_some() {
            return self.show("Approve Autopilot's changes first".into(), true, cx);
        }
        let text = (self.chat_drafts.get(&id)).map_or("", |t| t.trim());
        if text.is_empty() || !self.pending.start(Action::Reply, Some(&id)) {
            return;
        }
        let text = text.to_string();
        self.chat_drafts.remove(&id);
        let cli = self.cli.clone();
        cx.spawn(async move |this, cx| {
            let (to, words) = (id.clone(), text.clone());
            let r = (cx.background_executor())
                .spawn(async move { cli.autopilot_with(&Action::Reply.argv(Some(&to)), &words) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending
                    .finish(Action::Reply, Some(&id), this.reads + 1);
                match r {
                    Ok(_) => {
                        let says = "Sent: its run carries on with your reply, once a slot is free";
                        this.show(says.into(), false, cx)
                    }
                    Err(e) => {
                        // Back in its box, before whatever was typed there meanwhile.
                        let draft = this.chat_drafts.entry(id).or_default();
                        *draft = model::restored(draft, text);
                        this.show(format!("Couldn't send your reply: {e}"), true, cx)
                    }
                }
                this.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Under a run's page: the box (the chat's look), amber-edged while the run waits on an answer.
    /// It says why when no message can reach the run; a link to the ticket stays for an answer that
    /// should be kept there.
    pub(crate) fn reply_box(&self, item: &Item, cx: &mut Context<Self>) -> AnyElement {
        let closed = model::reply_closed(item);
        let sending = self.pending.contains(Action::Reply, Some(&item.id));
        let typing = self.reply_to().is_some_and(|i| i.id == item.id);
        let draft = (self.chat_drafts.get(&item.id)).map_or("", String::as_str);
        let asked = item.status == "blocked";
        let edge = match (typing, asked) {
            (true, _) => rgba(FOCUS),
            (false, true) => rgba((AMBER << 8) | 0x66),
            (false, false) => c(LINE2),
        };
        let hint = if asked {
            "Reply to Claude. Sending resumes the run with your answer."
        } else {
            "Message Claude: sending resumes this run with what you write."
        };
        let (id, url) = (item.id.clone(), item.url.clone());
        div()
            .flex_none()
            .m(px(10.))
            .px(px(12.))
            .py(px(10.))
            .bg(c(SIDE))
            .border_1()
            .border_color(edge)
            .rounded(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .map(|d| match (closed, sending, draft.is_empty()) {
                (Some(why), _, _) => d.text_color(c(DIM)).child(why),
                // What's typed while one is being sent shows: a reply that comes back joins it.
                (None, true, true) => d.text_color(c(DIM)).child("Sending…"),
                (None, false, true) => d.text_color(c(DIM)).child(format!(
                    "{}{hint} ↵ sends, ⇧↵ new line.",
                    if typing { "▏" } else { "" }
                )),
                (None, _, false) => d
                    .text_color(c(BRIGHT))
                    .child(format!("{draft}{}", if typing { "▏" } else { "" })),
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1())
                    .children(url.map(|url| {
                        button("reply-on-ticket", "Answer on the ticket", false, true).on_click(
                            cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)),
                        )
                    }))
                    .child(
                        button(
                            "reply-send",
                            "Send",
                            true,
                            closed.is_none() && !sending && !draft.trim().is_empty(),
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| this.send_reply(id.clone(), cx),
                        )),
                    ),
            )
            .into_any_element()
    }
}

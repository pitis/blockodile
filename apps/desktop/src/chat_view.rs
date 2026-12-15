//! The chat block on screen (`chat.rs` reads the transcript): the shown session's agent as a
//! conversation, newest at the bottom, and a line that types into that same agent. It follows the
//! terminal block's session (a sidebar session, or an Autopilot run's tab); put it above the
//! terminal for ThinkRail's layout. Each session keeps its own draft.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, InteractiveElement, IntoElement, Keystroke,
    ParentElement, StatefulInteractiveElement, Styled, div, px, rgba,
};

use crate::chat::{self, Who};
use crate::dock::{Tip, agent_icon, icon};
use crate::herdr::{self, Pane};
use crate::launchers::{self, Launcher};
use crate::model::{self, Action};
use crate::{
    AMBER, BRIGHT, Block, Cmd, DIM, Desktop, FG, FOCUS, HOVER, LIME, LINE2, RED, SIDE, Sel, block,
    c, empty, in_trash, menu, starts_claude,
};

/// The chat's chips' tooltips: a running Claude's (Claude Code's /model, and /effort mostly, save
/// the pick for new sessions too), a plain shell's Claude (`chat::start_status`, `--model` and
/// `--effort` picked on it), and its other agents'.
const SWITCH: &str = "Switch model or effort: Claude Code may save your pick as its default";
const STARTS: &str = "What ↵ starts claude on here: your pick, else its settings' model (or your last session's) and effort";
const PICK: &str = "The agent ↵ starts in this session's terminal: pick another";

/// How long a start (`start_agent`) holds the chat's session before Herdr names its agent: ↵ says
/// it's starting meanwhile.
const START_WAIT: Duration = Duration::from_secs(15);

impl Desktop {
    /// The session the chat is about: the terminal block's.
    fn chat_pane(&self) -> Option<&Pane> {
        let p = self.session_pane()?;
        self.herdr.panes.iter().find(|x| x.pane_id == p)
    }

    /// The Claude session the chat reads: the one Herdr's hook names in the pane, which follows a
    /// /clear, else a ticket's on its record, so it shows before its tab is open and without the hook.
    fn chat_session(&self) -> Option<String> {
        let named = (self.chat_pane())
            .and_then(|p| p.agent_session.as_ref())
            .filter(|s| s.agent == "claude" && s.kind == "id")
            .map(|s| s.value.clone());
        named
            .or_else(|| self.selected_item()?.session.clone())
            .or_else(|| self.thread_sessions().pop().map(|(s, _)| s))
    }

    /// The selected conversation's runs that have a session, in its order (`model::threads`), each
    /// with its header (`model::round_title`): one run alone has none, as a ticket always had.
    fn thread_sessions(&self) -> Vec<(String, Option<String>)> {
        let Some(Sel::Item(id)) = &self.selected else {
            return Vec::new();
        };
        let thread = model::thread_of(self.items(), id).unwrap_or_default();
        let now = model::now();
        let several = thread.len() > 1;
        (model::chat_order(&thread).iter())
            .filter_map(|i| {
                Some((
                    i.session.clone()?,
                    several.then(|| model::round_title(i, now)),
                ))
            })
            .collect()
    }

    /// The conversation's earlier runs' transcripts, read beside the live one (`chat`) and kept
    /// while it is shown: whether any has news (a new run or new lines), and whether a header
    /// changed (a running round's time), which redraws without scrolling.
    fn read_rounds(&mut self, live: &str) -> (bool, bool) {
        let rounds = self.thread_sessions();
        let before = self.chat_rounds.len();
        self.chat_rounds
            .retain(|s, _| rounds.iter().any(|(r, _)| r == s) && s != live);
        let mut new = self.chat_rounds.len() != before;
        for (session, _) in rounds.iter().filter(|(s, _)| s != live) {
            if !self.chat_rounds.contains_key(session)
                && let Some(p) = chat::transcript(&chat::config_dir(), session)
            {
                self.chat_rounds
                    .insert(session.clone(), chat::Reader::new(p));
            }
            if let Some(r) = self.chat_rounds.get_mut(session) {
                new |= r.read().unwrap_or(false);
            }
        }
        // A run that gets its session is news; a header that says how it went now only redraws.
        let heads: Vec<_> = rounds
            .into_iter()
            .map(|(s, h)| (s, h.unwrap_or_default()))
            .collect();
        new |= !(heads.iter().map(|h| &h.0)).eq(self.chat_heads.iter().map(|h| &h.0));
        let retitled = heads != self.chat_heads;
        self.chat_heads = heads;
        (new, retitled)
    }

    /// The chat's lines: each run of the conversation under its header, in order, the live one's
    /// from its reader when its transcript is there.
    fn thread_lines(&self, live: Option<&(String, chat::Reader)>) -> Vec<chat::Line> {
        let unmatched = live.filter(|(at, _)| !self.chat_heads.iter().any(|(s, _)| s == at));
        if let Some((_, reader)) = unmatched
            && !matches!(self.selected, Some(Sel::Item(_)))
        {
            return reader.lines.clone();
        }
        let mut out = Vec::new();
        for (session, head) in &self.chat_heads {
            if !head.is_empty() {
                out.push(chat::line(Who::Step, head));
            }
            let reader = match live {
                Some((at, r)) if at == session => Some(r),
                _ => self.chat_rounds.get(session),
            };
            if reader.is_some_and(|r| r.cut) && !live.is_some_and(|(at, _)| at == session) {
                out.push(chat::line(Who::Step, "Earlier messages aren't shown"));
            }
            out.extend(reader.map_or(&[][..], |r| &r.lines[..]).iter().cloned());
        }
        // Herdr can see a new live session before the item snapshot names it.
        if let Some((_, reader)) = unmatched {
            out.extend_from_slice(&reader.lines);
        }
        out
    }

    /// What the message box says when no agent is in front for the ticket shown: a run takes no
    /// input, one nothing is driving takes a typed reply (its run resumes with it) or is opened live
    /// (↵ with nothing typed, or Open session on the board), and one that's queued has nothing to
    /// talk to yet.
    fn chat_closed(&self) -> Option<&'static str> {
        let item = self.selected_item()?;
        if item.status == "running" {
            return Some("Autopilot is running this: ⌘K Take over to talk to it");
        }
        if self.pending.contains(Action::OpenSession, Some(&item.id)) {
            return Some("Opening this session…");
        }
        if let Some(p) = self.chat_pane() {
            return p.agent.is_none().then_some("Opening this session…");
        }
        Some(
            if model::takes_over(item, false) && model::reply_closed(item).is_none() {
                "Type a reply: ↵ resumes its run with it. Empty, ↵ opens this session"
            } else if model::takes_over(item, false) {
                "↵ opens this session, to talk to it"
            } else {
                "No session to talk to right now"
            },
        )
    }

    /// Whose draft is typed: a ticket's own, so what's typed while its session opens isn't lost, or
    /// the session's. None when nothing typed could reach it.
    fn draft_key(&self) -> Option<String> {
        let Some(item) = self.selected_item() else {
            return Some(self.chat_pane()?.pane_id.clone());
        };
        let reachable = self.session_pane().is_some()
            || self.pending.contains(Action::OpenSession, Some(&item.id))
            || model::takes_over(item, false);
        (item.status != "running" && reachable).then(|| item.id.clone())
    }

    /// What is typed for the chat's session.
    fn draft(&mut self) -> Option<&mut String> {
        let key = self.draft_key()?;
        Some(self.chat_drafts.entry(key).or_default())
    }

    pub(crate) fn chat_focused(&self) -> bool {
        (self.grid.blocks.get(self.grid.focus)).is_some_and(|(b, _)| *b == Block::Chat)
    }

    /// Reads the chat's transcript again, while a chat block is in the shown grid or a Claude runs
    /// in the session (its terminal's header says its model and effort: `header_status`): its Claude
    /// session (herdr's `agent_session`), found once, then what was appended since.
    // shortcut: read on the UI thread (a 16 MiB tail each time a session is shown, then appends
    // only: 29 to 41 ms on this Mac's largest, 2026-12-07); move it to a background read if showing
    // one ever stutters.
    pub(crate) fn sync_chat(&mut self, cx: &mut Context<Self>) {
        self.sync_start_status(cx);
        self.sync_board_repo(cx);
        self.sync_changes(cx);
        let read = self.claude_runs() || self.grid.blocks.iter().any(|(b, _)| *b == Block::Chat);
        let Some(id) = self.chat_session().filter(|_| read) else {
            self.chat = None;
            return;
        };
        let had = self.chat.is_some();
        if self.chat.as_ref().is_none_or(|(at, _)| *at != id) {
            self.chat = chat::transcript(&chat::config_dir(), &id)
                .map(|p| (id.clone(), chat::Reader::new(p)));
        }
        let (rounds, retitled) = self.read_rounds(&id);
        let Some((_, r)) = self.chat.as_mut() else {
            // The live run's transcript isn't there (yet): the conversation's earlier runs still show.
            if rounds || retitled || had {
                let lines = self.thread_lines(None);
                self.chat_shown =
                    chat::with_rules(&lines, &crate::rules::log(&crate::rules::dir()));
                if rounds {
                    self.chat_scroll.scroll_to_bottom();
                }
                cx.notify();
            }
            return;
        };
        let was = r.status.clone();
        // New lines scroll to the bottom; a chip-only change (`/model`'s answer) redraws only.
        let new = r.read().unwrap_or(false) || rounds;
        // A call still waiting for its result may be an ask the hook has just logged.
        let waiting =
            (r.lines.iter()).any(|l| l.who == Who::Tool && l.id.is_some() && l.refused.is_none());
        let moved = r.status != was;
        if new || waiting || retitled {
            let lines = self.thread_lines(self.chat.as_ref());
            let shown = chat::with_rules(&lines, &crate::rules::log(&crate::rules::dir()));
            if shown != self.chat_shown {
                self.chat_shown = shown;
                cx.notify();
            }
        }
        if new {
            self.chat_scroll.scroll_to_bottom();
            cx.notify();
        } else if moved {
            cx.notify();
        }
    }

    /// A plain shell's: what `claude` would start on there (`chat::start_status`, with the model
    /// picked on its chip), read off the UI thread each time one is shown, its folder changes or a
    /// model is picked.
    fn sync_start_status(&mut self, cx: &mut Context<Self>) {
        // Read again once it's a plain shell again (a Claude run there may have saved a new
        // default), or after a `cd`: the folder's settings count.
        let Some(p) = self.plain_shell() else {
            self.start_status = None;
            return;
        };
        let model = self.start_flag(&p.pane_id, "--model");
        let key = (p.pane_id.clone(), p.cwd.clone(), model);
        if self.start_status.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        // The session's last shown until this is read: no flash of the agent chip on a pick.
        let was = (self.start_status.take()).filter(|(k, _)| k.0 == key.0);
        self.start_status = Some((key.clone(), was.map(|(_, s)| s).unwrap_or_default()));
        let (folder, model) = (key.1.clone(), key.2.clone());
        cx.spawn(async move |this, cx| {
            let s = (cx.background_executor())
                .spawn(async move {
                    let folder = folder.as_deref().map(Path::new);
                    chat::start_status(&chat::config_dir(), folder, model.as_deref())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.start_status.as_ref().is_some_and(|(k, _)| *k == key) {
                    this.start_status = Some((key, s));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What ↵ starts Claude on in the chat's plain shell: `start_status` (the picked model read into
    /// it), with the picked effort over its own.
    fn start_shown(&self) -> Option<chat::Status> {
        let pane = &self.plain_shell()?.pane_id;
        let (_, s) = (self.start_status.as_ref()).filter(|(k, _)| k.0 == *pane)?;
        let effort = self
            .start_flag(pane, "--effort")
            .or_else(|| s.effort.clone());
        Some(chat::Status {
            effort,
            ..s.clone()
        })
    }

    /// The value picked for `flag` (`--model`) on plain shell `pane`'s Claude chip.
    fn start_flag(&self, pane: &str, flag: &str) -> Option<String> {
        let flags = self.start_flags.get(pane)?;
        let value = |f: &String| Some(f.strip_prefix(flag)?.strip_prefix(' ')?.to_string());
        flags.iter().find_map(value)
    }

    /// A model or effort picked on the plain shell's Claude chip (`flag`: `--effort high`): shown at
    /// once, and what ↵ starts `claude` with there.
    pub(crate) fn pick_start_flag(&mut self, flag: String, cx: &mut Context<Self>) {
        let Some(pane) = self.plain_shell().map(|p| p.pane_id.clone()) else {
            return self.show("This session has an agent already".into(), true, cx);
        };
        chat::set_flag(self.start_flags.entry(pane).or_default(), flag);
        self.sync_start_status(cx);
        cx.notify();
    }

    /// The chat's keys, while its block is focused: typing, ⇧↵ a new line, ↵ sends, Escape clears.
    /// False when the key isn't the chat's.
    pub(crate) fn chat_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        if k.key == "enter" && !m.shift {
            self.send_chat(cx);
            return true;
        }
        // ⌘V, and Ctrl+V as Claude Code's own terminal takes an image with: text, and images as files.
        let pasting = k.key == "v" && (m.platform || m.control);
        let clip = pasting.then(|| cx.read_from_clipboard()).flatten();
        let paste = match (clip, self.draft().map(|d| d.clone())) {
            (Some(item), Some(before)) => {
                match chat::pasted(item.entries(), &before, &chat::paste_dir()) {
                    Ok(text) => Some(text),
                    Err(e) => {
                        self.show(format!("Couldn't paste the image: {e}"), true, cx);
                        return true;
                    }
                }
            }
            _ => None,
        };
        let Some(draft) = self.draft() else {
            return false;
        };
        match k.key.as_str() {
            "enter" => draft.push('\n'),
            "backspace" => _ = draft.pop(),
            "escape" if !draft.is_empty() => draft.clear(),
            "v" if pasting => draft.push_str(paste.as_deref().unwrap_or_default()),
            // gpui gives Tab a "\t" to type.
            "tab" => return false,
            _ if !m.platform && !m.control => match &k.key_char {
                Some(ch) => draft.push_str(ch),
                None => return false,
            },
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The chat's agent's pane, if it has an agent.
    fn agent_pane(&self) -> Option<String> {
        (self.chat_pane())
            .filter(|p| p.agent.is_some())
            .map(|p| p.pane_id.clone())
    }

    /// Sends what's typed to the session's agent: its draft empties at once, and gets the text back
    /// if it fails (that session's, whichever is shown by then). In a plain shell's, ↵ starts the
    /// agent chip's agent instead (`start_agent`), the draft kept until it's queued.
    fn send_chat(&mut self, cx: &mut Context<Self>) {
        if let Some(says) = self.chat_closed() {
            // A ticket: what's typed is a reply, which resumes its run (`reply.rs`); nothing typed,
            // ↵ opens its session live, as before; with something in flight on it, neither
            // (`model::chat_enter`).
            let does = self.selected_item().map(|i| {
                let typed = (self.chat_drafts.get(&i.id)).is_some_and(|d| !d.trim().is_empty());
                let in_tab = self.session_pane().is_some();
                let does = model::chat_enter(i, in_tab, self.pending.busy(&i.id), typed);
                (does, i.id.clone())
            });
            return match does {
                Some((model::Enter::Reply, id)) => self.send_reply(id, cx),
                Some((model::Enter::Open, id)) => self.act(Action::OpenSession, Some(id), cx),
                _ => self.show(says.into(), false, cx),
            };
        }
        let Some(pane) = self.agent_pane() else {
            if let Some(name) = self.chat_starting() {
                return self.show(format!("Starting {name}…"), false, cx);
            }
            return match self.chat_agent() {
                Some(l) => self.start_agent(l, false, cx),
                None => self.show("No agent in this session to send it to".into(), true, cx),
            };
        };
        let key = self.draft_key().unwrap_or_else(|| pane.clone());
        let typed = self.chat_drafts.remove(&key).unwrap_or_default();
        let text = typed.trim().to_string();
        if !text.is_empty() {
            self.prompt(pane, text, Some(key), cx);
        }
    }

    /// The chat's session when it's a sidebar one with no agent (an Autopilot run's tab is its run's).
    fn plain_shell(&self) -> Option<&Pane> {
        matches!(self.selected, Some(Sel::Pane(_))).then_some(())?;
        self.chat_pane().filter(|p| p.agent.is_none())
    }

    /// The launchers the chat's agent chip offers: those installed (`launchers::installed`).
    pub(crate) fn agents_installed(&self) -> Vec<Launcher> {
        launchers::installed(&self.launchers, self.agent_path.as_deref())
    }

    /// The agent the chat's plain shell is starting (`start_agent`), until Herdr names one there or
    /// `START_WAIT` is up.
    fn chat_starting(&self) -> Option<&str> {
        let (name, at) = self.starting.get(&self.plain_shell()?.pane_id)?;
        (at.elapsed() < START_WAIT).then_some(name.as_str())
    }

    /// The agent ↵ starts in the chat's plain shell: None without one, while one is starting, before
    /// the login shell's PATH is read, or with no installed launcher running a default's command.
    fn chat_agent(&self) -> Option<Launcher> {
        self.plain_shell()?;
        self.agent_path.as_ref()?;
        if self.chat_starting().is_some() {
            return None;
        }
        launchers::default_agent(&self.agents_installed()).cloned()
    }

    /// Pane's: a session shown for the first time this run with nothing running in its terminal gets
    /// Claude Code (the first installed default launcher, `chat_agent`) started there, so its
    /// terminal is Claude's own screen. Decided once per pane: later shows leave it as it is. Waits
    /// while Herdr hasn't listed it, the login shell's PATH isn't read, or an agent is starting.
    pub(crate) fn start_claude_once(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self
            .chat_pane()
            .filter(|_| matches!(self.selected, Some(Sel::Pane(_))))
        else {
            return;
        };
        let (p, plain) = (pane.pane_id.clone(), pane.agent.is_none());
        // Typed into already: the line is the user's, never cleared for Claude.
        let typed = (self.terminal.as_ref()).is_some_and(|t| {
            let t = t.read(cx);
            t.target == p && t.typed
        });
        if typed {
            self.shown_once.insert(p);
            return;
        }
        // Not decided yet, though `chat_agent` is None then too: its PATH is read after the first
        // reads, and the session shown at launch would otherwise never get Claude.
        if self.shown_once.contains(&p)
            || (plain && (self.agent_path.is_none() || self.chat_starting().is_some()))
        {
            return;
        }
        // Its folder gone: deleted, or in the Trash (a shell's folder follows it there).
        let gone =
            (pane.cwd.as_deref()).is_some_and(|f| !std::path::Path::new(f).is_dir() || in_trash(f));
        self.shown_once.insert(p);
        if let Some(l) = self.chat_agent().filter(|_| !gone) {
            self.start_agent(l, true, cx);
        }
    }

    /// Starts `l` in the chat's plain shell: its command typed into the terminal (only with the
    /// shell in front: whatever runs there would get it), and what's typed, if any, put first on its
    /// terminal's TODO list, which sends it once Herdr names the agent and says it's ready. Only for
    /// a default's command, whose program Herdr names; any other's message stays in the draft.
    /// `auto`: started on its own (`start_claude_once`), so a busy terminal is left unsaid.
    pub(crate) fn start_agent(&mut self, l: Launcher, auto: bool, cx: &mut Context<Self>) {
        let Some(p) = self.plain_shell() else {
            let why = match self.chat_pane() {
                Some(_) => "This session has an agent already",
                None => "Pick a project's session first",
            };
            return self.show(why.into(), true, cx);
        };
        let (pane, term) = (p.pane_id.clone(), p.terminal_id.clone());
        // Until Herdr names it, a second ↵ would type the command into the starting agent.
        if let Some(name) = self.chat_starting() {
            return self.show(format!("Starting {name}…"), false, cx);
        }
        self.starting.retain(|_, (_, at)| at.elapsed() < START_WAIT);
        (self.starting).insert(pane.clone(), (l.name.clone(), Instant::now()));
        if !auto {
            self.show(format!("Starting {}…", l.name), false, cx);
        }
        // Claude's with the model and effort picked on its chip.
        let flags =
            (self.start_flags.get(&pane)).filter(|f| starts_claude(&l.command) && !f.is_empty());
        let mut run = flags.map_or(l.command.clone(), |f| {
            format!("{} {}", l.command, f.join(" "))
        });
        // Not the default: its id says so to the start chip's guess (`chat::PICKED`).
        if let Some(id) = (flags.into_iter().flatten())
            .any(|f| f.starts_with("--model "))
            .then(chat::picked_session_id)
            .flatten()
        {
            run += &format!(" --session-id {id}");
        }
        let (cli, at, command) = (self.cli.clone(), pane.clone(), run.clone());
        cx.spawn(async move |this, cx| {
            let r = (cx.background_executor())
                .spawn(async move {
                    let info = serde_json::json!({"pane_id": at});
                    if !herdr::shell_in_front(&cli.herdr_request("pane.process_info", info)?) {
                        return Err(herdr::Error::new("something else runs in its terminal"));
                    }
                    // Ctrl-U first, as a key: what was left typed at the prompt would run joined to it
                    // (`git staclaude`). Inside `pane run`'s text it's typed as a literal ^U (tried).
                    cli.herdr(&["pane", "send-keys", &at, "ctrl+u"])?;
                    cli.herdr(&["pane", "run", &at, &command]).map(|_| ())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = r {
                    this.starting.remove(&pane);
                    if !auto {
                        this.show(format!("Couldn't start {}: {e}", l.name), true, cx);
                    }
                    return;
                }
                this.start_flags.remove(&pane);
                if starts_claude(&l.command) {
                    this.started_claude.insert(pane.clone());
                }
                let now = format!("Typed {run} into its terminal");
                this.show(now.clone(), false, cx);
                let typed = (this.chat_drafts.get(&pane))
                    .map_or("", |t| t.trim())
                    .to_string();
                let queue = term.filter(|_| !typed.is_empty() && launchers::trusted(&l));
                // A failure says so over the line above, the message kept in the draft.
                if let Some(t) = queue
                    && this.change_queue(|q| q.queues.entry(t).or_default().insert(0, typed), cx)
                {
                    this.chat_drafts.remove(&pane);
                    let then = "your message is first on its TODO list, sent once it's ready";
                    this.show(format!("{now}: {then}"), false, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Types `text` into the chat's agent (the model chip's `/model` and `/effort`).
    pub(crate) fn prompt_agent(&mut self, text: String, cx: &mut Context<Self>) {
        match self.agent_pane() {
            Some(pane) => self.prompt(pane, text, None, cx),
            None => self.show("No agent in this session to send it to".into(), true, cx),
        }
    }

    /// `text` to `pane`'s agent, on herdr's socket (`agent.prompt`: herdr refuses unless the agent is
    /// in front, and sends it as a paste and Enter); a failure is said, and puts a message back in
    /// its draft (`draft`).
    fn prompt(&mut self, pane: String, text: String, back: Option<String>, cx: &mut Context<Self>) {
        // Waiting on a permission prompt, its Enter would answer it: nothing is typed then.
        let shown = (self.herdr.panes.iter()).find(|p| p.pane_id == pane);
        if shown.is_some_and(|p| p.agent_status == "blocked") {
            if let Some(key) = back {
                self.chat_drafts.insert(key, text);
            }
            let why = "It's waiting on a prompt: answer it in its terminal first";
            return self.show(why.into(), true, cx);
        }
        let (cli, sent) = (self.cli.clone(), text.clone());
        cx.spawn(async move |this, cx| {
            let params = serde_json::json!({"target": pane, "text": sent});
            let r = (cx.background_executor())
                .spawn(async move { cli.herdr_request("agent.prompt", params) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = r {
                    if let Some(key) = back {
                        let draft = this.chat_drafts.entry(key).or_default();
                        if draft.is_empty() {
                            *draft = text;
                        }
                    }
                    this.show(format!("Couldn't send it: {e}"), true, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// What the chat of a session with no agent says.
    fn no_agent_yet(&self) -> String {
        if let Some(name) = self.chat_starting() {
            return format!("Starting {name}…");
        }
        if let Some(l) = self.chat_agent() {
            let name = l.name;
            return format!(
                "No agent in this session yet: ↵ starts {name} in its terminal, with what you type"
            );
        }
        let installed = self.agents_installed();
        match installed.first() {
            _ if self.plain_shell().is_none() || self.agent_path.is_none() => {
                "No agent in this session yet".into()
            }
            Some(l) => format!("No agent in this session yet: ⌘K Start {} here starts one", l.name),
            None => "No agent CLI found to start here: install Claude Code, Codex, the Cursor agent or Gemini CLI".into(),
        }
    }

    /// The chat's ⌘K rows, which its chips' menus hold: a plain shell's `Start <name> here` for each
    /// launcher installed (the agent chip), or a Claude's model or effort to switch to (the model
    /// chip, ThinkRail's picker), typed in as `/model` or `/effort`, the one it runs on marked.
    pub(crate) fn chat_palette(&self) -> Vec<(String, Cmd)> {
        if self.plain_shell().is_some() {
            let ls = self.agents_installed();
            // When ↵ starts Claude: its model and effort, for the start (it isn't running to be asked).
            let claude = self.chat_agent().is_some_and(|l| starts_claude(&l.command));
            let picks = (chat::start_rows(self.start_shown().as_ref()).into_iter())
                .filter(|_| claude)
                .map(|(label, flag)| (label, Cmd::StartFlag(flag)));
            let starts =
                (ls.into_iter()).map(|l| (format!("Start {} here", l.name), Cmd::StartAgent(l)));
            return starts.chain(picks).collect();
        }
        if self.chat_pane().and_then(|p| p.agent.as_deref()) != Some("claude") {
            return Vec::new();
        }
        let status = self.chat.as_ref().map(|(_, r)| &r.status);
        let rows = chat::agent_rows(status).into_iter();
        rows.map(|(label, typed)| (label, Cmd::Prompt(typed)))
            .collect()
    }

    /// Herdr names the shown session's agent Claude: one runs there now.
    fn claude_runs(&self) -> bool {
        self.chat_pane()
            .is_some_and(|p| p.agent.as_deref() == Some("claude"))
    }

    /// A running Claude's status for its terminal's header (`header_says`), once its model or effort
    /// is read: before a session's first reply, or without Herdr's Claude hook, there is none to say.
    pub(crate) fn header_status(&self) -> Option<&chat::Status> {
        let claude = self.claude_runs();
        (self.chat.as_ref().map(|(_, r)| &r.status))
            .filter(|s| claude && (s.model.is_some() || s.effort.is_some()))
    }

    /// The shown Claude's model chip in its terminal's header (`terminal_block`): the message box's.
    pub(crate) fn claude_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tip = self.menu.is_none().then_some(SWITCH);
        model_chip(self.header_status(), tip, cx)
    }

    /// The shown session is a Claude's, running or just started by the window: its terminal's tab
    /// is Chat (`chat_tabs`).
    pub(crate) fn claude_shown(&self) -> bool {
        self.claude_runs() || (self.selected.as_ref()).is_some_and(|s| self.is_agent(s))
    }

    pub(crate) fn chat_block(&self, cx: &mut Context<Self>) -> Div {
        let pane = self.chat_pane();
        let claude = pane.is_some_and(|p| p.agent.as_deref() == Some("claude"));
        let status = (self.chat.as_ref())
            .map(|(_, r)| &r.status)
            .filter(|_| claude);
        let header = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .children(self.chat_tabs(false, cx))
            .child(div().flex_1())
            .when(self.tickets.shown, |d| d.child(self.board_tools(true, cx)))
            .when(!self.tickets.shown, |d| {
                d.children(pane.map(|p| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(DIM))
                        .child(p.name())
                }))
            })
            .children(status.and_then(|s| Some(context_meter(s.context?, s.window()))));
        if self.tickets.shown {
            return block(
                header,
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(self.ticket_board(cx)),
            );
        }
        if self.changes.shown {
            return block(header, self.changes_view(cx));
        }
        if self.wiki.shown && self.has_wiki_tab() {
            return block(header, self.wiki_view(cx));
        }
        let says = |t: &str| empty(t).into_any_element();
        // A ticket's conversation doesn't wait for its tab or for Herdr (`chat_session`).
        // A conversation's earlier runs too, while its next round waits to start (#68).
        let known = self.selected_item().is_some_and(|i| i.session.is_some())
            || !self.thread_sessions().is_empty();
        let body: AnyElement = match (pane, &self.chat) {
            (None, _) if !known => says("Pick a session: the chat is its agent"),
            (Some(p), _) if !known && p.agent.is_none() => says(&self.no_agent_yet()),
            (Some(p), _) if !known && p.agent.as_deref() != Some("claude") => {
                says("The chat reads Claude Code's sessions; ↵ still sends to this agent")
            }
            (Some(p), _) if !known && p.agent_session.is_none() => says(
                "Herdr doesn't know this Claude's session: run herdr integration install claude, then start Claude again",
            ),
            (_, None) if self.chat_shown.is_empty() => says("No messages yet"),
            (_, live) => div()
                .id("chat-lines")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.chat_scroll)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .when(live.as_ref().is_some_and(|(_, r)| r.cut), |d| {
                    d.child(
                        div()
                            .text_color(c(DIM))
                            .child("Earlier messages aren't shown"),
                    )
                })
                .children(self.chat_shown.iter().map(|l| {
                    match l.who {
                        Who::You => div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(11.)).text_color(c(LIME)).child("You"))
                            .child(div().text_color(c(BRIGHT)).child(l.text.clone())),
                        Who::Agent => div().text_color(c(FG)).child(l.text.clone()),
                        Who::Tool => div()
                            .font_family(self.font.clone())
                            .text_size(px(11.))
                            .text_color(c(DIM))
                            .truncate()
                            .child(format!("⏺ {}", l.text)),
                        Who::Thinking => div()
                            .text_size(px(12.))
                            .text_color(c(DIM))
                            .child(format!("✻ {}", l.text)),
                        // A run of the conversation starts here (#68).
                        Who::Step => div()
                            .mt(px(6.))
                            .pt(px(6.))
                            .border_t_1()
                            .border_color(c(LINE2))
                            .text_size(px(11.))
                            .text_color(c(DIM))
                            .child(l.text.clone()),
                        // Under the call it is about: red when it stopped it, amber when it asked or warned.
                        Who::Rule => div()
                            .border_l_2()
                            .border_color(c(if l.text.starts_with(chat::STOPPED) {
                                RED
                            } else {
                                AMBER
                            }))
                            .pl(px(8.))
                            .text_size(px(12.))
                            .text_color(c(FG))
                            .child(l.text.clone()),
                    }
                }))
                // Herdr says so from its screen: the transcript gets nothing while a command runs.
                .when(pane.is_some_and(|p| p.agent_status == "working"), |d| {
                    d.child(div().text_color(c(DIM)).child("✻ Working…"))
                })
                // Its permission prompt shows only in its terminal, which isn't drawn beside the chat.
                .when(pane.is_some_and(|p| p.agent_status == "blocked"), |d| {
                    let why = "It's waiting on a prompt: answer it in its terminal";
                    d.child(div().text_color(c(AMBER)).child(why))
                })
                .into_any_element(),
        };
        let typing = self.chat_focused() && self.palette.is_none() && self.settings.is_none();
        let draft = (self.draft_key())
            .and_then(|k| self.chat_drafts.get(&k))
            .map_or("", String::as_str);
        // A plain shell's: the agent ↵ starts there, its menu every installed one.
        let start = self.chat_agent();
        let starting_on = self
            .start_shown()
            .filter(|s| s.model.is_some() || s.effort.is_some());
        // Not over the chip's own menu, which a click leaves the pointer on.
        let tip = |t| self.menu.is_none().then_some(t);
        let closed = self.chat_closed();
        let to = start.as_ref().map_or("the agent", |l| l.name.as_str());
        let does = if start.is_some() {
            "starts it here"
        } else {
            "sends"
        };
        // ThinkRail's message box: a rounded field a step lighter than the chat.
        let input = div()
            .flex_none()
            .mx(px(10.))
            .mb(px(10.))
            .px(px(12.))
            .py(px(10.))
            .bg(c(SIDE))
            .border_1()
            .border_color(if typing { rgba(FOCUS) } else { c(LINE2) })
            .rounded(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .map(|d| match (closed, draft.is_empty(), typing) {
                (Some(says), true, _) => d.text_color(c(DIM)).child(says),
                (None, true, true) => d
                    .text_color(c(DIM))
                    .child(format!("▏Message {to}: ↵ {does}, ⇧↵ new line")),
                (None, true, false) => d.text_color(c(DIM)).child(format!("Message {to}…")),
                (_, false, _) => d
                    .text_color(c(BRIGHT))
                    .child(format!("{draft}{}", if typing { "▏" } else { "" })),
            })
            // ThinkRail's row under what's typed: the model chip (a Claude's) or the agent chip (a
            // plain shell's), and Send on the right.
            .when(
                pane.is_some_and(|p| p.agent.is_some()) || start.is_some(),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .when(claude, |d| d.child(model_chip(status, tip(SWITCH), cx)))
                            .children(start.as_ref().map(|l| match &starting_on {
                                // Claude's: what `claude` starts on, as a running one's.
                                Some(s) if starts_claude(&l.command) => {
                                    model_chip(Some(s), tip(STARTS), cx).into_any_element()
                                }
                                _ => agent_chip(l, tip(PICK), cx).into_any_element(),
                            }))
                            .child(div().flex_1())
                            .child(send_button(start.is_some() || !draft.trim().is_empty(), cx)),
                    )
                },
            );
        block(
            header,
            div().flex().flex_col().flex_1().min_h_0().child(body),
        )
        .child(div().pt(px(4.)).child(input))
    }
}

/// ThinkRail's model chip, in the message box under what's typed and in a Claude's terminal header
/// (`claude_chip`): the model and effort the chat's
/// Claude runs on (none read yet: "Model"), or a plain shell's would start on (`tip` says which);
/// a click opens its menu of the ⌘K rows (switch them, or start it).
fn model_chip(
    status: Option<&chat::Status>,
    tip: Option<&'static str>,
    cx: &mut Context<Desktop>,
) -> impl IntoElement {
    let model = status.and_then(|s| s.model.as_deref());
    let effort = status.and_then(|s| s.effort.as_deref());
    // Its level as bars, ThinkRail's: one per level up to it, of Claude Code's five.
    let level = effort.and_then(|e| chat::EFFORTS.iter().position(|x| *x == e));
    let bars = level.map(|at| {
        div()
            .flex()
            .items_end()
            .gap(px(1.5))
            .children((0..5).map(move |i| {
                let bar = div().w(px(2.5)).h(px(4. + 2. * i as f32)).rounded(px(1.));
                bar.bg(c(if i <= at { LIME } else { LINE2 }))
            }))
    });
    div()
        .id("model-chip")
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|d| d.bg(c(HOVER)))
        .child(icon("icons/agents/claude.svg", 14., FG))
        .child(div().text_color(c(BRIGHT)).child(match model {
            Some(m) => format!("Claude {m}"),
            None => "Model".into(),
        }))
        .children(bars)
        .children(effort.map(|e| {
            let mut letters = e.chars();
            let first = letters.next().map(|f| f.to_uppercase().collect::<String>());
            div()
                .text_color(c(DIM))
                .child(first.unwrap_or_default() + letters.as_str())
        }))
        .child(icon("icons/chevron-down.svg", 12., DIM))
        .when_some(tip, |d, tip| {
            d.tooltip(move |_, cx| cx.new(|_| Tip(tip.into())).into())
        })
        .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
            this.open_menu(menu::On::Agent, e.position(), window, cx)
        }))
}

/// The agent chip of a session with none: the one ↵ starts here; a click opens the menu of each
/// installed one's Start <name> here.
fn agent_chip(
    l: &Launcher,
    tip: Option<&'static str>,
    cx: &mut Context<Desktop>,
) -> impl IntoElement {
    // Its program's logo, as the sidebar's rows have (a robot for one it doesn't know).
    let first = l.command.split_whitespace().next().unwrap_or_default();
    let logo = agent_icon(first.rsplit('/').next());
    div()
        .id("agent-chip")
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|d| d.bg(c(HOVER)))
        .child(icon(logo, 14., FG))
        .child(div().text_color(c(BRIGHT)).child(l.name.clone()))
        .child(icon("icons/chevron-down.svg", 12., DIM))
        .when_some(tip, |d, tip| {
            d.tooltip(move |_, cx| cx.new(|_| Tip(tip.into())).into())
        })
        .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
            this.open_menu(menu::On::Agent, e.position(), window, cx)
        }))
}

/// ThinkRail's Send: does what ↵ does (sends what's typed, or in a plain shell starts the agent
/// chip's agent); dim while it has nothing to do.
fn send_button(ready: bool, cx: &mut Context<Desktop>) -> impl IntoElement {
    div()
        .id("chat-send")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .bg(c(LINE2))
        .text_color(c(if ready { BRIGHT } else { DIM }))
        .when(ready, |d| d.cursor_pointer().hover(|d| d.bg(c(0x3a3a3a))))
        .child("Send")
        .child(div().px(px(4.)).rounded(px(3.)).bg(c(SIDE)).child("↵"))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_chat(cx)))
}

/// ThinkRail's context meter: five cells filling as the last reply's context fills its model's
/// window (amber from 80%), its share in words; the tokens alone when the window isn't known.
fn context_meter(tokens: u64, window: Option<u64>) -> impl IntoElement {
    let exact = format!("{tokens} tokens in context at the last reply");
    let Some(window) = window else {
        let k = format!("{}K tokens", tokens.div_ceil(1000));
        return (div().id("context").text_color(c(DIM)).child(k))
            .tooltip(move |_, cx| cx.new(|_| Tip(exact.clone().into())).into());
    };
    let share = tokens as f64 / window as f64;
    let filled = (share * 5.).ceil() as usize;
    let color = if share >= 0.8 { AMBER } else { LIME };
    div()
        .id("context")
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(c(DIM))
        .child(div().flex().gap(px(2.)).children((0..5).map(|i| {
            let cell = div().w(px(8.)).h(px(5.)).rounded(px(1.)).border_1();
            match i < filled {
                true => cell.bg(c(color)).border_color(c(color)),
                false => cell.border_color(c(LINE2)),
            }
        })))
        .child(chat::context_label(tokens, window))
        .tooltip(move |_, cx| cx.new(|_| Tip(exact.clone().into())).into())
}

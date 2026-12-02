//! The spec, edited in the window (#158; the owner, 2026-11-12: "the spec.md should be editable
//! directly in the program"): a ticket's text, which is its GitHub issue's body (written back with
//! `gh`), or a project's SPEC.md, in a web view's text box laid over the Specs panel. WebKit's box
//! brings undo, spelling, input methods and the Edit menu's copy and paste. A save is refused when
//! the ticket or the file changed since the edit opened: it would write over someone else's words.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    ClickEvent, Context, Div, ParentElement, StatefulInteractiveElement, Styled, Window, canvas,
    div, px,
};
use serde_json::Value;

use crate::dock::Panel;
use crate::{Desktop, LINE2, RED, button, c, web};

/// GitHub's longest issue body, in characters.
const MAX_ISSUE: usize = 65_536;
/// The longest SPEC.md edited here: as much as the panel shows.
const MAX_FILE: u64 = 512 << 10;

/// What an edit writes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// The body of the GitHub issue at `url`, the ticket `key` (what messages name it by).
    Issue { url: String, key: String },
    /// SPEC.md `path` (from the project's folder, as the Specs panel lists it) under `root`.
    File(String, String),
}

impl Target {
    fn name(&self) -> String {
        match self {
            Target::Issue { key, .. } => key.clone(),
            Target::File(_, path) => path.clone(),
        }
    }
}

/// An edit under way. The text box is a web view: its page sends the text on each change, and on
/// Save (`save: true`), so what is written is what the box holds then.
pub struct Edit {
    pub target: Target,
    /// What the ticket or file held when the edit opened; None while it is read.
    base: Option<String>,
    text: String,
    view: Option<Rc<wry::WebView>>,
    /// The page's, and the edit's own: a late answer for an edit cancelled meanwhile is dropped.
    nonce: String,
    /// Shown on the last frame: hidden, it gives the keys back; shown the first time, it takes them.
    shown: bool,
    focused: bool,
    /// Hidden while it had the keys (the palette opened over it, say): it takes them again on
    /// showing.
    had_keys: bool,
    saving: bool,
    /// Why opening or the last save failed.
    failed: Option<String>,
    /// ⌘Q said once that this edit isn't saved: the next one quits.
    quit_warned: bool,
}

impl Edit {
    /// Whether the text differs from what was opened (a text box writes every line end as `\n`).
    fn changed(&self) -> bool {
        (self.base.as_ref()).is_some_and(|b| !same(b, &self.text))
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        if let Some(v) = &self.view {
            web::release(v);
        }
    }
}

/// The same text, line ends aside: GitHub keeps a body typed in the browser with `\r\n`.
fn same(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// Whether `url` is a GitHub issue's: only those are written back. Jira's text is read as plain
/// lines, which written back would lose its formatting; Linear's isn't written yet.
pub fn is_issue(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://github.com/") else {
        return false;
    };
    let name = |s: &str| {
        !s.is_empty() && (s.bytes()).all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    matches!(rest.split('/').collect::<Vec<_>>().as_slice(),
        [owner, repo, "issues", n] if name(owner) && name(repo)
            && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// What `target` holds now. `gh` is the program run for an issue.
pub fn read(target: &Target, gh: &str) -> Result<String, String> {
    match target {
        Target::Issue { url, .. } => {
            let out = crate::board::run(
                gh,
                &["issue", "view", url, "--json", "body"],
                &std::env::temp_dir(),
            )?;
            let v: Value = serde_json::from_str(&out).map_err(|e| format!("gh issue view: {e}"))?;
            v["body"]
                .as_str()
                .map(String::from)
                .ok_or_else(|| "gh issue view: no body in its answer".into())
        }
        Target::File(root, path) => read_file(Path::new(root), path),
    }
}

/// File `path` under `root`, whole: a plain file (a symlink could point anywhere), as UTF-8 (a save
/// would otherwise change bytes nobody typed), and short enough to show.
fn read_file(root: &Path, path: &str) -> Result<String, String> {
    let file = root.join(path);
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    let meta = std::fs::symlink_metadata(&file).map_err(fail)?;
    if !meta.is_file() {
        return Err(format!("{path} isn't a plain file (a link, say)"));
    }
    if meta.len() > MAX_FILE {
        return Err(format!(
            "{path} is longer than 512 KiB: edit it in your editor"
        ));
    }
    let mut bytes = Vec::new();
    (std::fs::File::open(&file).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes)))
        .map_err(fail)?;
    String::from_utf8(bytes).map_err(|_| format!("{path} isn't UTF-8 text"))
}

/// Writes `text` to `target`, if it still holds `base`.
pub fn save(target: &Target, base: &str, text: &str, gh: &str) -> Result<(), String> {
    // A file written with `\r\n` keeps them: the box gave every line end back as `\n`.
    let text = match target {
        Target::File(..) if base.contains("\r\n") => {
            text.replace("\r\n", "\n").replace('\n', "\r\n")
        }
        _ => text.to_string(),
    };
    match target {
        Target::Issue { .. } if text.chars().count() > MAX_ISSUE => {
            return Err(format!("GitHub takes {MAX_ISSUE} characters at most"));
        }
        Target::File(..) if text.len() as u64 > MAX_FILE => {
            return Err("512 KiB at most: the panel shows no more".into());
        }
        _ => {}
    }
    // shortcut: a change landing between this read and the write is written over; GitHub has no
    // conditional edit of a body, and nothing else writes a SPEC.md in the same second yet.
    if read(target, gh)? != base {
        return Err(format!(
            "{} changed since you opened it: copy your text, Cancel, and Edit again",
            target.name()
        ));
    }
    match target {
        Target::Issue { url, .. } => input(gh, &["issue", "edit", url, "--body-file", "-"], &text),
        Target::File(root, path) => {
            let file = Path::new(root).join(path);
            let tmp = file.with_file_name(format!(".SPEC.md.{}.tmp", std::process::id()));
            let fail = |e: std::io::Error| {
                let _ = std::fs::remove_file(&tmp);
                format!("{}: {e}", file.display())
            };
            // Renamed over it: a crash mid-write never leaves half a spec. With its own permissions.
            let mode = std::fs::metadata(&file).map(|m| m.permissions());
            std::fs::write(&tmp, &text).map_err(fail)?;
            if let Ok(mode) = mode {
                std::fs::set_permissions(&tmp, mode).map_err(fail)?;
            }
            std::fs::rename(&tmp, &file).map_err(fail)
        }
    }
}

/// Runs `program` with `text` on its stdin: a body is never part of a command line.
fn input(program: &str, args: &[&str], text: &str) -> Result<(), String> {
    let wrong = |e: std::io::Error| format!("{program}: {e}");
    let mut child = (Command::new(program).args(args))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(wrong)?;
    let wrote = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(text.as_bytes()),
        None => Ok(()),
    };
    let out = child.wait_with_output().map_err(wrong)?;
    if !out.status.success() {
        let why = crate::cli::last_line(&String::from_utf8_lossy(&out.stderr))
            .unwrap_or_else(|| format!("exit {}", out.status));
        return Err(format!("{program} {}: {why}", args[..2].join(" ")));
    }
    // A command that took only part of the text mustn't pass for one that took it all.
    wrote.map_err(|e| format!("{program} didn't take all of the text ({e})"))
}

/// The text box's page: `text` in a box that fills it, in the window's colours and font. The page
/// sends `{n, text}` on each change; `n`, its nonce, tells its messages from a page a dropped link
/// put in its place. `SAVE`, run in it, makes it read-only and sends the text marked `save`.
pub fn page(text: &str, nonce: &str, theme: &Value) -> String {
    // In a script: `<` written out would let a `</script>` in the text end it.
    let js = |v: &Value| v.to_string().replace('<', "\\u003c");
    let css = |k: &str| theme[k].as_str().unwrap_or("inherit").to_string();
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>
html, body {{ margin: 0; height: 100%; background: {bg}; }}
textarea {{ box-sizing: border-box; width: 100%; height: 100%; margin: 0; border: 0; outline: 0;
  resize: none; padding: 8px 10px; background: {bg}; color: {fg}; caret-color: {accent};
  font: 12.5px/1.5 {font}, ui-monospace, Menlo, monospace; }}
</style></head><body><textarea id="t" spellcheck="true"></textarea><script>
const N = {nonce};
const t = document.getElementById("t");
const send = (save) => window.ipc.postMessage(JSON.stringify({{ n: N, text: t.value, save }}));
t.value = {text};
t.setSelectionRange(t.value.length, t.value.length);
t.focus();
t.addEventListener("input", () => send(false));
</script></body></html>"#,
        bg = css("bg"),
        fg = css("fg"),
        accent = css("accent"),
        font = js(&theme["font"]),
        text = js(&Value::from(text)),
        nonce = js(&Value::from(nonce)),
    )
}

/// Run in the page on Save: after every change it already sent, the box's text as it is.
const SAVE: &str = "t.readOnly = true; send(true);";
const UNLOCK: &str = "t.readOnly = false;";

/// The text a message from the page carries and whether it's Save's, if it has the page's `nonce`.
pub fn sent(body: &str, nonce: &str) -> Option<(String, bool)> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("n")?.as_str()? != nonce {
        return None;
    }
    let text = v.get("text")?.as_str()?.to_string();
    Some((text, v.get("save").and_then(Value::as_bool) == Some(true)))
}

impl Desktop {
    /// Edit, on a ticket or a SPEC.md: what it holds is read off the UI thread, then shown in the
    /// text box. Another edit with changes stays until it is saved or cancelled.
    pub(crate) fn edit_spec(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &self.spec_edit {
            if e.target == target {
                return;
            }
            if e.changed() {
                let why = format!("Save or cancel your edit of {} first", e.target.name());
                return self.show(why, true, cx);
            }
        }
        let nonce = match web::nonce() {
            Ok(n) => n,
            Err(why) => return self.show(format!("Couldn't open it: {why}"), true, cx),
        };
        self.spec_edit = Some(Edit {
            target: target.clone(),
            base: None,
            text: String::new(),
            view: None,
            nonce: nonce.clone(),
            shown: false,
            focused: false,
            had_keys: false,
            saving: false,
            failed: None,
            quit_warned: false,
        });
        cx.spawn_in(window, async move |this, cx| {
            let t = target.clone();
            let read = (cx.background_executor())
                .spawn(async move { read(&t, "gh") })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.spec_read(&nonce, read, window, cx)
            });
        })
        .detach();
        cx.notify();
    }

    fn spec_read(
        &mut self,
        nonce: &str,
        read: Result<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = web::theme(&self.font);
        // Cancelled, or another edit opened, meanwhile: dropped.
        let Some(e) = (self.spec_edit.as_mut()).filter(|e| e.nonce == nonce) else {
            return;
        };
        let opened = read.and_then(|text| {
            let (this, acx) = (cx.entity().downgrade(), window.to_async(cx));
            // Handled on the next turn, not inside WebKit's callback.
            let sent = move |body: String| {
                let this = this.clone();
                (acx.spawn(async move |cx| this.update(cx, |this, cx| this.spec_sent(&body, cx))))
                    .detach();
            };
            let view = wry::WebViewBuilder::new()
                .with_html(page(&text, nonce, &theme))
                .with_ipc_handler(move |r| sent(r.into_body()))
                .with_navigation_handler(|url| !url.starts_with("file:"))
                .with_background_color((10, 10, 10, 255))
                .with_visible(false)
                .build_as_child(window)
                .map_err(|e| format!("Couldn't open a web view: {e}"))?;
            Ok((text, view))
        });
        match opened {
            Ok((text, view)) => {
                (e.base, e.text) = (Some(text.clone()), text);
                e.view = Some(Rc::new(view));
            }
            Err(why) => e.failed = Some(format!("Couldn't open it: {why}")),
        }
        cx.notify();
    }

    /// The text box's page sent its text: on each change, or Save's, which writes it.
    fn spec_sent(&mut self, body: &str, cx: &mut Context<Self>) {
        let Some(e) = self.spec_edit.as_mut() else {
            return;
        };
        let Some((text, saving)) = sent(body, &e.nonce) else {
            return;
        };
        // While it saves, the box is read-only: only Save's own message counts.
        if e.saving != saving {
            return;
        }
        let was = e.changed();
        e.text = text;
        if !saving {
            // Each key needn't draw the window again: only Save and Discard changes do.
            if e.changed() != was {
                cx.notify();
            }
            return;
        }
        let Some(base) = e.base.clone().filter(|_| e.changed()) else {
            // Typed back to what it was: nothing to write.
            e.saving = false;
            if let Some(v) = &e.view {
                let _ = v.evaluate_script(UNLOCK);
            }
            return cx.notify();
        };
        let (target, text, nonce) = (e.target.clone(), e.text.clone(), e.nonce.clone());
        cx.spawn(async move |this, cx| {
            let saved = (cx.background_executor())
                .spawn(async move { save(&target, &base, &text, "gh") })
                .await;
            let _ = this.update(cx, |this, cx| this.spec_saved(&nonce, saved, cx));
        })
        .detach();
    }

    /// Save: the page is asked for its text (`SAVE`), which `spec_sent` writes.
    fn save_spec(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.spec_edit.as_mut().filter(|e| e.changed() && !e.saving) else {
            return;
        };
        let Some(v) = &e.view else {
            return;
        };
        (e.saving, e.failed) = (true, None);
        if let Err(why) = v.evaluate_script(SAVE) {
            (e.saving, e.failed) = (false, Some(format!("Couldn't read the text box: {why}")));
        }
        cx.notify();
    }

    fn spec_saved(&mut self, nonce: &str, saved: Result<(), String>, cx: &mut Context<Self>) {
        // Cancelled while it saved: what it said is dropped with it.
        let Some(e) = (self.spec_edit.as_mut()).filter(|e| e.nonce == nonce) else {
            return;
        };
        let Ok(()) = saved.map_err(|why| {
            (e.saving, e.failed) = (false, Some(why));
            if let Some(v) = &e.view {
                let _ = v.evaluate_script(UNLOCK);
            }
        }) else {
            return cx.notify();
        };
        let target = e.target.clone();
        self.spec_edit = None;
        self.refocus = true;
        match &target {
            Target::Issue { key, .. } => {
                self.show(format!("Saved {key} to GitHub"), false, cx);
                // Read again when it shows, even if a read was under way: that one has the old text.
                self.ticket_specs.remove(key);
                self.sync_ticket_spec(true, cx);
            }
            Target::File(root, path) => {
                self.show(format!("Saved {path}"), false, cx);
                let open = (self.specs.as_ref()).is_some_and(|s| {
                    &s.root == root && s.open.as_ref().is_some_and(|(p, _)| p == path)
                });
                if open {
                    self.open_spec(Some(path.clone()), cx);
                }
            }
        }
        cx.notify();
    }

    /// Cancel, also while a save hangs (`gh` has no time limit): one already sent may still land.
    fn cancel_spec_edit(&mut self, cx: &mut Context<Self>) {
        self.spec_edit = None;
        self.refocus = true;
        cx.notify();
    }

    /// Quits, unless an edit with changes would be lost: the first ⌘Q (or Quit) says so, the next
    /// quits. The menu bar panel's Quit and a click on the Edit menu's don't ask.
    pub(crate) fn quit(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = (self.spec_edit.as_mut()).filter(|e| e.changed() && !e.quit_warned) {
            e.quit_warned = true;
            let why = format!(
                "Your edit of {} isn't saved: quit again to drop it",
                e.target.name()
            );
            return self.show(why, true, cx);
        }
        cx.quit();
    }

    /// Whether `target` is being edited (its text box shows in its place).
    pub(crate) fn editing(&self, target: &Target) -> bool {
        self.spec_edit.as_ref().is_some_and(|e| &e.target == target)
    }

    /// Whether the edit's text box is drawn now: the Specs panel shows its ticket or file, and
    /// nothing is over it. The task board takes the dock's place.
    fn spec_edit_shown(&self) -> bool {
        let Some(e) = &self.spec_edit else {
            return false;
        };
        let over = self.palette.is_some() || self.settings.is_some() || self.menu.is_some();
        if over || self.task_board.is_some() || !self.dock.contains(&Panel::Specs) {
            return false;
        }
        match &e.target {
            Target::Issue { url, .. } => {
                (self.spec_ticket()).and_then(|i| i.url.as_ref()) == Some(url)
            }
            Target::File(root, path) => {
                self.spec_ticket().is_none()
                    && self.panel_root().as_ref() == Some(root)
                    && (self.specs.as_ref()).is_some_and(|s| {
                        &s.root == root && s.open.as_ref().is_some_and(|(p, _)| p == path)
                    })
            }
        }
    }

    /// Each frame: the text box shows only where it is drawn. Hidden with the keys, it gives them
    /// back (they would stay with a view nobody sees) and takes them again on showing, as a field
    /// does once a popover over it closes; shown the first time, it takes them.
    pub(crate) fn sync_spec_edit(&mut self) {
        let shown = self.spec_edit_shown();
        let Some(e) = self.spec_edit.as_mut() else {
            return;
        };
        let Some(v) = &e.view else {
            return;
        };
        let _ = v.set_visible(shown);
        if e.shown && !shown {
            e.had_keys = web::has_keys();
            if e.had_keys {
                web::release(v);
            }
        }
        if shown && (!e.focused || e.had_keys) {
            let _ = v.focus();
            (e.focused, e.had_keys) = (true, false);
        }
        e.shown = shown;
    }

    /// Gives the keys back from the text box: only for an explicit move (`focus_block`: a click, a
    /// chord, a session picked), never for a poll's refocus, which would send what you type on to
    /// a run's terminal.
    pub(crate) fn release_spec_keys(&mut self) {
        if let Some(e) = self.spec_edit.as_mut() {
            e.had_keys = false;
            if let Some(v) = &e.view {
                web::release(v);
            }
        }
    }

    /// The Edit button over a ticket or a SPEC.md; none while it is edited.
    pub(crate) fn edit_button(
        &self,
        target: Target,
        cx: &mut Context<Self>,
    ) -> Option<impl gpui::IntoElement> {
        (!self.editing(&target)).then(|| {
            button("spec-edit", "Edit", false, true).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| this.edit_spec(target.clone(), window, cx),
            ))
        })
    }

    /// The edit in the Specs panel: the text box, why it couldn't open or save, then Cancel (Discard
    /// changes, once something changed) and Save.
    pub(crate) fn spec_editor(&self, cx: &mut Context<Self>) -> Option<Div> {
        let e = self.spec_edit.as_ref()?;
        let body = match &e.view {
            Some(v) => {
                let v = v.clone();
                let page = canvas(
                    move |b, window, _| {
                        // A native view isn't clipped: cut to what the panel shows.
                        let mask = window.content_mask().bounds;
                        web::place(&v, b.intersect(&mask));
                    },
                    |_, _, _, _| {},
                );
                (div()
                    .flex_1()
                    .min_h_0()
                    .p(px(1.))
                    .rounded(px(4.))
                    .border_1())
                .border_color(c(LINE2))
                .child(page.size_full())
            }
            None if e.failed.is_none() => crate::empty("Opening…"),
            None => div().flex_1(),
        };
        let cancel = match e.changed() && !e.saving {
            true => "Discard changes",
            false => "Cancel",
        };
        let save = match (&e.target, e.saving) {
            (_, true) => "Saving…",
            (Target::Issue { .. }, false) => "Save to GitHub",
            (Target::File(..), false) => "Save file",
        };
        let can = e.view.is_some() && e.changed() && !e.saving;
        let buttons = (div().flex().flex_none().justify_end().gap(px(8.)))
            .child(
                button("spec-cancel", cancel, false, true)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_spec_edit(cx))),
            )
            .child(button("spec-save", save, true, can).when(can, |b| {
                b.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_spec(cx)))
            }));
        Some(
            (div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(px(8.))
                .p(px(10.)))
            .child(body)
            .children((e.failed.clone()).map(|why| div().text_color(c(RED)).child(why)))
            .child(buttons),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_github_issue_s_link_is_written_back() {
        assert!(is_issue("https://github.com/pitis/blockodile/issues/158"));
        assert!(is_issue("https://github.com/a-b/c.d_e/issues/1"));
        for no in [
            "https://github.com/pitis/blockodile/pull/158",
            "http://github.com/pitis/blockodile/issues/158",
            "https://github.com.evil/pitis/blockodile/issues/158",
            "https://github.com/pitis/blockodile/issues/158/x",
            "https://github.com/pitis/blockodile/issues/158#issuecomment-1",
            "https://github.com/pitis/blockodile/issues/",
            "https://github.com//blockodile/issues/1",
            "https://acme.atlassian.net/browse/AB-1",
        ] {
            assert!(!is_issue(no), "{no}");
        }
    }

    #[test]
    fn line_ends_aside_the_text_is_the_same() {
        assert!(same("a\r\nb\n", "a\nb\n"));
        assert!(!same("a\nb", "a\nb\n"));
    }

    #[test]
    fn the_page_holds_the_text_as_data_and_only_its_own_messages_count() {
        let theme = json!({"bg": "#0a0a0a", "fg": "#d4d4d4", "accent": "#a3e635", "font": "Menlo"});
        let text = "a </script><script>alert(1)</script> \"b\"\n<!-- c ü 🐊";
        let p = page(text, "n1", &theme);
        assert_eq!(p.matches("</script>").count(), 1, "only the page's own");
        assert!(!p.contains("<!-- c"));
        // What the box starts with is the text, exactly.
        let lit = (p.split("t.value = ").nth(1))
            .and_then(|r| r.split(";\n").next())
            .unwrap();
        assert_eq!(serde_json::from_str::<String>(lit).unwrap(), text);
        assert!(p.contains(r#"const N = "n1";"#));
        let ok = |save| Some(("x\ny".to_string(), save));
        assert_eq!(
            sent(r#"{"n":"n1","text":"x\ny","save":false}"#, "n1"),
            ok(false)
        );
        assert_eq!(
            sent(r#"{"n":"n1","text":"x\ny","save":true}"#, "n1"),
            ok(true)
        );
        assert_eq!(sent(r#"{"n":"n1","text":"x\ny"}"#, "n1"), ok(false));
        assert_eq!(sent(r#"{"n":"n2","text":"x","save":true}"#, "n1"), None);
        assert_eq!(sent(r#"{"text":"x"}"#, "n1"), None);
        assert_eq!(sent(r#"{"n":"n1"}"#, "n1"), None);
        assert_eq!(sent("not json", "n1"), None);
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("spec-edit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_spec_md_is_saved_only_over_what_was_opened() {
        let d = dir("file");
        std::fs::create_dir_all(d.join("api")).unwrap();
        std::fs::write(d.join("api/SPEC.md"), "# old\n").unwrap();
        let t = Target::File(d.display().to_string(), "api/SPEC.md".into());
        let base = read(&t, "gh").unwrap();
        assert_eq!(base, "# old\n");
        save(&t, &base, "# new\n", "gh").unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("api/SPEC.md")).unwrap(),
            "# new\n"
        );
        // Changed by someone else since: not written over.
        let why = save(&t, &base, "# mine\n", "gh").unwrap_err();
        assert!(why.contains("changed since you opened it"), "{why}");
        assert_eq!(
            std::fs::read_to_string(d.join("api/SPEC.md")).unwrap(),
            "# new\n"
        );
        // No temporary file is left beside it.
        let left: Vec<_> = std::fs::read_dir(d.join("api"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(left.len(), 1);
        assert!(save(&t, "# new\n", &"x".repeat(513 << 10), "gh").is_err());
        // One written with `\r\n` keeps them, though the box gives them back as `\n`.
        std::fs::write(d.join("api/SPEC.md"), "# a\r\nb\r\n").unwrap();
        save(&t, "# a\r\nb\r\n", "# a\nb\nc\n", "gh").unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("api/SPEC.md")).unwrap(),
            "# a\r\nb\r\nc\r\n"
        );
    }

    #[test]
    fn a_spec_md_that_isn_t_plain_utf_8_text_isn_t_opened() {
        let d = dir("odd");
        std::fs::write(d.join("bin.md"), [0xff, 0xfe, b'a']).unwrap();
        let root = d.display().to_string();
        let why = read(&Target::File(root.clone(), "bin.md".into()), "gh").unwrap_err();
        assert!(why.contains("isn't UTF-8"), "{why}");
        std::os::unix::fs::symlink("/etc/hosts", d.join("SPEC.md")).unwrap();
        let why = read(&Target::File(root.clone(), "SPEC.md".into()), "gh").unwrap_err();
        assert!(why.contains("isn't a plain file"), "{why}");
        std::fs::write(d.join("big.md"), "x".repeat(513 << 10)).unwrap();
        let why = read(&Target::File(root, "big.md".into()), "gh").unwrap_err();
        assert!(why.contains("longer than 512 KiB"), "{why}");
    }

    /// A `gh` that answers `issue view` with `body.json` and keeps what `issue edit` was given; with
    /// a `fail` file beside it, the edit is refused.
    fn fake_gh(d: &Path) -> String {
        let gh = d.join("gh");
        let script = format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n\"issue view\") cat '{0}/body.json' ;;\n\"issue edit\") echo \"$@\" > '{0}/args'; cat > '{0}/written'\n  [ -f '{0}/fail' ] && {{ echo 'HTTP 403: no' >&2; exit 1; }} ;;\nesac\nexit 0\n",
            d.display()
        );
        std::fs::write(&gh, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        gh.display().to_string()
    }

    #[test]
    fn a_ticket_s_body_is_written_on_stdin_and_only_over_what_was_opened() {
        let d = dir("issue");
        let gh = fake_gh(&d);
        let url = "https://github.com/o/r/issues/7";
        let t = Target::Issue {
            url: url.into(),
            key: "o/r#7".into(),
        };
        std::fs::write(d.join("body.json"), r#"{"body":"Old\r\ntext"}"#).unwrap();
        let base = read(&t, &gh).unwrap();
        assert_eq!(base, "Old\r\ntext");
        save(&t, &base, "New\ntext; $(rm -rf /)", &gh).unwrap();
        let args = std::fs::read_to_string(d.join("args")).unwrap();
        assert_eq!(args.trim(), format!("issue edit {url} --body-file -"));
        let written = std::fs::read_to_string(d.join("written")).unwrap();
        assert_eq!(written, "New\ntext; $(rm -rf /)");
        // Edited on GitHub since: not written over, and the ticket is named.
        std::fs::remove_file(d.join("written")).unwrap();
        std::fs::write(d.join("body.json"), r#"{"body":"Theirs"}"#).unwrap();
        let why = save(&t, &base, "Mine", &gh).unwrap_err();
        assert!(
            why.starts_with("o/r#7 changed since you opened it"),
            "{why}"
        );
        assert!(!d.join("written").exists());
        assert!(save(&t, "Theirs", &"x".repeat(MAX_ISSUE + 1), &gh).is_err());
        // The edit refused: gh's own words, and no "saved".
        std::fs::write(d.join("fail"), "").unwrap();
        let why = save(&t, "Theirs", "Mine", &gh).unwrap_err();
        assert_eq!(why, format!("{gh} issue edit: HTTP 403: no"));
    }
}

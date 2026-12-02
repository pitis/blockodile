//! Web modules, as blockodile.dev documents them (/docs/modules/web-modules, /docs/modules/sdk):
//! the module's HTML file in an iframe with `sandbox="allow-scripts"` loaded through `srcdoc` (an
//! opaque origin: no relative assets), `window.blockodile` injected before the module's own code.
//! The iframe sits in a host page of ours, in a WKWebView (wry) laid over the block. The SDK posts
//! to the host page, which passes on what its frame sent over wry's IPC; the window answers by
//! script. The nonce every message carries is the guard, not the host page: WebKit gives every
//! frame `webkit.messageHandlers.ipc` (wry's `window.ipc` is only a wrapper), so a frame the module
//! embeds, or a page its frame was sent to (a link), can post directly, but doesn't know it. The
//! answers go back on a channel the module's page opened with the nonce, so such a page gets none.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::SystemTime;

use gpui::{Bounds, Keystroke, Modifiers, Pixels};
use serde_json::{Value, json};

pub struct Web {
    pub view: Rc<wry::WebView>,
    nonce: String,
    file: PathBuf,
    /// The file's modified time when it was loaded: an edit reloads it (the docs' "an edit shows up").
    stamp: Option<SystemTime>,
    /// The context onContext was last sent.
    pub sent: Value,
}

impl Web {
    /// Module page `file` over `window`, hidden until its block is drawn; `sent` gets what its page
    /// posts.
    pub fn open(
        window: &gpui::Window,
        file: PathBuf,
        theme: &Value,
        sent: impl Fn(String) + 'static,
    ) -> Result<Web, String> {
        let html = read(&file)?;
        let nonce = nonce()?;
        // A dropped file is refused; a dropped link replaces the host page (`home` until `refresh`).
        let view = wry::WebViewBuilder::new()
            .with_html(host(&html, &nonce, theme))
            .with_ipc_handler(move |r| sent(r.into_body()))
            .with_navigation_handler(|url| !url.starts_with("file:"))
            .with_background_color((10, 10, 10, 255))
            .with_visible(false)
            .build_as_child(window)
            .map_err(|e| format!("Couldn't open a web view: {e}"))?;
        Ok(Web {
            view: Rc::new(view),
            nonce,
            stamp: stamp(&file),
            file,
            sent: Value::Null,
        })
    }

    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    /// Posts `m` to the module's page. The page checks the nonce first: one a dropped link put in
    /// the host page's place hasn't got it, nor has the page a reload is replacing (WebKit may still
    /// run a script there after the URL already reads the new one).
    pub fn send(&self, m: &Value) {
        let n = Value::from(self.nonce.as_str());
        // Best effort: a page still loading has no channel yet, and a module asks for `ctx` itself.
        let _ = self
            .view
            .evaluate_script(&format!("N === {n} && deliver({m})"));
    }

    /// Whether the host page is shown: it loads as about:blank (no base URL). Not wry's `url()`: it
    /// panics on the nil URL a view has once its web process died.
    fn home(&self) -> bool {
        use wry::WebViewExtMacOS;
        // SAFETY: a property read on the main thread, where gpui and the view live.
        let url = unsafe { self.view.webview().URL() };
        (url.and_then(|u| u.absoluteString())).is_some_and(|s| s.to_string() == "about:blank")
    }

    /// Gives the keys back to gpui's view, and drops what WebKit could undo: it keeps a text field's
    /// edits on the window's undo manager, where the menu's Undo would reach them from a terminal.
    pub fn release_keys(&self) {
        release(&self.view);
    }

    /// Loads the file again if it was edited since, if a dropped link replaced the host page (WebKit
    /// can't refuse a link's drop alone, and refusing all drops breaks a module's own drag), or if
    /// its web process died; an unreadable file leaves the page as it is. The new page gets a new
    /// nonce: an answer to the old page's call can't settle one of its own.
    pub fn refresh(&mut self, theme: &Value) {
        let now = stamp(&self.file);
        if now == self.stamp && self.home() {
            return;
        }
        if let (Ok(html), Ok(nonce)) = (read(&self.file), nonce()) {
            (self.stamp, self.nonce, self.sent) = (now, nonce, Value::Null);
            let _ = self.view.load_html(&host(&html, &self.nonce, theme));
        }
    }
}

impl Drop for Web {
    /// A web view that has the keys leaves them with the window, not with gpui's view: give them back.
    fn drop(&mut self) {
        self.release_keys();
    }
}

/// `Web::release_keys` for any web view: a web module's, or the Specs panel's text box
/// (`spec_edit.rs`).
pub fn release(view: &wry::WebView) {
    use wry::WebViewExtMacOS;
    let _ = view.focus_parent();
    // Asked of the view: wry's `ns_window()` panics once it has no window.
    if let Some(undo) = view.webview().undoManager() {
        undo.removeAllActions();
    }
}

/// The web view over `b`, in the window's points.
pub fn place(view: &wry::WebView, b: Bounds<Pixels>) {
    let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
    // Cut to the grid's area, a block outside it has no size left.
    let (w, h) = (
        f32::from(b.size.width).max(0.),
        f32::from(b.size.height).max(0.),
    );
    let _ = view.set_bounds(wry::Rect {
        position: wry::dpi::LogicalPosition::new(x, y).into(),
        size: wry::dpi::LogicalSize::new(w, h).into(),
    });
}

/// The Dock's icon: Blockodile's crocodile on a dark tile, made by `assets/dock-icon.swift` from
/// `docs/branding/blockodile/blockodile-head.svg`. A binary run outside an app bundle has none of its own.
pub fn dock_icon() {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let mtm = MainThreadMarker::new().expect("gpui runs on the main thread");
    let data = NSData::with_bytes(include_bytes!("../assets/blockodile-512.png"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        // SAFETY: an image, never None.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

/// The menu bar. WebKit has no shortcuts of its own for a text field's copy, paste, select all or
/// undo: it takes them from the Edit menu's actions, sent to the focused view. gpui is offered each
/// key first, so a chord the window binds wins. While gpui's view has the keys, Cut, Copy, Paste and
/// Select All go to gpui, which answers off (`NoAction`, below), and Undo and Redo find nothing
/// (`release_keys`).
pub fn menu_bar(cx: &gpui::App) {
    use objc2::{MainThreadMarker, MainThreadOnly, sel};
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
    use objc2_foundation::NSString;
    let mtm = MainThreadMarker::new().expect("gpui runs on the main thread");
    // gpui's app delegate takes those four (all six with no key window), and reads an item's tag as
    // an index into the actions of menus set through gpui. On an index with no action, gpui 0.2.2
    // locks its state again while still holding it: a deadlock, the window frozen for good, hit
    // while typing (AppKit checks the items as it matches a key to the menu's shortcuts). Our items
    // keep AppKit's default tag 0, and gpui numbers actions from 0 as it gets them and never drops
    // one: this stays the first menu gpui is given. Nothing handles `NoAction`, so each answers off.
    // Only gpui's action list stays: our bar replaces its menu below.
    let off = gpui::MenuItem::action("", gpui::NoAction);
    cx.set_menus(vec![gpui::Menu {
        name: "".into(),
        items: vec![off],
    }]);
    let bar = NSMenu::new(mtm);
    for (title, items) in [
        (
            "Blockodile",
            &[("Quit Blockodile", sel!(terminate:), "q")][..],
        ),
        (
            "Edit",
            &[
                ("Undo", sel!(undo:), "z"),
                // A capital: with Shift.
                ("Redo", sel!(redo:), "Z"),
                ("Cut", sel!(cut:), "x"),
                ("Copy", sel!(copy:), "c"),
                ("Paste", sel!(paste:), "v"),
                ("Select All", sel!(selectAll:), "a"),
            ],
        ),
    ] {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for (name, action, key) in items {
            let (name, key) = (NSString::from_str(name), NSString::from_str(key));
            // SAFETY: AppKit's own responder actions, sent to whichever responder takes them.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &name,
                    Some(*action),
                    &key,
                )
            };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}

/// Whether a web view has the keys (AppKit's first responder), whatever gpui's focus says: a click in
/// a page without the SDK (one a module embeds, or was sent to by a link) doesn't tell the window.
pub fn has_keys() -> bool {
    use objc2::MainThreadMarker;
    use objc2::runtime::{AnyClass, NSObjectProtocol};
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let window = objc2_app_kit::NSApplication::sharedApplication(mtm).keyWindow();
    let first = window.and_then(|w| w.firstResponder());
    (first.zip(AnyClass::get(c"WKWebView"))).is_some_and(|(r, web)| r.isKindOfClass(web))
}

fn read(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

fn stamp(file: &Path) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

pub fn nonce() -> Result<String, String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    (std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)))
        .map_err(|e| format!("/dev/urandom: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// `blockodile.theme`: the window's own colours (`main.rs`), so a module that uses them looks
/// native, and its font.
pub fn theme(font: &str) -> Value {
    let hex = |c: u32| format!("#{c:06x}");
    use crate::{AMBER, BG, BLUE, BRIGHT, DIM, FG, LIME, LINE, PANEL, RED};
    json!({
        "bg": hex(BG), "panel": hex(PANEL), "line": hex(LINE), "fg": hex(FG), "bright": hex(BRIGHT),
        "dim": hex(DIM), "accent": hex(LIME), "amber": hex(AMBER), "red": hex(RED),
        "blue": hex(BLUE), "font": font,
    })
}

/// The host page: `html` with the SDK put before its code (after its doctype: a script before it
/// would put the page in quirks mode) as the srcdoc of the sandboxed frame.
pub fn host(html: &str, nonce: &str, theme: &Value) -> String {
    let lead = |c: char| c.is_whitespace() || c == '\u{feff}';
    let start = html.len() - html.trim_start_matches(lead).len();
    let doctype = html[start..]
        .get(..9)
        .is_some_and(|d| d.eq_ignore_ascii_case("<!doctype"));
    let at = match html[start..].find('>') {
        Some(i) if doctype => start + i + 1,
        _ => 0,
    };
    let sdk = SDK
        .replace("NONCE", &Value::from(nonce).to_string())
        .replace("THEME", &theme.to_string());
    let doc = format!("{}<script>{sdk}</script>{}", &html[..at], &html[at..]);
    // JSON in a script, with no `<` left in it: nothing in the module's HTML can end the script.
    let srcdoc = Value::from(doc).to_string().replace('<', "\\u003c");
    // The nonce first: the module's HTML is the user's, "NONCE" in it stays as written.
    (HOST.replace("NONCE", &Value::from(nonce).to_string())).replace("SRCDOC", &srcdoc)
}

const HOST: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
html,body{margin:0;height:100%;overflow:hidden;background:#0a0a0a}
iframe{display:block;border:0;width:100%;height:100%}
</style></head><body><iframe sandbox="allow-scripts"></iframe><script>
const frame = document.querySelector("iframe"), N = NONCE;
let port = null;
addEventListener("message", (e) => {
  if (e.source !== frame.contentWindow) return;
  if (typeof e.data === "string") window.ipc.postMessage(e.data);
  // The module's page, from the nonce it knows: its end of the channel the window answers on.
  else if (e.data?.hello === N && e.ports[0]) port = e.ports[0];
});
function deliver(m) { port?.postMessage(m); }
frame.srcdoc = SRCDOC;
</script></body></html>"#;

/// `window.blockodile`, as the docs give it; `run` is a call too, so it can fail. Chords with Alt and
/// Ctrl or Cmd (the block-tiling family) go to the window, every other key stays the module's.
const SDK: &str = r#"(() => {
  const N = NONCE, theme = Object.freeze(THEME);
  let seq = 0;
  const waiting = new Map(), onContext = [], onCommand = [];
  const post = (m) => parent.postMessage(JSON.stringify({ ...m, n: N }), "*");
  const ch = new MessageChannel();
  const call = (method, params) => new Promise((ok, fail) => {
    const id = ++seq;
    waiting.set(id, [ok, fail]);
    post({ id, method, params: params ?? {} });
  });
  ch.port1.onmessage = (e) => {
    const m = e.data;
    if (!m) return;
    if (waiting.has(m.id)) {
      const [ok, fail] = waiting.get(m.id);
      waiting.delete(m.id);
      "error" in m ? fail(new Error(m.error)) : ok(m.result);
    } else if (m.context) onContext.forEach((f) => f(m.context));
  };
  parent.postMessage({ hello: N }, "*", [ch.port2]);
  const named = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down",
    Backspace: "backspace", Escape: "escape", Space: "space", Comma: ",", Equal: "=", Enter: "enter" };
  addEventListener("keydown", (e) => {
    if (!e.altKey || !(e.ctrlKey || e.metaKey)) return;
    const c = e.code;
    const key = c.startsWith("Key") ? c.slice(3).toLowerCase() : c.startsWith("Digit") ? c.slice(5) : named[c];
    if (!key) return;
    e.preventDefault();
    e.stopPropagation();
    post({ key, ctrl: e.ctrlKey, alt: true, shift: e.shiftKey, meta: e.metaKey });
  }, true);
  addEventListener("pointerdown", () => post({ focus: true }), true);
  const api = Object.freeze({
    call,
    run: (id, extra) => call("run", { id, extra }),
    onContext: (f) => { onContext.push(f); },
    onCommand: (f) => { onCommand.push(f); },
    theme,
  });
  Object.defineProperty(window, "blockodile", { value: api });
  Object.defineProperty(window, "crocofile", { value: api });
})();"#;

/// What a module sent.
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// `blockodile.call(method, params)`, answered under `id`.
    Call {
        id: u64,
        method: String,
        params: Value,
    },
    /// A chord of the block-tiling family, pressed in the module.
    Key(Keystroke),
    /// A click in the module: its block takes the focus.
    Focus,
}

/// A message from the page, if it carries the page's `nonce` and is one the SDK sends.
pub fn sent(body: &str, nonce: &str) -> Option<Sent> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("n")?.as_str()? != nonce {
        return None;
    }
    if let Some(id) = v.get("id").and_then(Value::as_u64) {
        let method = v.get("method")?.as_str()?.to_string();
        let params = v.get("params").cloned().unwrap_or(Value::Null);
        return Some(Sent::Call { id, method, params });
    }
    if v.get("focus").is_some() {
        return Some(Sent::Focus);
    }
    let key = v.get("key")?.as_str()?;
    let on = |m: &str| v.get(m).and_then(Value::as_bool).unwrap_or(false);
    let named = [
        "left",
        "right",
        "up",
        "down",
        "backspace",
        "escape",
        "space",
        ",",
        "=",
        "enter",
    ];
    let one = key.len() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let family = on("alt") && (on("ctrl") || on("meta"));
    (family && (one || named.contains(&key))).then(|| {
        Sent::Key(Keystroke {
            modifiers: Modifiers {
                control: on("ctrl"),
                alt: true,
                shift: on("shift"),
                platform: on("meta"),
                function: false,
            },
            key: key.into(),
            key_char: None,
        })
    })
}

/// The answer to call `id`, as the SDK reads it.
pub fn reply(id: u64, r: Result<Value, String>) -> Value {
    match r {
        Ok(v) => json!({"id": id, "result": v}),
        Err(e) => json!({"id": id, "error": e}),
    }
}

/// What `call(method, params)` answers, `ctx` being the session's context (its `cwd` is where
/// relative paths and commands start). Blocks: `shell.run` waits for its command (the docs: for
/// short ones). No path is fenced: a module runs commands already, with the user's rights.
pub fn answer(method: &str, params: &Value, ctx: &Value) -> Result<Value, String> {
    let cwd = Path::new(ctx["cwd"].as_str().unwrap_or("/"));
    let arg = |k: &str| {
        (params.get(k).and_then(Value::as_str)).ok_or_else(|| format!("{method}: no {k}"))
    };
    let failed = |p: &str, e: std::io::Error| format!("{method} {p}: {e}");
    match method {
        "ctx" => Ok(ctx.clone()),
        "fs.list" => {
            let p = arg("path")?;
            list(&cwd.join(p)).map_err(|e| failed(p, e))
        }
        "fs.read" => {
            let p = arg("path")?;
            (std::fs::read_to_string(cwd.join(p)).map(Value::String)).map_err(|e| failed(p, e))
        }
        "fs.write" => {
            let p = arg("path")?;
            (std::fs::write(cwd.join(p), arg("content")?).map(|()| Value::Null))
                .map_err(|e| failed(p, e))
        }
        // shortcut: no timeout, as the docs' (short commands only): one left running holds its thread
        // and never answers; a command module is the place for it.
        "shell.run" => {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let out = Command::new(shell)
                .args(["-lc", arg("command")?])
                .current_dir(cwd)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| format!("shell.run: {e}"))?;
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            Ok(json!({
                // Killed by a signal: no code.
                "code": out.status.code().unwrap_or(-1),
                "stdout": text(&out.stdout),
                "stderr": text(&out.stderr),
            }))
        }
        _ => Err(format!("no method {method}")),
    }
}

/// `fs.list`: folders first, then by name whatever its case.
fn list(dir: &Path) -> std::io::Result<Value> {
    let mut items: Vec<(bool, String, u64)> = (std::fs::read_dir(dir)?.flatten())
        .map(|e| {
            let size = e.metadata().map_or(0, |m| m.len());
            (
                e.path().is_dir(),
                e.file_name().to_string_lossy().into_owned(),
                size,
            )
        })
        .collect();
    items.sort_by(|a, b| (b.0.cmp(&a.0)).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    let items: Vec<Value> = (items.into_iter())
        .map(|(dir, name, size)| json!({"name": name, "dir": dir, "size": size}))
        .collect();
    // `components` drops a `.` (the docs list "."), so a module can go up by cutting the last name.
    let path: PathBuf = dir.components().collect();
    Ok(json!({"path": path, "items": items}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_page_knows_the_nonce_and_a_module_s_own_nonce_text_is_kept() {
        let page = host("<p>NONCE</p>", "abc", &theme("Menlo"));
        assert!(page.contains(r#"N = "abc";"#), "the channel's check");
        let srcdoc = page.split("frame.srcdoc = ").nth(1).unwrap();
        let doc: String =
            serde_json::from_str(srcdoc.split(";\n</script>").next().unwrap()).unwrap();
        assert!(doc.ends_with("<p>NONCE</p>"), "{doc}");
    }

    #[test]
    fn the_sdk_goes_before_the_module_s_code_and_nothing_in_it_ends_the_host_s_script() {
        let theme = theme("Menlo");
        let html = "<!DOCTYPE html><html><body><script>x()</script></body></html>";
        let page = host(html, "abc", &theme);
        let srcdoc = page.split("frame.srcdoc = ").nth(1).unwrap();
        let srcdoc = srcdoc.split(";\n</script>").next().unwrap();
        assert!(!srcdoc.contains('<'), "no tag in the JSON: {srcdoc}");
        let doc: String = serde_json::from_str(srcdoc).unwrap();
        assert!(
            doc.starts_with("<!DOCTYPE html><script>(() => {"),
            "after the doctype: {doc}"
        );
        assert!(
            doc.contains(r#"const N = "abc""#)
                && doc.ends_with("<script>x()</script></body></html>")
        );
        assert!(doc.contains(r##""accent":"#b4ee35""##), "the window's lime");
        let bom = host("\u{feff}<!doctype html><p>hi</p>", "abc", &theme);
        let after = "\u{feff}\\u003c!doctype html>\\u003cscript>";
        assert!(bom.contains(after), "after a BOM's doctype too");
        let bare = host("  <p>hi</p>", "abc", &theme);
        let doc: String = serde_json::from_str(
            bare.split("frame.srcdoc = ")
                .nth(1)
                .unwrap()
                .split(";\n</script>")
                .next()
                .unwrap(),
        )
        .unwrap();
        assert!(
            doc.starts_with("<script>") && doc.ends_with("  <p>hi</p>"),
            "{doc}"
        );
    }

    #[test]
    fn only_messages_with_the_page_s_nonce_and_the_tiling_family_s_chords_count() {
        let call = r#"{"n": "abc", "id": 3, "method": "fs.read", "params": {"path": "a"}}"#;
        assert_eq!(
            sent(call, "abc"),
            Some(Sent::Call {
                id: 3,
                method: "fs.read".into(),
                params: json!({"path": "a"}),
            })
        );
        assert_eq!(
            sent(call, "abd"),
            None,
            "another nonce: a page the frame was sent to"
        );
        assert_eq!(sent(&call.replace(r#""n": "abc", "#, ""), "abc"), None);
        assert_eq!(
            sent(r#"{"n": "abc", "focus": true}"#, "abc"),
            Some(Sent::Focus)
        );
        let key =
            |k: &str, mods: &str| sent(&format!(r#"{{"n": "abc", "key": "{k}", {mods}}}"#), "abc");
        let Some(Sent::Key(k)) = key("left", r#""ctrl": true, "alt": true"#) else {
            panic!("⌃⌥←")
        };
        assert_eq!(k, Keystroke::parse("ctrl-alt-left").unwrap());
        let Some(Sent::Key(k)) = key("f", r#""meta": true, "alt": true, "shift": true"#) else {
            panic!("⌘⌥⇧F")
        };
        assert_eq!(k, Keystroke::parse("cmd-alt-shift-f").unwrap());
        assert_eq!(
            key("f", r#""ctrl": true"#),
            None,
            "no Alt: the module's own key"
        );
        assert_eq!(key("q", r#""alt": true"#), None, "Alt alone too");
        assert_eq!(
            key("F1", r#""ctrl": true, "alt": true"#),
            None,
            "a key the SDK doesn't send"
        );
        assert_eq!(sent("not json", "abc"), None);
    }

    #[test]
    fn calls_answer_as_the_docs_say() {
        let d = std::env::temp_dir().join(format!("bk-web-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("Docs")).unwrap();
        std::fs::write(d.join("b.txt"), "bee").unwrap();
        std::fs::write(d.join("A.md"), "a").unwrap();
        let ctx = json!({"cwd": d, "home": "/h", "paneId": "w1:p1", "agentStatus": "idle"});
        let ask = |m: &str, p: Value| answer(m, &p, &ctx);
        assert_eq!(ask("ctx", json!({})), Ok(ctx.clone()));
        let names: Vec<(String, bool)> = ask("fs.list", json!({"path": "."})).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["name"].as_str().unwrap().into(),
                    i["dir"].as_bool().unwrap(),
                )
            })
            .collect();
        let want = [
            ("Docs", true),
            ("src", true),
            ("A.md", false),
            ("b.txt", false),
        ];
        assert_eq!(
            names,
            want.map(|(n, d)| (n.to_string(), d)),
            "folders first, any case"
        );
        let listed = ask("fs.list", json!({"path": "./src/"})).unwrap();
        assert_eq!(
            listed["path"],
            json!(d.join("src")),
            "no `.` or trailing slash"
        );
        assert_eq!(ask("fs.read", json!({"path": "b.txt"})), Ok(json!("bee")));
        let abs = d.join("src/new.txt");
        assert_eq!(
            ask("fs.write", json!({"path": abs, "content": "new"})),
            Ok(Value::Null)
        );
        assert_eq!(
            std::fs::read_to_string(&abs).unwrap(),
            "new",
            "an absolute path as given"
        );
        let r = ask(
            "shell.run",
            json!({"command": "cat b.txt; echo no >&2; exit 3"}),
        )
        .unwrap();
        // A login profile may print first.
        let ends = |k: &str, with: &str| r[k].as_str().is_some_and(|o| o.ends_with(with));
        assert!(
            r["code"] == 3 && ends("stdout", "bee") && ends("stderr", "no\n"),
            "{r}"
        );
        assert!(
            ask("fs.read", json!({"path": "gone"}))
                .unwrap_err()
                .starts_with("fs.read gone: ")
        );
        assert_eq!(ask("fs.read", json!({})), Err("fs.read: no path".into()));
        assert_eq!(ask("os.exec", json!({})), Err("no method os.exec".into()));
        assert_eq!(reply(2, Err("x".into())), json!({"id": 2, "error": "x"}));
        std::fs::remove_dir_all(&d).unwrap();
    }
}

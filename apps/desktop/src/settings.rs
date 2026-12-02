//! settings.json, as blockodile.dev documents it (/docs/keyboard/shortcuts):
//! `~/.config/blockodile/settings.json` (or `BLOCKODILE_SETTINGS`), read when the window opens:
//!
//! ```json
//! {"version": 1, "overlayModifier": "both", "keybindings": {"palette.open": "mod+k", "pane.rename": null}}
//! ```
//!
//! `overlayModifier` (`cmd`, `ctrl` or `both`, the default on a Mac) is what `mod` means in every
//! chord. `keybindings` maps a command id to a chord, or to null to unbind it; unknown ids are left
//! alone. Chords are tokens joined by `+`: `mod`; `cmd`, `ctrl`, `alt`, `shift` (`super`, `meta` and
//! `win` are cmd); the named keys `escape`, `comma`, `backspace`, `space`; else one key, any case
//! (`k`, `1`, `arrowleft`). The docs name `palette.open`, `pane.close`, `pane.rename` and
//! `add:<module>`; the window's other ids follow their style. Chords work while a terminal has the
//! keys: it passes bound ones to the window.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::Keystroke;

use crate::GridKey;
use crate::grid::Dir;

/// What a chord does.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Palette,
    Settings,
    Grid(GridKey),
    NewTerminal,
    NewProject,
    /// The tracker's board (the chat block's Board tab).
    TeamBoard,
    /// The docs' task board (`board.rs`).
    Tasks(BoardKey),
    /// Opens or closes a right-hand dock panel (`dock.rs`).
    Panel(crate::dock::Panel),
    /// Queue a task for the agent (the TODO list's line).
    Queue,
    /// Hide or show the sidebar.
    Sidebar,
    /// The next (true) or previous project's first session.
    Project(bool),
    /// Close the selected session (it asks first: the palette opens on it, and ↵ twice closes).
    CloseSession,
    /// Rename the selected session: its row becomes the field.
    Rename,
    /// Move the selected session (true: up) or its project one place.
    MoveSession(bool),
    MoveProject(bool),
    /// `add:<id>`: a block of module `<id>` (the docs: bound by hand).
    Add(String),
    /// The clipboard into the focused terminal, which answers it itself (`terminal.rs`).
    Paste,
    /// The focused terminal's selection to the clipboard (the docs: the terminal answers it).
    CopySelection,
    /// The selected session's project folder, in Finder…
    RevealProject,
    /// …or on the clipboard.
    CopyPath,
}

impl Key {
    /// A focused terminal's own (`terminal.rs`): the window lets it go on anywhere else.
    pub fn terminals(&self) -> bool {
        matches!(self, Key::Paste | Key::CopySelection)
    }

    /// The docs': "only while the board is open, so the shell keeps Ctrl+O elsewhere". Elsewhere
    /// the chord is the terminal's, as if it weren't bound.
    pub fn board_only(&self) -> bool {
        matches!(self, Key::Tasks(k) if !matches!(k, BoardKey::Open | BoardKey::New))
    }
}

/// The task board's commands (blockodile.dev's /docs/keyboard/shortcuts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardKey {
    Open,
    New,
    Start,
    Pr,
    Merge,
    Feedback,
    /// Open the card's session over the board, or close it.
    Peek,
    /// The session in the terminal layout.
    Full,
    Done,
    Delete,
}

/// Which key `mod` is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Overlay {
    Cmd,
    Ctrl,
    Both,
}

/// The chords in force: each concrete chord (`cmd-alt-left`, its modifiers in this order) and what
/// it does, and each command's chord as written, for showing.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    bound: BTreeMap<String, Key>,
    /// (command id, chord as written, what it does).
    written: Vec<(String, String, Key)>,
    overlay: Overlay,
}

impl gpui::Global for Keys {}

/// `BLOCKODILE_SETTINGS`, else `~/.config/blockodile/settings.json`.
pub fn path() -> PathBuf {
    match std::env::var_os("BLOCKODILE_SETTINGS").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => in_home(Path::new(&std::env::var_os("HOME").unwrap_or_default())),
    }
}

fn in_home(home: &Path) -> PathBuf {
    home.join(".config/blockodile/settings.json")
}

/// Sets `field` (a path into the file: `["overlayModifier"]`, `["keybindings", "pane.close"]`) to
/// `value` in the settings file at `path`, keeping everything else in the file's order (gpui turns
/// on serde_json's preserve_order; a new key goes last), and returns the file as written. A file
/// that isn't a JSON object is the user's to fix: it's left alone. Through a symlink (dotfiles),
/// the file it points to is written; a link to nothing is refused, not replaced.
pub fn set(path: &Path, field: &[&str], value: serde_json::Value) -> Result<String, String> {
    let real = match std::fs::canonicalize(path) {
        Ok(real) => real,
        Err(_) if path.is_symlink() => {
            return Err(format!(
                "{} links to a file that isn't there",
                path.display()
            ));
        }
        Err(_) => path.to_path_buf(),
    };
    let mut root = match std::fs::read_to_string(&real) {
        Ok(json) => serde_json::from_str(&json).map_err(|e| {
            format!(
                "{} isn't valid JSON ({e}): fix it by hand first",
                real.display()
            )
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({"version": 1}),
        Err(e) => return Err(format!("{}: {e}", real.display())),
    };
    let (last, parents) = field.split_last().expect("a field to set");
    let mut at = &mut root;
    for p in parents {
        let obj = at
            .as_object_mut()
            .ok_or_else(|| format!("{} isn't an object: fix it by hand first", real.display()))?;
        at = obj.entry(*p).or_insert_with(|| serde_json::json!({}));
    }
    let obj = at.as_object_mut().ok_or_else(|| {
        format!(
            "{}: {} isn't an object: fix it by hand first",
            real.display(),
            parents.join(".")
        )
    })?;
    obj.insert(last.to_string(), value);
    let json = serde_json::to_string_pretty(&root).expect("JSON serializes") + "\n";
    crate::layouts::write(&real, &json)
        .map_err(|e| format!("Couldn't save {}: {e}", real.display()))?;
    Ok(json)
}

/// The window's commands: id, name (Settings → Keyboard's, the docs' wording where it has one), what
/// it does, default chord ("" for palette-only).
fn commands() -> Vec<(String, &'static str, Key, String)> {
    use Dir::*;
    let g = Key::Grid;
    [
        (
            "palette.open",
            "Open command palette",
            Key::Palette,
            "mod+k",
        ),
        ("settings.open", "Open settings", Key::Settings, "mod+comma"),
        (
            "block.remove",
            "Remove focused block",
            g(GridKey::Close),
            "mod+backspace",
        ),
        (
            "block.focus.left",
            "Focus block left",
            g(GridKey::Focus(Left)),
            "mod+alt+arrowleft",
        ),
        (
            "block.focus.right",
            "Focus block right",
            g(GridKey::Focus(Right)),
            "mod+alt+arrowright",
        ),
        (
            "block.focus.up",
            "Focus block up",
            g(GridKey::Focus(Up)),
            "mod+alt+arrowup",
        ),
        (
            "block.focus.down",
            "Focus block down",
            g(GridKey::Focus(Down)),
            "mod+alt+arrowdown",
        ),
        (
            "block.swap.left",
            "Swap block left",
            g(GridKey::Swap(Left)),
            "mod+alt+shift+arrowleft",
        ),
        (
            "block.swap.right",
            "Swap block right",
            g(GridKey::Swap(Right)),
            "mod+alt+shift+arrowright",
        ),
        (
            "block.swap.up",
            "Swap block up",
            g(GridKey::Swap(Up)),
            "mod+alt+shift+arrowup",
        ),
        (
            "block.swap.down",
            "Swap block down",
            g(GridKey::Swap(Down)),
            "mod+alt+shift+arrowdown",
        ),
        (
            "block.fullscreen",
            "Toggle block fullscreen",
            g(GridKey::Full),
            "mod+alt+f",
        ),
        (
            "block.zoom.in",
            "Zoom in",
            g(GridKey::Zoom(true)),
            "mod+alt+i",
        ),
        (
            "block.zoom.out",
            "Zoom out",
            g(GridKey::Zoom(false)),
            "mod+alt+o",
        ),
        ("add:shell", "Add Shell command", g(GridKey::NewShell), ""),
        ("layout.reset", "Reset layout", g(GridKey::Reset), ""),
        ("pane.new", "New terminal", Key::NewTerminal, "mod+n"),
        ("project.new", "New project", Key::NewProject, "mod+shift+n"),
        // The docs' board is the task board's: the tracker's is palette only (ours).
        ("autopilot.board", "Team board", Key::TeamBoard, ""),
        (
            "board.open",
            "Open the board",
            Key::Tasks(BoardKey::Open),
            "mod+shift+b",
        ),
        (
            "board.new",
            "New board task",
            Key::Tasks(BoardKey::New),
            "mod+shift+t",
        ),
        (
            "board.start",
            "Start the selected card",
            Key::Tasks(BoardKey::Start),
            "mod+enter",
        ),
        (
            "board.pr",
            "Open PR",
            Key::Tasks(BoardKey::Pr),
            "mod+shift+p",
        ),
        (
            "board.merge",
            "Merge",
            Key::Tasks(BoardKey::Merge),
            "mod+shift+m",
        ),
        (
            "board.feedback",
            "Send feedback",
            Key::Tasks(BoardKey::Feedback),
            "mod+shift+enter",
        ),
        (
            "board.session",
            "Open the card's session",
            Key::Tasks(BoardKey::Peek),
            "mod+o",
        ),
        (
            "board.full",
            "Show the session full view",
            Key::Tasks(BoardKey::Full),
            "mod+shift+o",
        ),
        (
            "board.done",
            "Mark the session done",
            Key::Tasks(BoardKey::Done),
            "mod+shift+d",
        ),
        (
            "board.delete",
            "Delete the card",
            Key::Tasks(BoardKey::Delete),
            "",
        ),
        // Ours (ThinkRail's dock, #76): palette only until the owner picks chords.
        (
            "panel.specs",
            "Specs",
            Key::Panel(crate::dock::Panel::Specs),
            "",
        ),
        (
            "panel.files",
            "Files",
            Key::Panel(crate::dock::Panel::Files),
            "",
        ),
        (
            "panel.todo",
            "TODO list",
            Key::Panel(crate::dock::Panel::Todo),
            "",
        ),
        (
            "panel.review",
            "Review",
            Key::Panel(crate::dock::Panel::Review),
            "",
        ),
        (
            "panel.rules",
            "Rules",
            Key::Panel(crate::dock::Panel::Rules),
            "",
        ),
        ("queue.add", "Queue a task for the agent", Key::Queue, ""),
        ("sidebar.toggle", "Toggle sidebar", Key::Sidebar, "mod+b"),
        (
            "project.next",
            "Next project",
            Key::Project(true),
            "mod+arrowdown",
        ),
        (
            "project.prev",
            "Previous project",
            Key::Project(false),
            "mod+arrowup",
        ),
        ("pane.close", "Close session", Key::CloseSession, "mod+w"),
        // ⌘ only, not the docs' mod (owner, 2026-11-01): Ctrl+V stays the program's ^V (vim's
        // visual block, a shell's literal next key), as in a native Mac terminal.
        ("terminal.paste", "Paste into terminal", Key::Paste, "cmd+v"),
        // The docs': never mod+c, the interrupt every shell expects.
        (
            "terminal.copy",
            "Copy terminal selection",
            Key::CopySelection,
            "mod+shift+c",
        ),
        ("pane.rename", "Rename session", Key::Rename, ""),
        // The docs: "Show in folder / copy path — unbound — palette".
        ("project.reveal", "Show in folder", Key::RevealProject, ""),
        ("project.copy_path", "Copy path", Key::CopyPath, ""),
        (
            "session.move.up",
            "Move session up",
            Key::MoveSession(true),
            "mod+shift+arrowup",
        ),
        (
            "session.move.down",
            "Move session down",
            Key::MoveSession(false),
            "mod+shift+arrowdown",
        ),
        (
            "project.move.up",
            "Move project up",
            Key::MoveProject(true),
            "mod+shift+pageup",
        ),
        (
            "project.move.down",
            "Move project down",
            Key::MoveProject(false),
            "mod+shift+pagedown",
        ),
    ]
    .into_iter()
    .map(|(id, name, k, ch)| (id.to_string(), name, k, ch.to_string()))
    .collect()
}

/// What command `id` does (a web module's `blockodile.run`): the table's, else `add:<module>`'s.
/// Not a terminal's own key: a module that runs it has the keys itself.
pub fn command(id: &str) -> Option<Key> {
    let table = (commands().into_iter()).find(|(i, _, k, _)| i == id && !k.terminals());
    (table.map(|(_, _, k, _)| k)).or_else(|| {
        let module = id.strip_prefix("add:").filter(|m| !m.is_empty());
        module.map(|m| Key::Add(m.into()))
    })
}

/// A chord as written: tokens joined by `+`.
#[derive(Default)]
struct Chord {
    uses_mod: bool,
    cmd: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: String,
}

fn parse(written: &str) -> Option<Chord> {
    let mut c = Chord::default();
    for t in written.split('+') {
        match t.trim().to_ascii_lowercase().as_str() {
            "mod" => c.uses_mod = true,
            "cmd" | "super" | "meta" | "win" => c.cmd = true,
            "ctrl" => c.ctrl = true,
            "alt" => c.alt = true,
            "shift" => c.shift = true,
            "" => return None,
            _ if !c.key.is_empty() => return None,
            k => {
                c.key = match k {
                    "arrowleft" => "left",
                    "arrowright" => "right",
                    "arrowup" => "up",
                    "arrowdown" => "down",
                    "comma" => ",",
                    other => other,
                }
                .into()
            }
        }
    }
    (!c.key.is_empty()).then_some(c)
}

fn held_alone(overlay: Overlay, m: &gpui::Modifiers) -> bool {
    let one = match overlay {
        Overlay::Cmd => m.platform && !m.control,
        Overlay::Ctrl => m.control && !m.platform,
        Overlay::Both => m.platform != m.control,
    };
    one && !m.alt && !m.shift
}

fn mod_digit(overlay: Overlay, k: &Keystroke) -> bool {
    held_alone(overlay, &k.modifiers)
        && k.key.len() == 1
        && k.key.chars().all(|c| c.is_ascii_digit())
}

/// The keystrokes a chord stands for, as `chord` names them: `mod` is each key the overlay allows.
fn concrete(c: &Chord, overlay: Overlay) -> Vec<String> {
    let mods = match (c.uses_mod, overlay) {
        (false, _) => vec![(false, false)],
        (true, Overlay::Cmd) => vec![(true, false)],
        (true, Overlay::Ctrl) => vec![(false, true)],
        (true, Overlay::Both) => vec![(true, false), (false, true)],
    };
    (mods.into_iter())
        .map(|(cmd, ctrl)| {
            let m = gpui::Modifiers {
                platform: cmd || c.cmd,
                control: ctrl || c.ctrl,
                alt: c.alt,
                shift: c.shift,
                function: false,
            };
            chord(&m, &c.key)
        })
        .collect()
}

/// A keystroke's chord: its modifiers in a fixed order, then its key (fn left out: macOS sets it on
/// keys gpui already names).
fn chord(m: &gpui::Modifiers, key: &str) -> String {
    let mods = [
        (m.platform, "cmd"),
        (m.control, "ctrl"),
        (m.alt, "alt"),
        (m.shift, "shift"),
    ];
    let mut s: String = (mods.iter().filter(|(on, _)| *on))
        .map(|(_, n)| format!("{n}-"))
        .collect();
    s.push_str(&key.to_ascii_lowercase());
    s
}

/// A keystroke as settings.json writes it, in the docs' chord language: `mod` for the key the
/// overlay means (with Both, ⌘ or Ctrl alone), the arrows and comma by name (Settings → Keyboard
/// records with it).
pub fn written(k: &Keystroke, overlay: Overlay) -> String {
    let m = &k.modifiers;
    let (cmd, ctrl) = match overlay {
        Overlay::Cmd if m.platform => ("mod", m.control.then_some("ctrl")),
        Overlay::Ctrl if m.control => ("mod", m.platform.then_some("cmd")),
        Overlay::Both if m.platform != m.control => ("mod", None),
        _ => ("", None),
    };
    let mut t: Vec<&str> = Vec::new();
    match cmd {
        "mod" => t.extend([Some("mod"), ctrl].into_iter().flatten()),
        _ => t.extend(
            [m.platform.then_some("cmd"), m.control.then_some("ctrl")]
                .into_iter()
                .flatten(),
        ),
    }
    t.extend(
        [m.alt.then_some("alt"), m.shift.then_some("shift")]
            .into_iter()
            .flatten(),
    );
    let key = match k.key.as_str() {
        "left" => "arrowleft",
        "right" => "arrowright",
        "up" => "arrowup",
        "down" => "arrowdown",
        "," => "comma",
        other => other,
    };
    t.push(key);
    t.join("+")
}

/// What Settings → Keyboard writes for command `id` when keystroke `k` is recorded: Escape unbinds
/// (`null`, the docs), except for the palette, which something must open; any other keystroke is its
/// chord unless `Keys::check` refuses it.
pub fn recorded(keys: &Keys, id: &str, k: &Keystroke) -> Result<serde_json::Value, String> {
    if k.key == "escape" && k.modifiers == Default::default() {
        if id == "palette.open" {
            return Err(
                "Something has to open the palette: press a new chord for it instead".into(),
            );
        }
        return Ok(serde_json::Value::Null);
    }
    let w = written(k, keys.overlay);
    keys.check(id, &w)?;
    Ok(w.into())
}

/// Why a chord can't be bound, if it can't.
fn refused(c: &Chord, overlay: Overlay) -> Option<&'static str> {
    if !(c.uses_mod || c.cmd || c.ctrl) {
        return Some("needs mod, cmd or ctrl: without them it is typing");
    }
    // Holding the overlay modifier and typing digits is the session numbers (the docs: not a binding).
    let overlays = |k: &String| Keystroke::parse(k).is_ok_and(|k| mod_digit(overlay, &k));
    if concrete(c, overlay).iter().any(overlays) {
        return Some("mod and a digit is the session numbers' overlay");
    }
    // The window quits on any ⌘ chord whose key is Q, whatever else is held.
    let quits = |k: &String| k.starts_with("cmd-") && k.rsplit('-').next() == Some("q");
    if concrete(c, overlay).iter().any(quits) {
        return Some("a ⌘ chord with Q quits the window");
    }
    // gpui sends a shifted symbol as its character with ⇧ cleared: this chord would never come.
    let one = c.key.chars().count() == 1;
    if c.shift && one && !c.key.chars().all(|k| k.is_ascii_lowercase()) {
        return Some(
            "write the shifted character instead (mod+alt++ can't be written: pick another)",
        );
    }
    None
}

impl Default for Keys {
    fn default() -> Self {
        Self::build(Overlay::Both, &BTreeMap::new(), &mut Vec::new())
    }
}

impl Keys {
    /// The defaults with settings.json on top, and what in it was refused. No file: the defaults.
    pub fn read(path: &Path) -> (Self, Vec<String>) {
        match std::fs::read_to_string(path) {
            Ok(json) => Self::from_json(&json),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), vec![]),
            Err(e) => (Self::default(), vec![format!("{}: {e}", path.display())]),
        }
    }

    pub fn from_json(json: &str) -> (Self, Vec<String>) {
        let mut wrong = Vec::new();
        let settings: serde_json::Value = match serde_json::from_str(json) {
            Ok(v) => v,
            Err(e) => return (Self::default(), vec![format!("settings.json: {e}")]),
        };
        let overlay = match settings.get("overlayModifier").and_then(|v| v.as_str()) {
            None | Some("both") => Overlay::Both,
            Some("cmd") => Overlay::Cmd,
            Some("ctrl") => Overlay::Ctrl,
            Some(other) => {
                wrong.push(format!(
                    "settings.json: overlayModifier {other:?}: cmd, ctrl or both"
                ));
                Overlay::Both
            }
        };
        // Id → its chord (None: unbound); bound in the table's order, so of two ids on one chord
        // the earlier in `commands` keeps it.
        let mut mine = BTreeMap::new();
        let ids: Vec<String> = commands().into_iter().map(|(id, ..)| id).collect();
        for (id, chord) in settings
            .get("keybindings")
            .and_then(|k| k.as_object())
            .into_iter()
            .flatten()
        {
            // Unknown ids are left alone, as the docs say; a module's add:<id> can be bound by hand.
            if !ids.contains(id) && !id.starts_with("add:") {
                continue;
            }
            match chord {
                serde_json::Value::Null => {
                    mine.insert(id.clone(), None);
                }
                serde_json::Value::String(w) => {
                    match parse(w).map(|c| refused(&c, overlay).ok_or(c)) {
                        None => wrong.push(format!("settings.json: {id}: {w:?} isn't a chord")),
                        Some(Ok(why)) => wrong.push(format!("settings.json: {id}: {w}: {why}")),
                        Some(Err(_)) => {
                            mine.insert(id.clone(), Some(w.clone()));
                        }
                    }
                }
                other => wrong.push(format!(
                    "settings.json: {id}: {other} isn't a chord or null"
                )),
            }
        }
        let keys = Self::build(overlay, &mine, &mut wrong);
        (keys, wrong)
    }

    /// The defaults under `mine` (the file's chords; theirs win a chord a default had, and the first
    /// of two for one chord wins). Something always opens the palette: every other command is in it.
    fn build(
        overlay: Overlay,
        mine: &BTreeMap<String, Option<String>>,
        wrong: &mut Vec<String>,
    ) -> Self {
        let mut keys = Keys {
            bound: BTreeMap::new(),
            written: Vec::new(),
            overlay,
        };
        let commands = commands();
        let bind = |keys: &mut Keys, id: &str, key: Key, w: &str, wrong: &mut Vec<String>| {
            let Some(c) = parse(w) else { return };
            let all = concrete(&c, overlay);
            if let Some(taken) = all.iter().find(|k| keys.bound.contains_key(*k)) {
                let by = keys.holder(taken).unwrap_or_default();
                wrong.push(format!("settings.json: {id}: {w} is already {by}'s"));
                return;
            }
            for k in all {
                keys.bound.insert(k, key.clone());
            }
            keys.written.push((id.to_string(), w.to_string(), key));
        };
        for (id, _, key, _) in &commands {
            if let Some(Some(w)) = mine.get(id) {
                bind(&mut keys, id, key.clone(), w, wrong);
            }
        }
        // Then the modules' add:<id>, which the table doesn't list.
        for (id, w) in mine {
            if let (Some(m), Some(w)) = (id.strip_prefix("add:"), w)
                && !commands.iter().any(|(t, ..)| t == id)
            {
                bind(&mut keys, id, Key::Add(m.to_string()), w, wrong);
            }
        }
        for (id, _, key, default) in &commands {
            if mine.contains_key(id) || default.is_empty() {
                continue;
            }
            // A default whose chord the file gave to another command steps aside.
            let c = parse(default).expect("a default chord parses");
            if concrete(&c, overlay)
                .iter()
                .all(|k| !keys.bound.contains_key(k))
            {
                bind(&mut keys, id, key.clone(), default, wrong);
            }
        }
        // Every other command is reached through the palette: something always opens it, mod+k
        // when nothing else does, taken back from a command the file gave it to.
        if keys.shown(Key::Palette).is_none() {
            let c = parse("mod+k").expect("parses");
            for k in concrete(&c, overlay) {
                keys.bound.insert(k, Key::Palette);
            }
            let bound = keys.bound.clone();
            let mut lost = Vec::new();
            keys.written.retain(|(id, w, key)| {
                let holds = parse(w).is_some_and(|c| {
                    concrete(&c, overlay)
                        .iter()
                        .all(|k| bound.get(k) == Some(key))
                });
                if !holds {
                    lost.push(format!(
                        "settings.json: {id}: {w} opens the palette instead: nothing else did"
                    ));
                }
                holds
            });
            if lost.is_empty() {
                lost.push("settings.json: nothing opened the palette, so mod+k does".into());
            }
            wrong.extend(lost);
            keys.written
                .push(("palette.open".into(), "mod+k".into(), Key::Palette));
        }
        keys
    }

    /// The command whose chord stands for keystroke `k` (`cmd-j`).
    fn holder(&self, k: &str) -> Option<&str> {
        (self.written.iter())
            .find(|(_, w, _)| {
                parse(w).is_some_and(|c| concrete(&c, self.overlay).iter().any(|x| x == k))
            })
            .map(|(id, _, _)| id.as_str())
    }

    /// Whether these modifiers are the overlay modifier held alone (the docs' hold-mod numbers).
    pub fn mod_held(&self, m: &gpui::Modifiers) -> bool {
        held_alone(self.overlay, m)
    }

    /// A digit typed while the overlay modifier is held: a session number.
    pub fn is_mod_digit(&self, k: &Keystroke) -> bool {
        mod_digit(self.overlay, k)
    }

    /// The overlay modifier as the palette shows it.
    pub fn mod_symbol(&self) -> &'static str {
        if self.overlay == Overlay::Ctrl {
            "⌃"
        } else {
            "⌘"
        }
    }

    /// What a keystroke does, if anything.
    pub fn get(&self, k: &Keystroke) -> Option<Key> {
        self.bound.get(&chord(&k.modifiers, &k.key)).cloned()
    }

    /// A chord that does `key`, as the palette and footer show it (`⌘⌥F`; `mod` is ⌃ when it is Ctrl).
    pub fn shown(&self, key: Key) -> Option<String> {
        let (_, w, _) = self.written.iter().find(|(_, _, k)| *k == key)?;
        self.symbols(w)
    }

    /// The table's commands, for Settings → Keyboard: id, name and chord as shown (none: unbound;
    /// not every command is in the palette yet). Hand-bound `add:<module>` chords aren't listed.
    pub fn catalog(&self) -> Vec<(String, &'static str, Option<String>)> {
        (commands().into_iter())
            .map(|(id, name, ..)| {
                let w = self.written.iter().find(|(i, ..)| *i == id);
                let chord = w.and_then(|(_, w, _)| self.symbols(w));
                (id, name, chord)
            })
            .collect()
    }

    /// Why command `id` can't take chord `w` (as written), if it can't: a chord that isn't one, one
    /// `refused`, or one another command holds (Settings → Keyboard asks to unbind that first).
    pub fn check(&self, id: &str, w: &str) -> Result<(), String> {
        let c = parse(w).ok_or_else(|| format!("{w} isn't a chord"))?;
        if let Some(why) = refused(&c, self.overlay) {
            return Err(format!(
                "{}: {why}",
                self.symbols(w).unwrap_or_else(|| w.into())
            ));
        }
        let shown = self.symbols(w).unwrap_or_else(|| w.into());
        for k in concrete(&c, self.overlay) {
            match self.holder(&k) {
                Some(other) if other != id => {
                    let name = (commands().into_iter())
                        .find(|(i, ..)| i == other)
                        .map_or(other.to_string(), |(_, n, ..)| n.to_string());
                    return Err(format!("{shown} is {name}'s: unbind it first"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// What `mod` is.
    pub fn overlay(&self) -> Overlay {
        self.overlay
    }

    /// A chord as written (`mod+alt+f`), in symbols (`⌘⌥F`).
    pub fn symbols(&self, w: &str) -> Option<String> {
        let c = parse(w)?;
        let m = if self.overlay == Overlay::Ctrl {
            "⌃"
        } else {
            "⌘"
        };
        let mods = [
            (c.uses_mod, m),
            (c.cmd, "⌘"),
            (c.ctrl, "⌃"),
            (c.alt, "⌥"),
            (c.shift, "⇧"),
        ];
        let mut s: String = (mods.iter().filter(|(on, _)| *on))
            .map(|(_, n)| *n)
            .collect();
        s.push_str(&match c.key.as_str() {
            "left" => "←".into(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "backspace" => "⌫".into(),
            "escape" => "Esc".into(),
            "enter" => "↵".into(),
            "space" => "Space".into(),
            "pageup" => "PgUp".into(),
            "pagedown" => "PgDn".into(),
            other => other.to_uppercase(),
        });
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(s: &str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    #[test]
    fn the_boards_chords_are_a_terminals_while_it_is_closed() {
        for k in [
            BoardKey::Start,
            BoardKey::Pr,
            BoardKey::Merge,
            BoardKey::Feedback,
            BoardKey::Peek,
        ] {
            assert!(Key::Tasks(k).board_only(), "{k:?}");
        }
        assert!(Key::Tasks(BoardKey::Done).board_only() && Key::Tasks(BoardKey::Full).board_only());
        assert!(
            !Key::Tasks(BoardKey::Open).board_only(),
            "opens it from anywhere"
        );
        assert!(!Key::Tasks(BoardKey::New).board_only());
        assert!(!Key::Palette.board_only() && !Key::TeamBoard.board_only());
        assert_eq!(
            command("board.open"),
            Some(Key::Tasks(BoardKey::Open)),
            "the docs' id"
        );
        assert_eq!(command("autopilot.board"), Some(Key::TeamBoard));
        assert_eq!(command("board.delete"), Some(Key::Tasks(BoardKey::Delete)));
        assert_eq!(
            command("panel.todo"),
            Some(Key::Panel(crate::dock::Panel::Todo))
        );
        assert_eq!(
            command("panel.specs"),
            Some(Key::Panel(crate::dock::Panel::Specs))
        );
        assert_eq!(
            command("panel.files"),
            Some(Key::Panel(crate::dock::Panel::Files))
        );
        assert_eq!(
            command("panel.rules"),
            Some(Key::Panel(crate::dock::Panel::Rules))
        );
        assert_eq!(
            command("panel.review"),
            Some(Key::Panel(crate::dock::Panel::Review))
        );
        assert_eq!(command("queue.add"), Some(Key::Queue));
    }

    #[test]
    fn a_setting_written_keeps_the_rest_of_the_file() {
        let dir = std::env::temp_dir().join(format!("blockodile-set-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let _ = std::fs::remove_file(&path);
        let json = set(&path, &["overlayModifier"], "ctrl".into()).unwrap();
        assert_eq!(
            Keys::from_json(&json).0.overlay(),
            Overlay::Ctrl,
            "no file: one is made"
        );
        std::fs::write(
            &path,
            r#"{"version": 1, "mine": [1], "keybindings": {"add:files": "mod+alt+e"}}"#,
        )
        .unwrap();
        set(&path, &["keybindings", "pane.new"], serde_json::Value::Null).unwrap();
        let back: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            back,
            serde_json::json!({"version": 1, "mine": [1],
                "keybindings": {"add:files": "mod+alt+e", "pane.new": null}})
        );
        std::fs::write(&path, "{not json").unwrap();
        assert!(
            set(&path, &["overlayModifier"], "cmd".into())
                .unwrap_err()
                .contains("fix it by hand")
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{not json",
            "left alone"
        );
        // Dotfiles: the link stays a link, and the file it points to changes.
        let (real, link) = (dir.join("real.json"), dir.join("link.json"));
        std::fs::write(&real, "{}").unwrap();
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        set(&link, &["overlayModifier"], "cmd".into()).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(std::fs::read_to_string(&real).unwrap().contains("\"cmd\""));
        // A link to nothing is refused, not replaced by a file.
        let (gone, dangling) = (dir.join("gone.json"), dir.join("dangling.json"));
        let _ = std::fs::remove_file(&dangling);
        std::os::unix::fs::symlink(&gone, &dangling).unwrap();
        assert!(set(&dangling, &["overlayModifier"], "cmd".into()).is_err());
        assert!(
            std::fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        // The file's order is kept (gpui turns on serde_json's preserve_order), a new key last.
        std::fs::write(&path, r#"{"version": 1, "keybindings": {}, "mine": 2}"#).unwrap();
        let json = set(&path, &["overlayModifier"], "cmd".into()).unwrap();
        let at = |k: &str| json.find(k).unwrap();
        assert!(
            at("version") < at("keybindings") && at("mine") < at("overlayModifier"),
            "{json}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_keystroke_is_written_in_the_docs_chord_language() {
        assert_eq!(
            written(&stroke("cmd-alt-left"), Overlay::Both),
            "mod+alt+arrowleft"
        );
        assert_eq!(
            written(&stroke("ctrl-j"), Overlay::Both),
            "mod+j",
            "Both: Ctrl alone is mod"
        );
        assert_eq!(written(&stroke("cmd-ctrl-j"), Overlay::Both), "cmd+ctrl+j");
        assert_eq!(written(&stroke("ctrl-j"), Overlay::Cmd), "ctrl+j");
        assert_eq!(written(&stroke("cmd-ctrl-j"), Overlay::Cmd), "mod+ctrl+j");
        assert_eq!(
            written(&stroke("cmd-shift-,"), Overlay::Ctrl),
            "cmd+shift+comma"
        );
        assert_eq!(written(&stroke("alt-x"), Overlay::Both), "alt+x");
        // What it writes reads back as the same keystroke.
        for (s, o) in [
            ("cmd-alt-shift-up", Overlay::Both),
            ("ctrl-,", Overlay::Ctrl),
            ("cmd-j", Overlay::Cmd),
        ] {
            let c = parse(&written(&stroke(s), o)).unwrap();
            assert!(concrete(&c, o).contains(&s.to_string()), "{s}");
        }
    }

    #[test]
    fn a_recorded_chord_another_command_holds_or_that_is_typing_is_refused() {
        let k = Keys::default();
        assert_eq!(k.check("board.open", "mod+j"), Ok(()));
        assert_eq!(
            k.check("board.open", "mod+shift+b"),
            Ok(()),
            "its own chord"
        );
        assert_eq!(
            k.check("board.open", "mod+n"),
            Err("⌘N is New terminal's: unbind it first".into())
        );
        assert!(
            k.check("board.open", "alt+x")
                .unwrap_err()
                .contains("it is typing")
        );
        assert!(
            k.check("board.open", "mod+1")
                .unwrap_err()
                .contains("session numbers")
        );
    }

    #[test]
    fn escape_unbinds_a_recorded_command_but_the_palette() {
        let k = Keys::default();
        let esc = stroke("escape");
        assert_eq!(
            recorded(&k, "board.open", &esc),
            Ok(serde_json::Value::Null)
        );
        assert!(
            recorded(&k, "palette.open", &esc)
                .unwrap_err()
                .contains("open the palette")
        );
        assert_eq!(
            recorded(&k, "board.open", &stroke("cmd-j")),
            Ok("mod+j".into())
        );
        assert_eq!(
            recorded(&k, "palette.open", &stroke("cmd-j")),
            Ok("mod+j".into())
        );
        assert!(recorded(&k, "board.open", &stroke("cmd-n")).is_err());
    }

    #[test]
    fn every_command_is_in_the_catalog_with_its_chord() {
        let (k, _) =
            Keys::from_json(r#"{"keybindings": {"pane.new": null, "layout.reset": "mod+alt+r"}}"#);
        let cat = k.catalog();
        assert_eq!(cat.len(), commands().len());
        let chord = |id: &str| cat.iter().find(|c| c.0 == id).unwrap().2.clone();
        assert_eq!(
            chord("settings.open").as_deref(),
            Some("⌘,"),
            "the docs' mod+comma"
        );
        assert_eq!(chord("pane.new"), None, "unbound");
        assert_eq!(chord("layout.reset").as_deref(), Some("⌘⌥R"));
        assert!(
            cat.iter().all(|c| !c.1.is_empty()),
            "every command has a name"
        );
    }

    #[test]
    fn the_settings_live_where_the_docs_say() {
        assert_eq!(
            in_home(Path::new("/Users/me")),
            Path::new("/Users/me/.config/blockodile/settings.json")
        );
    }

    #[test]
    fn the_defaults_are_the_docs_table_with_cmd_or_ctrl_as_mod() {
        let k = Keys::default();
        for m in ["cmd", "ctrl"] {
            let at = |s: &str| k.get(&stroke(&format!("{m}-{s}")));
            assert_eq!(at("k"), Some(Key::Palette), "{m}");
            assert_eq!(at("backspace"), Some(Key::Grid(GridKey::Close)));
            assert_eq!(at("alt-left"), Some(Key::Grid(GridKey::Focus(Dir::Left))));
            assert_eq!(
                at("alt-shift-down"),
                Some(Key::Grid(GridKey::Swap(Dir::Down)))
            );
            assert_eq!(at("alt-f"), Some(Key::Grid(GridKey::Full)));
            assert_eq!(at("n"), Some(Key::NewTerminal));
            assert_eq!(at("shift-n"), Some(Key::NewProject));
            assert_eq!(
                at("shift-b"),
                Some(Key::Tasks(BoardKey::Open)),
                "the docs' board"
            );
            assert_eq!(at("shift-t"), Some(Key::Tasks(BoardKey::New)));
            assert_eq!(at("enter"), Some(Key::Tasks(BoardKey::Start)));
            assert_eq!(at("shift-enter"), Some(Key::Tasks(BoardKey::Feedback)));
            assert_eq!(at("o"), Some(Key::Tasks(BoardKey::Peek)));
            assert_eq!(at("shift-d"), Some(Key::Tasks(BoardKey::Done)));
            assert_eq!(
                at("4"),
                None,
                "mod+digit is the session numbers' overlay, not a binding"
            );
        }
        assert_eq!(k.get(&stroke("cmd-ctrl-k")), None, "mod is one of them");
        assert_eq!(k.get(&stroke("cmd-v")), Some(Key::Paste));
        assert_eq!(
            k.get(&stroke("ctrl-v")),
            None,
            "Ctrl+V stays the program's ^V"
        );
        for m in ["cmd", "ctrl"] {
            let copy = k.get(&stroke(&format!("{m}-shift-c")));
            assert_eq!(copy, Some(Key::CopySelection), "the docs' mod+shift+c");
        }
        assert_eq!(k.get(&stroke("ctrl-c")), None, "never mod+c");
        assert_eq!(k.get(&stroke("alt-left")), None);
        assert_eq!(
            k.get(&stroke("cmd-alt-n")),
            None,
            "mod+alt+n is a connection's window"
        );
        assert_eq!(k.shown(Key::Palette).as_deref(), Some("⌘K"));
        assert_eq!(k.shown(Key::Grid(GridKey::Close)).as_deref(), Some("⌘⌫"));
        assert_eq!(
            k.shown(Key::Grid(GridKey::Focus(Dir::Left))).as_deref(),
            Some("⌘⌥←")
        );
    }

    #[test]
    fn the_overlay_modifier_is_held_alone() {
        let m = |s: &str| stroke(&format!("{s}-x")).modifiers;
        let both = Keys::default();
        assert!(both.mod_held(&m("cmd")) && both.mod_held(&m("ctrl")));
        assert!(!both.mod_held(&m("cmd-ctrl")) && !both.mod_held(&m("cmd-alt")));
        let (cmd, _) = Keys::from_json(r#"{"overlayModifier": "cmd"}"#);
        assert!(cmd.mod_held(&m("cmd")) && !cmd.mod_held(&m("ctrl")));
        assert!(both.is_mod_digit(&stroke("cmd-7")) && both.is_mod_digit(&stroke("ctrl-0")));
        assert!(!both.is_mod_digit(&stroke("cmd-alt-7")) && !both.is_mod_digit(&stroke("cmd-k")));
    }

    #[test]
    fn a_mod_digit_chord_is_the_overlay_s_and_refused() {
        let (k, wrong) =
            Keys::from_json(r#"{"keybindings": {"pane.new": "mod+1", "board.open": "cmd+0"}}"#);
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert_eq!(
            k.get(&stroke("cmd-n")),
            Some(Key::NewTerminal),
            "the default stays"
        );
        let (_, wrong) = Keys::from_json(r#"{"keybindings": {"pane.new": "mod+alt+1"}}"#);
        assert!(wrong.is_empty(), "with ⌥ it's a chord: {wrong:?}");
        let cmd_only = r#"{"overlayModifier": "cmd", "keybindings": {"pane.new": "ctrl+1"}}"#;
        let (k, wrong) = Keys::from_json(cmd_only);
        assert!(wrong.is_empty(), "Ctrl isn't this overlay's: {wrong:?}");
        assert_eq!(k.get(&stroke("ctrl-1")), Some(Key::NewTerminal));
    }

    #[test]
    fn the_documented_example_reads() {
        let (k, wrong) = Keys::from_json(
            r#"{"version": 1, "overlayModifier": "ctrl", "keybindings": {
                "palette.open": "mod+p", "block.remove": null, "add:files": "mod+alt+e",
                "block.focus.left": "ctrl+alt+arrowleft"}}"#,
        );
        assert!(wrong.is_empty(), "{wrong:?}");
        assert_eq!(k.get(&stroke("ctrl-p")), Some(Key::Palette), "mod is ctrl");
        assert_eq!(k.get(&stroke("cmd-p")), None);
        assert_eq!(k.get(&stroke("ctrl-k")), None, "the default moved");
        assert_eq!(k.get(&stroke("ctrl-backspace")), None, "unbound by null");
        assert_eq!(
            k.get(&stroke("ctrl-alt-left")),
            Some(Key::Grid(GridKey::Focus(Dir::Left)))
        );
        assert_eq!(k.shown(Key::Palette).as_deref(), Some("⌃P"));
    }

    #[test]
    fn the_palette_takes_back_mod_k_and_says_from_which_command() {
        let (k, wrong) = Keys::from_json(r#"{"keybindings": {"block.fullscreen": "cmd+k"}}"#);
        assert_eq!(k.get(&stroke("cmd-k")), Some(Key::Palette));
        assert_eq!(
            k.shown(Key::Grid(GridKey::Full)),
            None,
            "its chord went to the palette"
        );
        assert!(
            wrong.iter().any(|w| w.contains("block.fullscreen")),
            "{wrong:?}"
        );
    }

    #[test]
    fn no_chord_with_cmd_and_q_is_bound_the_window_quits_on_it() {
        for c in ["cmd+q", "mod+alt+q", "mod+shift+q", "cmd+ctrl+q"] {
            let (k, wrong) = Keys::from_json(&format!(
                r#"{{"keybindings": {{"block.fullscreen": "{c}"}}}}"#
            ));
            assert_eq!(wrong.len(), 1, "{c}: {wrong:?}");
            assert_eq!(
                k.get(&stroke("cmd-alt-f")),
                Some(Key::Grid(GridKey::Full)),
                "{c}"
            );
        }
    }

    #[test]
    fn a_taken_chord_names_the_command_that_has_it() {
        let (_, wrong) = Keys::from_json(
            r#"{"keybindings": {"block.focus.left": "mod+j", "block.focus.right": "mod+j"}}"#,
        );
        assert!(wrong[0].contains("block.focus.left"), "{wrong:?}");
    }

    #[test]
    fn a_module_s_add_id_binds_by_hand() {
        let (k, wrong) = Keys::from_json(
            r#"{"keybindings": {"add:btop": "mod+alt+b", "add:shell": "mod+alt+s"}}"#,
        );
        assert!(wrong.is_empty(), "{wrong:?}");
        assert_eq!(k.get(&stroke("cmd-alt-b")), Some(Key::Add("btop".into())));
        assert_eq!(
            k.get(&stroke("ctrl-alt-s")),
            Some(Key::Grid(GridKey::NewShell)),
            "add:shell is the built-in"
        );
    }

    #[test]
    fn a_chord_that_would_type_or_vanish_is_refused() {
        let (k, wrong) = Keys::from_json(
            r#"{"keybindings": {"block.fullscreen": "alt+f", "board.open": "cmd+q",
                "block.swap.up": "mod+alt+shift+=", "pane.new": "mod+", "palette.open": null}}"#,
        );
        assert_eq!(wrong.len(), 5, "{wrong:?}");
        assert!(
            wrong.iter().any(|w| w.contains("alt+f")),
            "no mod, cmd or ctrl: it types"
        );
        assert!(
            wrong.iter().any(|w| w.contains("palette")),
            "something always opens it"
        );
        assert_eq!(k.get(&stroke("cmd-k")), Some(Key::Palette));
        assert_eq!(
            k.get(&stroke("cmd-alt-f")),
            Some(Key::Grid(GridKey::Full)),
            "refused: default kept"
        );
        let (k, wrong) = Keys::from_json(
            r#"{"keybindings": {"block.focus.left": "mod+j", "block.focus.right": "mod+j"}}"#,
        );
        assert_eq!(wrong.len(), 1, "a chord twice: {wrong:?}");
        assert_eq!(
            k.get(&stroke("cmd-j")),
            Some(Key::Grid(GridKey::Focus(Dir::Left))),
            "the first"
        );
        let (_, wrong) = Keys::from_json("{");
        assert_eq!(wrong.len(), 1);
    }

    #[test]
    fn a_command_id_names_what_it_does() {
        assert_eq!(command("block.fullscreen"), Some(Key::Grid(GridKey::Full)));
        assert_eq!(command("add:shell"), Some(Key::Grid(GridKey::NewShell)));
        assert_eq!(command("add:files"), Some(Key::Add("files".into())));
        assert_eq!(command("add:"), None);
        assert_eq!(command("terminal.focus"), None, "not one of this window's");
        assert_eq!(
            (command("terminal.paste"), command("terminal.copy")),
            (None, None),
            "a focused terminal's: a module running it has the keys itself"
        );
    }
}

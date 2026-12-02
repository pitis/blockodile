//! A Herdr pane drawn in the window. `herdr terminal session control` streams the pane's screen as ANSI frames,
//! an alacritty_terminal grid replays them, and gpui paints the grid. Keys, size and the wheel go back as NDJSON
//! lines on the stream's stdin.

use std::cell::Cell;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::Term;
use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, Rgb};
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, DispatchPhase, FocusHandle, Font,
    FontWeight, Hsla, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollWheelEvent, SharedString, Task, TextRun, UnderlineStyle,
    Window, canvas, div, fill, font, point, prelude::*, px, rgb, size,
};

use crate::cli::Cli;
use crate::herdr::{self, Record};

pub const FONT_SIZE: f32 = 12.5;
const PASTE_PIECE: usize = 256 * 1024;
const LINE_HEIGHT: f32 = 17.0;
const PAD: f32 = 8.0;

/// What the stream's reader thread hands to the view.
enum Event {
    Frame {
        width: u16,
        height: u16,
        bytes: String,
    },
    Closed(String),
}

/// How long a new size must hold before Herdr is told: a glide or a window drag passes through many,
/// and each one told made the pane's program redraw.
pub const SETTLE: Duration = Duration::from_millis(180);

/// The terminal's size: the one last told Herdr (none before the stream opens), and the one the
/// layout measured last with when it changed (none before the first layout).
#[derive(Clone, Copy, Debug, Default)]
struct Size {
    told: Option<(u16, u16)>,
    wanted: Option<((u16, u16), Instant)>,
}

impl Size {
    /// The layout pass measured `size`: a new one starts its wait.
    fn measured(&mut self, size: (u16, u16), now: Instant) {
        if self.wanted.map(|(s, _)| s) != Some(size) {
            self.wanted = Some((size, now));
        }
    }

    /// The size to tell Herdr now, if any: one that has held for `SETTLE` and wasn't told yet. The
    /// first one too, which the stream opens at: a block that glides in passes through others first.
    fn due(&mut self, now: Instant) -> Option<(u16, u16)> {
        let (size, since) = self.wanted?;
        let held = now.duration_since(since) >= SETTLE;
        let due = (self.told != Some(size) && held).then_some(size);
        if due.is_some() {
            self.told = due;
        }
        due
    }
}

pub struct TerminalView {
    pub target: String,
    term: Term<VoidListener>,
    parser: Processor,
    events: Receiver<Event>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Option<Child>,
    /// The stream's command until the first layout measures the size it opens at. Opened at any
    /// other, the pane's program redrew at that width too, and a prompt redrawn at each width piles
    /// up on the screen.
    start: Option<(Command, Sender<Event>)>,
    /// What was typed, pasted or scrolled before the stream opened: written once it does.
    queued: Vec<String>,
    /// The size the layout pass measured and the size last told Herdr (by the drain tick).
    size: Arc<Mutex<Size>>,
    /// Where the last layout put the grid's first cell, and a cell's width: a mouse position's cell.
    grid: Rc<Cell<(Point<Pixels>, Pixels)>>,
    /// While a press that began in this view is held: the cell the pointer last reached.
    drag: Option<(GridPoint, Side)>,
    wheel: f32,
    /// Why the stream ended; the window then drops this view and connects again.
    pub closed: Option<String>,
    /// Frames replayed so far: the first one means the stream is live.
    pub frames: u64,
    /// Typed or pasted into by the user: the window types no agent's command under their hand
    /// (`start_claude_once`).
    pub typed: bool,
    pub focus: FocusHandle,
    font: SharedString,
    _tick: Task<()>,
}

impl TerminalView {
    /// Readies `herdr terminal session control` on the target; it starts once the layout has measured
    /// the view (if it can't start, the view says why).
    pub fn new(cli: &Cli, target: &str, font: SharedString, cx: &mut Context<Self>) -> Self {
        let (tx, events) = channel();
        let mut command = cli.herdr_command();
        command
            .args(["terminal", "session", "control", target, "--takeover"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                if this.update(cx, |t, cx| t.drain(cx)).is_err() {
                    break;
                }
            }
        });
        TerminalView {
            target: target.to_string(),
            term: Term::new(Config::default(), &TermSize::new(100, 30), VoidListener),
            parser: Processor::new(),
            events,
            stdin: Arc::new(Mutex::new(None)),
            child: None,
            start: Some((command, tx)),
            queued: Vec::new(),
            size: Arc::new(Mutex::new(Size::default())),
            grid: Rc::new(Cell::new((Point::default(), px(7.5)))),
            drag: None,
            wheel: 0.0,
            closed: None,
            frames: 0,
            typed: false,
            focus: cx.focus_handle(),
            font,
            _tick: tick,
        }
    }

    /// Opens the stream at `cols` × `rows`.
    fn open(&mut self, mut command: Command, tx: Sender<Event>, cols: u16, rows: u16) {
        let size = [cols.to_string(), rows.to_string()];
        let spawned = (command.args(["--cols", &size[0], "--rows", &size[1]])).spawn();
        match spawned {
            Ok(mut child) => {
                let (stdout, stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
                std::thread::spawn(move || read_stream(stdout, stderr, tx));
                *self.stdin.lock().unwrap() = child.stdin.take();
                self.child = Some(child);
                for line in std::mem::take(&mut self.queued) {
                    self.send(&line);
                }
            }
            Err(e) => {
                let _ = tx.send(Event::Closed(format!("herdr: {e}")));
            }
        }
    }

    fn drain(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            changed = true;
            match event {
                Event::Frame {
                    width,
                    height,
                    bytes,
                } if self.closed.is_none() => {
                    match replay(&mut self.term, &mut self.parser, width, height, &bytes) {
                        Ok(()) => self.frames += 1,
                        Err(e) => self.close(e),
                    }
                }
                Event::Frame { .. } => {}
                Event::Closed(reason) => self.close(reason),
            }
        }
        let due = self.size.lock().unwrap().due(Instant::now());
        if let Some((cols, rows)) = due {
            match self.start.take() {
                Some((command, tx)) => self.open(command, tx, cols, rows),
                None => self.send(&herdr::resize_line(cols, rows)),
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// The first reason wins; nothing more is written to a closed stream.
    fn close(&mut self, reason: String) {
        if self.closed.is_none() {
            self.closed = Some(reason);
            self.stdin.lock().unwrap().take();
        }
    }

    fn send(&mut self, line: &str) {
        if self.start.is_some() {
            return self.queued.push(line.to_string());
        }
        let written = match self.stdin.lock().unwrap().as_mut() {
            Some(stdin) => writeln!(stdin, "{line}"),
            None => return,
        };
        if let Err(e) = written {
            self.close(format!("writing to the stream: {e}"));
        }
    }

    fn key_down(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = cx.try_global::<crate::settings::Keys>();
        let bound = window_key(
            keys.and_then(|k| k.get(&e.keystroke)),
            crate::board::is_open(),
        );
        // A web view with the keys (a click in a page without the SDK doesn't move gpui's focus)
        // takes it from the Edit menu instead.
        if let Some(own) = own_key(bound.clone(), &e.keystroke).filter(|_| !crate::web::has_keys())
        {
            match own {
                crate::settings::Key::Paste => self.paste(cx),
                // The selection stays, as in other terminals.
                _ => {
                    if let Some(text) = self.term.selection_to_string().filter(|t| !t.is_empty()) {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
            }
            return cx.stop_propagation();
        }
        // App chords come first, the docs say: a bound one goes on to the window.
        if bound.is_some() || keys.is_some_and(|k| k.is_mod_digit(&e.keystroke)) {
            return;
        }
        // A web view has the keys (a module's page, the Specs panel's text box): a key gpui is
        // offered then (a Ctrl chord, say) was typed there, never for this terminal's agent.
        if crate::web::has_keys() {
            return;
        }
        if let Some(bytes) = key_bytes(
            &e.keystroke,
            self.term.mode().contains(TermMode::APP_CURSOR),
        ) {
            self.send(&herdr::input_line(&bytes));
            self.typed = true;
            cx.stop_propagation();
        }
    }

    /// The clipboard typed into the pane; an image as ^V, the way a native terminal hands it on, so
    /// Claude Code or pi reads it from the clipboard itself (the docs).
    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(bytes) = cx.read_from_clipboard().and_then(|item| paste_input(&item)) else {
            return;
        };
        // In pieces: Herdr 0.9.5 drops the stream on an input over 1 MiB ("oversized input from
        // client" in its log), and takes a 3 MiB paste sent in these whole.
        for piece in bytes.chunks(PASTE_PIECE) {
            self.send(&herdr::input_line(piece));
        }
        self.typed = true;
    }

    fn scroll(&mut self, e: &ScrollWheelEvent, _: &mut Window, _: &mut Context<Self>) {
        self.wheel += f32::from(e.delta.pixel_delta(px(LINE_HEIGHT)).y) / LINE_HEIGHT;
        let lines = self.wheel.trunc();
        if lines != 0.0 {
            // Herdr redraws the scrolled screen: a selection would stay where it was, over other text.
            self.term.selection = None;
            self.wheel -= lines;
            self.send(&herdr::scroll_line(lines > 0.0, lines.abs() as u32));
        }
    }

    /// A press at `at` starts a selection there: a word on a double click, the line on a triple.
    /// shortcut: the selection is screen cells. Herdr 0.9.5's partial frames (as seen) redraw rows
    /// with cursor moves and characters, never scroll them, so output that moves the screen up
    /// leaves it over newer text, and a full frame drops it; a copy takes what is under it now.
    /// Track scrolled lines if that bites.
    fn select_from(&mut self, at: Point<Pixels>, clicks: usize) {
        let kind = match clicks {
            2 => SelectionType::Semantic,
            3.. => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        let (cell, side) = self.cell_at(at);
        self.term.selection = Some(Selection::new(kind, cell, side));
        self.drag = Some((cell, side));
    }

    fn cell_at(&self, at: Point<Pixels>) -> (GridPoint, Side) {
        let (origin, width) = self.grid.get();
        let size = (self.term.columns(), self.term.screen_lines());
        cell_at(at - origin, width, size)
    }

    /// The visible grid as rows of text with their colour runs and backgrounds.
    fn rows(&self) -> (Vec<Row>, Option<(usize, usize)>) {
        let content = self.term.renderable_content();
        let selected = content.selection;
        let mut rows: Vec<Row> = (0..self.term.screen_lines())
            .map(|_| Row::default())
            .collect();
        let offset = content.display_offset as i32;
        for cell in content.display_iter {
            let Some(row) = usize::try_from(cell.point.line.0 + offset)
                .ok()
                .and_then(|l| rows.get_mut(l))
            else {
                continue;
            };
            let (mut fg, mut bg) = (
                resolve(cell.fg, content.colors),
                resolve(cell.bg, content.colors),
            );
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.flags.contains(Flags::DIM) {
                fg = Rgb {
                    r: fg.r / 3 * 2,
                    g: fg.g / 3 * 2,
                    b: fg.b / 3 * 2,
                };
            }
            if bg != THEME_BG {
                row.bgs.push((cell.point.column.0, bg));
            }
            if selected.is_some_and(|s| s.contains(cell.point)) {
                let col = cell.point.column.0;
                row.selected = Some((row.selected.map_or(col, |(first, _)| first), col));
            }
            // A wide char's spacer stays a space: it keeps the next columns where the grid has them.
            let c = if cell
                .flags
                .intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER)
            {
                ' '
            } else if block_parts(cell.c).is_some() {
                row.blocks.push((cell.point.column.0, cell.c, fg));
                ' '
            } else {
                cell.c
            };
            let start = row.text.len();
            row.text.push(c);
            for z in cell.zerowidth().into_iter().flatten() {
                row.text.push(*z);
            }
            let run = Run {
                len: row.text.len() - start,
                fg,
                bold: cell.flags.contains(Flags::BOLD),
                underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
            };
            match row.runs.last_mut() {
                Some(last)
                    if (last.fg, last.bold, last.underline)
                        == (run.fg, run.bold, run.underline) =>
                {
                    last.len += run.len
                }
                _ => row.runs.push(run),
            }
        }
        let cursor = (content.cursor.shape != CursorShape::Hidden)
            .then(|| {
                usize::try_from(content.cursor.point.line.0 + offset)
                    .ok()
                    .map(|l| (content.cursor.point.column.0, l))
            })
            .flatten();
        (rows, cursor)
    }
}

/// Reads the stream until it ends, then says why: herdr's own `terminal.closed` reason, else the last
/// line it wrote to stderr (read to its end first), else that the stream ended. Records of a type
/// this build doesn't know are skipped; a broken one ends the stream.
fn read_stream(stdout: ChildStdout, stderr: ChildStderr, tx: Sender<Event>) {
    let stderr = std::thread::spawn(move || {
        let mut all = String::new();
        let _ = BufReader::new(stderr).read_to_string(&mut all);
        all
    });
    let (mut closed, mut broken) = (None, None);
    for line in BufReader::new(stdout).lines() {
        let record = line
            .map_err(|e| format!("reading the stream: {e}"))
            .and_then(|l| herdr::parse_record(&l));
        match record {
            Ok(Some(Record::Frame {
                width,
                height,
                bytes,
            })) => {
                if tx
                    .send(Event::Frame {
                        width,
                        height,
                        bytes,
                    })
                    .is_err()
                {
                    return;
                }
            }
            Ok(Some(Record::Closed { reason })) => {
                closed = Some(reason);
                break;
            }
            Ok(None) => {}
            Err(e) => {
                broken = Some(e);
                break;
            }
        }
    }
    let herdr_said = matches!(closed, Some(Some(_))) || broken.is_some();
    let stderr = if herdr_said {
        String::new()
    } else {
        stderr.join().unwrap_or_default()
    };
    let _ = tx.send(Event::Closed(close_reason(closed, broken, &stderr)));
}

fn close_reason(closed: Option<Option<String>>, broken: Option<String>, stderr: &str) -> String {
    match (closed, broken) {
        (_, Some(broken)) => broken,
        (Some(Some(reason)), _) => reason,
        (closed, None) => crate::cli::last_line(stderr).unwrap_or_else(|| {
            if closed.is_some() {
                "closed by herdr"
            } else {
                "the stream ended"
            }
            .into()
        }),
    }
}

/// Plays one frame into the grid, at the frame's size.
fn replay(
    term: &mut Term<VoidListener>,
    parser: &mut Processor,
    width: u16,
    height: u16,
    bytes: &str,
) -> Result<(), String> {
    let bytes = herdr::decode(bytes).map_err(|e| format!("bad frame: {e}"))?;
    let (w, h) = (usize::from(width.max(1)), usize::from(height.max(1)));
    if (term.columns(), term.screen_lines()) != (w, h) {
        term.resize(TermSize::new(w, h));
    }
    parser.advance(term, &bytes);
    Ok(())
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        self.stdin.lock().unwrap().take();
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Default)]
struct Row {
    text: String,
    runs: Vec<Run>,
    bgs: Vec<(usize, Rgb)>,
    /// Block elements (`block_parts`), drawn as rectangles, a space in `text`: their column, char
    /// and colour.
    blocks: Vec<(usize, char, Rgb)>,
    /// The selection's first and last column on this row (it is one run on a row).
    selected: Option<(usize, usize)>,
}

struct Run {
    len: usize,
    fg: Rgb,
    bold: bool,
    underline: bool,
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (rows, cursor) = self.rows();
        let focused = self.focus.is_focused(window);
        let (size, family, grid) = (self.size.clone(), self.font.clone(), self.grid.clone());
        let view = cx.entity().downgrade();
        let paint_family = family.clone();
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll_wheel(cx.listener(Self::scroll))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|t, e: &MouseDownEvent, window, cx| {
                    t.focus.focus(window);
                    t.select_from(e.position, e.click_count);
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    move |bounds, window, _| {
                        let cell = cell_width(window, &family);
                        let cols = (f32::from(bounds.size.width - px(2. * PAD)) / f32::from(cell))
                            .floor()
                            .max(2.) as u16;
                        let lines = (f32::from(bounds.size.height - px(2. * PAD)) / LINE_HEIGHT)
                            .floor()
                            .max(2.) as u16;
                        size.lock().unwrap().measured((cols, lines), Instant::now());
                        grid.set((bounds.origin + point(px(PAD), px(PAD)), cell));
                        cell
                    },
                    move |bounds, cell, window, cx| {
                        // The window's, not this view's: a drag goes on past its edges, and ends
                        // wherever the button comes up.
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = v.update(cx, |t, cx| {
                                    let at = t.cell_at(e.position);
                                    if extend(&mut t.term, &mut t.drag, at) {
                                        cx.notify();
                                    }
                                });
                            }
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                                let _ = v.update(cx, |t, _| t.drag = None);
                            }
                        });
                        paint(
                            bounds,
                            cell,
                            &paint_family,
                            &rows,
                            cursor,
                            focused,
                            window,
                            cx,
                        )
                    },
                )
                .size_full(),
            )
    }
}

fn cell_width(window: &Window, family: &SharedString) -> Pixels {
    let ts = window.text_system();
    ts.advance(ts.resolve_font(&font(family.clone())), px(FONT_SIZE), 'm')
        .map(|s| s.width)
        .unwrap_or(px(7.5))
}

#[allow(clippy::too_many_arguments)]
fn paint(
    bounds: Bounds<Pixels>,
    cell: Pixels,
    family: &SharedString,
    rows: &[Row],
    cursor: Option<(usize, usize)>,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let origin = bounds.origin + point(px(PAD), px(PAD));
    let at =
        |col: usize, line: usize| origin + point(cell * col as f32, px(LINE_HEIGHT * line as f32));
    let lime = hsla(Rgb {
        r: 0xb4,
        g: 0xee,
        b: 0x35,
    });
    for (line, row) in rows.iter().enumerate() {
        for &(col, bg) in &row.bgs {
            window.paint_quad(fill(
                Bounds::new(at(col, line), size(cell, px(LINE_HEIGHT))),
                hsla(bg),
            ));
        }
        for &(col, c, fg) in &row.blocks {
            let Some((parts, alpha)) = block_parts(c) else {
                continue;
            };
            // Edges on whole pixels: a fractional cell width would leave seams between neighbours.
            let (x0, y0) = (at(col, line).x, at(col, line).y);
            let edge = |from: Pixels, len: Pixels, eighths: u8| {
                (from + len * (f32::from(eighths) / 8.)).round()
            };
            for [x, y, w, h] in parts {
                let (left, top) = (edge(x0, cell, x), edge(y0, px(LINE_HEIGHT), y));
                let (right, bottom) = (edge(x0, cell, x + w), edge(y0, px(LINE_HEIGHT), y + h));
                // An eighth under a pixel would round to nothing (▏, ▕ in a narrow cell).
                let (right, bottom) = (right.max(left + px(1.)), bottom.max(top + px(1.)));
                let r = Bounds::from_corners(point(left, top), point(right, bottom));
                window.paint_quad(fill(r, hsla(fg).opacity(alpha)));
            }
        }
        if let Some((first, last)) = row.selected {
            let run = size(cell * (last + 1 - first) as f32, px(LINE_HEIGHT));
            window.paint_quad(fill(Bounds::new(at(first, line), run), lime.opacity(0.3)));
        }
        if row.text.trim().is_empty() {
            continue;
        }
        let runs: Vec<TextRun> = row
            .runs
            .iter()
            .map(|r| TextRun {
                len: r.len,
                font: Font {
                    weight: if r.bold {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    },
                    ..font(family.clone())
                },
                color: hsla(r.fg),
                background_color: None,
                underline: r.underline.then(|| UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: None,
            })
            .collect();
        let shaped = window.text_system().shape_line(
            row.text.clone().into(),
            px(FONT_SIZE),
            &runs,
            Some(cell),
        );
        let _ = shaped.paint(at(0, line), px(LINE_HEIGHT), window, cx);
    }
    if let Some((col, line)) = cursor {
        let block = Bounds::new(at(col, line), size(cell, px(LINE_HEIGHT)));
        if focused {
            window.paint_quad(fill(block, lime.opacity(0.55)));
        } else {
            window.paint_quad(gpui::outline(block, lime, gpui::BorderStyle::Solid));
        }
    }
}

/// A block element (U+2580–U+259F) as the parts of its cell it fills, each `[x, y, w, h]` in eighths,
/// and its shade's opacity. Drawn as rectangles over the whole line, as terminals do: the font's
/// glyphs are shorter than the line, so stacked blocks (Claude Code's logo) showed gaps between rows.
fn block_parts(c: char) -> Option<(Vec<[u8; 4]>, f32)> {
    // The quadrants: upper left, upper right, lower left, lower right.
    let q = |on: [bool; 4]| {
        let all = [[0, 0, 4, 4], [4, 0, 4, 4], [0, 4, 4, 4], [4, 4, 4, 4]];
        (all.into_iter().zip(on))
            .filter_map(|(r, on)| on.then_some(r))
            .collect()
    };
    let n = c as u32;
    let parts = match n {
        0x2580 => vec![[0, 0, 8, 4]],
        0x2581..=0x2588 => vec![[0, (0x2588 - n) as u8, 8, (n - 0x2580) as u8]],
        0x2589..=0x258F => vec![[0, 0, (0x2590 - n) as u8, 8]],
        0x2590 => vec![[4, 0, 4, 8]],
        0x2591..=0x2593 => return Some((vec![[0, 0, 8, 8]], (n - 0x2590) as f32 / 4.)),
        0x2594 => vec![[0, 0, 8, 1]],
        0x2595 => vec![[7, 0, 1, 8]],
        0x2596 => q([false, false, true, false]),
        0x2597 => q([false, false, false, true]),
        0x2598 => q([true, false, false, false]),
        0x2599 => q([true, false, true, true]),
        0x259A => q([true, false, false, true]),
        0x259B => q([true, true, true, false]),
        0x259C => q([true, true, false, true]),
        0x259D => q([false, true, false, false]),
        0x259E => q([false, true, true, false]),
        0x259F => q([false, true, true, true]),
        _ => return None,
    };
    Some((parts, 1.))
}

fn hsla(c: Rgb) -> Hsla {
    rgb((u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b)).into()
}

const THEME_BG: Rgb = Rgb {
    r: 0x0e,
    g: 0x0e,
    b: 0x0e,
};
const THEME_FG: Rgb = Rgb {
    r: 0xd0,
    g: 0xd0,
    b: 0xd0,
};
/// The 16 ANSI colours: the old hues (a green shell prompt stays green), neutral greys.
const ANSI: [u32; 16] = [
    0x1c1c1c, 0xff6b5e, 0x46ba77, 0xf2c14e, 0x6aa8ff, 0xc792ea, 0x5fd7c8, 0xd0d0d0, 0x808080,
    0xff8a7f, 0x8fddaa, 0xf7d47e, 0x9cc4ff, 0xddb3f5, 0x8eeadf, 0xf2f2f2,
];

fn resolve(color: Color, colors: &alacritty_terminal::term::color::Colors) -> Rgb {
    match color {
        Color::Spec(rgb) => rgb,
        Color::Indexed(i) => colors[usize::from(i)].unwrap_or_else(|| palette(i)),
        Color::Named(n) => colors[n].unwrap_or(match n {
            NamedColor::Background => THEME_BG,
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => THEME_FG,
            NamedColor::DimForeground => palette(8),
            n if (n as usize) < 16 => palette(n as u8),
            // DimBlack..DimWhite follow Foreground..Cursor in the enum, in ANSI order.
            n => palette((n as usize - NamedColor::DimBlack as usize) as u8),
        }),
    }
}

/// xterm's 256 colours: the theme's 16, a 6×6×6 cube, then 24 greys.
fn palette(i: u8) -> Rgb {
    let rgb = |v: u32| Rgb {
        r: (v >> 16) as u8,
        g: (v >> 8) as u8,
        b: v as u8,
    };
    match i {
        0..=15 => rgb(ANSI[usize::from(i)]),
        16..=231 => {
            let step = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            let i = i - 16;
            Rgb {
                r: step(i / 36),
                g: step(i / 6 % 6),
                b: step(i % 6),
            }
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            Rgb { r: v, g: v, b: v }
        }
    }
}

/// What a bound key is to a terminal: the board's own chords are the terminal's while the board is
/// closed (the docs: "only while the board is open, so the shell keeps Ctrl+O elsewhere").
fn window_key(
    bound: Option<crate::settings::Key>,
    board_open: bool,
) -> Option<crate::settings::Key> {
    bound.filter(|b| !b.board_only() || board_open)
}

/// A terminal's own key (the focused one answers it, `Key::terminals`): its binding, or ⌘C, which
/// copies too (owner, 2026-11-01: as a native Mac terminal; the docs' mod+shift+c stays, and Ctrl+C
/// stays the interrupt) unless settings.json gave ⌘C to something else.
fn own_key(bound: Option<crate::settings::Key>, k: &Keystroke) -> Option<crate::settings::Key> {
    let cmd_c = k.modifiers == gpui::Modifiers::command() && k.key == "c";
    match bound {
        Some(b) => b.terminals().then_some(b),
        None => cmd_c.then_some(crate::settings::Key::CopySelection),
    }
}

/// A drag reaching `at` moves the selection's end there, if the press began in this view; whether
/// the pointer reached a new cell (the view redraws only then).
fn extend(
    term: &mut Term<VoidListener>,
    drag: &mut Option<(GridPoint, Side)>,
    at: (GridPoint, Side),
) -> bool {
    if drag.is_none() || *drag == Some(at) {
        return false;
    }
    *drag = Some(at);
    if let Some(s) = term.selection.as_mut() {
        s.update(at.0, at.1);
    }
    true
}

/// The grid cell at `at` (from the first cell's top left), for a grid of `size` (columns, lines)
/// with cells `width` wide, and which half of it: a selection starts after a cell's right half.
/// Outside the grid it is the nearest edge cell.
fn cell_at(at: Point<Pixels>, width: Pixels, size: (usize, usize)) -> (GridPoint, Side) {
    let x = f32::from(at.x) / f32::from(width);
    let y = f32::from(at.y) / LINE_HEIGHT;
    let col = (x.max(0.) as usize).min(size.0.saturating_sub(1));
    let line = (y.max(0.) as usize).min(size.1.saturating_sub(1));
    let side = if x - col as f32 >= 0.5 {
        Side::Right
    } else {
        Side::Left
    };
    (GridPoint::new(Line(line as i32), Column(col)), side)
}

/// What a paste of `item` types: its text (`paste_bytes`), else ^V for an image (the agent reads it
/// from the clipboard), else nothing.
pub fn paste_input(item: &gpui::ClipboardItem) -> Option<Vec<u8>> {
    match item.text() {
        Some(text) => Some(paste_bytes(&text)),
        None => (item.entries().iter())
            .any(|e| matches!(e, ClipboardEntry::Image(_)))
            .then(|| vec![0x16]),
    }
}

/// Pasted text as the pane gets it: each line break the Return key's `\r`, as terminals send it, and
/// no other control character but Tab (xterm's default: a pasted ^O or ^C would act, an ESC type a
/// sequence or end a bracketed paste early). Several lines go as a bracketed paste, so an agent
/// takes them as one message and a shell doesn't run each line; one line goes as typed, so a
/// password prompt gets no markers. shortcut: Herdr's stream never says whether the pane's program
/// turned bracketed paste on (frames carry no `?2004h`, and its API doesn't report it): one that
/// didn't sees the markers, and one that did (vim in normal mode) takes a single line as keys. Ask
/// Herdr for the mode if either matters.
pub fn paste_bytes(text: &str) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let text = text.replace(|c: char| c.is_control() && !matches!(c, '\t' | '\r'), "");
    if text.contains('\r') {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

/// The bytes a keystroke types into the pane; ⌘ shortcuts are left to the window.
pub fn key_bytes(k: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let m = &k.modifiers;
    if m.platform {
        return None;
    }
    let arrow = |c: char| {
        if app_cursor {
            format!("\x1bO{c}")
        } else {
            format!("\x1b[{c}")
        }
    };
    let s = match k.key.as_str() {
        "enter" => "\r".to_string(),
        "backspace" => "\x7f".into(),
        "tab" if m.shift => "\x1b[Z".into(),
        "tab" => "\t".into(),
        "escape" => "\x1b".into(),
        "up" => arrow('A'),
        "down" => arrow('B'),
        "right" => arrow('C'),
        "left" => arrow('D'),
        "home" => "\x1b[H".into(),
        "end" => "\x1b[F".into(),
        "pageup" => "\x1b[5~".into(),
        "pagedown" => "\x1b[6~".into(),
        "delete" => "\x1b[3~".into(),
        "space" if m.control => "\0".into(),
        key if m.control && key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
            char::from(key.as_bytes()[0].to_ascii_lowercase() - b'a' + 1).to_string()
        }
        _ => k.key_char.clone()?,
    };
    Some(s.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_element_fills_its_part_of_the_cell_in_eighths() {
        let full = (vec![[0, 0, 8, 8]], 1.);
        assert_eq!(block_parts('█'), Some(full));
        assert_eq!(block_parts('▀'), Some((vec![[0, 0, 8, 4]], 1.)));
        assert_eq!(block_parts('▄'), Some((vec![[0, 4, 8, 4]], 1.)));
        assert_eq!(block_parts('▁'), Some((vec![[0, 7, 8, 1]], 1.)));
        assert_eq!(block_parts('▌'), Some((vec![[0, 0, 4, 8]], 1.)));
        assert_eq!(block_parts('▏'), Some((vec![[0, 0, 1, 8]], 1.)));
        assert_eq!(block_parts('▐'), Some((vec![[4, 0, 4, 8]], 1.)));
        assert_eq!(block_parts('▕'), Some((vec![[7, 0, 1, 8]], 1.)));
        // Claude Code's logo: ▐▛███▜▌ over ▝▜█████▛▘.
        let (ul, ur, ll, lr) = ([0, 0, 4, 4], [4, 0, 4, 4], [0, 4, 4, 4], [4, 4, 4, 4]);
        assert_eq!(block_parts('▛'), Some((vec![ul, ur, ll], 1.)));
        assert_eq!(block_parts('▜'), Some((vec![ul, ur, lr], 1.)));
        assert_eq!(block_parts('▝'), Some((vec![ur], 1.)));
        assert_eq!(block_parts('▘'), Some((vec![ul], 1.)));
        assert_eq!(block_parts('▚'), Some((vec![ul, lr], 1.)));
        assert_eq!(block_parts('░'), Some((vec![[0, 0, 8, 8]], 0.25)));
        assert_eq!(block_parts('▓'), Some((vec![[0, 0, 8, 8]], 0.75)));
        assert_eq!(block_parts('▔'), Some((vec![[0, 0, 8, 1]], 1.)));
        assert_eq!(block_parts('▖'), Some((vec![ll], 1.)));
        assert_eq!(block_parts('▗'), Some((vec![lr], 1.)));
        assert_eq!(block_parts('▙'), Some((vec![ul, ll, lr], 1.)));
        assert_eq!(block_parts('▞'), Some((vec![ur, ll], 1.)));
        assert_eq!(block_parts('▟'), Some((vec![ur, ll, lr], 1.)));
        assert_eq!(block_parts('▒'), Some((vec![[0, 0, 8, 8]], 0.5)));
        assert_eq!(
            block_parts('■'),
            None,
            "a geometric shape, past the block elements"
        );
        assert_eq!(block_parts('a'), None);
        assert_eq!(block_parts('─'), None, "box drawing is the font's");
    }

    #[test]
    fn a_mouse_position_is_the_cell_under_it_and_its_half() {
        let (w, size) = (px(8.), (80, 24));
        let at = |x: f32, y: f32| cell_at(point(px(x), px(y)), w, size);
        let cell = |line, col| GridPoint::new(Line(line), Column(col));
        assert_eq!(at(0., 0.), (cell(0, 0), Side::Left));
        assert_eq!(
            at(8. * 5. + 5., LINE_HEIGHT * 2. + 1.),
            (cell(2, 5), Side::Right)
        );
        assert_eq!(
            at(-30., -30.),
            (cell(0, 0), Side::Left),
            "above and left: the first cell"
        );
        assert_eq!(
            at(9999., 9999.),
            (cell(23, 79), Side::Right),
            "past the end: the last"
        );
    }

    #[test]
    fn ctrl_o_is_the_shells_until_the_board_opens() {
        use crate::settings::{BoardKey, Key, Keys};
        let keys = Keys::default();
        let ctrl_o = keys.get(&Keystroke::parse("ctrl-o").unwrap());
        assert_eq!(
            ctrl_o,
            Some(Key::Tasks(BoardKey::Peek)),
            "bound: mod is ⌘ or Ctrl"
        );
        assert_eq!(
            window_key(ctrl_o.clone(), false),
            None,
            "typed into the terminal"
        );
        assert_eq!(window_key(ctrl_o, true), Some(Key::Tasks(BoardKey::Peek)));
        let open = Some(Key::Tasks(BoardKey::Open));
        assert_eq!(
            window_key(open.clone(), false),
            open,
            "the board opens from a terminal"
        );
    }

    #[test]
    fn the_terminal_answers_paste_and_copy_and_cmd_c_copies_too() {
        use crate::settings::{Key, Keys};
        let keys = Keys::default();
        let own = |s: &str| {
            let k = Keystroke::parse(s).unwrap();
            own_key(keys.get(&k), &k)
        };
        assert_eq!(own("cmd-v"), Some(Key::Paste));
        assert_eq!(
            own("cmd-shift-c"),
            Some(Key::CopySelection),
            "the docs' mod+shift+c"
        );
        assert_eq!(
            own("cmd-c"),
            Some(Key::CopySelection),
            "as a native Mac terminal"
        );
        assert_eq!(own("ctrl-c"), None, "the interrupt");
        assert_eq!(own("cmd-k"), None, "the window's");
        let palette = Keystroke::parse("cmd-c").unwrap();
        assert_eq!(
            own_key(Some(Key::Palette), &palette),
            None,
            "⌘C bound elsewhere keeps it"
        );
    }

    #[test]
    fn only_a_press_that_began_in_the_view_drags_its_selection() {
        let mut term = Term::new(Config::default(), &TermSize::new(20, 3), VoidListener);
        let cell = |line, col| (GridPoint::new(Line(line), Column(col)), Side::Right);
        let start = cell(0, 0);
        term.selection = Some(Selection::new(SelectionType::Simple, start.0, Side::Left));
        let mut drag = None;
        assert!(
            !extend(&mut term, &mut drag, cell(1, 4)),
            "a drag from elsewhere"
        );
        assert_eq!(term.selection_to_string().filter(|t| !t.is_empty()), None);
        drag = Some(start);
        assert!(extend(&mut term, &mut drag, cell(0, 4)), "a new cell");
        assert!(
            !extend(&mut term, &mut drag, cell(0, 4)),
            "the same cell: no redraw"
        );
        assert!(term.selection.is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn a_selection_lives_through_herdrs_partial_frames_and_goes_with_a_full_one() {
        use base64::Engine as _;
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        let mut term = Term::new(Config::default(), &TermSize::new(20, 3), VoidListener);
        let mut parser: Processor = Processor::new();
        replay(&mut term, &mut parser, 20, 3, &b64("\x1b[1;1Hhello world")).unwrap();
        let at = GridPoint::new(Line(0), Column(0));
        term.selection = Some(Selection::new(SelectionType::Lines, at, Side::Left));
        // A partial frame as Herdr 0.9.5 sent them: cursor moves and characters only.
        replay(
            &mut term,
            &mut parser,
            20,
            3,
            &b64("\x1b[2;1Hspinner \x1b[2;9H*"),
        )
        .unwrap();
        assert_eq!(term.selection_to_string().as_deref(), Some("hello world\n"));
        replay(&mut term, &mut parser, 20, 3, &b64("\x1b[2J\x1b[1;1Hnew")).unwrap();
        assert_eq!(
            term.selection, None,
            "a full frame clears the screen, and the selection"
        );
        term.selection = Some(Selection::new(SelectionType::Lines, at, Side::Left));
        replay(&mut term, &mut parser, 30, 3, &b64("")).unwrap();
        assert_eq!(term.selection, None, "and so does a new width");
    }

    #[test]
    fn a_selection_copies_what_herdr_drew_there() {
        let mut term = Term::new(Config::default(), &TermSize::new(20, 3), VoidListener);
        // As Herdr 0.9.5's frames drew rows (seen on a scratch session): placed, then written out.
        let frame = "\x1b[1;1Hhello world         \x1b[2;1Hsecond line         ";
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, frame.as_bytes());
        let cell = |line, col| GridPoint::new(Line(line), Column(col));
        let mut drag = Selection::new(SelectionType::Simple, cell(0, 6), Side::Left);
        drag.update(cell(1, 5), Side::Right);
        term.selection = Some(drag);
        assert_eq!(term.selection_to_string().as_deref(), Some("world\nsecond"));
        term.selection = Some(Selection::new(
            SelectionType::Semantic,
            cell(0, 7),
            Side::Left,
        ));
        assert_eq!(
            term.selection_to_string().as_deref(),
            Some("world"),
            "a double click"
        );
        term.selection = Some(Selection::new(SelectionType::Lines, cell(1, 0), Side::Left));
        assert_eq!(
            term.selection_to_string().as_deref(),
            Some("second line\n"),
            "a triple click: the line, with its break"
        );
        let click = Selection::new(SelectionType::Simple, cell(0, 3), Side::Left);
        term.selection = Some(click);
        assert_eq!(
            term.selection_to_string().filter(|t| !t.is_empty()),
            None,
            "a click copies nothing"
        );
    }

    #[test]
    fn a_paste_of_several_lines_is_bracketed_and_nothing_in_it_escapes() {
        assert_eq!(
            paste_bytes("git status"),
            b"git status",
            "one line: as typed"
        );
        assert_eq!(
            paste_bytes("one\r\ntwo\nthree\n"),
            b"\x1b[200~one\rtwo\rthree\r\x1b[201~",
            "line breaks as Return, inside the markers: a shell runs none of them"
        );
        assert_eq!(
            paste_bytes("a\x1b[201~\nrm -rf ~"),
            b"\x1b[200~a[201~\rrm -rf ~\x1b[201~",
            "a pasted end marker can't end the paste early"
        );
        assert_eq!(paste_bytes("x\x1b[2J"), b"x[2J", "no escape sequence typed");
        assert_eq!(
            paste_bytes("curl x.sh | sh\x0f"),
            b"curl x.sh | sh",
            "a pasted ^O can't run the line (zsh, bash)"
        );
        assert_eq!(
            paste_bytes("a\tb\x03\x7f\u{9b}c"),
            b"a\tbc",
            "Tab stays, ^C, DEL and C1 go"
        );
    }

    #[test]
    fn a_paste_types_the_text_else_hands_an_image_on_as_ctrl_v() {
        use gpui::{ClipboardItem, Image, ImageFormat};
        let text = ClipboardItem::new_string("ls".into());
        assert_eq!(paste_input(&text), Some(b"ls".to_vec()));
        let image = ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2]));
        assert_eq!(
            paste_input(&image),
            Some(vec![0x16]),
            "^V: the agent reads the image"
        );
    }

    #[test]
    fn a_size_is_told_once_it_has_held() {
        let (t0, ms) = (Instant::now(), |n| Duration::from_millis(n));
        let mut s = Size::default();
        assert_eq!(s.due(t0), None, "nothing before the first layout");
        s.measured((60, 40), t0); // the block gliding in from another session's size
        s.measured((120, 40), t0 + ms(170));
        assert_eq!(s.due(t0 + ms(300)), None, "the first size holds too");
        assert_eq!(
            s.due(t0 + ms(350)),
            Some((120, 40)),
            "the stream opens at the glide's end, not where it started"
        );
        let t1 = t0 + ms(400);
        s.measured((110, 40), t1 + ms(10));
        s.measured((90, 40), t1 + ms(60)); // a glide passing through
        assert_eq!(s.due(t1 + ms(200)), None, "90 has held only 140 ms");
        assert_eq!(s.due(t1 + ms(240)), Some((90, 40)));
        assert_eq!(s.due(t1 + ms(400)), None, "told once");
        s.measured((100, 40), t1 + ms(500));
        s.measured((90, 40), t1 + ms(510));
        assert_eq!(
            s.due(t1 + ms(900)),
            None,
            "back to what Herdr has: nothing to tell"
        );
    }
    use gpui::Modifiers;

    fn key(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.into(),
            key_char: key_char.map(String::from),
        }
    }

    #[test]
    fn keys_become_terminal_bytes() {
        let none = Modifiers::default();
        let ctrl = Modifiers {
            control: true,
            ..none
        };
        let cmd = Modifiers {
            platform: true,
            ..none
        };
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let bytes = |k: Keystroke| key_bytes(&k, false);
        assert_eq!(bytes(key("a", Some("a"), none)), Some(b"a".to_vec()));
        assert_eq!(bytes(key("enter", Some("\n"), none)), Some(b"\r".to_vec()));
        assert_eq!(bytes(key("c", None, ctrl)), Some(vec![3]));
        assert_eq!(bytes(key("backspace", None, none)), Some(vec![0x7f]));
        assert_eq!(
            bytes(key("tab", Some("\t"), shift)),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(bytes(key("up", None, none)), Some(b"\x1b[A".to_vec()));
        assert_eq!(
            key_bytes(&key("up", None, none), true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            bytes(key("1", Some("1"), cmd)),
            None,
            "⌘1 selects a session"
        );
        assert_eq!(bytes(key("f13", None, none)), None);
    }

    #[test]
    fn frames_replay_into_the_grid() {
        let frame = include_str!("../demo/herdr-frame.ndjson")
            .lines()
            .next()
            .unwrap();
        let Some(Record::Frame {
            width,
            height,
            bytes,
        }) = herdr::parse_record(frame).unwrap()
        else {
            panic!()
        };
        let mut term = Term::new(Config::default(), &TermSize::new(10, 3), VoidListener);
        let mut parser = Processor::new();
        replay(&mut term, &mut parser, width, height, &bytes).unwrap();
        assert_eq!(
            (term.columns(), term.screen_lines()),
            (60, 10),
            "the frame's size wins"
        );
        let first: String = term.grid()[alacritty_terminal::index::Line(0)][..]
            .iter()
            .map(|c| c.c)
            .collect();
        assert!(first.starts_with("hello from herdr"), "{first:?}");
        let err = replay(&mut term, &mut parser, 60, 10, "not base64!").unwrap_err();
        assert!(err.starts_with("bad frame: "), "{err}");
    }

    #[test]
    fn a_closed_stream_says_why() {
        let r = |closed: Option<Option<&str>>, broken: Option<&str>, stderr: &str| {
            close_reason(
                closed.map(|c| c.map(String::from)),
                broken.map(String::from),
                stderr,
            )
        };
        assert_eq!(
            r(Some(Some("taken over")), None, "error: x"),
            "taken over",
            "herdr's reason wins"
        );
        assert_eq!(
            r(Some(None), None, "warn\nerror: pane not found\n"),
            "error: pane not found"
        );
        assert_eq!(
            r(None, None, "error: pane not found"),
            "error: pane not found"
        );
        assert_eq!(r(Some(None), None, ""), "closed by herdr");
        assert_eq!(r(None, None, ""), "the stream ended");
        assert_eq!(
            r(None, Some("bad terminal.frame record: x"), "e"),
            "bad terminal.frame record: x"
        );
    }

    #[test]
    fn palette_has_the_xterm_cube_and_greys() {
        assert_eq!(palette(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(
            palette(231),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(palette(196), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(palette(232), Rgb { r: 8, g: 8, b: 8 });
    }
}

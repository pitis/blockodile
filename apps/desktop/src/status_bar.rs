//! Autopilot in the macOS menu bar (#109): an icon for its state (`model::bar_icon`), whose click
//! opens its panel (`bar_panel`). Closing the window keeps Blockodile here (the owner's
//! choice): the window is only ordered out (`hide_main`), and the app stays up for the panel.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSColor, NSImage, NSImageSymbolConfiguration, NSScreen, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength, NSView, NSWindow, NSWindowButton,
    NSWindowDidExitFullScreenNotification, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNotificationCenter, NSString};
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::model::Tint;

/// What a click on the icon does (`Bar::new`'s `on_click`).
type OnClick = Box<dyn FnMut()>;

thread_local! {
    static ON_CLICK: RefCell<Option<OnClick>> = const { RefCell::new(None) };
    /// The window's own NSWindow, which closing only orders out.
    static MAIN: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    /// It was in full screen when it closed, so it goes back there when it's shown again.
    static WAS_FULL: Cell<bool> = const { Cell::new(false) };
    /// A close waiting for full screen's exit to end (`ExitWatch`), and which close it is.
    static CLOSING: Cell<bool> = const { Cell::new(false) };
    static CLOSES: Cell<u32> = const { Cell::new(0) };
    /// Told when MAIN is out of full screen; the notification centre doesn't keep it alive.
    static WATCH: RefCell<Option<Retained<ExitWatch>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BlockodileFullScreenExit"]
    struct ExitWatch;

    impl ExitWatch {
        /// MAIN is out of full screen, AppKit's animation over: a close that waited for it goes on.
        #[unsafe(method(exited:))]
        fn exited(&self, _note: Option<&AnyObject>) {
            if CLOSING.replace(false) {
                // Only once it's hidden: a reopen mid-exit mustn't toggle it back mid-animation.
                WAS_FULL.set(true);
                hide_main();
            }
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BlockodileStatusTarget"]
    struct Target;

    impl Target {
        /// The icon clicked.
        #[unsafe(method(click:))]
        fn click(&self, _sender: Option<&AnyObject>) {
            ON_CLICK.with_borrow_mut(|f| {
                if let Some(f) = f {
                    f()
                }
            });
        }
    }
);

/// The menu bar item: its icon and tooltip, and what a click does.
pub struct Bar {
    item: Retained<NSStatusItem>,
    /// A control's target is weak: this keeps it.
    _target: Retained<Target>,
    shown: Option<(&'static str, Option<Tint>, String)>,
}

impl Bar {
    /// The item, empty until `show`; `on_click` runs on each click. None off the main thread.
    pub fn new(on_click: impl FnMut() + 'static) -> Option<Bar> {
        let mtm = MainThreadMarker::new()?;
        ON_CLICK.set(Some(Box::new(on_click)));
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let this = Target::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init, on a fresh instance.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        if let Some(b) = item.button(mtm) {
            // SAFETY: `click:` is Target's, and `Bar` keeps the target alive.
            unsafe {
                b.setTarget(Some(&target));
                b.setAction(Some(sel!(click:)));
            }
        }
        Some(Bar {
            item,
            _target: target,
            shown: None,
        })
    }

    /// Shows `icon` (an SF Symbol) and `tip`, when either changed.
    pub fn show(&mut self, icon: &'static str, tint: Option<Tint>, tip: &str) {
        let now = (icon, tint, tip.to_string());
        let Some(mtm) = MainThreadMarker::new().filter(|_| self.shown.as_ref() != Some(&now))
        else {
            return;
        };
        if let Some(b) = self.item.button(mtm) {
            let image = image(icon, tint);
            // No symbol by that name: a word, so the item keeps a width and its panel.
            let title = if image.is_none() { "Autopilot" } else { "" };
            b.setImage(image.as_deref());
            b.setTitle(&NSString::from_str(title));
            b.setToolTip(Some(&NSString::from_str(tip)));
        }
        self.shown = Some(now);
    }

    /// Where the icon is, in global coordinates from the main display's top left (where gpui places
    /// a window given no display): its left edge, its bottom, and its own screen's right edge. Not
    /// `cx.displays()`' bounds: gpui 0.2.2 gives every display an origin of 0, 0.
    pub fn anchor(&self) -> Option<(f64, f64, f64)> {
        let mtm = MainThreadMarker::new()?;
        let window = self.item.button(mtm)?.window()?;
        let (frame, screen) = (window.frame(), window.screen()?.frame());
        // AppKit counts up from the main display's bottom.
        let main = NSScreen::screens(mtm).firstObject()?.frame();
        let right = screen.origin.x + screen.size.width;
        Some((frame.origin.x, main.size.height - frame.origin.y, right))
    }
}

/// SF Symbol `name`, in the menu bar's own colour (a template) or in `tint`'s.
fn image(name: &str, tint: Option<Tint>) -> Option<Retained<NSImage>> {
    let (name, said) = (NSString::from_str(name), NSString::from_str("Autopilot"));
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&name, Some(&said))?;
    let Some(tint) = tint else {
        image.setTemplate(true);
        return Some(image);
    };
    let colours = match tint {
        Tint::Yellow => [NSColor::blackColor(), NSColor::systemYellowColor()],
        Tint::Green => [NSColor::whiteColor(), NSColor::systemGreenColor()],
    };
    let palette = NSArray::from_retained_slice(&colours);
    let config = NSImageSymbolConfiguration::configurationWithPaletteColors(&palette);
    // Uncoloured rather than none, as the menu bar app's `?? base`.
    let image = image.imageWithSymbolConfiguration(&config).unwrap_or(image);
    image.setTemplate(false);
    Some(image)
}

/// A gpui window's NSWindow.
fn ns_window(window: &gpui::Window) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
        return None;
    };
    // SAFETY: gpui's own content view, alive while its window is.
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Keeps the window's NSWindow, for `hide_main` and `show_main`, and watches it leave full screen.
pub fn set_main(window: &gpui::Window) {
    let center = NSNotificationCenter::defaultCenter();
    if let Some(old) = WATCH.take() {
        // SAFETY: an observer this added; gone from the centre before it's dropped.
        unsafe { center.removeObserver(&old) };
    }
    let w = ns_window(window);
    if let (Some(w), Some(mtm)) = (&w, MainThreadMarker::new()) {
        let this = ExitWatch::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init on a freshly allocated object.
        let watch: Retained<ExitWatch> = unsafe { msg_send![super(this), init] };
        let window: &AnyObject = w;
        // SAFETY: `exited:` is ExitWatch's and takes the notification; WATCH keeps it alive until
        // it's removed above. The name is AppKit's own constant.
        unsafe {
            center.addObserver_selector_name_object(
                &watch,
                sel!(exited:),
                Some(NSWindowDidExitFullScreenNotification),
                Some(window),
            )
        };
        WATCH.set(Some(watch));
    }
    MAIN.set(w);
}

/// The window off screen, Blockodile still up (in the menu bar, and the Dock).
fn hide_main() {
    MAIN.with_borrow(|w| {
        if let Some(w) = w {
            w.orderOut(None);
        }
    });
}

fn main_full() -> bool {
    MAIN.with_borrow(|w| {
        w.as_ref()
            .is_some_and(|w| w.styleMask().contains(NSWindowStyleMask::FullScreen))
    })
}

/// Closing the window: off screen, Blockodile still up. One in full screen leaves it first and is
/// ordered out when AppKit says the exit is over (`ExitWatch`): ordered out in full screen, or while
/// it animates out (its style mask loses FullScreen as that starts), it left its Space behind, empty
/// and black (#139).
pub fn close_main(cx: &mut gpui::App) {
    if CLOSING.get() {
        return; // a second click while it leaves full screen
    }
    if !main_full() {
        return hide_main();
    }
    let n = CLOSES.get().wrapping_add(1);
    CLOSES.set(n);
    CLOSING.set(true);
    MAIN.with_borrow(|w| {
        if let Some(w) = w {
            w.toggleFullScreen(None);
        }
    });
    // shortcut: AppKit ignoring the toggle would leave every later close waiting; after 3 s (its
    // animation takes under one) the window stays up and the next close tries again.
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(3)).await;
        if CLOSES.get() == n {
            CLOSING.set(false);
        }
    })
    .detach();
}

/// The window back on screen, minimised or not (the caller activates the app).
pub fn show_main() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).unhide(None);
    }
    MAIN.with_borrow(|w| {
        if let Some(w) = w {
            if w.isMiniaturized() {
                w.deminiaturize(None);
            }
            CLOSING.set(false);
            w.makeKeyAndOrderFront(None);
            if WAS_FULL.replace(false) && !w.styleMask().contains(NSWindowStyleMask::FullScreen) {
                w.toggleFullScreen(None);
            }
        }
    });
}

/// What fits gpui window `window` to a height, its top kept where it is: AppKit's own resize keeps
/// the bottom. Called later, outside gpui's update (it reaches gpui's resize at once).
pub fn fitter(window: &gpui::Window) -> Option<impl FnOnce(f64) + 'static> {
    let w = ns_window(window)?;
    Some(move |height: f64| {
        let mut frame = w.frame();
        frame.origin.y += frame.size.height - height;
        frame.size.height = height;
        w.setFrame_display(frame, true);
    })
}

/// Without the close, minimise and zoom buttons gpui's windows keep: a menu bar panel's.
pub fn bare(window: &gpui::Window) {
    let Some(w) = ns_window(window) else {
        return;
    };
    for b in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(b) = w.standardWindowButton(b) {
            b.setHidden(true);
        }
    }
}

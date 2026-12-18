//! The Buddy's native window: a borderless, non-activating `NSPanel` that floats over every app and Space,
//! holding one layer-backed view that turns the mouse into a click, a drag or a menu, and draws the robot,
//! its badge or the Compact pill with Core Animation layers.
//!
//! Every function here touches AppKit and so takes a `MainThreadMarker`: the only way in from elsewhere is
//! `app.run_on_main_thread`. The panel lives in a `thread_local!` on the main thread, and no `RefCell` borrow
//! is ever held while AppKit runs, because a drag or a menu spins a nested event loop that can call back in.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibilityButtonRole, NSAccessibilityPostNotification, NSAccessibilityValueChangedNotification, NSApplication,
    NSApplicationDidChangeScreenParametersNotification, NSBackingStoreType, NSColor, NSEvent, NSEventModifierFlags,
    NSFloatingWindowLevel, NSMenu, NSMenuItem, NSPanel, NSResponder, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, NSWorkspaceDidWakeNotification,
};
use objc2_core_foundation::{CFData, CGFloat};
use objc2_core_graphics::{CGColor, CGColorRenderingIntent, CGDataProvider, CGImage};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{kCAAlignmentCenter, kCAFilterNearest, kCAGravityResize, CALayer, CATextLayer, CATransaction};

use super::clips::{self, Clip, CELL, COLUMNS, ROWS};
use super::place::{Rect, Screen, PANEL_SIZE};

/// Pointer travel, in points, that turns a press into a drag. Below it a wobbly click is still a click.
pub const DRAG_THRESHOLD: f64 = 5.0;

/// One press of the mouse, from `mouseDown` to `mouseUp`. Pure, so the click-or-drag rule is tested without AppKit.
#[derive(Clone, Debug, PartialEq)]
pub struct Gesture {
    /// Pointer at the press, in screen points.
    start: (f64, f64),
    /// Panel origin at the press, so a drag moves the panel by exactly the pointer's travel.
    origin: (f64, f64),
    /// The target when the press began: what the user saw is what a click opens, even if the target changes
    /// before the button comes up.
    target: Option<String>,
    dragging: bool,
}

/// What a pointer movement means for the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Movement {
    /// Still inside the click threshold.
    Still,
    /// The press just became a drag; move the panel to this origin.
    DragStarted((f64, f64)),
    /// An ongoing drag; move the panel to this origin.
    Drag((f64, f64)),
}

/// How a press ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Release {
    Click(Option<String>),
    DragEnded,
}

impl Gesture {
    pub fn down(pointer: (f64, f64), origin: (f64, f64), target: Option<String>) -> Self {
        Gesture { start: pointer, origin, target, dragging: false }
    }

    pub fn moved(&mut self, pointer: (f64, f64)) -> Movement {
        let (dx, dy) = (pointer.0 - self.start.0, pointer.1 - self.start.1);
        let to = (self.origin.0 + dx, self.origin.1 + dy);
        if self.dragging {
            return Movement::Drag(to);
        }
        // NaN never compares greater, so a bad pointer reading stays a click rather than throwing the panel.
        if (dx * dx + dy * dy).sqrt() > DRAG_THRESHOLD {
            self.dragging = true;
            return Movement::DragStarted(to);
        }
        Movement::Still
    }

    pub fn up(self) -> Release {
        if self.dragging {
            Release::DragEnded
        } else {
            Release::Click(self.target)
        }
    }
}

/// One line of the right-click menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Item { title: String, tag: isize },
    Separator,
}

/// What the panel reports back. Each runs on the main thread inside an AppKit event, with no panel borrow held.
pub struct Callbacks {
    /// A press released without a drag, with the target captured when it began. VoiceOver's press comes here too.
    pub click: Box<dyn Fn(Option<String>)>,
    /// A drag ended with the panel at this origin, in screen points.
    pub drag_ended: Box<dyn Fn((f64, f64))>,
    /// The entries for a right-click or Control-click menu; an empty list opens nothing.
    pub menu: Box<dyn Fn() -> Vec<MenuEntry>>,
    /// A menu entry was chosen, by its tag.
    pub menu_chosen: Box<dyn Fn(isize)>,
    /// The displays changed or the Mac woke: the panel may now be off screen.
    pub screens_changed: Box<dyn Fn()>,
    /// Reduce Motion was switched, with its new value.
    pub motion_changed: Box<dyn Fn(bool)>,
}

/// An sRGB colour, each part 0 to 1.
pub type Rgb = (f64, f64, f64);

/// The small circle on the robot's shoulder.
#[derive(Clone, Debug, PartialEq)]
pub struct BadgeLook {
    pub text: String,
    pub colour: Rgb,
}

/// What the view shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    /// One frame of the atlas, with or without a badge.
    Buddy { clip: Clip, column: u32, badge: Option<BadgeLook> },
    /// A rounded pill with a status dot and a number; no atlas is decoded for it.
    Compact { dot: Rgb, number: String },
}

/// The layers the view draws with, made once with the panel.
struct Layers {
    sprite: Retained<CALayer>,
    badge: Retained<CALayer>,
    badge_text: Retained<CATextLayer>,
    pill: Retained<CALayer>,
    dot: Retained<CALayer>,
    pill_text: Retained<CATextLayer>,
}

struct Panel {
    window: Retained<BuddyPanel>,
    view: Retained<BuddyView>,
    /// Menu items and notification centres hold their target weakly, so the panel keeps it alive.
    menu_target: Retained<MenuTarget>,
    layers: Rc<Layers>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static CALLBACKS: RefCell<Option<Rc<Callbacks>>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
    /// What VoiceOver reads for the Buddy.
    static LABEL: RefCell<String> = const { RefCell::new(String::new()) };
    /// The atlas cut into its 20 frames, decoded the first time the Buddy draws and kept for the life of the app.
    static FRAMES: RefCell<Option<Rc<Vec<objc2_core_foundation::CFRetained<CGImage>>>>> = const { RefCell::new(None) };
}

/// The callbacks, cloned out so the `RefCell` is free again before any of them runs.
fn callbacks() -> Option<Rc<Callbacks>> {
    CALLBACKS.with(|c| c.try_borrow().ok().and_then(|c| c.clone()))
}

fn current_target() -> Option<String> {
    TARGET.with(|t| t.try_borrow().ok().and_then(|t| t.clone()))
}

fn current_label() -> String {
    LABEL.with(|l| l.try_borrow().map(|l| l.clone()).unwrap_or_default())
}

fn layers() -> Option<Rc<Layers>> {
    PANEL.with(|p| p.try_borrow().ok().and_then(|p| p.as_ref().map(|p| p.layers.clone())))
}

/// Whether RustyCode is the active app; logged beside each gesture so a live check can prove the Buddy never
/// activated it.
fn app_active(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm).isActive()
}

define_class!(
    // SAFETY: NSPanel has no subclassing requirements beyond calling its designated initialiser, which
    // `BuddyPanel::new` does, and this class does not implement Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustyCodeBuddyPanel"]
    struct BuddyPanel;

    unsafe impl NSObjectProtocol for BuddyPanel {}

    impl BuddyPanel {
        // The panel must never take the keyboard or become the main window: typing in another app goes on
        // reaching that app while the Buddy changes state or is dragged.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            false
        }
    }
);

impl BuddyPanel {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // NonactivatingPanel is what keeps a click on the Buddy from bringing RustyCode forward; it is only
        // valid on an NSPanel.
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        // SAFETY: `initWithContentRect:styleMask:backing:defer:` is NSWindow's designated initialiser, called
        // once on a freshly allocated instance on the main thread, with argument types that match its signature.
        unsafe {
            msg_send![super(this), initWithContentRect: frame, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
        }
    }
}

/// The view's per-instance state.
#[derive(Default)]
struct ViewIvars {
    gesture: RefCell<Option<Gesture>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling its designated initialiser, which
    // `BuddyView::new` does, and this class does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustyCodeBuddyView"]
    #[ivars = ViewIvars]
    struct BuddyView;

    unsafe impl NSObjectProtocol for BuddyView {}

    impl BuddyView {
        // The first click on an inactive app's window is normally swallowed to activate it; the Buddy must act
        // on that first click.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // Moving is done by hand in `mouseDragged:`, so AppKit must not also drag the window.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            // Control-click is the one-button mouse's right-click.
            if event.modifierFlags().contains(NSEventModifierFlags::Control) {
                self.open_menu(event);
                return;
            }
            let Some(window) = self.window() else { return };
            let pointer = NSEvent::mouseLocation();
            let origin = window.frame().origin;
            self.set_gesture(Some(Gesture::down((pointer.x, pointer.y), (origin.x, origin.y), current_target())));
            log::debug!("buddy panel: mouse down (app active: {})", app_active(self.mtm()));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            let pointer = NSEvent::mouseLocation();
            // The borrow ends with this statement, before AppKit moves the window.
            let movement = match self.ivars().gesture.try_borrow_mut() {
                Ok(mut g) => g.as_mut().map(|g| g.moved((pointer.x, pointer.y))),
                Err(_) => None,
            };
            let to = match movement {
                Some(Movement::DragStarted(to)) => {
                    log::info!("buddy panel: drag started (app active: {})", app_active(self.mtm()));
                    to
                }
                Some(Movement::Drag(to)) => to,
                Some(Movement::Still) | None => return,
            };
            if let Some(window) = self.window() {
                window.setFrameOrigin(NSPoint::new(to.0, to.1));
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            // None when the panel was hidden mid-gesture, which cleared the press: nothing to finish.
            let Some(gesture) = self.take_gesture() else { return };
            let active = app_active(self.mtm());
            let Some(cb) = callbacks() else { return };
            match gesture.up() {
                Release::Click(target) => {
                    log::info!("buddy panel: click received (has target: {}, app active: {active})", target.is_some());
                    (cb.click)(target);
                }
                Release::DragEnded => {
                    let origin = self.window().map(|w| w.frame().origin);
                    log::info!("buddy panel: drag ended (app active: {active})");
                    if let Some(o) = origin {
                        (cb.drag_ended)((o.x, o.y));
                    }
                }
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.open_menu(event);
        }

        // A move to a display with another scale: the text layers must re-render at the new density.
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn view_did_change_backing_properties(&self) {
            // SAFETY: calls NSView's own implementation of this selector, which takes no arguments.
            unsafe {
                let _: () = msg_send![super(self), viewDidChangeBackingProperties];
            }
            apply_scale(self);
        }

        // VoiceOver: the Buddy is one button whose label is the presentation's sentence and whose press acts
        // like a click.
        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            // SAFETY: an AppKit constant, valid for the life of the process.
            Some(unsafe { NSAccessibilityButtonRole }.retain())
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&current_label()))
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            log::info!("buddy panel: accessibility press");
            if let Some(cb) = callbacks() {
                (cb.click)(current_target());
            }
            true
        }
    }
);

impl BuddyView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ViewIvars::default());
        // SAFETY: `initWithFrame:` is NSView's designated initialiser, called once on a freshly allocated
        // instance on the main thread.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn set_gesture(&self, gesture: Option<Gesture>) {
        match self.ivars().gesture.try_borrow_mut() {
            Ok(mut g) => *g = gesture,
            Err(_) => log::warn!("could not record the Buddy gesture: its state was busy"),
        }
    }

    fn take_gesture(&self) -> Option<Gesture> {
        self.ivars().gesture.try_borrow_mut().ok().and_then(|mut g| g.take())
    }

    fn open_menu(&self, event: &NSEvent) {
        // A menu replaces any press in progress: its nested event loop swallows the mouse-up.
        self.set_gesture(None);
        let Some(cb) = callbacks() else { return };
        let entries = (cb.menu)();
        if entries.is_empty() {
            return;
        }
        let mtm = self.mtm();
        let Some(target) = PANEL.with(|p| p.try_borrow().ok().and_then(|p| p.as_ref().map(|p| p.menu_target.clone()))) else {
            return;
        };
        let menu = NSMenu::new(mtm);
        // Items are enabled by hand, so AppKit's validation never greys one out behind our back.
        menu.setAutoenablesItems(false);
        for entry in entries {
            match entry {
                MenuEntry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
                MenuEntry::Item { title, tag } => {
                    // SAFETY: the selector names a method `MenuTarget` defines with the matching `(&self, &NSMenuItem)`
                    // signature, and the target is kept alive by the panel for as long as the menu can fire.
                    let item = unsafe {
                        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm),
                            &NSString::from_str(&title),
                            Some(sel!(buddyMenuItemChosen:)),
                            &NSString::from_str(""),
                        );
                        item.setTarget(Some(&target as &AnyObject));
                        item
                    };
                    item.setTag(tag);
                    item.setEnabled(true);
                    menu.addItem(&item);
                }
            }
        }
        log::info!("buddy panel: menu opened (app active: {})", app_active(mtm));
        // Runs a nested event loop until the menu closes, by a choice or by a click elsewhere or Escape.
        NSMenu::popUpContextMenu_withEvent_forView(&menu, event, self);
        log::info!("buddy panel: menu closed (app active: {})", app_active(mtm));
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustyCodeBuddyMenuTarget"]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        #[unsafe(method(buddyMenuItemChosen:))]
        fn item_chosen(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            log::info!("buddy panel: menu item {tag} chosen");
            if let Some(cb) = callbacks() {
                (cb.menu_chosen)(tag);
            }
        }

        // The three system notices the Buddy follows. NSNotificationCenter delivers each on the main thread,
        // because every one of them is posted there.
        #[unsafe(method(buddyScreensChanged:))]
        fn screens_changed(&self, _note: &NSNotification) {
            log::info!("buddy panel: displays changed");
            if let Some(cb) = callbacks() {
                (cb.screens_changed)();
            }
        }

        #[unsafe(method(buddyDidWake:))]
        fn did_wake(&self, _note: &NSNotification) {
            log::info!("buddy panel: the Mac woke");
            if let Some(cb) = callbacks() {
                (cb.screens_changed)();
            }
        }

        #[unsafe(method(buddyDisplayOptionsChanged:))]
        fn display_options_changed(&self, _note: &NSNotification) {
            let reduce = reduce_motion();
            log::info!("buddy panel: display options changed (reduce motion: {reduce})");
            if let Some(cb) = callbacks() {
                (cb.motion_changed)(reduce);
            }
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` is NSObject's designated initialiser, called once on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// Listens for display changes, wake and the accessibility display options.
fn observe(target: &MenuTarget) {
    let center = NSNotificationCenter::defaultCenter();
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: each selector names a `MenuTarget` method taking one `&NSNotification`, the names are AppKit
    // constants, and the panel keeps the target alive until `destroy` removes it from both centres.
    unsafe {
        center.addObserver_selector_name_object(
            target,
            sel!(buddyScreensChanged:),
            Some(NSApplicationDidChangeScreenParametersNotification),
            None,
        );
        workspace.addObserver_selector_name_object(target, sel!(buddyDidWake:), Some(NSWorkspaceDidWakeNotification), None);
        workspace.addObserver_selector_name_object(
            target,
            sel!(buddyDisplayOptionsChanged:),
            Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
        );
    }
}

fn unobserve(target: &MenuTarget) {
    // SAFETY: removing an observer that may or may not be registered is always allowed.
    unsafe {
        NSNotificationCenter::defaultCenter().removeObserver(target);
        NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(target);
    }
}

/// Whether the user asked macOS to reduce motion.
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

fn srgb(c: Rgb, alpha: f64) -> objc2_core_foundation::CFRetained<CGColor> {
    CGColor::new_srgb(c.0 as CGFloat, c.1 as CGFloat, c.2 as CGFloat, alpha as CGFloat)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// Badge: a 26 point circle at the top right. Pill: 64 by 28 points, centred low in the panel, where the
/// robot's feet would be.
const BADGE: f64 = 26.0;
const PILL_W: f64 = 64.0;
const PILL_H: f64 = 28.0;
/// The robot's near-black, from the app icon, and a warm white for text on it.
const INK: Rgb = (0x1B as f64 / 255.0, 0x16 as f64 / 255.0, 0x14 as f64 / 255.0);
const RUST: Rgb = (0xD9 as f64 / 255.0, 0x56 as f64 / 255.0, 0x1F as f64 / 255.0);
const PAPER: Rgb = (0xF5 as f64 / 255.0, 0xF0 as f64 / 255.0, 0xEA as f64 / 255.0);

fn text_layer(size: f64, colour: Rgb) -> Retained<CATextLayer> {
    let text = CATextLayer::new();
    text.setFontSize(size as CGFloat);
    text.setForegroundColor(Some(&srgb(colour, 1.0)));
    // SAFETY: an AppKit constant, valid for the life of the process.
    text.setAlignmentMode(unsafe { kCAAlignmentCenter });
    text
}

fn make_layers(root: &CALayer) -> Layers {
    let sprite = CALayer::new();
    sprite.setFrame(rect(0.0, 0.0, PANEL_SIZE, PANEL_SIZE));
    // SAFETY: Core Animation constants, valid for the life of the process.
    unsafe {
        sprite.setContentsGravity(kCAGravityResize);
        // Nearest neighbour keeps the pixel art's edges hard at every scale.
        sprite.setMagnificationFilter(kCAFilterNearest);
        sprite.setMinificationFilter(kCAFilterNearest);
    }

    let badge = CALayer::new();
    badge.setFrame(rect(PANEL_SIZE - BADGE - 2.0, PANEL_SIZE - BADGE - 2.0, BADGE, BADGE));
    badge.setCornerRadius((BADGE / 2.0) as CGFloat);
    badge.setBorderWidth(2.0);
    badge.setBorderColor(Some(&srgb(PAPER, 1.0)));
    // A text layer draws from its top, so it is sized to one line and set a little above centre.
    let badge_text = text_layer(16.0, PAPER);
    badge_text.setFrame(rect(0.0, 2.0, BADGE, 20.0));
    badge.addSublayer(&badge_text);

    let pill = CALayer::new();
    pill.setFrame(rect((PANEL_SIZE - PILL_W) / 2.0, 8.0, PILL_W, PILL_H));
    pill.setCornerRadius((PILL_H / 2.0) as CGFloat);
    pill.setBackgroundColor(Some(&srgb(INK, 0.94)));
    pill.setBorderWidth(1.5);
    pill.setBorderColor(Some(&srgb(RUST, 1.0)));
    let dot = CALayer::new();
    dot.setFrame(rect(11.0, (PILL_H - 10.0) / 2.0, 10.0, 10.0));
    dot.setCornerRadius(5.0);
    pill.addSublayer(&dot);
    let pill_text = text_layer(15.0, PAPER);
    pill_text.setFrame(rect(24.0, 4.0, PILL_W - 30.0, 20.0));
    pill.addSublayer(&pill_text);

    for layer in [&sprite, &badge, &pill] {
        layer.setHidden(true);
        root.addSublayer(layer);
    }
    Layers { sprite, badge, badge_text, pill, dot, pill_text }
}

/// Sets every layer's backing scale from the window, so text stays sharp on a Retina display.
fn apply_scale(view: &BuddyView) {
    let Some(window) = view.window() else { return };
    let scale = window.backingScaleFactor();
    let Some(l) = layers() else { return };
    if let Some(root) = view.layer() {
        root.setContentsScale(scale);
    }
    l.sprite.setContentsScale(scale);
    l.badge.setContentsScale(scale);
    l.badge_text.setContentsScale(scale);
    l.pill.setContentsScale(scale);
    l.dot.setContentsScale(scale);
    l.pill_text.setContentsScale(scale);
}

/// Decodes the embedded atlas with Core Graphics and cuts it into one image per cell, row by row.
/// Each frame is its own image (rather than one image with a moving `contentsRect`), so the cell picked is
/// fixed in the image's own top-left pixel space and cannot be flipped by the layer's coordinate system.
fn decode_atlas() -> Result<Vec<objc2_core_foundation::CFRetained<CGImage>>, String> {
    let data = CFData::from_bytes(clips::ATLAS_PNG);
    let provider = CGDataProvider::with_cf_data(Some(&data)).ok_or("no data provider for the atlas")?;
    // SAFETY: a null decode array is allowed and means "no remapping".
    let image = unsafe {
        CGImage::with_png_data_provider(Some(&provider), std::ptr::null(), false, CGColorRenderingIntent::RenderingIntentDefault)
    }
    .ok_or("the atlas is not a readable PNG")?;
    let (w, h) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
    if (w, h) != (clips::ATLAS_WIDTH as usize, clips::ATLAS_HEIGHT as usize) {
        return Err(format!("the atlas is {w} x {h}, not {} x {}", clips::ATLAS_WIDTH, clips::ATLAS_HEIGHT));
    }
    let mut frames = Vec::with_capacity((ROWS * COLUMNS) as usize);
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let cell = rect((column * CELL) as f64, (row * CELL) as f64, CELL as f64, CELL as f64);
            frames.push(CGImage::with_image_in_rect(Some(&image), cell).ok_or("could not cut a frame from the atlas")?);
        }
    }
    Ok(frames)
}

fn frames() -> Result<Rc<Vec<objc2_core_foundation::CFRetained<CGImage>>>, String> {
    if let Some(f) = FRAMES.with(|f| f.try_borrow().ok().and_then(|f| f.clone())) {
        return Ok(f);
    }
    let decoded = Rc::new(decode_atlas()?);
    FRAMES.with(|f| {
        if let Ok(mut f) = f.try_borrow_mut() {
            *f = Some(decoded.clone());
        }
    });
    Ok(decoded)
}

/// Makes the panel, hidden, at the screen origin. A second call only replaces the callbacks.
pub fn create(mtm: MainThreadMarker, cb: Callbacks) -> Result<(), String> {
    CALLBACKS.with(|c| c.try_borrow_mut().map(|mut c| *c = Some(Rc::new(cb)))).map_err(|_| "the Buddy callbacks were busy".to_string())?;
    if exists() {
        return Ok(());
    }
    let size = NSSize::new(PANEL_SIZE, PANEL_SIZE);
    let window = BuddyPanel::new(mtm, NSRect::new(NSPoint::new(0.0, 0.0), size));
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(false);
    window.setLevel(NSFloatingWindowLevel);
    // An NSPanel hides itself when its app goes inactive by default; the Buddy exists to be seen over other apps.
    window.setHidesOnDeactivate(false);
    // SAFETY: the panel is owned by `Retained` in PANEL, so AppKit must not also release it when it closes.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    let view = BuddyView::new(mtm, NSRect::new(NSPoint::new(0.0, 0.0), size));
    view.setWantsLayer(true);
    window.setContentView(Some(&view));
    let Some(root) = view.layer() else {
        return Err("the Buddy view has no layer".into());
    };
    let layers = Rc::new(make_layers(&root));
    let menu_target = MenuTarget::new(mtm);
    observe(&menu_target);
    let stored = PANEL.with(|p| {
        p.try_borrow_mut().map(|mut p| *p = Some(Panel { window, view: view.clone(), menu_target: menu_target.clone(), layers }))
    });
    if stored.is_err() {
        unobserve(&menu_target);
        return Err("the Buddy panel was busy".into());
    }
    apply_scale(&view);
    Ok(())
}

pub fn exists() -> bool {
    PANEL.with(|p| p.try_borrow().map(|p| p.is_some()).unwrap_or(false))
}

/// The panel and its view, cloned out so no borrow is held while AppKit runs.
fn parts() -> Option<(Retained<BuddyPanel>, Retained<BuddyView>)> {
    PANEL.with(|p| p.try_borrow().ok().and_then(|p| p.as_ref().map(|p| (p.window.clone(), p.view.clone()))))
}

/// Shows the panel over every app without activating RustyCode or taking the keyboard.
pub fn show(_mtm: MainThreadMarker) {
    if let Some((window, view)) = parts() {
        window.orderFrontRegardless();
        apply_scale(&view);
    }
}

/// Hides the panel and forgets any press in progress, so a later mouse-up cannot click or end a drag.
pub fn hide(_mtm: MainThreadMarker) {
    if let Some((window, view)) = parts() {
        view.set_gesture(None);
        window.orderOut(None);
    }
}

/// Closes and drops the panel, its callbacks and its notification observers.
pub fn destroy(mtm: MainThreadMarker) {
    hide(mtm);
    let panel = PANEL.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
    CALLBACKS.with(|c| {
        if let Ok(mut c) = c.try_borrow_mut() {
            *c = None;
        }
    });
    set_target(None);
    if let Some(panel) = panel {
        unobserve(&panel.menu_target);
        panel.window.close();
    }
}

/// The session token a click should open; captured at each mouse-down.
pub fn set_target(target: Option<String>) {
    TARGET.with(|t| {
        if let Ok(mut t) = t.try_borrow_mut() {
            *t = target;
        }
    });
}

/// Moves the panel's bottom-left corner to this point, in screen points.
pub fn set_origin(_mtm: MainThreadMarker, x: f64, y: f64) {
    if let Some((window, _)) = parts() {
        window.setFrameOrigin(NSPoint::new(x, y));
    }
}

/// The panel's bottom-left corner, in screen points.
pub fn origin(_mtm: MainThreadMarker) -> Option<(f64, f64)> {
    parts().map(|(window, _)| {
        let o = window.frame().origin;
        (o.x, o.y)
    })
}

/// The main screen's usable area (menu bar and Dock taken off) as (x, y, width, height).
pub fn main_screen_area(mtm: MainThreadMarker) -> Option<(f64, f64, f64, f64)> {
    let f = NSScreen::mainScreen(mtm)?.visibleFrame();
    Some((f.origin.x, f.origin.y, f.size.width, f.size.height))
}

/// Every display as the placement maths needs it. The first in `NSScreen.screens` is the one with the menu
/// bar, and it is the fallback; `mainScreen` is not used for that because it follows keyboard focus.
pub fn screens(mtm: MainThreadMarker) -> Vec<Screen> {
    let all = NSScreen::screens(mtm);
    (0..all.count())
        .map(|i| {
            let s = all.objectAtIndex(i);
            let f = s.visibleFrame();
            Screen {
                name: s.localizedName().to_string(),
                area: Rect { x: f.origin.x, y: f.origin.y, width: f.size.width, height: f.size.height },
                main: i == 0,
            }
        })
        .collect()
}

/// Draws `look`, sets the click target and VoiceOver's label. An `Err` means the atlas could not be decoded;
/// nothing was drawn and the caller falls back to Compact.
pub fn render(_mtm: MainThreadMarker, look: &Look, label: &str, target: Option<String>) -> Result<(), String> {
    let Some((_, view)) = parts() else { return Ok(()) };
    let Some(l) = layers() else { return Ok(()) };
    let frame = match look {
        Look::Buddy { clip, column, .. } => {
            let all = frames()?;
            let index = (clip.row() * COLUMNS + (*column).min(COLUMNS - 1)) as usize;
            Some(all.get(index).cloned().ok_or("the atlas has too few frames")?)
        }
        Look::Compact { .. } => None,
    };
    set_target(target);

    // Frames swap instantly: Core Animation's implicit fades would blur pixel art and lag the state.
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    if let Some(root) = view.layer() {
        // Clears whatever the debug placeholder painted on the root layer.
        root.setBackgroundColor(None);
        root.setBorderWidth(0.0);
        root.setCornerRadius(0.0);
    }
    match look {
        Look::Buddy { badge, .. } => {
            if let Some(image) = &frame {
                let object: &AnyObject = (**image).as_ref();
                // SAFETY: a CGImage is valid layer contents, and the layer retains it.
                unsafe { l.sprite.setContents(Some(object)) };
            }
            l.sprite.setHidden(false);
            l.pill.setHidden(true);
            match badge {
                Some(b) => {
                    l.badge.setBackgroundColor(Some(&srgb(b.colour, 1.0)));
                    // SAFETY: an NSString is valid text-layer content, and the layer retains it.
                    unsafe { l.badge_text.setString(Some(&NSString::from_str(&b.text))) };
                    l.badge_text.setFontSize(if b.text.chars().count() > 1 { 12.0 } else { 16.0 });
                    l.badge.setHidden(false);
                }
                None => l.badge.setHidden(true),
            }
        }
        Look::Compact { dot, number } => {
            l.dot.setBackgroundColor(Some(&srgb(*dot, 1.0)));
            // SAFETY: an NSString is valid text-layer content, and the layer retains it.
            unsafe { l.pill_text.setString(Some(&NSString::from_str(number))) };
            l.sprite.setHidden(true);
            l.badge.setHidden(true);
            l.pill.setHidden(false);
        }
    }
    CATransaction::commit();

    let changed = LABEL.with(|current| match current.try_borrow_mut() {
        Ok(mut current) if *current != label => {
            *current = label.to_string();
            true
        }
        _ => false,
    });
    if changed {
        // SAFETY: the view is a live NSView and the name is an AppKit constant.
        unsafe { NSAccessibilityPostNotification(&view, NSAccessibilityValueChangedNotification) };
    }
    Ok(())
}

/// Draws the Checkpoint 1 placeholder: a rust-orange circle with transparent corners, and a ring in the given
/// sRGB colour, or none. Clicks on the transparent corners are meant to reach the app beneath. Debug demo only.
pub fn draw_placeholder(_mtm: MainThreadMarker, ring: Option<(f64, f64, f64)>) {
    let Some((_, view)) = parts() else { return };
    let Some(layer) = view.layer() else {
        log::warn!("could not draw the Buddy placeholder: the view has no layer");
        return;
    };
    let body = srgb(RUST, 1.0);
    layer.setBackgroundColor(Some(&body));
    layer.setCornerRadius(PANEL_SIZE / 2.0);
    match ring {
        Some(c) => {
            layer.setBorderWidth(6.0);
            layer.setBorderColor(Some(&srgb(c, 1.0)));
        }
        None => layer.setBorderWidth(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_that_stays_within_the_threshold_is_a_click_with_the_target_from_the_press() {
        let mut g = Gesture::down((100.0, 100.0), (50.0, 50.0), Some("t1".into()));
        assert_eq!(g.moved((103.0, 104.0)), Movement::Still);
        assert_eq!(g.up(), Release::Click(Some("t1".into())));
    }

    #[test]
    fn moving_past_the_threshold_drags_once_and_suppresses_the_click() {
        let mut g = Gesture::down((100.0, 100.0), (50.0, 50.0), Some("t1".into()));
        assert_eq!(g.moved((106.0, 100.0)), Movement::DragStarted((56.0, 50.0)));
        // Coming back inside the threshold does not turn the drag back into a click.
        assert_eq!(g.moved((101.0, 101.0)), Movement::Drag((51.0, 51.0)));
        assert_eq!(g.up(), Release::DragEnded);
    }

    #[test]
    fn the_drag_follows_the_pointer_from_the_original_origin_in_any_direction() {
        let mut g = Gesture::down((0.0, 0.0), (-1000.0, 200.0), None);
        assert_eq!(g.moved((-20.0, -30.0)), Movement::DragStarted((-1020.0, 170.0)));
        assert_eq!(g.moved((-25.0, -35.0)), Movement::Drag((-1025.0, 165.0)));
    }

    #[test]
    fn a_click_without_a_target_carries_none() {
        let g = Gesture::down((0.0, 0.0), (0.0, 0.0), None);
        assert_eq!(g.up(), Release::Click(None));
    }

    #[test]
    fn a_bad_pointer_reading_never_starts_a_drag() {
        let mut g = Gesture::down((0.0, 0.0), (0.0, 0.0), None);
        assert_eq!(g.moved((f64::NAN, 0.0)), Movement::Still);
    }
}

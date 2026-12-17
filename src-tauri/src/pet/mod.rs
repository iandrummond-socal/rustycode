//! The desktop pet (plan `plans/rustycode-desktop-pet.md`). macOS only: `lib.rs` declares this module
//! behind `cfg(target_os = "macos")`, so other targets never see it.
//!
//! `reduce`, `clips` and `place` are pure and tested without AppKit; `panel` is the only part that draws.
//! This file joins them: the managed `PetState`, the `pet_snapshot` and `pet_mode` commands, the mode switch,
//! and the one timer that moves frames and ends a hop.
//!
//! Threading: the state sits behind one `Mutex` that is only ever held for a few lines and never across an
//! AppKit call, a menu, an emit or a menu-item update. Every panel call happens on the main thread; work that
//! may create or destroy the panel is queued there (`on_main`) rather than run inside an AppKit event, because
//! a menu or a drag is a nested event loop whose view must not disappear under it.

pub mod clips;
pub mod panel;
pub mod place;
pub mod reduce;

/// Debug builds started with `RUSTYCODE_PET_DEMO=1` show a placeholder that steps through the poses.
#[cfg(debug_assertions)]
pub mod demo;
/// Debug builds started with `RUSTYCODE_PET_PROBE=default|live|create` measure whether the hidden page sleeps.
#[cfg(debug_assertions)]
pub mod probe;
/// Debug builds started with `RUSTYCODE_PET_TOGGLES=<n>` switch the mode `n` times and log what is left over.
#[cfg(debug_assertions)]
pub mod toggles;

use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use objc2::MainThreadMarker;
use serde_json::json;
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Wry};

use crate::state::AppState;
use clips::Clip;
use place::{Point, SavedSpot};
use reduce::{Badge, PetSnapshot, Pose, Presentation, Reducer};

/// Settings keys (`settings.json` in the app's config folder).
pub const KEY_MODE: &str = "petMode";
pub const KEY_SCREEN: &str = "petScreen";
pub const KEY_X: &str = "petX";
pub const KEY_Y: &str = "petY";

/// Status colours from D25.
const WORKING: panel::Rgb = (0x3b as f64 / 255.0, 0x82 as f64 / 255.0, 0xf6 as f64 / 255.0);
const WAITING: panel::Rgb = (1.0, 0x5a as f64 / 255.0, 0x1f as f64 / 255.0);
const FAILED: panel::Rgb = (0xc8 as f64 / 255.0, 0x1e as f64 / 255.0, 0x3a as f64 / 255.0);
const IDLE: panel::Rgb = (0x8a as f64 / 255.0, 0x84 as f64 / 255.0, 0x80 as f64 / 255.0);

/// Tags of the pet's right-click menu.
const MENU_OPEN: isize = 1;
const MENU_SWITCH: isize = 2;
const MENU_RESET: isize = 3;
const MENU_OFF: isize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Compact,
    Pet,
}

impl Mode {
    /// A saved or sent mode. Anything unknown, missing or misspelt is Off, the safe default for a public app.
    pub fn parse(text: Option<&str>) -> Mode {
        match text {
            Some("compact") => Mode::Compact,
            Some("pet") => Mode::Pet,
            _ => Mode::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Compact => "compact",
            Mode::Pet => "pet",
        }
    }
}

/// Whether the debug demo owns the panel. The demo and the real pet share one panel, so while the demo runs
/// the real pet never creates, draws or destroys it, and the page is told the pet is off.
pub fn demo_running() -> bool {
    #[cfg(debug_assertions)]
    {
        demo::enabled()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// What the view should show, before it is turned into layers.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Hidden,
    Compact,
    Pet { clip: Clip, column: u32 },
}

/// One drawing decision: what to show and when to look again.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub look: Look,
    pub presentation: Presentation,
    /// The next frame change or the end of a hop, whichever is first; `None` means nothing changes until the
    /// next snapshot.
    pub deadline: Option<Instant>,
}

/// What the log records about the presentation: never a token, title or label.
type Summary = (Pose, Badge, usize, usize, bool);

/// The pet's pure core: the mode, the reducer and the running clip. Time is passed in, so it is tested
/// without AppKit or a clock.
#[derive(Debug)]
pub struct Core {
    pub mode: Mode,
    reducer: Reducer,
    /// The clip on screen and when it started; a change of count alone keeps it running.
    clip: Option<(Clip, Instant)>,
    pub reduce_motion: bool,
    /// Set when the atlas could not be decoded; Pet then draws as Compact.
    pub atlas_failed: bool,
    logged: Option<Summary>,
}

impl Core {
    pub fn new(mode: Mode) -> Self {
        Core { mode, reducer: Reducer::new(), clip: None, reduce_motion: false, atlas_failed: false, logged: None }
    }

    pub fn apply(&mut self, snapshot: PetSnapshot, now: Instant) -> bool {
        self.reducer.apply(snapshot, now)
    }

    /// Forget the session state, as after a page load or turning the pet off.
    pub fn reset(&mut self) {
        self.reducer.reset();
        self.clip = None;
    }

    pub fn feed(&self) -> Option<String> {
        self.reducer.feed().map(str::to_string)
    }

    pub fn present(&self, now: Instant) -> Presentation {
        self.reducer.present(now)
    }

    pub fn frame(&mut self, now: Instant) -> Frame {
        let presentation = self.reducer.present(now);
        let hop_ends = self.reducer.next_deadline(now);
        let (look, deadline) = match self.mode {
            Mode::Off => {
                self.clip = None;
                (Look::Hidden, None)
            }
            Mode::Pet if !self.atlas_failed => {
                let clip = Clip::for_pose(presentation.pose);
                let started = match self.clip {
                    Some((running, started)) if running == clip => started,
                    _ => {
                        self.clip = Some((clip, now));
                        now
                    }
                };
                let (column, next) = if self.reduce_motion {
                    (clip.still_frame(), None)
                } else {
                    clips::frame_at(clip, now.saturating_duration_since(started))
                };
                let next = next.map(|d| now + d);
                (Look::Pet { clip, column }, earliest(next, hop_ends))
            }
            Mode::Compact | Mode::Pet => {
                self.clip = None;
                (Look::Compact, hop_ends)
            }
        };
        Frame { look, presentation, deadline }
    }

    /// A log line when what the user sees has changed (pose, badge, counts, whether a click has a target),
    /// else `None`. The line carries no token, title or label.
    pub fn note(&mut self, p: &Presentation) -> Option<String> {
        let summary = (p.pose, p.badge, p.attention, p.running, p.target.is_some());
        if self.logged == Some(summary) {
            return None;
        }
        self.logged = Some(summary);
        Some(format!(
            "pet: shows {:?}, badge {:?}, attention {}, running {}, click target: {}",
            p.pose,
            p.badge,
            p.attention,
            p.running,
            p.target.is_some()
        ))
    }
}

fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// A count for a badge or pill: more than nine shows as "9+".
pub fn count_text(n: usize) -> String {
    if n > 9 {
        "9+".to_string()
    } else {
        n.to_string()
    }
}

/// `?` for a question, `!` for approval or failure, and the count when more than one session needs the user.
pub fn badge_look(p: &Presentation) -> Option<panel::BadgeLook> {
    let symbol = match p.badge {
        Badge::None => return None,
        Badge::Question => "?",
        Badge::Approval | Badge::Error => "!",
    };
    let text = if p.attention > 1 { count_text(p.attention) } else { symbol.to_string() };
    let colour = if p.badge == Badge::Error { FAILED } else { WAITING };
    Some(panel::BadgeLook { text, colour })
}

/// The Compact pill's status dot.
pub fn status_colour(pose: Pose) -> panel::Rgb {
    match pose {
        Pose::Wait => WAITING,
        Pose::Error => FAILED,
        Pose::Work => WORKING,
        Pose::Idle | Pose::Celebrate => IDLE,
    }
}

/// Turns a frame into what the panel draws; `None` for Hidden.
fn panel_look(frame: &Frame) -> Option<panel::Look> {
    let p = &frame.presentation;
    match frame.look {
        Look::Hidden => None,
        Look::Pet { clip, column } => Some(panel::Look::Pet { clip, column, badge: badge_look(p) }),
        Look::Compact => Some(panel::Look::Compact {
            dot: status_colour(p.pose),
            number: count_text(if p.attention > 0 { p.attention } else { p.running }),
        }),
    }
}

/// The one owned timer. Every reschedule, hide and Off aborts the previous task, so no sleeper outlives its use.
#[derive(Default)]
pub struct Timer {
    handle: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl Timer {
    pub fn replace(&mut self, next: Option<tauri::async_runtime::JoinHandle<()>>) {
        if let Some(old) = self.handle.take() {
            old.abort();
        }
        self.handle = next;
    }

    pub fn cancel(&mut self) {
        self.replace(None);
    }

    /// Whether a timer task is held and has not finished. Debug only, for the toggle run.
    #[cfg(debug_assertions)]
    pub fn outstanding(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.inner().is_finished())
    }
}

/// The View menu's three mode ticks, kept here so every route to a mode change updates them.
#[derive(Clone)]
pub struct MenuTicks {
    pub off: CheckMenuItem<Wry>,
    pub compact: CheckMenuItem<Wry>,
    pub pet: CheckMenuItem<Wry>,
}

struct Inner {
    core: Core,
    /// Rises on every draw and mode change; a timer callback already queued on the main thread for an older
    /// value does nothing.
    generation: u64,
    timer: Timer,
}

/// Managed by Tauri.
pub struct PetState {
    inner: Mutex<Inner>,
    ticks: Mutex<Option<MenuTicks>>,
}

impl PetState {
    pub fn new(mode: Mode) -> Self {
        PetState { inner: Mutex::new(Inner { core: Core::new(mode), generation: 0, timer: Timer::default() }), ticks: Mutex::new(None) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A poisoned lock only means a panic elsewhere; the state itself is still whole.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The mode the page and menus should show: Off while the debug demo owns the panel.
    pub fn mode(&self) -> Mode {
        if demo_running() {
            Mode::Off
        } else {
            self.lock().core.mode
        }
    }

    /// Whether the pet's timer is outstanding. Debug only, for the toggle run.
    #[cfg(debug_assertions)]
    pub fn timer_outstanding(&self) -> bool {
        self.lock().timer.outstanding()
    }

    pub fn set_menu(&self, ticks: MenuTicks) {
        *self.ticks.lock().unwrap_or_else(|e| e.into_inner()) = Some(ticks);
    }
}

/// The saved mode, read once at launch.
pub fn saved_mode(settings: &crate::settings::Settings) -> Mode {
    Mode::parse(settings.get_string(KEY_MODE).as_deref())
}

fn saved_spot(settings: &crate::settings::Settings) -> Option<SavedSpot> {
    let x = settings.get_f64(KEY_X, f64::NAN);
    let y = settings.get_f64(KEY_Y, f64::NAN);
    // Neither saved means the first run: the default spot. A single bad value is made safe by `place`.
    if x.is_nan() && y.is_nan() {
        return None;
    }
    Some(SavedSpot { screen: settings.get_string(KEY_SCREEN), x, y })
}

fn write_spot(settings: &crate::settings::Settings, spot: &SavedSpot) {
    if let Some(name) = &spot.screen {
        settings.set_string(KEY_SCREEN, name);
    }
    settings.set_f64(KEY_X, spot.x);
    settings.set_f64(KEY_Y, spot.y);
}

/// Runs `f` on the main thread later, never inside the current call: from a worker thread the event loop
/// queues it, so it runs after any AppKit event, menu or drag on the stack has returned.
fn on_main(app: &AppHandle, f: impl FnOnce(&AppHandle, MainThreadMarker) + Send + 'static) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let inner = handle.clone();
        let result = handle.run_on_main_thread(move || match MainThreadMarker::new() {
            Some(mtm) => f(&inner, mtm),
            None => log::warn!("could not update the pet: not on the main thread"),
        });
        if let Err(e) = result {
            // The event loop has gone, so the app is quitting.
            log::debug!("pet: main thread unavailable: {e}");
        }
    });
}

/// Draws now when already on the main thread, else as soon as the main thread is free.
fn request_render(app: &AppHandle) {
    match MainThreadMarker::new() {
        Some(mtm) => render(app, mtm),
        None => on_main(app, render),
    }
}

/// Draws the current frame and schedules the next look.
fn render(app: &AppHandle, mtm: MainThreadMarker) {
    if !panel::exists() {
        return;
    }
    let state = app.state::<PetState>();
    let now = Instant::now();
    let (frame, generation, line) = {
        let mut inner = state.lock();
        let frame = inner.core.frame(now);
        inner.generation += 1;
        let line = if frame.look == Look::Hidden { None } else { inner.core.note(&frame.presentation) };
        (frame, inner.generation, line)
    };
    if let Some(line) = line {
        log::info!("{line}");
    }
    let Some(look) = panel_look(&frame) else {
        state.lock().timer.cancel();
        return;
    };
    if let Err(e) = panel::render(mtm, &look, &frame.presentation.label, frame.presentation.target.clone()) {
        log::warn!("could not draw the pet's art, showing Compact instead: {e}");
        state.lock().core.atlas_failed = true;
        // Bounded: with the atlas marked failed the next frame is Compact, which never decodes it.
        render(app, mtm);
        return;
    }
    schedule(app, frame.deadline, generation);
}

fn schedule(app: &AppHandle, deadline: Option<Instant>, generation: u64) {
    let next = deadline.map(|deadline| {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
            let inner = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    tick(&inner, mtm, generation);
                }
            });
        })
    });
    app.state::<PetState>().lock().timer.replace(next);
}

fn tick(app: &AppHandle, mtm: MainThreadMarker, generation: u64) {
    if app.state::<PetState>().lock().generation != generation {
        return;
    }
    render(app, mtm);
}

/// Creates, places and draws the panel for the current mode, or destroys it for Off.
fn apply_panel(app: &AppHandle, mtm: MainThreadMarker) {
    let state = app.state::<PetState>();
    let mode = state.lock().core.mode;
    if mode == Mode::Off || demo_running() {
        if !demo_running() {
            panel::destroy(mtm);
        }
        return;
    }
    if !panel::exists() {
        if let Err(e) = panel::create(mtm, callbacks(app)) {
            log::warn!("could not make the pet's window, turning the pet off: {e}");
            set_mode(app, Mode::Off, false);
            return;
        }
        state.lock().core.reduce_motion = panel::reduce_motion();
        place_panel(app, mtm);
    }
    render(app, mtm);
    panel::show(mtm);
}

/// Puts the panel at the saved spot, or the default one, on a connected screen. Never saves: a move forced
/// by an unplugged display must not overwrite the spot, so replugging it brings the pet back.
fn place_panel(app: &AppHandle, mtm: MainThreadMarker) {
    let saved = saved_spot(&app.state::<AppState>().settings);
    let screens = panel::screens(mtm);
    if let Some((_, p)) = place::restore(saved.as_ref(), &screens) {
        panel::set_origin(mtm, p.x, p.y);
    }
}

fn drag_ended(app: &AppHandle, mtm: MainThreadMarker, origin: (f64, f64)) {
    let screens = panel::screens(mtm);
    let Some(spot) = place::save(Point { x: origin.0, y: origin.1 }, &screens) else { return };
    write_spot(&app.state::<AppState>().settings, &spot);
    // Released partly or wholly off screen: settle it where the saved spot says, inside the usable area.
    if let Some((_, p)) = place::restore(Some(&spot), &screens) {
        panel::set_origin(mtm, p.x, p.y);
    }
    log::info!("pet: position saved");
}

fn reset_position(app: &AppHandle, mtm: MainThreadMarker) {
    let screens = panel::screens(mtm);
    let Some((_, p)) = place::restore(None, &screens) else { return };
    if let Some(spot) = place::save(p, &screens) {
        write_spot(&app.state::<AppState>().settings, &spot);
    }
    panel::set_origin(mtm, p.x, p.y);
    log::info!("pet: position reset");
}

/// Shows the main window and, with a target, asks the page to open that session. The page ignores a token
/// from another feed or one it no longer lists, so then only the window opens.
fn open_target(app: &AppHandle, target: Option<String>) {
    crate::window::open_main(app);
    let Some(token) = target else { return };
    let feed = app.state::<PetState>().lock().core.feed();
    let Some(feed) = feed else {
        log::info!("pet: no feed is connected, so only the window opened");
        return;
    };
    match app.emit_to("main", "pet-open", json!({ "feed": feed, "token": token })) {
        Ok(()) => log::info!("pet: asked the page to open the session"),
        Err(e) => log::warn!("could not ask the page to open the session: {e}"),
    }
}

fn callbacks(app: &AppHandle) -> panel::Callbacks {
    let (a, b, c, d, e) = (app.clone(), app.clone(), app.clone(), app.clone(), app.clone());
    panel::Callbacks {
        click: Box::new(move |target| {
            log::info!("pet: clicked (has target: {})", target.is_some());
            open_target(&a, target);
        }),
        drag_ended: Box::new(move |origin| {
            if let Some(mtm) = MainThreadMarker::new() {
                drag_ended(&b, mtm, origin);
            }
        }),
        menu: Box::new(move || {
            let other = match c.state::<PetState>().lock().core.mode {
                Mode::Pet => "Compact",
                _ => "Pet",
            };
            vec![
                panel::MenuEntry::Item { title: "Open RustyCode".into(), tag: MENU_OPEN },
                panel::MenuEntry::Item { title: other.into(), tag: MENU_SWITCH },
                panel::MenuEntry::Separator,
                panel::MenuEntry::Item { title: "Reset Position".into(), tag: MENU_RESET },
                panel::MenuEntry::Item { title: "Turn Off Pet".into(), tag: MENU_OFF },
            ]
        }),
        // Queued, not run here: the menu's nested loop is still on the stack, and Turn Off destroys the view.
        menu_chosen: Box::new(move |tag| {
            on_main(&d, move |app, mtm| match tag {
                MENU_OPEN => open_target(app, None),
                MENU_SWITCH => {
                    let next = match app.state::<PetState>().lock().core.mode {
                        Mode::Pet => Mode::Compact,
                        _ => Mode::Pet,
                    };
                    set_mode(app, next, true);
                }
                MENU_RESET => reset_position(app, mtm),
                MENU_OFF => set_mode(app, Mode::Off, true),
                _ => {}
            })
        }),
        screens_changed: Box::new(move || on_main(&e, place_panel)),
        motion_changed: {
            let app = app.clone();
            Box::new(move |reduce| {
                app.state::<PetState>().lock().core.reduce_motion = reduce;
                on_main(&app, render);
            })
        },
    }
}

fn sync_ticks(app: &AppHandle, mode: Mode) {
    let ticks = app.state::<PetState>().ticks.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(t) = ticks else { return };
    // A check item flips itself when clicked, so all three are set every time, even for the same mode.
    for (item, on) in [(&t.off, mode == Mode::Off), (&t.compact, mode == Mode::Compact), (&t.pet, mode == Mode::Pet)] {
        if let Err(e) = item.set_checked(on) {
            log::warn!("could not update the pet menu: {e}");
        }
    }
}

/// Changes the mode: saves it (when asked), updates the menu ticks, tells the page, then creates or destroys
/// the panel on the main thread.
pub fn set_mode(app: &AppHandle, mode: Mode, save: bool) {
    if demo_running() {
        log::info!("pet: the debug demo owns the panel, so the real pet stays off");
        sync_ticks(app, Mode::Off);
        return;
    }
    let state = app.state::<PetState>();
    let previous = {
        let mut inner = state.lock();
        let previous = inner.core.mode;
        inner.core.mode = mode;
        if mode == Mode::Off || previous == Mode::Off {
            inner.core.reset();
        }
        if mode == Mode::Off {
            inner.timer.cancel();
        }
        inner.generation += 1;
        previous
    };
    if save {
        app.state::<AppState>().settings.set_string(KEY_MODE, mode.as_str());
    }
    sync_ticks(app, mode);
    if let Err(e) = app.emit_to("main", "pet-mode", json!({ "mode": mode.as_str() })) {
        log::warn!("could not tell the page the pet's mode: {e}");
    }
    log::info!("pet: mode {} -> {}", previous.as_str(), mode.as_str());
    on_main(app, apply_panel);
}

/// The View menu's Desktop Pet items (`pet:<what>` ids).
pub fn menu_click(app: &AppHandle, what: &str) {
    match what {
        "off" => set_mode(app, Mode::Off, true),
        "compact" => set_mode(app, Mode::Compact, true),
        "pet" => set_mode(app, Mode::Pet, true),
        "open" => {
            let p = app.state::<PetState>().lock().core.present(Instant::now());
            // Only a session that needs the user: waiting or failed. Otherwise just the window.
            let target = if p.attention > 0 { p.target } else { None };
            log::info!("pet: go to the session that needs you (has target: {})", target.is_some());
            open_target(app, target);
        }
        "reset" => on_main(app, |app, mtm| {
            if panel::exists() {
                reset_position(app, mtm);
            } else {
                // No panel to move: save the default spot so the next one starts there.
                let screens = panel::screens(mtm);
                if let Some(spot) = place::restore(None, &screens).and_then(|(_, p)| place::save(p, &screens)) {
                    write_spot(&app.state::<AppState>().settings, &spot);
                }
                log::info!("pet: position reset");
            }
        }),
        other => log::warn!("unknown pet menu item {other}"),
    }
}

/// Starts the pet from the saved mode. Called once from `setup`, after the main window exists.
pub fn start(app: &AppHandle) {
    #[cfg(debug_assertions)]
    listen_for_open_results(app);
    if demo_running() {
        log::info!("pet: the debug demo is running, so the real pet stays off");
        sync_ticks(app, Mode::Off);
        return;
    }
    let mode = app.state::<PetState>().lock().core.mode;
    log::info!("pet: starting in mode {}", mode.as_str());
    if mode != Mode::Off {
        on_main(app, apply_panel);
    }
}

/// Removes the panel and stops the timer as the app quits.
pub fn shutdown(app: &AppHandle) {
    {
        let state = app.state::<PetState>();
        let mut inner = state.lock();
        inner.timer.cancel();
        inner.generation += 1;
    }
    if demo_running() {
        return;
    }
    match MainThreadMarker::new() {
        Some(mtm) => panel::destroy(mtm),
        None => {
            let _ = app.run_on_main_thread(|| {
                if let Some(mtm) = MainThreadMarker::new() {
                    panel::destroy(mtm);
                }
            });
        }
    }
}

/// The main page started loading (a launch, a reload or a recovery after a web process crash): drop what the
/// old page said, so no stale pose survives it. The new page's feed sends a fresh baseline.
pub fn page_started(app: &AppHandle) {
    let Some(state) = app.try_state::<PetState>() else { return };
    state.lock().core.reset();
    log::info!("pet: the page is loading, state cleared");
    request_render(app);
}

/// Debug builds: the page reports how it handled a `pet-open`, as one fixed word, so a live check can read it.
#[cfg(debug_assertions)]
fn listen_for_open_results(app: &AppHandle) {
    use tauri::Listener;
    app.listen_any("pet-open-result", |event| {
        let value = serde_json::from_str::<serde_json::Value>(event.payload()).ok();
        let outcome = value.as_ref().and_then(|v| v.get("outcome")).and_then(|o| o.as_str());
        // Only the page's three words reach the log; anything else is named, never echoed.
        let outcome = outcome.filter(|o| matches!(*o, "opened" | "other-feed" | "unknown-token")).unwrap_or("unrecognised");
        log::info!("pet: the page's pet-open handling: {outcome}");
    });
}

fn main_only(window: &WebviewWindow, name: &str) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(format!("{name} is only for the main window"))
    }
}

/// The page's full view of every root session. Ignored while the pet is off or the demo runs.
#[tauri::command]
pub fn pet_snapshot(window: WebviewWindow, snapshot: PetSnapshot) -> Result<(), String> {
    main_only(&window, "pet_snapshot")?;
    if demo_running() {
        return Ok(());
    }
    let app = window.app_handle().clone();
    let accepted = {
        let state = app.state::<PetState>();
        let mut inner = state.lock();
        if inner.core.mode == Mode::Off {
            return Ok(());
        }
        inner.core.apply(snapshot, Instant::now())
    };
    if accepted {
        request_render(&app);
    }
    Ok(())
}

/// The current mode: "off", "compact" or "pet".
#[tauri::command]
pub fn pet_mode(window: WebviewWindow) -> Result<String, String> {
    main_only(&window, "pet_mode")?;
    Ok(window.app_handle().state::<PetState>().mode().as_str().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use reduce::{Finish, Outcome, PetSession, SessionState};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn snapshot(rev: u64, sessions: Vec<PetSession>) -> PetSnapshot {
        PetSnapshot { feed: "f".into(), rev, ready: true, sessions }
    }

    fn working(token: &str) -> PetSession {
        PetSession { token: token.into(), state: SessionState::Working, since: Some(1), finish: None }
    }

    #[test]
    fn unknown_saved_modes_read_as_off() {
        assert_eq!(Mode::parse(Some("pet")), Mode::Pet);
        assert_eq!(Mode::parse(Some("compact")), Mode::Compact);
        assert_eq!(Mode::parse(Some("off")), Mode::Off);
        for bad in [None, Some(""), Some("Pet"), Some("on"), Some("true")] {
            assert_eq!(Mode::parse(bad), Mode::Off, "{bad:?}");
        }
        for mode in [Mode::Off, Mode::Compact, Mode::Pet] {
            assert_eq!(Mode::parse(Some(mode.as_str())), mode);
        }
    }

    #[test]
    fn the_shared_fixture_parses_and_reduces() {
        let text = include_str!("fixtures/snapshot.json");
        let snap: PetSnapshot = serde_json::from_str(text).expect("the page's snapshot shape");
        assert_eq!((snap.feed.as_str(), snap.rev, snap.ready, snap.sessions.len()), ("feed-fixture", 7, true, 6));
        assert_eq!(snap.sessions[3].finish, Some(Finish { seq: 1, outcome: Outcome::Succeeded }));
        let mut core = Core::new(Mode::Pet);
        let t = Instant::now();
        assert!(core.apply(snap, t));
        let p = core.present(t);
        assert_eq!((p.pose, p.badge, p.target.as_deref()), (Pose::Wait, Badge::Approval, Some("t1")));
        assert_eq!((p.attention, p.running), (3, 1), "two waiting and one failure; one working");
        assert_eq!(core.feed().as_deref(), Some("feed-fixture"));
    }

    #[test]
    fn off_and_on_a_hundred_times_leaves_at_most_one_timer() {
        struct Alive(Arc<AtomicUsize>);
        impl Drop for Alive {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let alive = Arc::new(AtomicUsize::new(0));
        let spawn = |alive: Arc<AtomicUsize>| {
            alive.fetch_add(1, Ordering::SeqCst);
            let guard = Alive(alive);
            tauri::async_runtime::spawn(async move {
                let _guard = guard;
                std::future::pending::<()>().await;
            })
        };
        let mut timer = Timer::default();
        for _ in 0..100 {
            timer.replace(Some(spawn(alive.clone())));
            timer.cancel();
            timer.replace(Some(spawn(alive.clone())));
        }
        std::thread::sleep(ms(200));
        assert!(alive.load(Ordering::SeqCst) <= 1, "{} timers still alive", alive.load(Ordering::SeqCst));
        timer.cancel();
        std::thread::sleep(ms(200));
        assert_eq!(alive.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn off_shows_nothing_and_schedules_nothing() {
        let mut core = Core::new(Mode::Off);
        let t = Instant::now();
        core.apply(snapshot(1, vec![working("a")]), t);
        let f = core.frame(t);
        assert_eq!((f.look, f.deadline), (Look::Hidden, None));
    }

    #[test]
    fn a_change_of_count_alone_does_not_restart_the_running_clip() {
        let mut core = Core::new(Mode::Pet);
        let t = Instant::now();
        core.apply(snapshot(1, vec![working("a")]), t);
        assert_eq!(core.frame(t).look, Look::Pet { clip: Clip::Work, column: 0 });
        core.apply(snapshot(2, vec![working("a"), working("b")]), t + ms(200));
        let f = core.frame(t + ms(200));
        assert_eq!(f.look, Look::Pet { clip: Clip::Work, column: 1 }, "200 ms into the work clip, not restarted");
        assert_eq!(f.deadline, Some(t + ms(360)));
        assert_eq!(f.presentation.running, 2);
    }

    #[test]
    fn a_new_pose_starts_its_clip_from_the_first_frame() {
        let mut core = Core::new(Mode::Pet);
        let t = Instant::now();
        core.apply(snapshot(1, vec![working("a")]), t);
        core.frame(t);
        let waiting = PetSession { token: "a".into(), state: SessionState::Input, since: Some(1), finish: None };
        core.apply(snapshot(2, vec![waiting]), t + ms(500));
        let f = core.frame(t + ms(500));
        assert_eq!(f.look, Look::Pet { clip: Clip::Wait, column: 0 });
        assert_eq!(f.deadline, Some(t + ms(1200)));
    }

    #[test]
    fn the_timer_wakes_for_the_end_of_a_hop_even_in_compact() {
        let mut core = Core::new(Mode::Compact);
        let t = Instant::now();
        core.apply(snapshot(1, vec![working("a")]), t);
        let done = PetSession {
            token: "a".into(),
            state: SessionState::Idle,
            since: Some(1),
            finish: Some(Finish { seq: 1, outcome: Outcome::Succeeded }),
        };
        core.apply(snapshot(2, vec![done]), t + ms(10));
        let f = core.frame(t + ms(10));
        assert_eq!(f.look, Look::Compact);
        assert_eq!(f.presentation.pose, Pose::Celebrate);
        assert_eq!(f.deadline, Some(t + ms(910)));
    }

    #[test]
    fn reduce_motion_holds_the_still_frame_with_no_frame_timer() {
        let mut core = Core::new(Mode::Pet);
        core.reduce_motion = true;
        let t = Instant::now();
        let waiting = PetSession { token: "a".into(), state: SessionState::Approval, since: Some(1), finish: None };
        core.apply(snapshot(1, vec![waiting]), t);
        let f = core.frame(t + ms(5000));
        assert_eq!((f.look, f.deadline), (Look::Pet { clip: Clip::Wait, column: 1 }, None));
    }

    #[test]
    fn a_failed_atlas_draws_compact() {
        let mut core = Core::new(Mode::Pet);
        core.atlas_failed = true;
        assert_eq!(core.frame(Instant::now()).look, Look::Compact);
    }

    #[test]
    fn a_page_reset_clears_to_not_connected() {
        let mut core = Core::new(Mode::Pet);
        let t = Instant::now();
        core.apply(snapshot(5, vec![working("a")]), t);
        core.reset();
        let p = core.frame(t).presentation;
        assert_eq!((p.pose, p.target, p.label.as_str()), (Pose::Idle, None, reduce::NOT_CONNECTED));
        assert_eq!(core.feed(), None);
        // The new page's feed starts its revisions again and is accepted.
        assert!(core.apply(snapshot(0, vec![]), t));
    }

    #[test]
    fn the_log_line_comes_only_on_change_and_never_carries_a_token_or_label() {
        let mut core = Core::new(Mode::Pet);
        let t = Instant::now();
        core.apply(snapshot(1, vec![working("secret-token")]), t);
        let p = core.present(t);
        let line = core.note(&p).expect("first presentation is logged");
        assert!(!line.contains("secret-token") && !line.contains(&p.label), "{line}");
        assert!(line.contains("Work") && line.contains("running 1") && line.contains("click target: true"), "{line}");
        assert_eq!(core.note(&p), None, "nothing changed");
        core.apply(snapshot(2, vec![working("secret-token"), working("other")]), t);
        assert!(core.note(&core.present(t)).is_some(), "the count changed");
    }

    #[test]
    fn badges_and_pill_numbers() {
        let p = |badge, attention, running| Presentation {
            pose: Pose::Wait,
            badge,
            attention,
            running,
            target: None,
            label: String::new(),
        };
        assert_eq!(badge_look(&p(Badge::None, 0, 3)), None);
        assert_eq!(badge_look(&p(Badge::Question, 1, 0)).map(|b| b.text), Some("?".into()));
        assert_eq!(badge_look(&p(Badge::Approval, 1, 0)).map(|b| b.text), Some("!".into()));
        let failed = badge_look(&p(Badge::Error, 1, 0)).unwrap();
        assert_eq!((failed.text.as_str(), failed.colour), ("!", FAILED));
        assert_eq!(badge_look(&p(Badge::Approval, 3, 0)).map(|b| b.text), Some("3".into()));
        assert_eq!(badge_look(&p(Badge::Question, 12, 0)).map(|b| b.text), Some("9+".into()));
        assert_eq!(count_text(0), "0");
        assert_eq!(count_text(10), "9+");
        assert_eq!(status_colour(Pose::Work), WORKING);
        assert_eq!(status_colour(Pose::Celebrate), IDLE);
    }

    #[test]
    fn compact_shows_attention_first_then_running() {
        let presentation = Presentation { pose: Pose::Wait, badge: Badge::Question, attention: 2, running: 5, target: None, label: String::new() };
        let f = Frame { look: Look::Compact, presentation, deadline: None };
        assert_eq!(panel_look(&f), Some(panel::Look::Compact { dot: WAITING, number: "2".into() }));
        let presentation = Presentation { pose: Pose::Work, badge: Badge::None, attention: 0, running: 5, target: None, label: String::new() };
        let f = Frame { look: Look::Compact, presentation, deadline: None };
        assert_eq!(panel_look(&f), Some(panel::Look::Compact { dot: WORKING, number: "5".into() }));
    }
}

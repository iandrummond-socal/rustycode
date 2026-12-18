//! Debug builds started with `RUSTYCODE_BUDDY_TOGGLES=<n>` (1 to 1000) switch the Buddy's mode `n` times, about
//! 15 seconds after launch, to show that turning it on and off leaves nothing behind (plan Task 4.1).
//!
//! It cycles Compact, Off, Buddy, Off (starting with Off when the saved mode is on), so every step creates or
//! destroys the panel for real, with a short pause between so each step's main-thread work has run. Nothing
//! is saved, and it ends in the saved mode. One line at the end gives the number of toggles, the app's
//! window count (`NSApplication.windows`) before and after, and how many of the Off steps still had a timer
//! outstanding. No title, id or token is logged. Release builds have none of it.

use std::sync::mpsc;
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use tauri::{AppHandle, Manager};

use super::{demo_running, saved_mode, set_mode, BuddyState, Mode};
use crate::state::AppState;

/// How long the app is left to settle before the first toggle.
const SETTLE: Duration = Duration::from_secs(15);
/// The pause after each toggle, so its queued panel work has run before the next.
const PAUSE: Duration = Duration::from_millis(250);
/// The longest run the variable accepts.
const MAX: u32 = 1000;
/// The cycle; every other step is Off, so each step creates or destroys the panel.
const CYCLE: [Mode; 4] = [Mode::Compact, Mode::Off, Mode::Buddy, Mode::Off];

/// The run length from the variable's text: a whole number from 1 to 1000, else `None`.
pub fn parse(text: &str) -> Option<u32> {
    text.trim().parse::<u32>().ok().filter(|n| (1..=MAX).contains(n))
}

/// The `n` modes to switch through. Off first when the saved mode is on, so the first step already changes
/// whether the panel exists.
pub fn sequence(saved: Mode, n: u32) -> Vec<Mode> {
    let start = if saved == Mode::Off { 0 } else { 1 };
    (0..n as usize).map(|i| CYCLE[(start + i) % CYCLE.len()]).collect()
}

/// Starts the run when the environment asks for it. Called once from `setup`.
pub fn start(app: &AppHandle) {
    let Ok(raw) = std::env::var("RUSTYCODE_BUDDY_TOGGLES") else { return };
    let Some(n) = parse(&raw) else {
        log::warn!("buddy toggles: RUSTYCODE_BUDDY_TOGGLES must be a whole number from 1 to {MAX}; not running");
        return;
    };
    if demo_running() {
        log::warn!("buddy toggles: the debug demo owns the panel; not running");
        return;
    }
    log::info!("buddy toggles: {n} toggles will start in {} s", SETTLE.as_secs());
    let app = app.clone();
    // A plain thread: it only sleeps and waits, and every panel change still goes through `set_mode`.
    let spawned = std::thread::Builder::new().name("buddy-toggles".into()).spawn(move || run(&app, n));
    if let Err(e) = spawned {
        log::warn!("buddy toggles: could not start: {e}");
    }
}

fn run(app: &AppHandle, n: u32) {
    std::thread::sleep(SETTLE);
    let saved = saved_mode(&app.state::<AppState>().settings);
    let Some(before) = window_count(app) else {
        log::warn!("buddy toggles: could not count the app's windows; not running");
        return;
    };
    let (mut off_steps, mut off_with_timer) = (0u32, 0u32);
    for mode in sequence(saved, n) {
        set_mode(app, mode, false);
        std::thread::sleep(PAUSE);
        if mode == Mode::Off {
            off_steps += 1;
            if app.state::<BuddyState>().timer_outstanding() {
                off_with_timer += 1;
            }
        }
    }
    set_mode(app, saved, false);
    // Time for the last panel change and AppKit's release of any closed window.
    std::thread::sleep(Duration::from_secs(1));
    let after = window_count(app).map_or_else(|| "unknown".to_string(), |c| c.to_string());
    let timer_now = app.state::<BuddyState>().timer_outstanding();
    log::info!(
        "buddy toggles: done, {n} toggles, app windows before {before} after {after}, \
         timer outstanding at Off: {off_with_timer} of {off_steps} Off steps, back in mode {} (timer outstanding now: {timer_now})",
        saved.as_str()
    );
}

/// `NSApplication.windows.count`, read on the main thread; `None` if the main thread did not answer.
fn window_count(app: &AppHandle) -> Option<usize> {
    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || {
        let count = MainThreadMarker::new().map(|mtm| NSApplication::sharedApplication(mtm).windows().count());
        let _ = tx.send(count);
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(5)).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_number_from_one_to_a_thousand_runs() {
        assert_eq!(parse("100"), Some(100));
        assert_eq!(parse(" 1 "), Some(1));
        assert_eq!(parse("1000"), Some(1000));
        for bad in ["", "0", "1001", "-5", "ten", "2.5"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_step_changes_whether_the_panel_exists() {
        for saved in [Mode::Off, Mode::Compact, Mode::Buddy] {
            let steps = sequence(saved, 100);
            assert_eq!(steps.len(), 100);
            let mut on = saved != Mode::Off;
            for (i, mode) in steps.into_iter().enumerate() {
                let next = mode != Mode::Off;
                assert_ne!(on, next, "step {i} from {saved:?} does not create or destroy the panel");
                on = next;
            }
        }
        assert_eq!(sequence(Mode::Off, 4), CYCLE.to_vec());
        assert!(sequence(Mode::Buddy, 6).contains(&Mode::Compact) && sequence(Mode::Buddy, 6).contains(&Mode::Buddy));
    }
}

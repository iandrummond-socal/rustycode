//! Debug builds started with `RUSTYCODE_BUDDY_DEMO=1` show the placeholder and step it through idle, work, wait
//! and celebrate every 3 seconds. Checkpoint 1's live gate runs on it, and it stays as the replay harness.
//!
//! It only logs what the panel receives: a click here opens nothing, so the activation checks measure the
//! panel alone. The demo and the real Buddy share the one panel, so while the demo runs the real Buddy stays off
//! (`buddy::demo_running`). The panel does not belong to the main window, so closing that window leaves it in place.

use std::time::Duration;

use objc2::MainThreadMarker;
use tauri::AppHandle;

use super::panel::{self, Callbacks, MenuEntry};
use super::place::{MARGIN, PANEL_SIZE};

/// How long each pose shows.
const STEP: Duration = Duration::from_secs(3);

/// One pose of the demo: its name for the log, a ring in the status colour, and a stand-in target so a click
/// shows whether one was captured. The targets are fixed demo words, never a session's.
struct DemoStep {
    name: &'static str,
    ring: Option<(f64, f64, f64)>,
    target: Option<&'static str>,
}

/// Status colours from D25: working #3b82f6, waiting #ff5a1f; celebrate borrows a bright green so it reads
/// as different from the others.
const STEPS: [DemoStep; 4] = [
    DemoStep { name: "idle", ring: None, target: None },
    DemoStep { name: "work", ring: Some((59.0 / 255.0, 130.0 / 255.0, 246.0 / 255.0)), target: Some("demo-work") },
    DemoStep { name: "wait", ring: Some((1.0, 90.0 / 255.0, 31.0 / 255.0)), target: Some("demo-wait") },
    DemoStep { name: "celebrate", ring: Some((34.0 / 255.0, 197.0 / 255.0, 94.0 / 255.0)), target: Some("demo-celebrate") },
];

/// Tags of the test menu's entries.
const MENU_ONE: isize = 1;
const MENU_TWO: isize = 2;

pub fn enabled() -> bool {
    std::env::var("RUSTYCODE_BUDDY_DEMO").as_deref() == Ok("1")
}

/// Starts the demo when the environment asks for it. Called once from `setup`, after the main window exists.
pub fn start(app: &AppHandle) {
    if !enabled() {
        return;
    }
    log::info!("buddy demo: starting");
    if let Err(e) = app.run_on_main_thread(|| {
        let Some(mtm) = MainThreadMarker::new() else {
            log::warn!("could not start the Buddy demo: not on the main thread");
            return;
        };
        show(mtm);
    }) {
        log::warn!("could not start the Buddy demo: {e}");
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut i = 0usize;
        loop {
            tokio::time::sleep(STEP).await;
            i = (i + 1) % STEPS.len();
            let result = handle.run_on_main_thread(move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    apply(mtm, i);
                }
            });
            // The event loop has gone, so the app is quitting.
            if result.is_err() {
                break;
            }
        }
    });
}

fn show(mtm: MainThreadMarker) {
    let cb = Callbacks {
        click: Box::new(|_target| log::info!("buddy demo: click handled")),
        drag_ended: Box::new(|_origin| log::info!("buddy demo: drag handled")),
        menu: Box::new(|| {
            vec![
                MenuEntry::Item { title: "Test Item One".into(), tag: MENU_ONE },
                MenuEntry::Separator,
                MenuEntry::Item { title: "Test Item Two".into(), tag: MENU_TWO },
            ]
        }),
        menu_chosen: Box::new(|tag| log::info!("buddy demo: test menu item {tag} handled")),
        screens_changed: Box::new(|| log::info!("buddy demo: displays changed")),
        motion_changed: Box::new(|reduce| log::info!("buddy demo: reduce motion {reduce}")),
    };
    if let Err(e) = panel::create(mtm, cb) {
        log::warn!("could not make the Buddy demo panel: {e}");
        return;
    }
    // Lower right of the main screen's usable area, like the Buddy's default spot.
    if let Some((x, y, w, _)) = panel::main_screen_area(mtm) {
        panel::set_origin(mtm, x + w - PANEL_SIZE - MARGIN, y + MARGIN);
    }
    apply(mtm, 0);
    panel::show(mtm);
}

fn apply(mtm: MainThreadMarker, i: usize) {
    let step = &STEPS[i % STEPS.len()];
    panel::set_target(step.target.map(String::from));
    panel::draw_placeholder(mtm, step.ring);
    log::info!("buddy demo: pose {}", step.name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_steps_through_the_four_poses_in_order() {
        let names: Vec<&str> = STEPS.iter().map(|s| s.name).collect();
        assert_eq!(names, ["idle", "work", "wait", "celebrate"]);
        assert!(STEPS[0].target.is_none(), "idle has nothing to open");
    }
}

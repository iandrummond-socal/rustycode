//! Debug-only probe for gate 8 of Checkpoint 1: does the main page keep running while its window is hidden?
//!
//! `RUSTYCODE_BUDDY_PROBE` picks how the page is kept awake:
//! - `default`: untouched, today's behaviour.
//! - `live`: `WKPreferences.inactiveSchedulingPolicy` set to none on the live page (macOS 14+). With
//!   `RUSTYCODE_BUDDY_PROBE_RESTORE_SECS=N` the old value is put back after N seconds, to show that switching it
//!   off restores the old behaviour.
//! - `create`: Tauri's `background_throttling(Disabled)` when the window is made (see `window.rs`).
//!
//! In every mode the page calls `buddy_probe_tick` once a second (the script is appended in `window.rs`), and Rust
//! logs any gap over 2 seconds, plus a watchdog line when no tick has arrived for over 2 seconds.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{Manager, WebviewWindow};

/// A gap longer than this means the page's one-second timer was held back.
pub const GAP_LIMIT: Duration = Duration::from_secs(2);
/// A heartbeat line every this many ticks, so a quiet log still proves the timer ran.
const HEARTBEAT_TICKS: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeMode {
    Default,
    Live,
    Create,
}

pub fn parse(text: &str) -> Option<ProbeMode> {
    match text {
        "default" => Some(ProbeMode::Default),
        "live" => Some(ProbeMode::Live),
        "create" => Some(ProbeMode::Create),
        _ => None,
    }
}

/// The probe mode from the environment, or None when the probe is off or the value is unknown.
pub fn mode() -> Option<ProbeMode> {
    std::env::var("RUSTYCODE_BUDDY_PROBE").ok().and_then(|v| parse(&v))
}

/// The page script that ticks once a second. Errors are dropped: a missing tick is itself the measurement.
pub const PAGE_SCRIPT: &str = r#"
;(() => {
  setInterval(() => {
    const t = window.__TAURI_INTERNALS__
    if (t) t.invoke("buddy_probe_tick").catch(() => {})
  }, 1000)
})()
"#;

/// Tick bookkeeping, pure so the gap rule is tested without a clock.
#[derive(Debug, Default)]
pub struct Ticks {
    last: Option<Instant>,
    count: u64,
    longest: Duration,
    /// Set once the watchdog has reported the current silence, so a long sleep is one line, not hundreds.
    silence_reported: bool,
}

impl Ticks {
    /// Records a tick and returns the gap since the previous one when it is over the limit.
    pub fn tick(&mut self, now: Instant) -> Option<Duration> {
        let gap = self.last.map(|last| now.saturating_duration_since(last));
        self.last = Some(now);
        self.count += 1;
        self.silence_reported = false;
        let gap = gap?;
        self.longest = self.longest.max(gap);
        (gap > GAP_LIMIT).then_some(gap)
    }

    /// For the watchdog: how long the page has been silent, once per silence, when over the limit.
    pub fn silent_for(&mut self, now: Instant) -> Option<Duration> {
        let quiet = now.saturating_duration_since(self.last?);
        if quiet > GAP_LIMIT && !self.silence_reported {
            self.silence_reported = true;
            return Some(quiet);
        }
        None
    }
}

static TICKS: Mutex<Ticks> = Mutex::new(Ticks { last: None, count: 0, longest: Duration::ZERO, silence_reported: false });
/// The page's policy before `live` changed it, so the restore puts back exactly what was there.
static OLD_POLICY: AtomicIsize = AtomicIsize::new(-1);

fn ticks() -> std::sync::MutexGuard<'static, Ticks> {
    // A poisoned lock only means a panic elsewhere; the counts are still good enough for a debug probe.
    TICKS.lock().unwrap_or_else(|e| e.into_inner())
}

fn main_visible(window: &WebviewWindow) -> bool {
    window.is_visible().unwrap_or(false)
}

#[tauri::command]
pub fn buddy_probe_tick(window: WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("buddy_probe_tick is only for the main window".into());
    }
    let (gap, count, longest) = {
        let mut t = ticks();
        let gap = t.tick(Instant::now());
        (gap, t.count, t.longest)
    };
    if let Some(gap) = gap {
        log::warn!("buddy probe: page timer gap of {} ms (main window visible: {})", gap.as_millis(), main_visible(&window));
    }
    if count % HEARTBEAT_TICKS == 0 {
        log::info!(
            "buddy probe: {count} ticks, longest gap {} ms, main window visible: {}",
            longest.as_millis(),
            main_visible(&window)
        );
    }
    Ok(())
}

/// Starts the probe for this window when the environment asks for it. Called once from `setup`.
pub fn start(window: &WebviewWindow) {
    let Ok(raw) = std::env::var("RUSTYCODE_BUDDY_PROBE") else { return };
    let Some(mode) = parse(&raw) else {
        log::warn!("buddy probe: unknown mode; use default, live or create");
        return;
    };
    log::info!("buddy probe: mode {mode:?}");
    match mode {
        ProbeMode::Default => {}
        ProbeMode::Create => log::info!("buddy probe: background throttling was disabled when the window was made"),
        ProbeMode::Live => {
            set_live_policy(window, true);
            let restore = std::env::var("RUSTYCODE_BUDDY_PROBE_RESTORE_SECS").ok().and_then(|v| v.parse::<u64>().ok());
            if let Some(secs) = restore {
                let w = window.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                    set_live_policy(&w, false);
                });
            }
        }
    }
    let w = window.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            // The window is gone, so the app is quitting.
            if w.app_handle().get_webview_window("main").is_none() {
                break;
            }
            let quiet = ticks().silent_for(Instant::now());
            if let Some(quiet) = quiet {
                log::warn!("buddy probe: no tick for {} ms (main window visible: {})", quiet.as_millis(), main_visible(&w));
            }
        }
    });
}

/// Sets the live page's inactive scheduling policy to none (`on`), or puts back the value it had (`!on`).
fn set_live_policy(window: &WebviewWindow, on: bool) {
    use objc2_web_kit::{WKInactiveSchedulingPolicy, WKWebView};
    let result = window.with_webview(move |webview| {
        // SAFETY: on macOS `inner()` is the window's WKWebView, and this closure runs on the main thread.
        // The getter and setter exist from macOS 14, the app's minimum. `configuration` returns a copy, which
        // is expected to share the live view's WKPreferences object so the change reaches the running page;
        // that is not verified here, and gate 8 is what proves it.
        unsafe {
            let view = &*(webview.inner() as *const WKWebView);
            let prefs = view.configuration().preferences();
            let before = prefs.inactiveSchedulingPolicy();
            let next = if on {
                OLD_POLICY.store(before.0, Ordering::SeqCst);
                WKInactiveSchedulingPolicy::None
            } else {
                match OLD_POLICY.load(Ordering::SeqCst) {
                    -1 => return,
                    old => WKInactiveSchedulingPolicy(old),
                }
            };
            prefs.setInactiveSchedulingPolicy(next);
            // Read back through a fresh `configuration`: if WebKit ever copied the preferences instead of
            // sharing them, this line shows the old value and the probe's log tells the truth.
            let after = view.configuration().preferences().inactiveSchedulingPolicy();
            log::info!("buddy probe live: inactive scheduling policy {} -> {} (0 suspend, 1 throttle, 2 none)", before.0, after.0);
        }
    });
    if let Err(e) = result {
        log::warn!("could not set the page's inactive scheduling policy: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_parse_and_anything_else_is_off() {
        assert_eq!(parse("default"), Some(ProbeMode::Default));
        assert_eq!(parse("live"), Some(ProbeMode::Live));
        assert_eq!(parse("create"), Some(ProbeMode::Create));
        assert_eq!(parse("Live"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn only_a_gap_over_two_seconds_is_reported() {
        let t0 = Instant::now();
        let mut t = Ticks::default();
        assert_eq!(t.tick(t0), None, "the first tick has nothing to compare with");
        assert_eq!(t.tick(t0 + Duration::from_millis(1000)), None);
        assert_eq!(t.tick(t0 + Duration::from_millis(3000)), None, "exactly 2 s is not over the limit");
        assert_eq!(t.tick(t0 + Duration::from_millis(5500)), Some(Duration::from_millis(2500)));
        assert_eq!(t.longest, Duration::from_millis(2500));
        assert_eq!(t.count, 4);
    }

    #[test]
    fn the_watchdog_reports_each_silence_once() {
        let t0 = Instant::now();
        let mut t = Ticks::default();
        assert_eq!(t.silent_for(t0), None, "no tick yet means the page has not started");
        t.tick(t0);
        assert_eq!(t.silent_for(t0 + Duration::from_secs(1)), None);
        assert_eq!(t.silent_for(t0 + Duration::from_secs(3)), Some(Duration::from_secs(3)));
        assert_eq!(t.silent_for(t0 + Duration::from_secs(30)), None);
        t.tick(t0 + Duration::from_secs(31));
        assert_eq!(t.silent_for(t0 + Duration::from_secs(34)), Some(Duration::from_secs(3)));
    }

    #[test]
    fn the_page_script_calls_the_probe_command() {
        assert!(PAGE_SCRIPT.contains(r#"invoke("buddy_probe_tick")"#));
    }
}

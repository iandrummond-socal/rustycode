use std::sync::Mutex;
use std::time::Duration;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_opener::OpenerExt;

/// Appended to the preload only in debug builds started with OPENCODE_TAURI_SELFTEST=1.
#[cfg(debug_assertions)]
const SELFTEST_LOADER: &str = r#"
document.addEventListener("DOMContentLoaded", () => {
  const s = document.createElement("script")
  s.type = "module"
  s.src = "/selftest.js"
  document.head.appendChild(s)
})
"#;

/// The two delayed actions that can fight a window the user (or the desktop Buddy) just opened or closed: the
/// launch safety net that shows a still-hidden window after 10 s, and the hide that follows leaving full screen.
static SAFETY_NET: Mutex<Option<tauri::async_runtime::JoinHandle<()>>> = Mutex::new(None);
static DELAYED_HIDE: Mutex<Option<tauri::async_runtime::JoinHandle<()>>> = Mutex::new(None);

fn abort(slot: &Mutex<Option<tauri::async_runtime::JoinHandle<()>>>) {
    if let Some(task) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
        task.abort();
    }
}

/// The page has shown the window once, so the launch safety net is no longer needed. Without this, a window
/// closed in the first 10 s came straight back (D33, gate 7).
pub fn page_shown() {
    abort(&SAFETY_NET);
}

/// Remembers the pending hide after leaving full screen, so a reopen in the meantime can cancel it.
pub fn set_delayed_hide(task: tauri::async_runtime::JoinHandle<()>) {
    if let Some(old) = DELAYED_HIDE.lock().unwrap_or_else(|e| e.into_inner()).replace(task) {
        old.abort();
    }
}

/// Cancels both delayed actions: the window was just opened on purpose.
pub fn cancel_delayed() {
    abort(&SAFETY_NET);
    abort(&DELAYED_HIDE);
}

/// Shows, unminimises and focuses the main window. The one road for every "bring RustyCode back" (Dock
/// click, second launch, desktop Buddy), so none of them can be undone by a delayed hide or the safety net.
pub fn open_main(app: &AppHandle) {
    cancel_delayed();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn preload(bootstrap: &str) -> String {
    #[allow(unused_mut)]
    let mut script = include_str!("preload.js").replace("__BOOTSTRAP__", bootstrap);
    // The Buddy's hidden-page probe ticks from the page once a second (buddy/probe.rs); debug builds only.
    #[cfg(all(debug_assertions, target_os = "macos"))]
    if crate::buddy::probe::mode().is_some() {
        script += crate::buddy::probe::PAGE_SCRIPT;
    }
    #[cfg(debug_assertions)]
    if std::env::var("OPENCODE_TAURI_SELFTEST").as_deref() == Ok("1") {
        return script + SELFTEST_LOADER;
    }
    script
}

pub fn bootstrap_json() -> String {
    format!(r#"{{"id":"main","packaged":{},"firstLaunchPending":false}}"#, !cfg!(debug_assertions))
}

fn is_own_origin(url: &tauri::Url) -> bool {
    let host_ok = url.host_str() == Some("localhost");
    (url.scheme() == "tauri" && host_ok) || (cfg!(debug_assertions) && url.scheme() == "http" && host_ok && url.port() == Some(1420))
}

pub fn create_main(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let nav_app = app.clone();
    let new_app = app.clone();
    let load_app = app.clone();
    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("RustyCode")
        .inner_size(1280.0, 800.0)
        .visible(false)
        .disable_drag_drop_handler()
        .zoom_hotkeys_enabled(false)
        .initialization_script(preload(&bootstrap_json()))
        .on_navigation(move |url| {
            if is_own_origin(url) {
                return true;
            }
            log::info!("navigation to {} sent to the system browser", url.scheme());
            if matches!(url.scheme(), "http" | "https" | "mailto") {
                let _ = nav_app.opener().open_url(url.as_str(), None::<&str>);
            }
            false
        })
        .on_new_window(move |url, _features| {
            log::info!("new-window request for a {} link", url.scheme());
            if matches!(url.scheme(), "http" | "https" | "mailto") {
                let _ = new_app.opener().open_url(url.as_str(), None::<&str>);
            }
            tauri::webview::NewWindowResponse::Deny
        })
        // A launch, a reload or Tauri's own reload after a web process crash: the desktop Buddy drops what the
        // old page told it, so it never keeps a stale pose. Tauri's crash reload is left in place.
        .on_page_load(move |_window, payload| {
            if payload.event() == PageLoadEvent::Started {
                #[cfg(target_os = "macos")]
                crate::buddy::page_started(&load_app);
                #[cfg(not(target_os = "macos"))]
                let _ = &load_app;
            }
        });

    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(
            app.state::<crate::state::AppState>().settings.get_f64("trafficLightX", 14.0),
            app.state::<crate::state::AppState>().settings.get_f64("trafficLightY", 14.0),
        ));

    // The Buddy probe's `create` mode: the page is never throttled, set before the web view exists because
    // WebKit reads it only then.
    #[cfg(all(debug_assertions, target_os = "macos"))]
    let builder = if crate::buddy::probe::mode() == Some(crate::buddy::probe::ProbeMode::Create) {
        builder.background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
    } else {
        builder
    };

    let window = builder.build()?;
    crate::handlers::window::apply_pinch_zoom(&window, app.state::<crate::state::AppState>().settings.get_bool("pinchZoom", false));

    // Safety net: a crash in the page must never leave an invisible app. Cancelled once the page has shown the
    // window, so it can never bring back a window the user closed on purpose.
    let fallback = window.clone();
    let net = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        if !fallback.is_visible().unwrap_or(true) {
            log::warn!("WindowThemeReady never arrived; showing the window after 10 s");
            let _ = fallback.show();
            let _ = fallback.set_focus();
        }
    });
    if let Some(old) = SAFETY_NET.lock().unwrap_or_else(|e| e.into_inner()).replace(net) {
        old.abort();
    }
    Ok(window)
}

pub fn attach_window_events(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    let w = window.clone();
    let was_fullscreen = std::sync::atomic::AtomicBool::new(false);
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(b) => crate::events::focus_changed(&app, *b),
        WindowEvent::Resized(_) => {
            let now = w.is_fullscreen().unwrap_or(false);
            if was_fullscreen.swap(now, std::sync::atomic::Ordering::Relaxed) != now {
                crate::events::fullscreen_changed(&app, now);
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_is_valid_json_with_the_main_id() {
        let v: serde_json::Value = serde_json::from_str(&bootstrap_json()).unwrap();
        assert_eq!(v["id"], "main");
    }

    #[test]
    fn preload_has_no_placeholder_left() {
        assert!(!preload(&bootstrap_json()).contains("__BOOTSTRAP__"));
    }

    #[test]
    fn own_origins_stay_in_the_app() {
        for ok in ["tauri://localhost/index.html", "http://localhost:1420/"] {
            assert!(is_own_origin(&ok.parse().unwrap()), "{ok}");
        }
        for no in ["https://example.com", "http://localhost:3000", "http://127.0.0.1:49374"] {
            assert!(!is_own_origin(&no.parse().unwrap()), "{no}");
        }
    }
}

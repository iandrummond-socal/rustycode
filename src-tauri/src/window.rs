use std::time::Duration;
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

fn preload(bootstrap: &str) -> String {
    let script = include_str!("preload.js").replace("__BOOTSTRAP__", bootstrap);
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
        });

    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(
            app.state::<crate::state::AppState>().settings.get_f64("trafficLightX", 14.0),
            app.state::<crate::state::AppState>().settings.get_f64("trafficLightY", 14.0),
        ));

    let window = builder.build()?;
    crate::handlers::window::apply_pinch_zoom(&window, app.state::<crate::state::AppState>().settings.get_bool("pinchZoom", false));

    // Safety net: a crash in the page must never leave an invisible app.
    let fallback = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        if !fallback.is_visible().unwrap_or(true) {
            log::warn!("WindowThemeReady never arrived; showing the window after 10 s");
            let _ = fallback.show();
            let _ = fallback.set_focus();
        }
    });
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

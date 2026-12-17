use crate::rpc::{HandlerResult, RpcError};
use crate::state::AppState;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, UserAttentionType, WebviewWindow};
use tauri_plugin_notification::NotificationExt;

/// `desktopZoomLevels` in upstream's desktop-menu.ts.
pub const ZOOM_LEVELS: [f64; 11] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// The level after `factor` in `direction` (+1 or -1); a factor between two levels snaps to the next one.
pub fn step_zoom(factor: f64, direction: i32) -> f64 {
    if direction > 0 {
        ZOOM_LEVELS.iter().copied().find(|l| *l > factor + 1e-9).unwrap_or(2.0)
    } else {
        ZOOM_LEVELS.iter().rev().copied().find(|l| *l < factor - 1e-9).unwrap_or(0.5)
    }
}

/// Two-finger pinch zooms the page only when the user allowed it (WKWebView's `allowsMagnification`).
#[allow(unused_variables)]
pub fn apply_pinch_zoom(window: &WebviewWindow, enabled: bool) {
    #[cfg(target_os = "macos")]
    {
        let result = window.with_webview(move |webview| {
            // SAFETY: on macOS `inner()` is the window's WKWebView, and this closure runs on the main thread.
            unsafe {
                let view = &*(webview.inner() as *const objc2_web_kit::WKWebView);
                view.setAllowsMagnification(enabled);
            }
        });
        if let Err(e) = result {
            log::warn!("could not set pinch zoom: {e}");
        }
    }
}

/// `#rrggbb` or `#rrggbbaa` to a window colour.
pub fn parse_hex_color(text: &str) -> Option<tauri::window::Color> {
    let hex = text.strip_prefix('#')?;
    if !(hex.len() == 6 || hex.len() == 8) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(tauri::window::Color(byte(0)?, byte(2)?, byte(4)?, if hex.len() == 8 { byte(6)? } else { 255 }))
}

fn fail<E: std::fmt::Display>(e: E) -> RpcError {
    RpcError::Failed(e.to_string())
}

fn set_zoom(app: &AppHandle, window: &WebviewWindow, factor: f64) -> Result<(), RpcError> {
    let state = app.state::<AppState>();
    window.set_zoom(factor).map_err(fail)?;
    state.settings.set_f64("zoomFactor", factor);
    let level = state.settings.get_f64("zoomLevel", 1.0);
    crate::events::zoom_changed(app, factor, level);
    Ok(())
}

pub async fn handle(app: &AppHandle, window: &WebviewWindow, tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    let state = app.state::<AppState>();
    let num = |name: &str| p.as_ref().and_then(|v| v.get(name)).and_then(Value::as_f64);
    Some(match tag {
        "WindowThemeReady" | "WindowShow" => {
            crate::window::page_shown();
            window.show().map_err(fail).and_then(|_| window.set_focus().map_err(fail)).map(|_| Value::Null)
        }
        "WindowSetFocus" => window.set_focus().map_err(fail).map(|_| Value::Null),
        "WindowGetFocused" => window.is_focused().map(|b| json!(b)).map_err(fail),
        "WindowGetFullscreen" => window.is_fullscreen().map(|b| json!(b)).map_err(fail),
        "WindowGetZoomFactor" => Ok(json!(state.settings.get_f64("zoomFactor", 1.0))),
        "WindowSetZoomFactor" => match num("factor") {
            Some(f) => set_zoom(app, window, f).map(|_| Value::Null),
            None => Err(RpcError::BadPayload("factor".into())),
        },
        "WindowGetZoomLevel" => Ok(json!(state.settings.get_f64("zoomLevel", 1.0))),
        "WindowSetZoomLevel" => match num("level") {
            Some(l) if ZOOM_LEVELS.iter().any(|z| (z - l).abs() < 1e-9) => {
                state.settings.set_f64("zoomLevel", l);
                set_zoom(app, window, l).map(|_| Value::Null)
            }
            _ => Err(RpcError::BadPayload("level".into())),
        },
        "WindowGetPinchZoomEnabled" => Ok(json!(state.settings.get_bool("pinchZoom", false))),
        "WindowSetPinchZoomEnabled" => {
            if let Some(b) = p.as_ref().and_then(|v| v.get("enabled")).and_then(Value::as_bool) {
                state.settings.set_bool("pinchZoom", b);
                apply_pinch_zoom(window, b);
                crate::events::pinch_zoom_changed(app, b);
            }
            Ok(Value::Null)
        }
        // Tauri 2.13 cannot move the traffic lights after the window exists, so the spot is saved
        // and used when the window is created on the next launch (docs/DECISIONS.md D16).
        "WindowSetTrafficLightsPosition" => {
            if let (Some(x), Some(y)) = (num("x"), num("y")) {
                state.settings.set_f64("trafficLightX", x);
                state.settings.set_f64("trafficLightY", y);
            }
            Ok(Value::Null)
        }
        // The title bar here is the page's own; nothing native to restyle.
        "WindowSetTitlebar" => Ok(Value::Null),
        "WindowRequestAttention" => {
            let _ = window.request_user_attention(Some(UserAttentionType::Informational));
            Ok(Value::Null)
        }
        // The page's `Notification` is replaced by preload.js, which sends the banner here.
        "ShellNotify" => {
            let text = |name: &str| p.as_ref().and_then(|v| v.get(name)).and_then(Value::as_str).unwrap_or("").to_string();
            app.notification()
                .builder()
                .title(text("title"))
                .body(text("body"))
                .show()
                .map(|_| Value::Null)
                .map_err(fail)
        }
        "MenuRunAction" => {
            let action = p.as_ref().and_then(|v| v.get("action")).and_then(Value::as_str).unwrap_or("");
            run_menu_action(app, window, action)
        }
        _ => return None,
    })
}

pub fn run_menu_action(app: &AppHandle, window: &WebviewWindow, action: &str) -> HandlerResult {
    let state = app.state::<AppState>();
    let js = |code: &str| window.eval(code).map_err(fail).map(|_| Value::Null);
    match action {
        "edit.undo" => js("document.execCommand('undo')"),
        "edit.redo" => js("document.execCommand('redo')"),
        "edit.cut" => js("document.execCommand('cut')"),
        "edit.copy" => js("document.execCommand('copy')"),
        "edit.delete" => js("document.execCommand('delete')"),
        "edit.selectAll" => js("document.execCommand('selectAll')"),
        "view.reload" => js("location.reload()"),
        "view.resetZoom" => set_zoom(app, window, 1.0).map(|_| Value::Null),
        "view.zoomIn" => set_zoom(app, window, step_zoom(state.settings.get_f64("zoomFactor", 1.0), 1)).map(|_| Value::Null),
        "view.zoomOut" => set_zoom(app, window, step_zoom(state.settings.get_f64("zoomFactor", 1.0), -1)).map(|_| Value::Null),
        "view.toggleFullscreen" => {
            let now = window.is_fullscreen().map_err(fail)?;
            window.set_fullscreen(!now).map_err(fail).map(|_| Value::Null)
        }
        "view.toggleDevTools" => {
            #[cfg(debug_assertions)]
            {
                if window.is_devtools_open() {
                    window.close_devtools();
                } else {
                    window.open_devtools();
                }
            }
            Ok(Value::Null)
        }
        "window.minimize" => window.minimize().map_err(fail).map(|_| Value::Null),
        "window.toggleMaximize" => {
            let max = window.is_maximized().map_err(fail)?;
            (if max { window.unmaximize() } else { window.maximize() }).map_err(fail).map(|_| Value::Null)
        }
        "window.close" => window.close().map_err(fail).map(|_| Value::Null),
        // A real exit request, so the keep-running setting is honoured (the system Quit item skips it).
        "app.quit" => {
            app.exit(0);
            Ok(Value::Null)
        }
        "app.relaunch" => {
            app.restart();
        }
        // window.new and app.installCli have no meaning in a single-window shell.
        "window.new" | "app.installCli" => Err(RpcError::Unavailable(format!("{action} is not available in this app"))),
        other => Err(RpcError::BadPayload(format!("unknown menu action {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours_parse() {
        assert_eq!(parse_hex_color("#101010").map(|c| (c.0, c.1, c.2, c.3)), Some((16, 16, 16, 255)));
        assert_eq!(parse_hex_color("#ff000080").map(|c| c.3), Some(128));
        assert!(parse_hex_color("red").is_none());
        assert!(parse_hex_color("#12345").is_none());
        assert!(parse_hex_color("#gggggg").is_none());
    }

    #[test]
    fn zoom_steps_walk_the_level_list() {
        assert_eq!(step_zoom(1.0, 1), 1.1);
        assert_eq!(step_zoom(1.0, -1), 0.9);
        assert_eq!(step_zoom(2.0, 1), 2.0);
        assert_eq!(step_zoom(0.5, -1), 0.5);
        assert_eq!(step_zoom(1.05, 1), 1.1, "between levels");
        assert_eq!(step_zoom(1.05, -1), 1.0, "between levels");
    }
}

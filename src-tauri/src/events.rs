//! Rust → window events. One Tauri event name, `desktop-event`, whose payload is upstream's event
//! object itself (`{ "_tag": "SidecarChanged", ... }`); the JS side dispatches by `_tag`.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tauri::{AppHandle, Emitter};

pub const EVENT_NAME: &str = "desktop-event";

pub fn emit(app: &AppHandle, event: Value) {
    if let Err(e) = app.emit(EVENT_NAME, event) {
        log::warn!("could not emit a desktop event: {e}");
    }
}

pub fn sidecar_changed_json(url: &str, password: Option<&str>) -> Value {
    let mut v = json!({ "_tag": "SidecarChanged", "url": url });
    if let Some(p) = password {
        v["password"] = json!(p);
    }
    v
}

pub fn sidecar_changed(app: &AppHandle, url: &str, password: Option<&str>) {
    emit(app, sidecar_changed_json(url, password));
}

pub fn storage_changed_json(name: &str, insert: &BTreeMap<String, String>, remove: &[String], revision: u64) -> Value {
    json!({ "_tag": "StorageChanged", "name": name, "insert": insert, "remove": remove, "revision": revision })
}

pub fn storage_changed(app: &AppHandle, name: &str, insert: &BTreeMap<String, String>, remove: &[String], revision: u64) {
    emit(app, storage_changed_json(name, insert, remove, revision));
}

pub fn menu_command(app: &AppHandle, id: &str, accelerator: bool) {
    emit(app, json!({ "_tag": "MenuCommandTriggered", "id": id, "accelerator": accelerator }));
}

pub fn focus_changed(app: &AppHandle, focused: bool) {
    emit(app, json!({ "_tag": "WindowFocusChanged", "focused": focused }));
}

pub fn fullscreen_changed(app: &AppHandle, fullscreen: bool) {
    emit(app, json!({ "_tag": "WindowFullscreenChanged", "fullscreen": fullscreen }));
}

pub fn pinch_zoom_changed(app: &AppHandle, enabled: bool) {
    emit(app, json!({ "_tag": "WindowPinchZoomChanged", "enabled": enabled }));
}

pub fn zoom_changed(app: &AppHandle, factor: f64, level: f64) {
    emit(app, json!({ "_tag": "WindowZoomChanged", "factor": factor, "level": level }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_event_carries_url_and_optional_password() {
        let with = sidecar_changed_json("http://127.0.0.1:1", Some("p"));
        assert_eq!(with, json!({ "_tag": "SidecarChanged", "url": "http://127.0.0.1:1", "password": "p" }));
        let without = sidecar_changed_json("http://127.0.0.1:1", None);
        assert!(without.get("password").is_none());
    }

    #[test]
    fn storage_event_matches_the_upstream_shape() {
        let mut insert = BTreeMap::new();
        insert.insert("k".to_string(), "v".to_string());
        let v = storage_changed_json("n", &insert, &["x".to_string()], 3);
        assert_eq!(v, json!({ "_tag": "StorageChanged", "name": "n", "insert": { "k": "v" }, "remove": ["x"], "revision": 3 }));
    }
}

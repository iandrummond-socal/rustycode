//! The one dispatcher every renderer → Rust call goes through, by upstream's RPC tag name.
use crate::handlers;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use tauri::{AppHandle, WebviewWindow};

#[derive(Debug, thiserror::Error, serde::Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum RpcError {
    #[error("unknown tag: {0}")]
    UnknownTag(String),
    #[error("bad payload: {0}")]
    BadPayload(String),
    #[error("unavailable: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Failed(String),
}

pub type HandlerResult = Result<Value, RpcError>;

pub fn payload<T: DeserializeOwned>(p: &Option<Value>) -> Result<T, RpcError> {
    serde_json::from_value(p.clone().unwrap_or(Value::Null)).map_err(|e| RpcError::BadPayload(e.to_string()))
}

/// Decode a `{ "$b64": "..." }` byte field (the web client sends bytes as base64, not number arrays).
pub fn bytes_field(v: &Value) -> Result<Vec<u8>, RpcError> {
    let s = v
        .get("$b64")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::BadPayload("expected a { $b64 } byte field".into()))?;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|e| RpcError::BadPayload(e.to_string()))
}

pub fn b64_field(bytes: &[u8]) -> Value {
    json!({ "$b64": base64::engine::general_purpose::STANDARD.encode(bytes) })
}

#[derive(Clone, Copy, Debug)]
pub enum Stub {
    Null,
    False,
    EmptyList,
    Value(&'static str),
    Unavailable,
}

/// Tags with a real handler.
pub const HANDLED: &[&str] = &[
    // app
    "AppAwaitInitialization", "AppReconnectService", "AppIsFirstLaunchOnboardingPending",
    "AppFinishFirstLaunchOnboarding", "AppRelaunch", "AppGetSpellcheckEnabled", "AppSetSpellcheckEnabled",
    "AppGetSmoothScrollingEnabled", "AppSetSmoothScrollingEnabled", "AppGetKeepServiceRunning",
    "AppSetKeepServiceRunning", "AppSetBackgroundColor", "AppRecordFatalRendererError",
    // storage and drafts
    "StorageItems", "StorageUpdate", "StorageClear", "DraftsGet", "DraftsSet", "DraftsDelete", "DraftsPutBlob",
    "DraftsGetBlob",
    // files
    "FilesOpenDirectoryPicker", "FilesOpenFilePicker", "FilesReadPickedFile", "FilesReleasePickedFiles",
    "FilesOpenExternal", "FilesOpenBrowser", "FilesWriteClipboardText", "FilesReadClipboardImage",
    "FilesRevealPath", "FilesOpenPath", "FilesSaveFile",
    // window and menu
    "WindowThemeReady", "WindowShow", "WindowSetFocus", "WindowGetFocused", "WindowGetFullscreen",
    "WindowGetZoomFactor", "WindowSetZoomFactor", "WindowGetZoomLevel", "WindowSetZoomLevel",
    "WindowGetPinchZoomEnabled", "WindowSetPinchZoomEnabled", "WindowSetTitlebar",
    "WindowSetTrafficLightsPosition", "WindowRequestAttention", "MenuRunAction",
];

/// Tags answered with a fixed value on purpose, so nothing is silent.
pub const STUBBED: &[(&str, Stub)] = &[
    ("AppCheckAppExists", Stub::False),
    ("AppResolveAppPath", Stub::Null),
    ("AppExportDebugLogs", Stub::Unavailable),
    ("AppSetNativeTranslations", Stub::Null),
    ("AppSetForceFocus", Stub::Null),
    ("AppTakeDeepLinks", Stub::EmptyList),
    ("WindowOpenSettings", Stub::False),
    ("WindowShowToast", Stub::Null),
    ("WindowDismissToast", Stub::Null),
    ("FilesStartDrag", Stub::False),
    ("WindowSetTaskbarBadge", Stub::Null),
    ("WindowSetTaskbarProgress", Stub::Null),
    ("WindowRequestMicrophone", Stub::False),
    ("WindowSetVoiceCallActive", Stub::Null),
    ("PluginGuis", Stub::Value(r#"{"plugins":[],"reserved":[]}"#)),
    // SSH servers need OpenCode's Electron-side plugin manager. Listed as off and failed, the window stops waiting for it
    // at startup (otherwise the startup gate sits out its 20 s servers timer, every launch).
    ("PluginList", Stub::Value(r#"[{"id":"ssh","builtin":true,"enabled":false,"error":"SSH servers are not available in RustyCode yet"}]"#)),
    ("PluginMenubarItems", Stub::EmptyList),
    ("PluginSubscribe", Stub::Value(r#"{"available":false}"#)),
    ("PluginConfigure", Stub::Null),
    ("PluginEmbed", Stub::Null),
    ("PluginMenubarItem", Stub::Null),
    ("PluginCall", Stub::Unavailable),
    ("PluginCapture", Stub::Unavailable),
    ("PluginEnable", Stub::Unavailable),
    ("PluginDisable", Stub::Unavailable),
    ("PluginReload", Stub::Unavailable),
];

pub fn stub_value(tag: &str) -> Option<HandlerResult> {
    let (_, stub) = STUBBED.iter().find(|(t, _)| *t == tag)?;
    Some(match stub {
        Stub::Null => Ok(Value::Null),
        Stub::False => Ok(Value::Bool(false)),
        Stub::EmptyList => Ok(json!([])),
        Stub::Value(text) => serde_json::from_str(text).map_err(|e| RpcError::Failed(e.to_string())),
        Stub::Unavailable => Err(RpcError::Unavailable(format!("{tag} is not available in this app"))),
    })
}

/// Debug-only tags used by the self-test; not upstream tags, so the coverage test skips them.
#[cfg(debug_assertions)]
pub const SHELL_TAGS: &[&str] = &["DebugWriteSelftest", "DebugExit", "ShellNotify"];

#[cfg(debug_assertions)]
fn shell_tag(tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    match tag {
        "DebugWriteSelftest" => Some(payload::<Value>(p).and_then(|v| {
            let text = v.get("json").and_then(Value::as_str).ok_or_else(|| RpcError::BadPayload("json".into()))?;
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../selftest-result.json");
            std::fs::write(path, text).map_err(|e| RpcError::Failed(e.to_string()))?;
            Ok(Value::Null)
        })),
        "DebugExit" => {
            let code = p.as_ref().and_then(|v| v.get("code")).and_then(Value::as_i64).unwrap_or(1);
            // Leave a moment for the reply to reach the page, then exit.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                std::process::exit(code as i32);
            });
            Some(Ok(Value::Null))
        }
        _ => None,
    }
}

pub async fn dispatch(app: &AppHandle, window: &WebviewWindow, tag: &str, payload: Option<Value>) -> HandlerResult {
    log::debug!("rpc {tag}");
    #[cfg(debug_assertions)]
    if let Some(r) = shell_tag(tag, &payload) {
        return r;
    }
    if let Some(r) = handlers::app::handle(app, tag, &payload).await {
        return r;
    }
    if let Some(r) = handlers::drafts::handle(app, tag, &payload).await {
        return r;
    }
    if let Some(r) = handlers::files::handle(app, tag, &payload).await {
        return r;
    }
    if let Some(r) = handlers::window::handle(app, window, tag, &payload).await {
        return r;
    }
    if let Some(r) = stub_value(tag) {
        return r;
    }
    Err(RpcError::UnknownTag(tag.to_string()))
}

/// Byte replies: one prefix byte (1 found, 0 missing), then the bytes.
pub async fn dispatch_bytes(app: &AppHandle, tag: &str, payload: Option<Value>) -> Result<Vec<u8>, RpcError> {
    if let Some(r) = handlers::files::handle_bytes(app, tag, &payload).await {
        return r;
    }
    if let Some(r) = handlers::drafts::handle_bytes(app, tag, &payload).await {
        return r;
    }
    Err(RpcError::UnknownTag(tag.to_string()))
}

#[tauri::command]
pub async fn desktop_rpc(
    app: AppHandle,
    window: WebviewWindow,
    tag: String,
    payload: Option<Value>,
) -> Result<Value, RpcError> {
    dispatch(&app, &window, &tag, payload).await
}

#[tauri::command]
pub async fn desktop_rpc_bytes(app: AppHandle, tag: String, payload: Option<Value>) -> Result<tauri::ipc::Response, RpcError> {
    dispatch_bytes(&app, &tag, payload).await.map(tauri::ipc::Response::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const BYTE_TAGS: &[&str] = &["FilesReadPickedFile", "DraftsGetBlob"];

    #[test]
    fn every_rpc_tag_is_handled_or_stubbed_exactly_once() {
        let tiers: Value = serde_json::from_str(include_str!("../../inventory/tiers.json")).unwrap();
        let handled: HashSet<&str> = HANDLED.iter().copied().collect();
        let stubbed: HashSet<&str> = STUBBED.iter().map(|(t, _)| *t).collect();
        assert_eq!(handled.len(), HANDLED.len(), "duplicate in HANDLED");
        assert_eq!(stubbed.len(), STUBBED.len(), "duplicate in STUBBED");
        assert!(handled.is_disjoint(&stubbed), "a tag is in both HANDLED and STUBBED");
        let mut seen_rpc = HashSet::new();
        for (tag, meta) in tiers.as_object().unwrap() {
            if meta["kind"] != "rpc" {
                continue;
            }
            seen_rpc.insert(tag.as_str());
            let (h, s) = (handled.contains(tag.as_str()), stubbed.contains(tag.as_str()));
            assert!(h ^ s, "{tag} must be in exactly one of HANDLED / STUBBED");
            if meta["tier"] == "M1" {
                assert!(h, "M1 tag {tag} must be HANDLED");
            }
        }
        for t in handled.iter().chain(stubbed.iter()) {
            assert!(seen_rpc.contains(t), "{t} is not an upstream rpc tag");
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn shell_tags_are_not_upstream_tags() {
        let tiers: Value = serde_json::from_str(include_str!("../../inventory/tiers.json")).unwrap();
        for t in SHELL_TAGS {
            assert!(tiers.get(*t).is_none(), "{t} collides with an upstream tag");
            assert!(!HANDLED.contains(t));
        }
    }

    #[test]
    fn byte_tags_are_handled() {
        for t in BYTE_TAGS {
            assert!(HANDLED.contains(t));
        }
    }

    #[test]
    fn unavailable_serialises_to_code_and_message() {
        let v = serde_json::to_value(RpcError::Unavailable("x".into())).unwrap();
        assert_eq!(v, json!({ "code": "unavailable", "message": "x" }));
    }

    #[test]
    fn unknown_tag_is_an_unknown_tag_error() {
        assert!(stub_value("Nope").is_none());
        let v = serde_json::to_value(RpcError::UnknownTag("Nope".into())).unwrap();
        assert_eq!(v["code"], "unknown_tag");
    }

    #[test]
    fn stub_shapes_match_upstream_schemas() {
        assert_eq!(stub_value("PluginGuis").unwrap().unwrap(), json!({ "plugins": [], "reserved": [] }));
        assert_eq!(stub_value("PluginSubscribe").unwrap().unwrap(), json!({ "available": false }));
        assert_eq!(stub_value("PluginList").unwrap().unwrap(), json!([{ "id": "ssh", "builtin": true, "enabled": false, "error": "SSH servers are not available in RustyCode yet" }]));
        assert_eq!(stub_value("FilesStartDrag").unwrap().unwrap(), json!(false));
        assert!(stub_value("PluginCall").unwrap().is_err());
    }

    #[test]
    fn bytes_field_round_trips() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(bytes_field(&b64_field(&all)).unwrap(), all);
        assert!(bytes_field(&json!([1, 2])).is_err());
    }
}

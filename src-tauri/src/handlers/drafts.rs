//! Namespaced storage and prompt drafts over `storage::Store`.
use crate::rpc::{bytes_field, HandlerResult, RpcError};
use crate::state::AppState;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tauri::{AppHandle, Manager};

fn db<T>(r: Result<T, rusqlite::Error>) -> Result<T, RpcError> {
    r.map_err(|e| RpcError::Failed(format!("storage: {e}")))
}

fn str_field(p: &Option<Value>, name: &str) -> Result<String, RpcError> {
    p.as_ref()
        .and_then(|v| v.get(name))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| RpcError::BadPayload(name.to_string()))
}

pub fn run(state: &AppState, tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    Some((|| -> HandlerResult {
        match tag {
            "StorageItems" => {
                let (items, revision) = db(state.storage.items(&str_field(p, "name")?))?;
                Ok(json!({ "items": items, "revision": revision }))
            }
            "StorageUpdate" => {
                let name = str_field(p, "name")?;
                let insert: BTreeMap<String, String> = serde_json::from_value(
                    p.as_ref().and_then(|v| v.get("insert")).cloned().unwrap_or(json!({})),
                )
                .map_err(|e| RpcError::BadPayload(e.to_string()))?;
                let remove: Vec<String> = serde_json::from_value(
                    p.as_ref().and_then(|v| v.get("remove")).cloned().unwrap_or(json!([])),
                )
                .map_err(|e| RpcError::BadPayload(e.to_string()))?;
                Ok(json!(db(state.storage.update(&name, &insert, &remove))?))
            }
            "StorageClear" => {
                db(state.storage.clear(&str_field(p, "name")?))?;
                Ok(Value::Null)
            }
            "DraftsGet" => Ok(json!(db(state.storage.doc_get(&str_field(p, "key")?))?)),
            "DraftsSet" => {
                let strict = p.as_ref().and_then(|v| v.get("strict")).and_then(Value::as_bool).unwrap_or(false);
                let missing = db(state.storage.doc_set(&str_field(p, "key")?, &str_field(p, "value")?, strict))?;
                Ok(json!(missing))
            }
            "DraftsDelete" => {
                db(state.storage.doc_delete(&str_field(p, "key")?))?;
                Ok(Value::Null)
            }
            "DraftsPutBlob" => {
                let data = bytes_field(p.as_ref().and_then(|v| v.get("data")).unwrap_or(&Value::Null))?;
                Ok(json!(db(state.storage.blob_put(&data))?))
            }
            _ => Err(RpcError::UnknownTag(String::new())),
        }
    })())
    .filter(|r| !matches!(r, Err(RpcError::UnknownTag(t)) if t.is_empty()))
}

pub async fn handle(app: &AppHandle, tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    run(&app.state::<AppState>(), tag, p)
}

pub fn blob_reply(state: &AppState, p: &Option<Value>) -> Result<Vec<u8>, RpcError> {
    let id = str_field(p, "id")?;
    Ok(match db(state.storage.blob_get(&id))? {
        Some(bytes) => {
            let mut out = Vec::with_capacity(bytes.len() + 1);
            out.push(1);
            out.extend_from_slice(&bytes);
            out
        }
        None => vec![0],
    })
}

pub async fn handle_bytes(app: &AppHandle, tag: &str, p: &Option<Value>) -> Option<Result<Vec<u8>, RpcError>> {
    (tag == "DraftsGetBlob").then(|| blob_reply(&app.state::<AppState>(), p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::Settings, storage::Store};

    fn state() -> AppState {
        let path = std::env::temp_dir().join(format!("oc-drafts-{}", uuid::Uuid::new_v4())).join("s.json");
        AppState::new(Store::open_in_memory().unwrap(), Settings::load(&path))
    }

    #[test]
    fn storage_update_then_items() {
        let s = state();
        let rev = run(&s, "StorageUpdate", &Some(json!({ "name": "n", "insert": { "a": "1" }, "remove": [] }))).unwrap().unwrap();
        let got = run(&s, "StorageItems", &Some(json!({ "name": "n" }))).unwrap().unwrap();
        assert_eq!(got, json!({ "items": { "a": "1" }, "revision": rev }));
    }

    #[test]
    fn strict_draft_path_and_blob_prefix() {
        let s = state();
        let doc = r#"{"p":{"blob":{"id":"nope"}}}"#;
        let missing = run(&s, "DraftsSet", &Some(json!({ "key": "k", "value": doc, "strict": true }))).unwrap().unwrap();
        assert_eq!(missing, json!(["nope"]));
        assert_eq!(run(&s, "DraftsGet", &Some(json!({ "key": "k" }))).unwrap().unwrap(), Value::Null);
        let id = run(&s, "DraftsPutBlob", &Some(json!({ "data": crate::rpc::b64_field(b"abc") }))).unwrap().unwrap();
        let reply = blob_reply(&s, &Some(json!({ "id": id }))).unwrap();
        assert_eq!(reply, [&[1u8][..], b"abc"].concat());
        assert_eq!(blob_reply(&s, &Some(json!({ "id": "x" }))).unwrap(), vec![0]);
    }

    #[test]
    fn other_tags_are_not_ours() {
        assert!(run(&state(), "AppRelaunch", &None).is_none());
    }
}

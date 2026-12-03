use crate::rpc::{b64_field, HandlerResult, RpcError};
use crate::state::AppState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// Only http, https and mailto leave the app (upstream `external-url.ts`).
pub fn allowed_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    matches!(url.scheme(), "http" | "https" | "mailto").then(|| url.to_string())
}

/// A file may be read back only if it is in the list the picker returned for that token.
pub fn check_picked(picked: &Mutex<HashMap<String, Vec<PathBuf>>>, token: &str, path: &str) -> Result<PathBuf, RpcError> {
    let map = picked.lock().unwrap_or_else(|p| p.into_inner());
    let list = map.get(token).ok_or_else(|| RpcError::Failed("unknown file token".into()))?;
    list.iter()
        .find(|p| p.as_path() == Path::new(path))
        .cloned()
        .ok_or_else(|| RpcError::Failed("that file was not picked".into()))
}

fn str_field(p: &Option<Value>, name: &str) -> Result<String, RpcError> {
    p.as_ref()
        .and_then(|v| v.get(name))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| RpcError::BadPayload(name.to_string()))
}

fn opt<'a>(p: &'a Option<Value>, name: &str) -> Option<&'a Value> {
    p.as_ref().and_then(|v| v.get("options")).and_then(|o| o.get(name))
}

fn fail<E: std::fmt::Display>(e: E) -> RpcError {
    RpcError::Failed(e.to_string())
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, RpcError> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(fail)?;
        w.write_image_data(rgba).map_err(fail)?;
    }
    Ok(out)
}

pub async fn handle(app: &AppHandle, tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    let state = app.state::<AppState>();
    Some(match tag {
        "FilesOpenDirectoryPicker" => {
            let multiple = opt(p, "multiple").and_then(Value::as_bool).unwrap_or(false);
            let title = opt(p, "title").and_then(Value::as_str).map(str::to_string);
            let dir = opt(p, "defaultPath").and_then(Value::as_str).map(PathBuf::from);
            let app = app.clone();
            let picked = tauri::async_runtime::spawn_blocking(move || {
                let mut b = app.dialog().file().set_can_create_directories(true);
                if let Some(t) = title {
                    b = b.set_title(t);
                }
                if let Some(d) = dir {
                    b = b.set_directory(d);
                }
                if multiple {
                    b.blocking_pick_folders().map(|v| v.into_iter().filter_map(|f| f.into_path().ok()).collect::<Vec<_>>())
                } else {
                    b.blocking_pick_folder().and_then(|f| f.into_path().ok()).map(|p| vec![p])
                }
            })
            .await
            .map_err(fail);
            picked.map(|opt| match opt {
                None => Value::Null,
                Some(paths) if multiple => json!(paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()),
                Some(paths) => paths.first().map(|p| json!(p.to_string_lossy())).unwrap_or(Value::Null),
            })
        }
        "FilesOpenFilePicker" => {
            let multiple = opt(p, "multiple").and_then(Value::as_bool).unwrap_or(false);
            let title = opt(p, "title").and_then(Value::as_str).map(str::to_string);
            let exts: Vec<String> = opt(p, "extensions")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let app2 = app.clone();
            let picked = tauri::async_runtime::spawn_blocking(move || {
                let mut b = app2.dialog().file();
                if let Some(t) = title {
                    b = b.set_title(t);
                }
                if !exts.is_empty() {
                    let refs: Vec<&str> = exts.iter().map(String::as_str).collect();
                    b = b.add_filter("Files", &refs);
                }
                if multiple {
                    b.blocking_pick_files().map(|v| v.into_iter().filter_map(|f| f.into_path().ok()).collect::<Vec<_>>())
                } else {
                    b.blocking_pick_file().and_then(|f| f.into_path().ok()).map(|p| vec![p])
                }
            })
            .await
            .map_err(fail);
            picked.map(|opt| match opt {
                None => Value::Null,
                Some(paths) => {
                    let token = uuid::Uuid::new_v4().to_string();
                    let files: Vec<Value> = paths
                        .iter()
                        .map(|p| {
                            json!({
                                "path": p.to_string_lossy(),
                                "name": p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                                "size": std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                            })
                        })
                        .collect();
                    state.picked.lock().unwrap_or_else(|e| e.into_inner()).insert(token.clone(), paths);
                    json!({ "token": token, "files": files })
                }
            })
        }
        "FilesReleasePickedFiles" => {
            if let Ok(token) = str_field(p, "token") {
                state.picked.lock().unwrap_or_else(|e| e.into_inner()).remove(&token);
            }
            Ok(Value::Null)
        }
        "FilesOpenExternal" | "FilesOpenBrowser" => {
            let ok = str_field(p, "url")
                .ok()
                .and_then(|u| allowed_url(&u))
                .map(|u| app.opener().open_url(u, None::<&str>).is_ok())
                .unwrap_or(false);
            if tag == "FilesOpenBrowser" {
                Ok(json!(ok))
            } else if ok {
                Ok(Value::Null)
            } else {
                Err(RpcError::Failed("that link cannot be opened".into()))
            }
        }
        "FilesWriteClipboardText" => str_field(p, "text")
            .and_then(|t| app.clipboard().write_text(t).map_err(fail))
            .map(|_| Value::Null),
        "FilesReadClipboardImage" => match app.clipboard().read_image() {
            Err(_) => Ok(Value::Null),
            Ok(img) => encode_png(img.rgba(), img.width(), img.height()).map(|png| {
                json!({ "buffer": b64_field(&png), "width": img.width(), "height": img.height() })
            }),
        },
        "FilesRevealPath" => Ok(json!(str_field(p, "path")
            .map(|path| app.opener().reveal_item_in_dir(path).is_ok())
            .unwrap_or(false))),
        "FilesOpenPath" => str_field(p, "path").map(|path| {
            let application = p.as_ref().and_then(|v| v.get("application")).and_then(Value::as_str);
            let result = match application {
                #[cfg(target_os = "macos")]
                Some(a) => std::process::Command::new("open").args(["-a", a, &path]).status().map(|_| ()).map_err(|e| e.to_string()),
                #[cfg(not(target_os = "macos"))]
                Some(a) => app.opener().open_path(&path, Some(a)).map_err(|e| e.to_string()),
                None => app.opener().open_path(&path, None::<&str>).map_err(|e| e.to_string()),
            };
            result.err().map(Value::from).unwrap_or(Value::Null)
        }),
        "FilesSaveFile" => {
            let content = str_field(p, "content");
            let title = opt(p, "title").and_then(Value::as_str).map(str::to_string);
            let app2 = app.clone();
            match content {
                Err(e) => Err(e),
                Ok(content) => tauri::async_runtime::spawn_blocking(move || {
                    let mut b = app2.dialog().file();
                    if let Some(t) = title {
                        b = b.set_title(t);
                    }
                    match b.blocking_save_file().and_then(|f| f.into_path().ok()) {
                        Some(path) => std::fs::write(path, content).is_ok(),
                        None => false,
                    }
                })
                .await
                .map(|ok| json!(ok))
                .map_err(fail),
            }
        }
        _ => return None,
    })
}

pub async fn handle_bytes(app: &AppHandle, tag: &str, p: &Option<Value>) -> Option<Result<Vec<u8>, RpcError>> {
    if tag != "FilesReadPickedFile" {
        return None;
    }
    let state = app.state::<AppState>();
    Some((|| {
        let path = check_picked(&state.picked, &str_field(p, "token")?, &str_field(p, "path")?)?;
        let bytes = std::fs::read(path).map_err(fail)?;
        let mut out = Vec::with_capacity(bytes.len() + 1);
        out.push(1);
        out.extend_from_slice(&bytes);
        Ok(out)
    })())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_allowlist() {
        for ok in ["http://a.com", "https://a.com/x?y=1", "mailto:a@b.com"] {
            assert!(allowed_url(ok).is_some(), "{ok}");
        }
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "opencode://x", "not a url", ""] {
            assert!(allowed_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_only_what_was_picked() {
        let picked = Mutex::new(HashMap::new());
        picked.lock().unwrap().insert("t1".to_string(), vec![PathBuf::from("/tmp/a.txt")]);
        assert!(check_picked(&picked, "t1", "/tmp/a.txt").is_ok());
        assert!(check_picked(&picked, "t1", "/etc/passwd").is_err(), "unlisted path");
        assert!(check_picked(&picked, "t1", "/tmp/../etc/passwd").is_err(), "traversal");
        assert!(check_picked(&picked, "nope", "/tmp/a.txt").is_err(), "unknown token");
    }

    #[test]
    fn png_encoding_produces_a_png() {
        let png = encode_png(&[255, 0, 0, 255], 1, 1).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }
}

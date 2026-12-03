use crate::rpc::{payload, HandlerResult, RpcError};
use crate::service::{self, Mode, ServiceError, ServiceInfo};
use crate::settings::Settings;
use crate::state::AppState;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

fn ready(info: &ServiceInfo) -> Value {
    let mut v = json!({ "url": info.url });
    if let Some(p) = &info.password {
        v["password"] = json!(p);
    }
    v
}

fn readable(e: ServiceError) -> RpcError {
    RpcError::Failed(match e {
        ServiceError::VersionMismatch { running, expected } => {
            format!("OpenCode {expected} is needed, but the running service is {running}")
        }
        ServiceError::CliVersionMismatch { found, expected } => {
            format!("OpenCode {expected} is needed, but the installed CLI is {found}")
        }
        other => format!("Could not reach the OpenCode service: {other}"),
    })
}

/// The simple on/off settings, testable without an app.
pub fn settings_rpc(settings: &Settings, tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    let (key, default) = match tag {
        "AppGetSpellcheckEnabled" | "AppSetSpellcheckEnabled" => ("spellcheck", true),
        "AppGetSmoothScrollingEnabled" | "AppSetSmoothScrollingEnabled" => ("smoothScrolling", true),
        "AppGetKeepServiceRunning" | "AppSetKeepServiceRunning" => ("keepServiceRunning", true),
        _ => return None,
    };
    if tag.starts_with("AppGet") {
        return Some(Ok(json!(settings.get_bool(key, default))));
    }
    Some(payload::<Value>(p).and_then(|v| {
        let enabled = v
            .get("enabled")
            .and_then(Value::as_bool)
            .ok_or_else(|| RpcError::BadPayload("enabled".into()))?;
        settings.set_bool(key, enabled);
        Ok(Value::Null)
    }))
}

pub async fn handle(app: &AppHandle, tag: &str, p: &Option<Value>) -> Option<HandlerResult> {
    let state = app.state::<AppState>();
    if let Some(r) = settings_rpc(&state.settings, tag, p) {
        return Some(r);
    }
    // Once a quit has begun the page may still try to reconnect; starting a service then would undo a stop.
    if matches!(tag, "AppAwaitInitialization" | "AppReconnectService") && crate::QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
        return Some(Err(RpcError::Failed("RustyCode is quitting".into())));
    }
    Some(match tag {
        "AppAwaitInitialization" => {
            if let Some(info) = state.service.read().await.as_ref() {
                return Some(Ok(ready(info)));
            }
            let cli = state.settings.get_string("cliPath").map(std::path::PathBuf::from);
            let first = service::ensure_with(crate::EXPECTED_CLI_VERSION, Mode::Strict, cli.as_deref()).await;
            let outcome = match first {
                Ok(info) => Ok(info),
                Err(e) => super::recovery::recover(app, Mode::Strict, e).await,
            };
            match outcome {
                Ok(info) => {
                    let out = ready(&info);
                    *state.service.write().await = Some(info);
                    Ok(out)
                }
                Err(e) => Err(readable(e)),
            }
        }
        "AppReconnectService" => match service::ensure_with(
            crate::EXPECTED_CLI_VERSION,
            Mode::Reconnect,
            state.settings.get_string("cliPath").map(std::path::PathBuf::from).as_deref(),
        )
        .await
        {
            Ok(info) => {
                let changed = state
                    .service
                    .read()
                    .await
                    .as_ref()
                    .map(|old| old.url != info.url || old.password != info.password)
                    .unwrap_or(true);
                let out = ready(&info);
                if changed {
                    crate::events::sidecar_changed(app, &info.url, info.password.as_deref());
                }
                *state.service.write().await = Some(info);
                Ok(out)
            }
            Err(e) => Err(readable(e)),
        },
        // Onboarding is skipped in Milestone 1: it is untested here.
        "AppIsFirstLaunchOnboardingPending" => Ok(json!(false)),
        "AppFinishFirstLaunchOnboarding" => {
            state.settings.set_bool("onboardingDone", true);
            Ok(Value::Null)
        }
        "AppRelaunch" => {
            app.restart();
        }
        "AppSetBackgroundColor" => {
            if let Some(c) = p.as_ref().and_then(|v| v.get("color")).and_then(Value::as_str) {
                state.settings.set_string("backgroundColor", c);
                if let (Some(color), Some(w)) = (super::window::parse_hex_color(c), app.get_webview_window("main")) {
                    let _ = w.set_background_color(Some(color));
                }
            }
            Ok(Value::Null)
        }
        "AppRecordFatalRendererError" => {
            let err = p.as_ref().and_then(|v| v.get("error"));
            log::error!(
                "renderer fatal error: {} (at {})",
                err.and_then(|e| e.get("error")).and_then(Value::as_str).unwrap_or("?"),
                err.and_then(|e| e.get("url")).and_then(Value::as_str).unwrap_or("?")
            );
            Ok(Value::Null)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_through_the_handler() {
        let path = std::env::temp_dir().join(format!("oc-app-{}", uuid::Uuid::new_v4())).join("s.json");
        let s = Settings::load(&path);
        let get = |s: &Settings| settings_rpc(s, "AppGetSpellcheckEnabled", &None).unwrap().unwrap();
        assert_eq!(get(&s), json!(true));
        settings_rpc(&s, "AppSetSpellcheckEnabled", &Some(json!({ "enabled": false }))).unwrap().unwrap();
        assert_eq!(get(&s), json!(false));
        assert!(settings_rpc(&s, "AppSetSpellcheckEnabled", &Some(json!({}))).unwrap().is_err());
        assert!(settings_rpc(&s, "Other", &None).is_none());
    }

    #[test]
    fn version_errors_read_like_a_person_wrote_them() {
        let e = readable(ServiceError::CliVersionMismatch { found: "2.5.0".into(), expected: "2.4.3".into() });
        assert_eq!(e.to_string(), "OpenCode 2.4.3 is needed, but the installed CLI is 2.5.0");
    }
}

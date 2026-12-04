//! Subscription usage for the Context pane. Two read-only questions, each answered in one normalised shape:
//! `{ plan?, windows: [{ id, label, percent, resetsAt }] }` or `{ error }`. Nothing here ever returns or logs a credential.
//!
//! - OpenAI: asks the installed Codex (`codex app-server`, method `account/rateLimits/read`) with the login Codex already has.
//! - OpenCode Go: GET https://opencode.ai/inference/go/v1/usage with the OpenCode sign-in OpenCode itself stored.
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const GO_USAGE_URL: &str = "https://opencode.ai/inference/go/v1/usage";
const PATH_EXTRA: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin";

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn find_codex() -> Option<PathBuf> {
    let home = home();
    let mut candidates: Vec<PathBuf> = ["/opt/homebrew/bin/codex", "/usr/local/bin/codex"].iter().map(PathBuf::from).collect();
    for sub in [".local/bin/codex", ".bun/bin/codex", ".npm-global/bin/codex"] {
        candidates.push(PathBuf::from(&home).join(sub));
    }
    if let Ok(path) = std::env::var("PATH") {
        candidates.extend(path.split(':').map(|d| PathBuf::from(d).join("codex")));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn window(id: &str, label: &str, percent: Option<f64>, resets: Value) -> Option<Value> {
    percent.map(|p| json!({ "id": id, "label": label, "percent": p.round().clamp(0.0, 100.0), "resetsAt": resets }))
}

type Lines = tokio::io::Lines<BufReader<tokio::process::ChildStdout>>;

async fn reply(lines: &mut Lines, id: u64) -> Result<Value, String> {
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        if msg.get("id").and_then(Value::as_u64) != Some(id) {
            continue;
        }
        if let Some(err) = msg.get("error") {
            return Err(err.get("message").and_then(Value::as_str).unwrap_or("Codex refused the request").to_string());
        }
        return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
    }
    Err("Codex closed before answering".into())
}

async fn openai_inner() -> Result<Value, String> {
    let codex = find_codex().ok_or("Codex isn't installed")?;
    let mut child = Command::new(codex)
        .arg("app-server")
        .env("PATH", format!("{PATH_EXTRA}:{}", std::env::var("PATH").unwrap_or_default()))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't start Codex: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("Codex has no input")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("Codex has no output")?).lines();
    let mut send = |v: Value| {
        let mut text = v.to_string();
        text.push('\n');
        text
    };
    stdin
        .write_all(send(json!({ "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "rustycode-usage", "version": "0" } } })).as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    reply(&mut lines, 1).await?;
    stdin.write_all(send(json!({ "method": "initialized" })).as_bytes()).await.map_err(|e| e.to_string())?;
    stdin.write_all(send(json!({ "id": 2, "method": "account/rateLimits/read" })).as_bytes()).await.map_err(|e| e.to_string())?;
    let result = reply(&mut lines, 2).await.map_err(|e| {
        if e.contains("sign") || e.contains("auth") { "Sign in to Codex to see this".to_string() } else { e }
    })?;
    let limits = result.get("rateLimits").ok_or("Codex returned no limits")?;
    let pick = |key: &str| -> Option<Value> {
        let w = limits.get(key).filter(|v| !v.is_null())?;
        let mins = w.get("windowDurationMins").and_then(Value::as_u64).unwrap_or(0);
        let (id, label) = if mins >= 20_000 { ("month", "Month") } else if mins >= 5_000 { ("week", "Week") } else { ("session", "Session") };
        window(id, label, w.get("usedPercent").and_then(Value::as_f64), w.get("resetsAt").cloned().unwrap_or(Value::Null))
    };
    let windows: Vec<Value> = ["primary", "secondary"].iter().filter_map(|k| pick(k)).collect();
    if windows.is_empty() {
        return Err("No usage windows reported for this plan".into());
    }
    Ok(json!({ "plan": limits.get("planType").and_then(Value::as_str), "windows": windows }))
}

fn opencode_db() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(home()).join(".local/share"));
    base.join("opencode/opencode.db")
}

async fn go_inner() -> Result<Value, String> {
    let out = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg(opencode_db())
        .arg("select json_extract(value,'$.access') from credential where integration_id='opencode' and active=1 limit 1;")
        .output()
        .await
        .map_err(|e| format!("Couldn't read the OpenCode sign-in: {e}"))?;
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if token.is_empty() {
        return Err("Sign in to OpenCode to see this".into());
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
    let resp = client.get(GO_USAGE_URL).bearer_auth(&token).send().await.map_err(|e| format!("Couldn't reach OpenCode: {e}"))?;
    let status = resp.status();
    if status.as_u16() == 401 {
        return Err("OpenCode sign-in expired. Use OpenCode once to refresh it".into());
    }
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = body.pointer("/error/message").and_then(Value::as_str).unwrap_or("No active Go subscription");
        return Err(msg.to_string());
    }
    let usage = body.get("usage").ok_or("OpenCode returned no usage")?;
    let pick = |key: &str, id: &str, label: &str| {
        let m = usage.get(key)?;
        window(id, label, m.get("percent").and_then(Value::as_f64), m.get("resetsAt").cloned().unwrap_or(Value::Null))
    };
    let windows: Vec<Value> = [pick("rolling", "session", "Session"), pick("weekly", "week", "Week"), pick("monthly", "month", "Month")]
        .into_iter()
        .flatten()
        .collect();
    if windows.is_empty() {
        return Err("No usage windows reported".into());
    }
    Ok(json!({ "windows": windows }))
}

async fn bounded(fut: impl std::future::Future<Output = Result<Value, String>>) -> Value {
    match tokio::time::timeout(Duration::from_secs(25), fut).await {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => json!({ "error": e }),
        Err(_) => json!({ "error": "Timed out" }),
    }
}

#[tauri::command]
pub async fn usage_openai() -> Value {
    bounded(openai_inner()).await
}

#[tauri::command]
pub async fn usage_go() -> Value {
    bounded(go_inner()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_rounds_and_clamps() {
        assert_eq!(window("a", "A", Some(33.4), Value::Null).unwrap()["percent"], 33.0);
        assert_eq!(window("a", "A", Some(140.0), Value::Null).unwrap()["percent"], 100.0);
        assert!(window("a", "A", None, Value::Null).is_none());
    }

    #[test]
    fn db_path_ends_in_the_opencode_database() {
        assert!(opencode_db().ends_with("opencode/opencode.db"));
    }

    /// Live check against this machine's real logins: `cargo test usage_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn usage_live() {
        println!("openai: {}", usage_openai().await);
        println!("go: {}", usage_go().await);
    }
}

//! Login-shell environment capture (mirrors upstream shell-env.ts).
use std::collections::HashMap;
use std::time::Duration;

pub fn parse_env(raw: &[u8]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for part in raw.split(|b| *b == 0) {
        if part.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(part);
        if let Some((k, v)) = s.split_once('=') {
            if !k.is_empty() {
                m.insert(k.to_string(), v.to_string());
            }
        }
    }
    m
}

async fn run(shell: &str, flag: &str) -> Option<HashMap<String, String>> {
    let fut = tokio::process::Command::new(shell)
        .args([flag, "-c", "env -0"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(5), fut).await.ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    let m = parse_env(&out.stdout);
    if m.is_empty() { None } else { Some(m) }
}

pub async fn login_shell_env() -> Option<HashMap<String, String>> {
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/sh".into() }
    });
    let name = shell.rsplit('/').next().unwrap_or("");
    if name.contains("nu") {
        return None;
    }
    let got = match run(&shell, "-il").await {
        Some(m) => Some(m),
        None => run(&shell, "-l").await,
    };
    match &got {
        Some(m) => log::info!("login shell env: {} keys, PATH found: {}", m.len(), m.contains_key("PATH")),
        None => log::warn!("login shell env unavailable"),
    }
    got
}

pub fn service_env(shell: Option<HashMap<String, String>>, current: HashMap<String, String>) -> HashMap<String, String> {
    let shell_has_xdg = shell.as_ref().and_then(|s| s.get("XDG_STATE_HOME")).is_some_and(|v| !v.is_empty());
    let mut env = current;
    if let Some(s) = shell {
        env.extend(s);
    }
    env.insert("OPENCODE_CLIENT".into(), "desktop".into());
    env.insert("OPENCODE_EXPERIMENTAL_ICON_DISCOVERY".into(), "true".into());
    env.insert("OPENCODE_EXPERIMENTAL_FILEWATCHER".into(), "true".into());
    for key in ["NO_PROXY", "no_proxy"] {
        let existing = env.get(key).cloned().unwrap_or_default();
        let mut parts: Vec<String> = existing.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        for add in ["127.0.0.1", "localhost", "::1"] {
            if !parts.iter().any(|p| p == add) {
                parts.push(add.into());
            }
        }
        env.insert(key.into(), parts.join(","));
    }
    if !shell_has_xdg {
        env.remove("XDG_STATE_HOME");
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(p: &[(&str, &str)]) -> HashMap<String, String> {
        p.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn parses_nul_separated() {
        let m = parse_env(b"A=1\0B=x=y\0C=\0");
        assert_eq!(m["A"], "1");
        assert_eq!(m["B"], "x=y");
        assert_eq!(m["C"], "");
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn xdg_rule_both_ways() {
        let cur = hm(&[("XDG_STATE_HOME", "/tmp/x")]);
        assert!(!service_env(None, cur.clone()).contains_key("XDG_STATE_HOME"));
        assert!(!service_env(Some(hm(&[("XDG_STATE_HOME", "")])), cur.clone()).contains_key("XDG_STATE_HOME"));
        let e = service_env(Some(hm(&[("XDG_STATE_HOME", "/s")])), cur);
        assert_eq!(e["XDG_STATE_HOME"], "/s");
    }

    #[test]
    fn no_proxy_appended_not_duplicated() {
        let e = service_env(None, hm(&[("NO_PROXY", "example.com,localhost")]));
        assert_eq!(e["NO_PROXY"], "example.com,localhost,127.0.0.1,::1");
        let e2 = service_env(None, e);
        assert_eq!(e2["NO_PROXY"], "example.com,localhost,127.0.0.1,::1");
        assert_eq!(e2["OPENCODE_CLIENT"], "desktop");
    }
}

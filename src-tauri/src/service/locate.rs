//! Find the OpenCode CLI and read its version.
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum LocateError {
    #[error("OpenCode CLI not found")]
    NotFound,
    #[error("could not read CLI version: {0}")]
    Version(String),
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.is_file() && std::fs::metadata(p).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

fn fixed_fallbacks() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("/opt/homebrew/bin/opencode"), PathBuf::from("/usr/local/bin/opencode")];
    if let Some(home) = dirs::home_dir() {
        for rel in [".opencode/bin/opencode", ".local/bin/opencode", ".bun/bin/opencode"] {
            v.push(home.join(rel));
        }
    }
    v
}

pub fn locate_cli(settings_override: Option<&Path>, login_path: Option<&str>) -> Result<PathBuf, LocateError> {
    locate_with(settings_override, login_path, &fixed_fallbacks())
}

fn locate_with(settings_override: Option<&Path>, login_path: Option<&str>, fallbacks: &[PathBuf]) -> Result<PathBuf, LocateError> {
    if let Some(p) = settings_override {
        if is_executable(p) {
            return Ok(p.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("opencode-cli");
            if is_executable(&bundled) {
                return Ok(bundled);
            }
        }
    }
    if let Some(path) = login_path {
        for dir in std::env::split_paths(path) {
            let c = dir.join("opencode");
            if is_executable(&c) {
                return Ok(c);
            }
        }
    }
    fallbacks.iter().find(|p| is_executable(p)).cloned().ok_or(LocateError::NotFound)
}

/// Upstream rule (cli-version.ts): text after the last " v", else a bare version.
pub fn parse_version(out: &str) -> Result<String, LocateError> {
    let t = out.trim();
    let cand = match t.rfind(" v") {
        Some(i) => &t[i + 2..],
        None => t,
    };
    let ok = !cand.is_empty()
        && cand.chars().next().is_some_and(|c| c.is_ascii_digit())
        && cand.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+');
    if ok {
        Ok(cand.to_string())
    } else {
        Err(LocateError::Version(format!("unrecognised output: {t:?}")))
    }
}

/// The CLI that ships inside this app, if `path` is it. `scripts/fetch-cli.sh` checks its version against the pin before
/// it can be bundled, so its version is known without starting the 220 MB binary (about 400 ms).
fn is_bundled(path: &Path) -> bool {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("opencode-cli"))).is_some_and(|b| b == path)
}

pub async fn cli_version(path: &Path) -> Result<String, LocateError> {
    if is_bundled(path) {
        return Ok(crate::EXPECTED_CLI_VERSION.to_string());
    }
    let fut = tokio::process::Command::new(path).arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let out = tokio::time::timeout(Duration::from_secs(30), fut)
        .await
        .map_err(|_| LocateError::Version("timed out".into()))?
        .map_err(|e| LocateError::Version(e.to_string()))?;
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("opencode v2.4.3\n").unwrap(), "2.4.3");
        assert_eq!(parse_version("2.4.3").unwrap(), "2.4.3");
        assert!(parse_version("garbage here").is_err());
        assert!(parse_version("").is_err());
    }

    #[test]
    fn only_the_apps_own_sidecar_counts_as_bundled() {
        let exe = std::env::current_exe().unwrap();
        assert!(is_bundled(&exe.parent().unwrap().join("opencode-cli")));
        assert!(!is_bundled(Path::new("/opt/homebrew/bin/opencode")));
        assert!(!is_bundled(&exe));
    }

    #[cfg(unix)]
    #[test]
    fn locate_order() {
        let base = std::env::temp_dir().join(format!("oc-locate-{}", std::process::id()));
        let (a, b, c) = (base.join("a"), base.join("b"), base.join("c"));
        for d in [&a, &b, &c] {
            std::fs::create_dir_all(d).unwrap();
        }
        let mk = |d: &PathBuf| {
            let p = d.join("opencode");
            std::fs::write(&p, "#!/bin/sh\n").unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let (pa, pb, pc) = (mk(&a), mk(&b), mk(&c));
        // override wins
        assert_eq!(locate_with(Some(&pb), Some(a.to_str().unwrap()), std::slice::from_ref(&pc)).unwrap(), pb);
        // PATH order wins over fallbacks
        let path = std::env::join_paths([&a, &b]).unwrap();
        assert_eq!(locate_with(None, path.to_str(), std::slice::from_ref(&pc)).unwrap(), pa);
        // fallback used when PATH has none
        assert_eq!(locate_with(None, Some("/nonexistent"), std::slice::from_ref(&pc)).unwrap(), pc);
        // nothing anywhere
        assert!(matches!(locate_with(None, None, &[]), Err(LocateError::NotFound)));
        let _ = std::fs::remove_dir_all(&base);
    }
}

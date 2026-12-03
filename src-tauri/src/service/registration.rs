//! The service registration file (`service.json`), as upstream client/src/service.ts `Info`.
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Deserialize)]
pub struct Registration {
    pub id: Option<String>,
    pub version: Option<String>,
    pub url: String,
    pub pid: u32,
    pub password: Option<String>,
}

impl fmt::Debug for Registration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registration")
            .field("id", &self.id)
            .field("version", &self.version)
            .field("url", &self.url)
            .field("pid", &self.pid)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// `$XDG_STATE_HOME/opencode/service.json` when set and non-empty, else `~/.local/state/opencode/service.json` (all OSes).
pub fn registration_path(env: &HashMap<String, String>) -> PathBuf {
    match env.get("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        Some(x) => PathBuf::from(x).join("opencode").join("service.json"),
        None => dirs::home_dir().unwrap_or_default().join(".local/state/opencode/service.json"),
    }
}

pub fn read_registration(path: &Path) -> Option<Registration> {
    let raw = match std::fs::read_to_string(path) {
        Ok(r) => r,
        Err(_) => return None,
    };
    match serde_json::from_str::<Registration>(&raw) {
        Ok(r) => Some(r),
        Err(_) => {
            log::warn!("service registration file is unreadable");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oc-reg-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn missing_and_corrupt() {
        assert!(read_registration(&tmp("nope.json")).is_none());
        let p = tmp("bad.json");
        std::fs::write(&p, "{not json").unwrap();
        assert!(read_registration(&p).is_none());
    }

    #[test]
    fn full_and_no_password() {
        let p = tmp("full.json");
        std::fs::write(&p, r#"{"id":"i","version":"2.4.3","url":"http://127.0.0.1:49374","pid":42,"password":"s3cret-pw"}"#).unwrap();
        let r = read_registration(&p).unwrap();
        assert_eq!(r.pid, 42);
        assert_eq!(r.password.as_deref(), Some("s3cret-pw"));
        assert!(!format!("{:?}", r).contains("s3cret-pw"));
        let p2 = tmp("nopw.json");
        std::fs::write(&p2, r#"{"url":"http://127.0.0.1:1","pid":1}"#).unwrap();
        assert!(read_registration(&p2).unwrap().password.is_none());
    }

    #[test]
    fn path_rule() {
        let mut e = HashMap::new();
        assert!(registration_path(&e).ends_with(".local/state/opencode/service.json"));
        e.insert("XDG_STATE_HOME".into(), "".into());
        assert!(registration_path(&e).ends_with(".local/state/opencode/service.json"));
        e.insert("XDG_STATE_HOME".into(), "/s".into());
        assert_eq!(registration_path(&e), PathBuf::from("/s/opencode/service.json"));
    }
}

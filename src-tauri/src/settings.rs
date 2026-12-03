//! Small app settings in one JSON file, read once and written atomically (tmp file, then rename).
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Settings {
    path: PathBuf,
    values: Mutex<Map<String, Value>>,
}

impl Settings {
    /// A missing or corrupt file gives defaults; a corrupt file is left alone until the next set.
    pub fn load(path: &Path) -> Settings {
        let values = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
        Settings { path: path.to_path_buf(), values: Mutex::new(values) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Map<String, Value>> {
        self.values.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.lock().get(key).and_then(Value::as_bool).unwrap_or(default)
    }

    pub fn set_bool(&self, key: &str, value: bool) {
        self.set(key, Value::Bool(value));
    }

    pub fn get_string(&self, key: &str) -> Option<String> {
        self.lock().get(key).and_then(Value::as_str).map(str::to_string)
    }

    pub fn set_string(&self, key: &str, value: &str) {
        self.set(key, Value::String(value.to_string()));
    }

    pub fn get_f64(&self, key: &str, default: f64) -> f64 {
        self.lock().get(key).and_then(Value::as_f64).unwrap_or(default)
    }

    pub fn set_f64(&self, key: &str, value: f64) {
        self.set(key, serde_json::json!(value));
    }

    fn set(&self, key: &str, value: Value) {
        let mut values = self.lock();
        values.insert(key.to_string(), value);
        if let Err(e) = write_atomic(&self.path, &Value::Object(values.clone())) {
            log::warn!("could not save settings: {e}");
        }
    }
}

fn write_atomic(path: &Path, value: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).unwrap_or_default())?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("oc-settings-{}-{name}", uuid::Uuid::new_v4())).join("settings.json")
    }

    #[test]
    fn defaults_on_a_missing_file() {
        let s = Settings::load(&temp("missing"));
        assert!(s.get_bool("keepServiceRunning", true));
        assert_eq!(s.get_string("cliPath"), None);
        assert_eq!(s.get_f64("zoomFactor", 1.0), 1.0);
    }

    #[test]
    fn persists_across_reload() {
        let path = temp("persist");
        let s = Settings::load(&path);
        s.set_bool("spellcheck", false);
        s.set_string("cliPath", "/x/opencode");
        s.set_f64("zoomFactor", 1.25);
        let again = Settings::load(&path);
        assert!(!again.get_bool("spellcheck", true));
        assert_eq!(again.get_string("cliPath").as_deref(), Some("/x/opencode"));
        assert_eq!(again.get_f64("zoomFactor", 1.0), 1.25);
        assert!(!path.with_extension("json.tmp").exists(), "no tmp file left behind");
    }

    #[test]
    fn a_corrupt_file_falls_back_and_is_not_overwritten_until_the_next_set() {
        let path = temp("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        let s = Settings::load(&path);
        assert!(!s.get_bool("pinchZoom", false));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        s.set_bool("pinchZoom", true);
        assert!(Settings::load(&path).get_bool("pinchZoom", false));
    }
}

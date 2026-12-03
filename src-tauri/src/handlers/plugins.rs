//! The plugin host is out of scope for this shell (its native views are Electron-only). Every
//! plugin RPC is answered by the `STUBBED` table in `rpc.rs` with a value that makes the renderer
//! see "no plugins"; plugin events are never emitted. Renderer-only built-ins (terminal, file,
//! review) load regardless.
#[cfg(test)]
mod tests {
    use crate::rpc::stub_value;
    use serde_json::json;

    #[test]
    fn plugin_stubs_describe_an_empty_host() {
        assert_eq!(stub_value("PluginGuis").unwrap().unwrap(), json!({ "plugins": [], "reserved": [] }));
        assert_eq!(stub_value("PluginMenubarItems").unwrap().unwrap(), json!([]));
        assert_eq!(stub_value("PluginSubscribe").unwrap().unwrap()["available"], json!(false));
        assert!(stub_value("PluginCall").unwrap().unwrap_err().to_string().starts_with("unavailable"));
    }
}

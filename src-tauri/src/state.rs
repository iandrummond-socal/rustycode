use crate::service::ServiceInfo;
use crate::{settings::Settings, storage::Store};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::sync::RwLock;

pub struct AppState {
    pub service: RwLock<Option<ServiceInfo>>,
    /// Files the user picked, by token. Only these paths may be read back.
    pub picked: Mutex<HashMap<String, Vec<PathBuf>>>,
    pub storage: Store,
    pub settings: Settings,
}

impl AppState {
    pub fn new(storage: Store, settings: Settings) -> AppState {
        AppState { service: RwLock::new(None), picked: Mutex::new(HashMap::new()), storage, settings }
    }
}

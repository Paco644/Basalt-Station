use crate::{engine, install, release};
use std::sync::{Arc, Mutex};

/// Shared runtime state for Tauri command handlers.
pub struct AppState {
    pub child: Mutex<Option<std::process::Child>>,
    pub port: Mutex<Option<u16>>,
    pub log_buf: install::LogBuf,
    pub progress: release::Progress,
    pub engine_info: Mutex<Option<engine::EngineInfo>>,
    pub server_error: Mutex<Option<String>>,
    pub downloads: Arc<Mutex<std::collections::HashMap<String, crate::hf_downloads::DownloadJob>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            child: Mutex::new(None),
            port: Mutex::new(None),
            log_buf: install::new_log_buf(),
            progress: Arc::new(Mutex::new(None)),
            engine_info: Mutex::new(None),
            server_error: Mutex::new(None),
            downloads: Arc::new(Mutex::new(std::collections::HashMap::new())),
        }
    }
}

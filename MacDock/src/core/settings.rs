use std::sync::{Arc, Mutex};

use crate::core::startup::discover_default_pinned_apps;
use crate::models::DockConfig;
use crate::services::configuration;

/// Loads the persisted configuration or initializes smart first-run defaults
/// (saving them to `%APPDATA%\MacDock\config.json`).
pub fn load_or_init_config() -> Arc<Mutex<DockConfig>> {
    let (mut cfg, existed) = configuration::load_config();
    if !existed {
        cfg.pinned_apps = discover_default_pinned_apps();
        let _ = configuration::save_config(&cfg);
    }
    Arc::new(Mutex::new(cfg))
}

/// Resets configuration to clean defaults and persists it.
pub fn reset_to_defaults(shared: &Arc<Mutex<DockConfig>>) {
    let cfg = DockConfig {
        pinned_apps: discover_default_pinned_apps(),
        ..Default::default()
    };
    *shared.lock().unwrap() = cfg.clone();
    let _ = configuration::save_config(&cfg);
}

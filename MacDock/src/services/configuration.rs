use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::models::DockConfig;

/// Returns `%APPDATA%\MacDock\config.json`.
pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MacDock")
        .join("config.json")
}

/// Loads `DockConfig` from `path`. Returns `(config, existed_on_disk)`.
pub fn load_config_from(path: &Path) -> (DockConfig, bool) {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
            match serde_json::from_str::<DockConfig>(clean) {
            Ok(mut cfg) => {
                cfg.sanitize();
                (cfg, true)
            }
                Err(err) => {
                    tracing::warn!("Invalid config at {}: {}; backing up and using defaults", path.display(), err);
                    let backup = path.with_extension("json.bak");
                    let _ = fs::copy(path, backup);
                    (DockConfig::default(), false)
                }
            }
        }
        Err(_) => (DockConfig::default(), false),
    }
}

/// Atomically persists `DockConfig` to `path` via write-temp + rename so sudden
/// power loss or crashes never leave a truncated JSON file.
pub fn save_config_to(path: &Path, config: &DockConfig) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut clean = config.clone();
    clean.sanitize();
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json.as_bytes())?;

    if path.exists() {
        // On Windows, `rename` may fail if destination exists on older filesystems; replace cleanly.
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path)
}

pub fn load_config() -> (DockConfig, bool) {
    load_config_from(&config_path())
}

pub fn save_config(config: &DockConfig) -> io::Result<()> {
    save_config_to(&config_path(), config)
}

/// Deletes config file so defaults are restored cleanly on reset.
pub fn delete_config() -> io::Result<()> {
    let path = config_path();
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

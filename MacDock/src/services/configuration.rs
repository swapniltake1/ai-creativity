use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::models::DockConfig;

/// Returns `%APPDATA%\MacDock\config.json`.
pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MacDock")
        .join("config.json")
}

/// Migrates older persisted schemas forward safely without losing user preferences.
pub fn migrate_config(cfg: &mut DockConfig) {
    if cfg.schema_version < 4 {
        cfg.schema_version = 4;
    }
    cfg.sanitize();
}

/// Loads `DockConfig` from `path`. Returns `(config, existed_on_disk)`.
/// On malformed JSON, preserves a `.json.bak` copy for manual inspection/recovery.
pub fn load_config_from(path: &Path) -> (DockConfig, bool) {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
            match serde_json::from_str::<DockConfig>(clean) {
                Ok(mut cfg) => {
                    migrate_config(&mut cfg);
                    (cfg, true)
                }
                Err(err) => {
                    tracing::warn!(
                        "Invalid config at {}: {}; backing up and using defaults",
                        path.display(),
                        err
                    );
                    let backup = path.with_extension("json.bak");
                    if let Err(copy_err) = fs::copy(path, &backup) {
                        tracing::error!(
                            "Failed to back up corrupt config to {}: {}",
                            backup.display(),
                            copy_err
                        );
                    }
                    (DockConfig::default(), false)
                }
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (DockConfig::default(), false),
        Err(err) => {
            tracing::warn!("Could not read config at {}: {}", path.display(), err);
            (DockConfig::default(), false)
        }
    }
}

/// Crash-safe atomic persistence for `DockConfig`:
/// 1. Writes formatted JSON to `.json.tmp` and calls `sync_all()`.
/// 2. If `path` exists, moves it to `.json.prev` (rollback backup).
/// 3. Renames `.json.tmp` -> `path`; restores `.json.prev` on failure.
/// 4. Removes `.json.prev` once the new config is safely in place.
pub fn save_config_to(path: &Path, config: &DockConfig) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut clean = config.clone();
    migrate_config(&mut clean);
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    let tmp_path = path.with_extension("json.tmp");
    let prev_path = path.with_extension("json.prev");

    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
    }

    let had_existing = path.exists();
    if had_existing {
        if prev_path.exists() {
            let _ = fs::remove_file(&prev_path);
        }
        fs::rename(path, &prev_path)?;
    }

    match fs::rename(&tmp_path, path) {
        Ok(()) => {
            if had_existing {
                if let Err(err) = fs::remove_file(&prev_path) {
                    tracing::debug!(
                        "Could not remove temp backup {}: {}",
                        prev_path.display(),
                        err
                    );
                }
            }
            Ok(())
        }
        Err(err) => {
            if had_existing && prev_path.exists() {
                let _ = fs::rename(&prev_path, path);
            }
            let _ = fs::remove_file(&tmp_path);
            Err(err)
        }
    }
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

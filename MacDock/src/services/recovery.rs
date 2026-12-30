use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::windows::taskbar;

static TASKBAR_HIDDEN_FLAG: AtomicBool = AtomicBool::new(false);

/// Marker written whenever MacDock hides the native Windows taskbar (Mode B).
/// On next startup (or crash recovery), if this marker still exists, MacDock
/// immediately restores the native taskbar.
pub fn recovery_marker_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MacDock")
        .join("taskbar_hidden.lock")
}

pub fn mark_taskbar_hidden() {
    TASKBAR_HIDDEN_FLAG.store(true, Ordering::SeqCst);
    let path = recovery_marker_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&path, std::process::id().to_string());
}

pub fn clear_taskbar_hidden_marker() {
    TASKBAR_HIDDEN_FLAG.store(false, Ordering::SeqCst);
    let path = recovery_marker_path();
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

pub fn was_taskbar_left_hidden() -> bool {
    recovery_marker_path().exists()
}

pub fn is_taskbar_marked_hidden() -> bool {
    TASKBAR_HIDDEN_FLAG.load(Ordering::SeqCst)
}

/// Always safe to call. Restores the native Windows taskbar and clears the recovery marker.
pub fn restore_taskbar_safely() {
    tracing::info!("Executing safe Windows taskbar restoration");
    taskbar::restore_native_taskbar();
    clear_taskbar_hidden_marker();
}

/// Installs a panic hook that always restores the Windows taskbar before aborting.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if TASKBAR_HIDDEN_FLAG.load(Ordering::SeqCst) || was_taskbar_left_hidden() {
            taskbar::restore_native_taskbar();
            clear_taskbar_hidden_marker();
        }
        tracing::error!("MacDock panicked: {}", info);
        previous(info);
    }));
}

/// Recovers any hidden taskbar left behind by a prior unexpected crash.
pub fn recover_if_previous_crash() -> bool {
    if was_taskbar_left_hidden() {
        tracing::warn!("Detected unclean shutdown with hidden taskbar; restoring immediately");
        restore_taskbar_safely();
        true
    } else {
        false
    }
}

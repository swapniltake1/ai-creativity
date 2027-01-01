use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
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

/// Atomically writes a recovery marker file to `path` (`write temp -> sync_all -> rename`)
/// so a power loss mid-write cannot leave an unreadable marker.
pub fn write_recovery_marker_at(path: &Path, pid: u32) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("lock.tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(pid.to_string().as_bytes())?;
        f.sync_all()?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}

/// Removes a recovery marker file if present, returning real I/O errors.
pub fn clear_recovery_marker_at(path: &Path) -> io::Result<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn mark_taskbar_hidden() {
    TASKBAR_HIDDEN_FLAG.store(true, Ordering::SeqCst);
    let path = recovery_marker_path();
    if let Err(err) = write_recovery_marker_at(&path, std::process::id()) {
        tracing::error!(
            "Failed to write taskbar recovery marker at {}: {}",
            path.display(),
            err
        );
    }
}

pub fn clear_taskbar_hidden_marker() {
    TASKBAR_HIDDEN_FLAG.store(false, Ordering::SeqCst);
    let path = recovery_marker_path();
    if let Err(err) = clear_recovery_marker_at(&path) {
        tracing::error!(
            "Failed to remove taskbar recovery marker at {}: {}",
            path.display(),
            err
        );
    }
}

pub fn was_taskbar_left_hidden() -> bool {
    recovery_marker_path().exists()
}

pub fn is_taskbar_marked_hidden() -> bool {
    TASKBAR_HIDDEN_FLAG.load(Ordering::SeqCst)
}

/// Always safe to call multiple times. Restores the native Windows taskbar,
/// verifies actual visibility via Win32 (`IsWindowVisible`), retries once if needed,
/// and clears the recovery marker only once verified (or if Explorer is absent).
pub fn restore_taskbar_safely() -> bool {
    tracing::info!("Executing safe Windows taskbar restoration");
    let mut visible = taskbar::restore_native_taskbar();
    if !visible {
        tracing::warn!(
            "Primary taskbar not yet visible after first restore attempt; retrying once"
        );
        std::thread::sleep(std::time::Duration::from_millis(80));
        visible = taskbar::restore_native_taskbar();
    }
    if visible {
        clear_taskbar_hidden_marker();
        tracing::info!("Windows taskbar restoration verified visible");
    } else {
        tracing::warn!("Windows taskbar restoration could not verify primary taskbar visibility");
    }
    visible
}

/// Installs a panic hook that always restores the Windows taskbar before unwinding/exiting.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if TASKBAR_HIDDEN_FLAG.load(Ordering::SeqCst) || was_taskbar_left_hidden() {
            let _ = taskbar::restore_native_taskbar();
            let _ = clear_recovery_marker_at(&recovery_marker_path());
            TASKBAR_HIDDEN_FLAG.store(false, Ordering::SeqCst);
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

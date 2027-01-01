use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, IsWindowVisible, ShowWindow, SystemParametersInfoW,
    SPIF_SENDCHANGE, SPI_GETWORKAREA, SPI_SETWORKAREA, SW_HIDE, SW_SHOWNA,
};

use crate::models::{Rect, TaskbarMode};
use crate::services::recovery;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskbarBackup {
    appbar_state: u32,
    work_area: Rect,
}

fn workarea_backup_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MacDock")
        .join("workarea_backup.json")
}

/// Finds the primary Windows taskbar (`Shell_TrayWnd`) and any secondary
/// multi-monitor taskbars (`Shell_SecondaryTrayWnd`).
pub fn find_all_taskbars() -> Vec<HWND> {
    let mut handles = Vec::new();

    // SAFETY: `FindWindowW` with static wide class name is safe.
    unsafe {
        if let Ok(primary) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            if !primary.0.is_null() {
                handles.push(primary);
            }
        }
        let ptr = &mut handles as *mut Vec<HWND>;
        let _ = EnumWindows(Some(collect_secondary_taskbars), LPARAM(ptr as isize));
    }

    handles
}

unsafe extern "system" fn collect_secondary_taskbars(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let handles = &mut *(lparam.0 as *mut Vec<HWND>);
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf);
    if len > 0 {
        let name = String::from_utf16_lossy(&buf[..len as usize]);
        if name == "Shell_SecondaryTrayWnd" {
            handles.push(hwnd);
        }
    }
    BOOL(1)
}

/// Returns `true` if the primary Windows taskbar is currently visible.
pub fn is_native_taskbar_visible() -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                return IsWindowVisible(hwnd).as_bool();
            }
        }
    }
    true
}

/// Reads the primary monitor's current Windows work area.
pub fn current_work_area() -> Option<Rect> {
    unsafe {
        let mut rc = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rc as *mut _ as *mut _),
            Default::default(),
        )
        .is_ok()
        {
            Some(Rect::new(rc.left, rc.top, rc.right, rc.bottom))
        } else {
            None
        }
    }
}

fn primary_full_bounds() -> Option<Rect> {
    unsafe {
        let hmon = MonitorFromWindow(HWND(std::ptr::null_mut()), MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            Some(Rect::new(r.left, r.top, r.right, r.bottom))
        } else {
            None
        }
    }
}

fn get_appbar_state() -> u32 {
    unsafe {
        let hwnd = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32
    }
}

fn set_appbar_state(state: u32) {
    unsafe {
        let hwnd = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            lParam: LPARAM(state as isize),
            ..Default::default()
        };
        let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

fn set_work_area_in_memory(rect: Rect) {
    let mut rc = RECT {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(&mut rc as *mut _ as *mut _),
            SPIF_SENDCHANGE,
        );
    }
}

fn backup_original_taskbar_state() {
    let path = workarea_backup_path();
    if path.exists() {
        return;
    }
    let wa = current_work_area().unwrap_or(Rect::new(0, 0, 1920, 1020));
    let state = get_appbar_state();
    let backup = TaskbarBackup {
        appbar_state: state,
        work_area: wa,
    };
    if let Some(parent) = path.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            tracing::error!("Failed to create backup dir {}: {}", parent.display(), err);
            return;
        }
    }
    if let Ok(json) = serde_json::to_string(&backup) {
        let tmp = path.with_extension("json.tmp");
        let write_res = fs::File::create(&tmp).and_then(|mut f| {
            use std::io::Write;
            f.write_all(json.as_bytes())?;
            f.sync_all()
        });
        if let Err(err) = write_res {
            tracing::error!(
                "Failed to write taskbar backup temp {}: {}",
                tmp.display(),
                err
            );
            return;
        }
        if let Err(err) = fs::rename(&tmp, &path) {
            tracing::error!(
                "Failed to finalize taskbar backup {}: {}",
                path.display(),
                err
            );
        }
    }
}

fn restore_original_taskbar_state() {
    let path = workarea_backup_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(backup) = serde_json::from_str::<TaskbarBackup>(&raw) {
            tracing::info!(
                "Restoring original taskbar state={} and work area ({},{})->({},{})",
                backup.appbar_state,
                backup.work_area.left,
                backup.work_area.top,
                backup.work_area.right,
                backup.work_area.bottom
            );
            set_appbar_state(backup.appbar_state);
            set_work_area_in_memory(backup.work_area);
        } else {
            // Backward compatibility with legacy plain-Rect backup format.
            set_appbar_state(0);
            if let Ok(orig) = serde_json::from_str::<Rect>(&raw) {
                set_work_area_in_memory(orig);
            }
        }
        if let Err(err) = fs::remove_file(&path) {
            tracing::warn!(
                "Could not delete taskbar backup {}: {}",
                path.display(),
                err
            );
        }
    } else if recovery::was_taskbar_left_hidden() {
        // Ensure auto-hide bit is cleared if recovery marker existed without backup file.
        set_appbar_state(0);
    }
}

/// Applies the selected taskbar mode reversibly without terminating explorer.exe
/// or modifying permanent system registry settings.
pub fn apply_taskbar_mode(mode: TaskbarMode) {
    match mode {
        TaskbarMode::Coexist => {
            let _ = restore_native_taskbar();
            recovery::clear_taskbar_hidden_marker();
        }
        TaskbarMode::HideNative => {
            hide_native_taskbar();
        }
    }
}

/// Hides the native Windows taskbar on all monitors (Mode B) and sets the taskbar
/// AppBar to auto-hide so Windows 11 itself releases the bottom strip cleanly
/// (allowing maximized apps to fill 100% of the screen with zero blank gap).
pub fn hide_native_taskbar() {
    crate::windows::process_monitor::set_suppress_native_taskbar(true);
    backup_original_taskbar_state();
    recovery::mark_taskbar_hidden();

    // Step 1: Tell Explorer's AppBar not to reserve screen space (releases bottom 48/60px cleanly!).
    let cur = get_appbar_state();
    if (cur & ABS_AUTOHIDE) == 0 {
        set_appbar_state(cur | ABS_AUTOHIDE);
    }

    // Step 2: Hide the taskbar windows completely (even the 1px autohide line disappears).
    let bars = find_all_taskbars();
    tracing::info!(
        "Hiding {} native Windows taskbar window(s) (Mode B, AppBar auto-hide active)",
        bars.len()
    );
    unsafe {
        for hwnd in bars {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }

    if let Some(full) = primary_full_bounds() {
        set_work_area_in_memory(full);
    }
}

/// Restores all native Windows taskbar windows, AppBar state, and the original work area.
/// Returns `true` when the primary Windows taskbar is confirmed visible afterwards
/// (or when Explorer is not yet running). Never touches explorer.exe lifetime or registry.
pub fn restore_native_taskbar() -> bool {
    crate::windows::process_monitor::set_suppress_native_taskbar(false);
    let bars = find_all_taskbars();
    tracing::info!("Restoring {} native Windows taskbar window(s)", bars.len());
    restore_original_taskbar_state();
    unsafe {
        for hwnd in &bars {
            let _ = ShowWindow(*hwnd, SW_SHOWNA);
        }
    }
    bars.is_empty() || is_native_taskbar_visible()
}

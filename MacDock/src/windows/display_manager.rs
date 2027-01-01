use std::mem::size_of;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

use crate::models::{MonitorInfo, MonitorTarget, Rect};

struct EnumState {
    monitors: Vec<MonitorInfo>,
}

/// Enumerates all currently connected displays with physical bounds, work areas,
/// primary flags, and effective Per-Monitor DPI values.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut state = EnumState {
        monitors: Vec::new(),
    };
    let ptr = &mut state as *mut EnumState;

    // SAFETY: `ptr` remains valid and uniquely accessed on this thread for the
    // synchronous duration of `EnumDisplayMonitors`.
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC(std::ptr::null_mut()),
            None,
            Some(monitor_enum_proc),
            LPARAM(ptr as isize),
        );
    }

    // Sort primary monitor first, then left-to-right for deterministic indexing.
    state.monitors.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.bounds.left.cmp(&b.bounds.left))
            .then_with(|| a.bounds.top.cmp(&b.bounds.top))
    });
    for (idx, m) in state.monitors.iter_mut().enumerate() {
        m.index = idx;
    }

    state.monitors
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumState);

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;

    if GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut _ as *mut _).as_bool() {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

        let name_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let device_name = String::from_utf16_lossy(&info.szDevice[..name_len]);

        let rc = info.monitorInfo.rcMonitor;
        let wa = info.monitorInfo.rcWork;
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;

        state.monitors.push(MonitorInfo {
            index: 0,
            device_name,
            bounds: Rect::new(rc.left, rc.top, rc.right, rc.bottom),
            work_area: Rect::new(wa.left, wa.top, wa.right, wa.bottom),
            dpi_x: dpi_x.max(96),
            dpi_y: dpi_y.max(96),
            is_primary,
        });
    }

    BOOL(1)
}

/// Resolves the user's configured `MonitorTarget` against currently connected
/// displays, gracefully falling back to the primary monitor when disconnected.
pub fn select_target_monitor(target: &MonitorTarget, monitors: &[MonitorInfo]) -> MonitorInfo {
    if monitors.is_empty() {
        return MonitorInfo {
            index: 0,
            device_name: "DISPLAY1".to_string(),
            bounds: Rect::new(0, 0, 1920, 1080),
            work_area: Rect::new(0, 0, 1920, 1032),
            dpi_x: 96,
            dpi_y: 96,
            is_primary: true,
        };
    }

    match target {
        MonitorTarget::Primary | MonitorTarget::All => monitors
            .iter()
            .find(|m| m.is_primary)
            .cloned()
            .unwrap_or_else(|| monitors[0].clone()),
        MonitorTarget::Index { index } => monitors
            .get(*index)
            .cloned()
            .or_else(|| monitors.iter().find(|m| m.is_primary).cloned())
            .unwrap_or_else(|| monitors[0].clone()),
        MonitorTarget::Device { name } => monitors
            .iter()
            .find(|m| m.device_name.eq_ignore_ascii_case(name))
            .cloned()
            .or_else(|| monitors.iter().find(|m| m.is_primary).cloned())
            .unwrap_or_else(|| monitors[0].clone()),
    }
}

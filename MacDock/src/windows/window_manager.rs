use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    TerminateProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOW, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::models::application::normalize_app_id;
use crate::models::{RunningApp, WindowInfo, WindowState};

const IGNORED_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "Windows.UI.Core.CoreWindow",
    "ApplicationFrameInputSinkWindow",
    "DummyDWMListenerWindow",
    "EdgeUiInputTopWndClass",
    "EdgeUiInputWndClass",
    "MacDockShelfWindow",
    "MacDockSecondaryShelfWindow",
    "MacDockMenuBarWindow",
    "MacDockMacPopoverWindow",
    "MacDockDownloadsWindow",
    "MacDockPreviewWindow",
    "MacDockExposeWindow",
    "MacDockNotifyWindow",
    "MacDockScratchpadWindow",
    "MacDockWidgetWindow",
    "MacDockQuickLookWindow",
    "MacDockLaunchpadWindow",
    "MacDockSettingsWindow",
];

struct EnumContext {
    foreground: isize,
    own_pid: u32,
    windows: Vec<WindowInfo>,
}

/// Enumerates all user-visible top-level application windows matching Windows 11 taskbar semantics.
pub fn enumerate_app_windows() -> Vec<WindowInfo> {
    let fg = unsafe { GetForegroundWindow().0 as isize };
    let own_pid = std::process::id();

    let mut ctx = EnumContext {
        foreground: fg,
        own_pid,
        windows: Vec::new(),
    };
    let ptr = &mut ctx as *mut EnumContext;

    // SAFETY: `ptr` lives on the current thread stack for the entire synchronous EnumWindows call.
    unsafe {
        let _ = EnumWindows(Some(enum_windows_proc), LPARAM(ptr as isize));
    }

    ctx.windows
}

/// Enumerates running applications grouped by normalized executable path,
/// preserving Z-order and avoiding duplicates.
pub fn enumerate_running_apps() -> Vec<RunningApp> {
    let windows = enumerate_app_windows();
    group_windows_into_apps(windows)
}

/// Groups a snapshot of windows into deduplicated `RunningApp` entries.
pub fn group_windows_into_apps(windows: Vec<WindowInfo>) -> Vec<RunningApp> {
    let mut apps: Vec<RunningApp> = Vec::new();
    let mut index_map: HashMap<String, usize> = HashMap::new();

    for win in windows {
        let id = if !win.exe_path.is_empty() {
            normalize_app_id(&win.exe_path)
        } else {
            format!("pid:{}", win.pid)
        };

        if let Some(&idx) = index_map.get(&id) {
            let app = &mut apps[idx];
            if win.is_foreground {
                app.is_active = true;
                app.primary_pid = win.pid;
            }
            app.windows.push(win);
        } else {
            let name = friendly_app_name(&win.exe_path, &win.title);
            let exe_path = PathBuf::from(&win.exe_path);
            let is_active = win.is_foreground;
            let primary_pid = win.pid;
            let idx = apps.len();
            index_map.insert(id.clone(), idx);
            apps.push(RunningApp {
                id,
                name,
                exe_path,
                windows: vec![win],
                is_active,
                primary_pid,
            });
        }
    }

    apps
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumContext);

    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }

    // Skip owned popup/dialog windows unless explicitly marked WS_EX_APPWINDOW.
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let has_appwindow = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_noactivate = (ex_style & WS_EX_NOACTIVATE.0) != 0;

    if is_tool && !has_appwindow {
        return BOOL(1);
    }
    if is_noactivate && !has_appwindow {
        return BOOL(1);
    }

    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or(HWND(std::ptr::null_mut()));
    if !owner.0.is_null() && !has_appwindow {
        return BOOL(1);
    }

    let class_name = get_window_class(hwnd);
    if IGNORED_CLASSES.iter().any(|c| *c == class_name) {
        return BOOL(1);
    }

    // Ignore DWM-cloaked background UWP / virtual-desktop-hidden windows.
    if is_window_cloaked(hwnd) {
        return BOOL(1);
    }

    let title = get_window_title(hwnd);
    if title.is_empty() {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.own_pid {
        return BOOL(1);
    }

    let exe_path = query_process_exe_path(pid).unwrap_or_default();

    // Filter out ApplicationFrameHost shell wrappers with no real title or background hosts.
    let exe_lower = exe_path.to_ascii_lowercase();
    if exe_lower.ends_with("\\shellexperiencehost.exe")
        || exe_lower.ends_with("\\searchhost.exe")
        || exe_lower.ends_with("\\startmenuexperiencehost.exe")
        || exe_lower.ends_with("\\textinputhost.exe")
        || exe_lower.ends_with("\\lockapp.exe")
    {
        return BOOL(1);
    }

    let state = if IsIconic(hwnd).as_bool() {
        WindowState::Minimized
    } else if IsZoomed(hwnd).as_bool() {
        WindowState::Maximized
    } else {
        WindowState::Normal
    };

    ctx.windows.push(WindowInfo {
        hwnd: hwnd.0 as isize,
        pid,
        title,
        class_name,
        exe_path,
        state,
        is_foreground: hwnd.0 as isize == ctx.foreground,
    });

    BOOL(1)
}

/// Returns the current foreground window handle, if any.
pub fn current_foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Restores (if minimized) and reliably brings `hwnd` to the foreground.
pub fn activate_window(hwnd_val: isize) {
    let hwnd = HWND(hwnd_val as *mut _);
    // SAFETY: Standard window activation with AttachThreadInput fallback to obey Windows foreground lock rules.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let cur_thread = GetCurrentThreadId();
        let attached = fg_thread != 0
            && fg_thread != cur_thread
            && AttachThreadInput(cur_thread, fg_thread, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(cur_thread, fg_thread, false);
        }
    }
}

/// Minimizes the specified window.
pub fn minimize_window(hwnd_val: isize) {
    let hwnd = HWND(hwnd_val as *mut _);
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// Handles clicking a running app icon:
/// - If active and `minimize_if_active` is true -> minimize it.
/// - Otherwise -> restore/bring it to the foreground.
pub fn toggle_or_activate_window(hwnd_val: isize, is_active: bool, minimize_if_active: bool) {
    let hwnd = HWND(hwnd_val as *mut _);
    let is_iconic = unsafe { IsIconic(hwnd).as_bool() };
    if is_active && !is_iconic && minimize_if_active {
        minimize_window(hwnd_val);
    } else {
        activate_window(hwnd_val);
    }
}

/// Gracefully requests a single window to close via `WM_CLOSE`.
pub fn close_window(hwnd_val: isize) {
    let hwnd = HWND(hwnd_val as *mut _);
    unsafe {
        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Requests all windows of an application to close gracefully.
/// If `force` is true, terminates the owning processes immediately.
pub fn quit_application(windows: &[WindowInfo], force: bool) {
    for w in windows {
        close_window(w.hwnd);
    }
    if force {
        let mut seen = Vec::new();
        for w in windows {
            if !seen.contains(&w.pid) {
                seen.push(w.pid);
                unsafe {
                    if let Ok(proc_h) = OpenProcess(PROCESS_TERMINATE, false, w.pid) {
                        let _ = TerminateProcess(proc_h, 0);
                        let _ = CloseHandle(proc_h);
                    }
                }
            }
        }
    }
}

/// Retrieves full executable path for a PID using `PROCESS_QUERY_LIMITED_INFORMATION`.
pub fn query_process_exe_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        hr.is_ok() && cloaked != 0
    }
}

fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

fn get_window_title(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if copied > 0 {
        String::from_utf16_lossy(&buf[..copied as usize])
    } else {
        String::new()
    }
}

/// Derives a clean human-readable app label from an exe path (fallback to window title).
pub fn friendly_app_name(exe_path: &str, window_title: &str) -> String {
    if !exe_path.is_empty() {
        let path = PathBuf::from(exe_path);
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let lower = stem.to_ascii_lowercase();
            let mapped = match lower.as_str() {
                "explorer" => return "File Explorer".to_string(),
                "msedge" => return "Microsoft Edge".to_string(),
                "chrome" => return "Google Chrome".to_string(),
                "firefox" => return "Firefox".to_string(),
                "code" => return "VS Code".to_string(),
                "windowsterminal" | "wt" => return "Terminal".to_string(),
                "notepad" => return "Notepad".to_string(),
                "calc" | "calculatorapp" => return "Calculator".to_string(),
                "applicationframehost" => return clean_title(window_title),
                "systemsettings" => return "Settings".to_string(),
                "taskmgr" => return "Task Manager".to_string(),
                "mspaint" => return "Paint".to_string(),
                "cmd" => return "Command Prompt".to_string(),
                "powershell" | "pwsh" => return "PowerShell".to_string(),
                "discord" => return "Discord".to_string(),
                "spotify" => return "Spotify".to_string(),
                "slack" => return "Slack".to_string(),
                "teams" | "ms-teams" => return "Teams".to_string(),
                _ => stem,
            };
            // Title-case simple lowercase exe stems.
            let mut chars = mapped.chars();
            if let Some(first) = chars.next() {
                if mapped
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c == '-')
                {
                    return first.to_ascii_uppercase().to_string()
                        + &chars.as_str().replace(['_', '-'], " ");
                }
            }
            return mapped.to_string();
        }
    }
    clean_title(window_title)
}

fn clean_title(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        "Application".to_string()
    } else if let Some((_, app)) = trimmed.rsplit_once(" - ") {
        app.trim().to_string()
    } else {
        trimmed.chars().take(32).collect()
    }
}

/// Returns `true` if the current foreground window is a true full-screen window
/// (video player, F11 browser, game, slideshow) covering the given monitor bounds.
/// Desktop/Explorer shell windows and MacDock's own windows are excluded.
pub fn is_foreground_fullscreen(
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let cls = get_window_class(fg);
        if matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "DV2ControlHost"
        ) {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        // Tolerate 2px rounding on borderless full-screen windows.
        r.left <= mon_left + 2
            && r.top <= mon_top + 2
            && r.right >= mon_right - 2
            && r.bottom >= mon_bottom - 2
    }
}

/// Returns `true` if the window's center point lies inside the specified monitor rect.
pub fn window_on_monitor(
    hwnd_raw: isize,
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return false;
        }
        let cx = (r.left + r.right) / 2;
        let cy = (r.top + r.bottom) / 2;
        cx >= mon_left && cx < mon_right && cy >= mon_top && cy < mon_bottom
    }
}

/// Minimizes the current foreground window (excluding desktop/shell/MacDock).
pub fn minimize_foreground_window() {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let _ = ShowWindow(fg, SW_MINIMIZE);
    }
}

/// Toggles maximize/restore on the current foreground window.
pub fn toggle_maximize_foreground_window() {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        if IsZoomed(fg).as_bool() {
            let _ = ShowWindow(fg, SW_RESTORE);
        } else {
            let _ = ShowWindow(fg, SW_MAXIMIZE);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSnap {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    CenterLarge,
    NextMonitor,
}

/// Tiles or moves the foreground window cleanly inside the monitor's exact `work_area`
/// (respecting MacDock's Menu Bar and Dock reservations).
pub fn snap_foreground_window(snap: WindowSnap) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOZORDER, SWP_SHOWWINDOW};
    let monitors = crate::windows::display_manager::enumerate_monitors();
    if monitors.is_empty() {
        return;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let mut cur_r = RECT::default();
        if GetWindowRect(fg, &mut cur_r).is_err() {
            return;
        }
        let cx = (cur_r.left + cur_r.right) / 2;
        let cy = (cur_r.top + cur_r.bottom) / 2;
        let cur_idx = monitors
            .iter()
            .position(|m| {
                cx >= m.bounds.left
                    && cx < m.bounds.right
                    && cy >= m.bounds.top
                    && cy < m.bounds.bottom
            })
            .unwrap_or(0);

        let target_mon = if snap == WindowSnap::NextMonitor && monitors.len() > 1 {
            &monitors[(cur_idx + 1) % monitors.len()]
        } else {
            &monitors[cur_idx]
        };

        let wa = target_mon.work_area;
        let w = wa.width();
        let h = wa.height();
        let (nx, ny, nw, nh) = match snap {
            WindowSnap::LeftHalf => (wa.left, wa.top, w / 2, h),
            WindowSnap::RightHalf => (wa.left + w / 2, wa.top, w - w / 2, h),
            WindowSnap::TopHalf => (wa.left, wa.top, w, h / 2),
            WindowSnap::BottomHalf => (wa.left, wa.top + h / 2, w, h - h / 2),
            WindowSnap::CenterLarge => {
                let nw = (w as f32 * 0.80) as i32;
                let nh = (h as f32 * 0.86) as i32;
                (wa.left + (w - nw) / 2, wa.top + (h - nh) / 2, nw, nh)
            }
            WindowSnap::NextMonitor => {
                let nw = (w as f32 * 0.82) as i32;
                let nh = (h as f32 * 0.86) as i32;
                (wa.left + (w - nw) / 2, wa.top + (h - nh) / 2, nw, nh)
            }
        };

        if IsZoomed(fg).as_bool() || IsIconic(fg).as_bool() {
            let _ = ShowWindow(fg, SW_RESTORE);
        }
        let _ = SetWindowPos(
            fg,
            None,
            nx,
            ny,
            nw.max(200),
            nh.max(150),
            SWP_NOZORDER | SWP_SHOWWINDOW,
        );
    }
}

/// Toggles Always-on-Top (`HWND_TOPMOST` / `HWND_NOTOPMOST`) on the current foreground window.
/// Returns `Some((window_title, is_now_pinned))`, or `None` if no valid window is focused.
pub fn toggle_foreground_always_on_top() -> Option<(String, bool)> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let was_top = (ex & WS_EX_TOPMOST.0) != 0;
        let target_z = if was_top {
            HWND_NOTOPMOST
        } else {
            HWND_TOPMOST
        };
        if SetWindowPos(hwnd, target_z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE).is_err() {
            return None;
        }
        let len = GetWindowTextLengthW(hwnd);
        let title = if len > 0 {
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(hwnd, &mut buf);
            String::from_utf16_lossy(&buf[..n.max(0) as usize])
        } else {
            "Active Window".to_string()
        };
        Some((title, !was_top))
    }
}

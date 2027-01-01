use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetWindow, IsWindowVisible, PostMessageW, RegisterWindowMessageW,
    ShowWindow, EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GA_ROOT, GW_OWNER, OBJID_WINDOW,
    SW_HIDE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
};

/// Custom window message posted whenever the running window set or active app changes.
pub const WM_MACDOCK_WINDOWS_CHANGED: u32 = WM_APP + 10;

static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static SUPPRESS_NATIVE_TASKBAR: AtomicBool = AtomicBool::new(false);

/// Enables or disables instant event-driven suppression of Explorer's auto-hide
/// taskbar popup (`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`) while Mode B is active.
pub fn set_suppress_native_taskbar(suppress: bool) {
    SUPPRESS_NATIVE_TASKBAR.store(suppress, Ordering::SeqCst);
}

/// Event-driven WinEventHook listener. Uses zero polling loops, skips our own process,
/// and filters out child/owned/hidden noise so idle CPU remains near 0%.
pub struct ProcessMonitor {
    hooks: Vec<HWINEVENTHOOK>,
    taskbar_created_msg: u32,
}

impl ProcessMonitor {
    pub fn start(target_hwnd: HWND) -> Self {
        NOTIFY_HWND.store(target_hwnd.0 as isize, Ordering::SeqCst);

        let mut hooks = Vec::new();
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;

        // SAFETY: Out-of-context WinEvent hooks run safely on the thread pumping messages.
        unsafe {
            let ranges = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY),
                (EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            ];
            for (min_ev, max_ev) in ranges {
                let h = SetWinEventHook(
                    min_ev,
                    max_ev,
                    None,
                    Some(win_event_callback),
                    0,
                    0,
                    flags,
                );
                if !h.0.is_null() {
                    hooks.push(h);
                } else {
                    tracing::warn!("SetWinEventHook failed for range ({}, {})", min_ev, max_ev);
                }
            }
        }

        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        tracing::info!(
            "ProcessMonitor installed {} event hook(s) (TaskbarCreated msg={})",
            hooks.len(),
            taskbar_created_msg
        );

        Self {
            hooks,
            taskbar_created_msg,
        }
    }

    pub fn taskbar_created_msg(&self) -> u32 {
        self.taskbar_created_msg
    }
}

impl Drop for ProcessMonitor {
    fn drop(&mut self) {
        unsafe {
            for hook in self.hooks.drain(..) {
                let _ = UnhookWinEvent(hook);
            }
        }
        NOTIFY_HWND.store(0, Ordering::SeqCst);
    }
}

unsafe extern "system" fn win_event_callback(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if hwnd.0.is_null() || id_object != OBJID_WINDOW.0 || id_child != 0 {
        return;
    }

    // In Mode B, instantly suppress Windows Explorer trying to pop open its hidden auto-hide taskbar
    // when the user hovers/clicks near the bottom edge of the screen for MacDock.
    if SUPPRESS_NATIVE_TASKBAR.load(Ordering::Relaxed)
        && (event == EVENT_OBJECT_SHOW || event == EVENT_OBJECT_LOCATIONCHANGE || event == EVENT_OBJECT_CREATE)
    {
        let mut buf = [0u16; 32];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&buf[..len as usize]);
            if cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd" {
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                return;
            }
        }
    }

    // Don't flood our UI thread with non-taskbar window location changes.
    if event == EVENT_OBJECT_LOCATIONCHANGE {
        return;
    }

    // Ignore child controls and owned popup/tooltip windows that don't appear on the Dock.
    if event != EVENT_OBJECT_DESTROY {
        if GetAncestor(hwnd, GA_ROOT) != hwnd {
            return;
        }
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or(HWND(std::ptr::null_mut()));
        if !owner.0.is_null() {
            return;
        }
        if event == EVENT_OBJECT_CREATE && !IsWindowVisible(hwnd).as_bool() {
            return;
        }
    }

    let target = NOTIFY_HWND.load(Ordering::Relaxed);
    if target == 0 {
        return;
    }

    // Coalesce rapid churn by posting a lightweight notification message to the dock UI thread.
    let _ = PostMessageW(
        HWND(target as *mut _),
        WM_MACDOCK_WINDOWS_CHANGED,
        WPARAM(event as usize),
        LPARAM(hwnd.0 as isize),
    );
}

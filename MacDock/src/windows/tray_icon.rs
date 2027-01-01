use std::mem::size_of;
use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, HICON, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_MACDOCK_TRAY: u32 = WM_APP + 25;

pub const TRAY_CMD_SETTINGS: u32 = 1001;
pub const TRAY_CMD_TOGGLE_VISIBILITY: u32 = 1002;
pub const TRAY_CMD_RESTORE_TASKBAR: u32 = 1003;
pub const TRAY_CMD_TOGGLE_TASKBAR_MODE: u32 = 1004;
pub const TRAY_CMD_QUIT: u32 = 1099;

/// System tray icon providing instant access to Settings and emergency Windows taskbar recovery.
pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    added: bool,
}

impl TrayIcon {
    pub fn add(hwnd: HWND) -> Self {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_MACDOCK_TRAY,
            ..Default::default()
        };

        // Try our embedded application icon (resource ID 1), fallback to default app icon.
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let icon = LoadIconW(hinst, windows::core::PCWSTR(std::ptr::dangling::<u16>()))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or(HICON(std::ptr::null_mut()));
            nid.hIcon = icon;
        }

        let tip = "MacDock — Right-click for Settings or Taskbar Recovery";
        for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, id: 1, added }
    }

    pub fn show_context_menu(hwnd: HWND, dock_visible: bool, taskbar_hidden: bool) -> u32 {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return 0;
            };
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                TRAY_CMD_SETTINGS as usize,
                w!("MacDock Settings..."),
            );
            let toggle_label = if dock_visible {
                w!("Hide Dock")
            } else {
                w!("Show Dock")
            };
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                TRAY_CMD_TOGGLE_VISIBILITY as usize,
                toggle_label,
            );

            let mode_label = if taskbar_hidden {
                w!("Switch to Mode A (Show Taskbar)")
            } else {
                w!("Switch to Mode B (Hide Taskbar)")
            };
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                TRAY_CMD_TOGGLE_TASKBAR_MODE as usize,
                mode_label,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                TRAY_CMD_RESTORE_TASKBAR as usize,
                w!("Restore Windows Taskbar (Emergency)"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_QUIT as usize, w!("Quit MacDock"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            cmd.0 as u32
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: self.id,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }
}

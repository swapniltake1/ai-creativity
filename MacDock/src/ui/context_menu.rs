use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, SetForegroundWindow, TrackPopupMenu,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON,
};

use crate::models::DockItem;

pub enum ContextAction {
    None,
    Open,
    NewWindow,
    ActivateWindow(isize),
    ShowAllWindows,
    Pin,
    Unpin,
    OpenFileLocation,
    Properties,
    CloseWindow,
    QuitApp,
    OpenSettings,
    RestoreTaskbar,
}

const CMD_OPEN: usize = 10;
const CMD_NEW_WINDOW: usize = 11;
const CMD_PIN: usize = 12;
const CMD_UNPIN: usize = 13;
const CMD_OPEN_LOCATION: usize = 14;
const CMD_PROPERTIES: usize = 15;
const CMD_CLOSE_WINDOW: usize = 16;
const CMD_QUIT_APP: usize = 17;
const CMD_SETTINGS: usize = 18;
const CMD_RESTORE_TASKBAR: usize = 19;
const CMD_SHOW_ALL_WINDOWS: usize = 20;
const CMD_WINDOW_BASE: usize = 100;

/// Displays the macOS-inspired right-click context menu for a Dock icon or empty shelf space.
pub fn show_item_menu(hwnd: HWND, item: Option<&DockItem>) -> ContextAction {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return ContextAction::None;
        };

        if let Some(app) = item {
            // Multiple open windows listed at top for quick switching.
            if app.windows.len() > 1 {
                for (idx, win) in app.windows.iter().take(12).enumerate() {
                    let prefix = if win.is_foreground { "• " } else { "  " };
                    let short: String = win.title.chars().take(48).collect();
                    let label = HSTRING::from(format!("{}{}", prefix, short));
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        CMD_WINDOW_BASE + idx,
                        PCWSTR(label.as_ptr()),
                    );
                }
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    CMD_SHOW_ALL_WINDOWS,
                    w!("Show All Windows (Exposé)"),
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }

            if app.is_downloads {
                let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, w!("Show Recent Downloads"));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if !app.is_trash {
                let open_label = if app.is_running {
                    w!("Show / Activate")
                } else {
                    w!("Open")
                };
                let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, open_label);
                let _ = AppendMenuW(menu, MF_STRING, CMD_NEW_WINDOW, w!("New Window"));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);

                if app.is_pinned {
                    let _ = AppendMenuW(menu, MF_STRING, CMD_UNPIN, w!("Unpin from Dock"));
                } else {
                    let _ = AppendMenuW(menu, MF_STRING, CMD_PIN, w!("Pin to Dock"));
                }

                let has_file = !app.target.is_empty() && std::path::Path::new(&app.target).exists();
                if has_file {
                    let _ =
                        AppendMenuW(menu, MF_STRING, CMD_OPEN_LOCATION, w!("Open File Location"));
                    let _ = AppendMenuW(menu, MF_STRING, CMD_PROPERTIES, w!("Properties"));
                } else {
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING | MF_GRAYED,
                        CMD_PROPERTIES,
                        w!("Properties"),
                    );
                }

                if app.is_running {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(menu, MF_STRING, CMD_CLOSE_WINDOW, w!("Close Window"));
                    let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT_APP, w!("Quit Application"));
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else {
                let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, w!("Open Recycle Bin"));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
        }

        let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Dock Settings..."));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_RESTORE_TASKBAR,
            w!("Restore Windows Taskbar"),
        );

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let raw = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        )
        .0 as usize;
        let _ = DestroyMenu(menu);

        match raw {
            CMD_OPEN => ContextAction::Open,
            CMD_NEW_WINDOW => ContextAction::NewWindow,
            CMD_PIN => ContextAction::Pin,
            CMD_UNPIN => ContextAction::Unpin,
            CMD_OPEN_LOCATION => ContextAction::OpenFileLocation,
            CMD_PROPERTIES => ContextAction::Properties,
            CMD_CLOSE_WINDOW => ContextAction::CloseWindow,
            CMD_QUIT_APP => ContextAction::QuitApp,
            CMD_SETTINGS => ContextAction::OpenSettings,
            CMD_RESTORE_TASKBAR => ContextAction::RestoreTaskbar,
            CMD_SHOW_ALL_WINDOWS => ContextAction::ShowAllWindows,
            x if (CMD_WINDOW_BASE..CMD_WINDOW_BASE + 12).contains(&x) => {
                if let Some(app) = item {
                    if let Some(win) = app.windows.get(x - CMD_WINDOW_BASE) {
                        return ContextAction::ActivateWindow(win.hwnd);
                    }
                }
                ContextAction::None
            }
            _ => ContextAction::None,
        }
    }
}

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
    EmptyTrash,
    LaunchCustom(String, String),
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
const CMD_EMPTY_TRASH: usize = 21;
const CMD_JUMP_BASE: usize = 200;
const CMD_WINDOW_BASE: usize = 100;

/// Returns app-specific Quick Action jump-list entries for popular Windows apps.
fn jump_list_for(item: &DockItem) -> Vec<(&'static str, &'static str, &'static str)> {
    let tl = item.target.to_ascii_lowercase();
    let nl = item.name.to_ascii_lowercase();
    if nl == "file explorer" || tl.ends_with("\\explorer.exe") {
        vec![
            ("Desktop", "explorer.exe", "shell:Desktop"),
            ("Downloads", "explorer.exe", "shell:Downloads"),
            ("Documents", "explorer.exe", "shell:Personal"),
            ("Pictures", "explorer.exe", "shell:My Pictures"),
        ]
    } else if nl == "google chrome" || tl.ends_with("\\chrome.exe") {
        vec![("New Incognito Window", "", "--incognito")]
    } else if nl == "microsoft edge" || tl.ends_with("\\msedge.exe") {
        vec![("New InPrivate Window", "", "--inprivate")]
    } else if nl == "vs code" || tl.ends_with("\\code.exe") {
        vec![("New Empty Window", "", "--new-window")]
    } else if tl.ends_with("\\wt.exe") {
        vec![
            ("Open PowerShell", "powershell.exe", ""),
            ("Open Command Prompt", "cmd.exe", ""),
        ]
    } else if tl == "ms-settings:" {
        vec![
            ("Display Settings", "ms-settings:display", ""),
            ("Sound Settings", "ms-settings:sound", ""),
            ("Wi-Fi & Network", "ms-settings:network-wifi", ""),
            ("Bluetooth", "ms-settings:bluetooth", ""),
            ("Windows Update", "ms-settings:windowsupdate", ""),
        ]
    } else {
        Vec::new()
    }
}

/// Displays the macOS-inspired right-click context menu for a Dock icon or empty shelf space.
pub fn show_item_menu(hwnd: HWND, item: Option<&DockItem>) -> ContextAction {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return ContextAction::None;
        };
        let mut jump_actions: Vec<(String, String)> = Vec::new();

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
                let jumps = jump_list_for(app);
                if !jumps.is_empty() {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    for (ji, (lbl, tgt, args)) in jumps.into_iter().enumerate() {
                        let resolved_tgt = if tgt.is_empty() {
                            app.target.clone()
                        } else {
                            tgt.to_string()
                        };
                        let label = HSTRING::from(lbl);
                        let _ = AppendMenuW(
                            menu,
                            MF_STRING,
                            CMD_JUMP_BASE + ji,
                            PCWSTR(label.as_ptr()),
                        );
                        jump_actions.push((resolved_tgt, args.to_string()));
                    }
                }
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
                let (cnt, bytes) = crate::windows::shortcut_resolver::query_recycle_bin_stats();
                if cnt > 0 {
                    let mb = bytes as f64 / (1024.0 * 1024.0);
                    let lbl = HSTRING::from(format!(
                        "Empty Recycle Bin ({} item{}, {:.1} MB)",
                        cnt,
                        if cnt == 1 { "" } else { "s" },
                        mb
                    ));
                    let _ = AppendMenuW(menu, MF_STRING, CMD_EMPTY_TRASH, PCWSTR(lbl.as_ptr()));
                } else {
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING | MF_GRAYED,
                        CMD_EMPTY_TRASH,
                        w!("Empty Recycle Bin (Empty)"),
                    );
                }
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
            CMD_EMPTY_TRASH => ContextAction::EmptyTrash,
            x if (CMD_JUMP_BASE..CMD_JUMP_BASE + 16).contains(&x) => {
                if let Some((t, a)) = jump_actions.get(x - CMD_JUMP_BASE) {
                    ContextAction::LaunchCustom(t.clone(), a.clone())
                } else {
                    ContextAction::None
                }
            }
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

use std::mem::size_of;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, FillRect, SetBkColor, SetTextColor, HBRUSH, HDC,
    HFONT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MoveWindow, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    GWLP_USERDATA, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN,
    WM_SETFONT, WM_SIZE, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
    WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};

use crate::dock::renderer::is_dark_theme;
use crate::models::{DockConfig, MonitorInfo};

const SCRATCH_CLASS: PCWSTR = w!("MacDockScratchpadWindow");
const ID_EDIT: usize = 101;
const ID_STATUS: usize = 102;
const ID_BTN_PIN: usize = 103;
const ID_BTN_CLEAR: usize = 104;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_WANTRETURN: u32 = 0x1000;
const EN_CHANGE: u32 = 0x0300;
const BS_PUSHBUTTON: u32 = 0x0000;

struct ScratchState {
    edit_hwnd: HWND,
    status_hwnd: HWND,
    pin_hwnd: HWND,
    clear_hwnd: HWND,
    bg_brush: HBRUSH,
    edit_brush: HBRUSH,
    font: HFONT,
    small_font: HFONT,
    is_dark: bool,
    pinned_top: bool,
}

/// Ultra-lightweight floating Quick Notes Scratchpad (< 0.3 MB RAM).
/// Persists instantly to `%APPDATA%\MacDock\notes.txt`.
pub struct QuickScratchpad {
    hwnd: HWND,
}

fn notes_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("MacDock");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("notes.txt")
}

fn load_notes() -> String {
    std::fs::read_to_string(notes_path()).unwrap_or_default()
}

fn save_notes(text: &str) {
    let path = notes_path();
    // Rolling backup: preserve previous non-empty snapshot in notes.bak before overwriting/clearing.
    if let Ok(prev) = std::fs::read_to_string(&path) {
        if !prev.trim().is_empty() && prev != text {
            let bak = path.with_extension("txt.bak");
            let _ = std::fs::write(bak, prev.as_bytes());
        }
    }
    let tmp = path.with_extension("txt.tmp");
    if std::fs::write(&tmp, text.as_bytes()).is_ok() {
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::rename(&tmp, &path);
    }
}

impl QuickScratchpad {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(scratch_wndproc),
                hInstance: hinst.into(),
                lpszClassName: SCRATCH_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST,
                SCRATCH_CLASS,
                w!("Quick Notes — MacDock"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME,
                200,
                160,
                380,
                420,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            let corner: u32 = DWMWCP_ROUND.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of::<u32>() as u32,
            );

            let font = CreateFontW(
                -15,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                w!("Segoe UI Variable Text"),
            );
            let small_font = CreateFontW(-12, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));

            let edit_hwnd = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                        ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN,
                    ),
                12,
                12,
                340,
                330,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();

            let status_hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("0 words · Auto-saved"),
                WS_CHILD | WS_VISIBLE,
                12,
                350,
                190,
                24,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_STATUS as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();

            let pin_hwnd = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("On Top: ON"),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON),
                206,
                346,
                84,
                26,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_PIN as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();

            let clear_hwnd = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("Clear"),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON),
                296,
                346,
                58,
                26,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_CLEAR as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();

            let _ = SendMessageW(edit_hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            let _ = SendMessageW(
                status_hwnd,
                WM_SETFONT,
                WPARAM(small_font.0 as usize),
                LPARAM(1),
            );
            let _ = SendMessageW(
                pin_hwnd,
                WM_SETFONT,
                WPARAM(small_font.0 as usize),
                LPARAM(1),
            );
            let _ = SendMessageW(
                clear_hwnd,
                WM_SETFONT,
                WPARAM(small_font.0 as usize),
                LPARAM(1),
            );

            let bg_brush = CreateSolidBrush(COLORREF(0x0022_1E1C));
            let edit_brush = CreateSolidBrush(COLORREF(0x002C_2724));

            let st = Box::new(ScratchState {
                edit_hwnd,
                status_hwnd,
                pin_hwnd,
                clear_hwnd,
                bg_brush,
                edit_brush,
                font,
                small_font,
                is_dark: true,
                pinned_top: true,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);

            // Populate initial note text cleanly.
            let initial = load_notes();
            let wide: Vec<u16> = initial
                .replace('\n', "\r\n")
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let _ = SetWindowTextW(edit_hwnd, PCWSTR(wide.as_ptr()));
            update_status_text(hwnd, &initial);
            layout_children(hwnd);

            Some(Self { hwnd })
        }
    }

    pub fn toggle(&self, monitor: &MonitorInfo, cfg: &DockConfig) {
        unsafe {
            if windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                return;
            }
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut ScratchState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.is_dark = is_dark_theme(cfg.theme);
                let dark_val: i32 = if st.is_dark { 1 } else { 0 };
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark_val as *const _ as *const _,
                    size_of::<i32>() as u32,
                );
                let _ = DeleteObject(st.bg_brush);
                let _ = DeleteObject(st.edit_brush);
                if st.is_dark {
                    st.bg_brush = CreateSolidBrush(COLORREF(0x0024_1F1D));
                    st.edit_brush = CreateSolidBrush(COLORREF(0x002E_2926));
                } else {
                    st.bg_brush = CreateSolidBrush(COLORREF(0x00F6_F4F2));
                    st.edit_brush = CreateSolidBrush(COLORREF(0x00FF_FDFA));
                }
            }

            let scale = monitor.scale_factor();
            let w = (380.0 * scale) as i32;
            let h = (420.0 * scale) as i32;
            let x = monitor.bounds.right - w - (26.0 * scale) as i32;
            let y = monitor.bounds.top + (68.0 * scale) as i32;
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, Default::default());
            layout_children(self.hwnd);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus((*ptr).edit_hwnd);
        }
    }
}

impl Drop for QuickScratchpad {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn layout_children(hwnd: HWND) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ScratchState;
    if ptr.is_null() {
        return;
    }
    let st = &*ptr;
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(120);
    let h = (rc.bottom - rc.top).max(120);
    let _ = MoveWindow(st.edit_hwnd, 12, 10, w - 24, h - 52, true);
    let _ = MoveWindow(st.status_hwnd, 12, h - 30, (w - 180).max(80), 22, true);
    let _ = MoveWindow(st.pin_hwnd, w - 160, h - 34, 88, 26, true);
    let _ = MoveWindow(st.clear_hwnd, w - 66, h - 34, 54, 26, true);
}

unsafe fn read_edit_text(edit_hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(edit_hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let copied = GetWindowTextW(edit_hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..copied.max(0) as usize]).replace("\r\n", "\n")
}

unsafe fn update_status_text(hwnd: HWND, text: &str) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ScratchState;
    if ptr.is_null() {
        return;
    }
    let words = text.split_whitespace().count();
    let chars = text.chars().count();
    let lbl = format!("{} words · {} chars · Saved", words, chars);
    let wide: Vec<u16> = lbl.encode_utf16().chain(Some(0)).collect();
    let _ = SetWindowTextW((*ptr).status_hwnd, PCWSTR(wide.as_ptr()));
}

unsafe extern "system" fn scratch_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ScratchState;
    match msg {
        WM_SIZE => {
            if !ptr.is_null() {
                layout_children(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                let text = read_edit_text((*ptr).edit_hwnd);
                save_notes(&text);
            }
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == 0x1B => {
            if !ptr.is_null() {
                let text = read_edit_text((*ptr).edit_hwnd);
                save_notes(&text);
            }
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_COMMAND if !ptr.is_null() => {
            let id = wparam.0 & 0xFFFF;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let st = &mut *ptr;
            if id == ID_EDIT && code == EN_CHANGE {
                let text = read_edit_text(st.edit_hwnd);
                save_notes(&text);
                update_status_text(hwnd, &text);
            } else if id == ID_BTN_PIN {
                st.pinned_top = !st.pinned_top;
                let flag = if st.pinned_top {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                let _ = SetWindowPos(hwnd, flag, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                let txt = if st.pinned_top {
                    w!("On Top: ON")
                } else {
                    w!("On Top: OFF")
                };
                let _ = SetWindowTextW(st.pin_hwnd, txt);
            } else if id == ID_BTN_CLEAR {
                let _ = SetWindowTextW(st.edit_hwnd, w!(""));
                save_notes("");
                update_status_text(hwnd, "");
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT if !ptr.is_null() => {
            let st = &*ptr;
            let hdc = HDC(wparam.0 as *mut _);
            if st.is_dark {
                SetTextColor(hdc, COLORREF(0x00F6_F4F2));
                SetBkColor(hdc, COLORREF(0x002E_2926));
            } else {
                SetTextColor(hdc, COLORREF(0x001E_1C1A));
                SetBkColor(hdc, COLORREF(0x00FF_FDFA));
            }
            LRESULT(st.edit_brush.0 as isize)
        }
        WM_CTLCOLORSTATIC if !ptr.is_null() => {
            let st = &*ptr;
            let hdc = HDC(wparam.0 as *mut _);
            if st.is_dark {
                SetTextColor(hdc, COLORREF(0x00B8_B2AC));
                SetBkColor(hdc, COLORREF(0x0024_1F1D));
            } else {
                SetTextColor(hdc, COLORREF(0x0058_5450));
                SetBkColor(hdc, COLORREF(0x00F6_F4F2));
            }
            LRESULT(st.bg_brush.0 as isize)
        }
        0x0014 if !ptr.is_null() => {
            // WM_ERASEBKGND
            let st = &*ptr;
            let hdc = HDC(wparam.0 as *mut _);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let _ = FillRect(hdc, &rc, st.bg_brush);
            LRESULT(1)
        }
        WM_DESTROY if !ptr.is_null() => {
            let st = Box::from_raw(ptr);
            let _ = DeleteObject(st.bg_brush);
            let _ = DeleteObject(st.edit_brush);
            let _ = DeleteObject(st.font);
            let _ = DeleteObject(st.small_font);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

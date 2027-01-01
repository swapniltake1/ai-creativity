use std::mem::size_of;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, PS_SOLID,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, PostMessageW,
    RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::dock::renderer::is_dark_theme;
use crate::models::{DockConfig, MonitorInfo, WindowInfo};
use crate::windows::window_manager;

const EXPOSE_CLASS: PCWSTR = w!("MacDockExposeWindow");
const MAX_WINDOWS: usize = 12;

#[derive(Clone)]
struct ExposeCard {
    hwnd: isize,
    title: String,
    thumb: isize,
    card_rect: RECT,
    close_rect: RECT,
    thumb_rect: RECT,
    is_active: bool,
}

struct ExposeState {
    is_dark: bool,
    scale: f32,
    w_px: i32,
    h_px: i32,
    cards: Vec<ExposeCard>,
    hover_idx: Option<usize>,
    hover_close: Option<usize>,
    selected_idx: usize,
}

/// Full-screen macOS Mission Control / Exposé live window switcher powered by GPU DWM thumbnails.
/// Trigger via `Ctrl+Alt+W`, Menu Bar `Window -> Mission Control`, or Spotlight.
pub struct ExposeOverlay {
    hwnd: HWND,
}

impl ExposeOverlay {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(expose_wndproc),
                hInstance: hinst.into(),
                lpszClassName: EXPOSE_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                EXPOSE_CLASS,
                w!("MacDock Mission Control"),
                WS_POPUP,
                0,
                0,
                800,
                600,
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

            let st = Box::new(ExposeState {
                is_dark: true,
                scale: 1.0,
                w_px: 800,
                h_px: 600,
                cards: Vec::new(),
                hover_idx: None,
                hover_close: None,
                selected_idx: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            Some(Self { hwnd })
        }
    }

    pub fn toggle(
        &self,
        monitor: &MonitorInfo,
        cfg: &DockConfig,
        filter_windows: Option<Vec<WindowInfo>>,
    ) {
        unsafe {
            if windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd).as_bool() {
                self.hide();
                return;
            }
            let wins = filter_windows.unwrap_or_else(window_manager::enumerate_app_windows);
            if wins.is_empty() {
                return;
            }
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut ExposeState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;
            clear_thumbs(st);
            st.is_dark = is_dark_theme(cfg.theme);
            st.scale = monitor.scale_factor();
            st.hover_idx = None;
            st.hover_close = None;
            st.selected_idx = 0;

            let dark_val: i32 = if st.is_dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                size_of::<i32>() as u32,
            );

            let s = st.scale;
            let count = wins.len().min(MAX_WINDOWS);
            let cols = if count <= 2 {
                count
            } else if count <= 6 {
                3
            } else {
                4
            };
            let rows = count.div_ceil(cols);

            let max_w = (monitor.bounds.width() as f32 * 0.86) as i32;
            let pad = (22.0 * s) as i32;
            let gap = (18.0 * s) as i32;
            let header_h = (56.0 * s) as i32;
            let card_title_h = (30.0 * s) as i32;

            let card_w = ((max_w - pad * 2 - gap * (cols as i32 - 1)) / cols as i32)
                .clamp((220.0 * s) as i32, (340.0 * s) as i32);
            let card_h = (card_w as f32 * 0.64) as i32;

            st.w_px = pad * 2 + cols as i32 * card_w + (cols as i32 - 1) * gap;
            st.h_px = header_h + pad + rows as i32 * card_h + (rows as i32 - 1) * gap + pad;

            let wx = monitor.bounds.left + (monitor.bounds.width() - st.w_px) / 2;
            let wy = monitor.bounds.top + (monitor.bounds.height() - st.h_px) / 2;
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                wx,
                wy,
                st.w_px,
                st.h_px,
                windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS(0),
            );
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);

            let close_sz = (20.0 * s) as i32;
            let inner = (8.0 * s) as i32;

            for (i, win) in wins.iter().take(MAX_WINDOWS).enumerate() {
                let r_i = i / cols;
                let c_i = i % cols;
                let cx0 = pad + c_i as i32 * (card_w + gap);
                let cy0 = header_h + r_i as i32 * (card_h + gap);
                let card_rect = RECT {
                    left: cx0,
                    top: cy0,
                    right: cx0 + card_w,
                    bottom: cy0 + card_h,
                };
                let close_rect = RECT {
                    left: card_rect.right - close_sz - inner,
                    top: card_rect.top + (card_title_h - close_sz) / 2,
                    right: card_rect.right - inner,
                    bottom: card_rect.top + (card_title_h + close_sz) / 2,
                };
                let avail = RECT {
                    left: card_rect.left + inner,
                    top: card_rect.top + card_title_h,
                    right: card_rect.right - inner,
                    bottom: card_rect.bottom - inner,
                };
                let mut thumb_h = 0isize;
                let mut dst = avail;
                if let Ok(h) = DwmRegisterThumbnail(self.hwnd, HWND(win.hwnd as *mut _)) {
                    thumb_h = h;
                    if let Ok(src_sz) = DwmQueryThumbnailSourceSize(h) {
                        dst = fit_aspect(avail, src_sz);
                    }
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_OPACITY
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: dst,
                        opacity: 255,
                        fVisible: windows::Win32::Foundation::BOOL(1),
                        fSourceClientAreaOnly: windows::Win32::Foundation::BOOL(1),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(h, &props);
                }
                st.cards.push(ExposeCard {
                    hwnd: win.hwnd,
                    title: win.title.clone(),
                    thumb: thumb_h,
                    card_rect,
                    close_rect,
                    thumb_rect: dst,
                    is_active: win.is_foreground,
                });
            }
            let _ = InvalidateRect(self.hwnd, None, true);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut ExposeState;
            if !ptr.is_null() {
                clear_thumbs(&mut *ptr);
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for ExposeOverlay {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn clear_thumbs(st: &mut ExposeState) {
    for c in st.cards.drain(..) {
        if c.thumb != 0 {
            let _ = DwmUnregisterThumbnail(c.thumb);
        }
    }
}

fn fit_aspect(avail: RECT, src: SIZE) -> RECT {
    let aw = (avail.right - avail.left).max(1) as f32;
    let ah = (avail.bottom - avail.top).max(1) as f32;
    if src.cx <= 0 || src.cy <= 0 {
        return avail;
    }
    let ratio = (aw / src.cx as f32).min(ah / src.cy as f32);
    let rw = (src.cx as f32 * ratio).round() as i32;
    let rh = (src.cy as f32 * ratio).round() as i32;
    let left = avail.left + ((aw as i32 - rw) / 2);
    let top = avail.top + ((ah as i32 - rh) / 2);
    RECT {
        left,
        top,
        right: left + rw,
        bottom: top + rh,
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

fn in_rect(x: i32, y: i32, r: &RECT) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

unsafe extern "system" fn expose_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ExposeState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize {
                clear_thumbs(st);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match wparam.0 as u32 {
                0x1B => {
                    clear_thumbs(st);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                0x25 | 0x26 => {
                    // Left / Up
                    st.selected_idx = st.selected_idx.saturating_sub(1);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                0x27 | 0x28 => {
                    // Right / Down
                    let m = st.cards.len().saturating_sub(1);
                    st.selected_idx = (st.selected_idx + 1).min(m);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                0x0D => {
                    if let Some(c) = st.cards.get(st.selected_idx) {
                        let target = c.hwnd;
                        clear_thumbs(st);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        window_manager::activate_window(target);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            let hov = st.cards.iter().position(|c| in_rect(x, y, &c.card_rect));
            let cls = hov.filter(|&i| in_rect(x, y, &st.cards[i].close_rect));
            if hov != st.hover_idx || cls != st.hover_close {
                st.hover_idx = hov;
                st.hover_close = cls;
                if let Some(h) = hov {
                    st.selected_idx = h;
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            if let Some(i) = st.cards.iter().position(|c| in_rect(x, y, &c.card_rect)) {
                let target = st.cards[i].hwnd;
                if in_rect(x, y, &st.cards[i].close_rect) {
                    let _ = PostMessageW(HWND(target as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else {
                    window_manager::activate_window(target);
                }
            }
            clear_thumbs(st);
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let bg = if st.is_dark {
                    rgb(24, 26, 34)
                } else {
                    rgb(238, 240, 246)
                };
                let card_bg = if st.is_dark {
                    rgb(42, 46, 56)
                } else {
                    rgb(255, 255, 255)
                };
                let card_hov = if st.is_dark {
                    rgb(56, 78, 120)
                } else {
                    rgb(220, 234, 255)
                };
                let fg = if st.is_dark {
                    rgb(244, 246, 252)
                } else {
                    rgb(26, 28, 36)
                };
                let accent = rgb(52, 132, 246);

                let br_bg = CreateSolidBrush(bg);
                FillRect(hdc, &ps.rcPaint, br_bg);
                let _ = DeleteObject(br_bg);

                let fh = -(17.0 * st.scale).round() as i32;
                let ft = CreateFontW(
                    fh,
                    0,
                    0,
                    0,
                    700,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    w!("Segoe UI Variable Display"),
                );
                let old_f = SelectObject(hdc, ft);
                let _ = SetBkMode(hdc, TRANSPARENT);
                let _ = SetTextColor(hdc, fg);
                let mut hdr_r = RECT {
                    left: (22.0 * st.scale) as i32,
                    top: 0,
                    right: st.w_px - (22.0 * st.scale) as i32,
                    bottom: (54.0 * st.scale) as i32,
                };
                let mut htxt: Vec<u16> = format!(
                    "Mission Control — {} Open Windows (Click to switch • Esc to close)",
                    st.cards.len()
                )
                .encode_utf16()
                .collect();
                let _ = DrawTextW(
                    hdc,
                    &mut htxt,
                    &mut hdr_r,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );

                let fch = -(12.0 * st.scale).round() as i32;
                let fc = CreateFontW(
                    fch,
                    0,
                    0,
                    0,
                    600,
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
                SelectObject(hdc, fc);
                let rad = (12.0 * st.scale) as i32;

                for (i, c) in st.cards.iter().enumerate() {
                    let sel = st.hover_idx == Some(i) || i == st.selected_idx;
                    let br = CreateSolidBrush(if sel { card_hov } else { card_bg });
                    let pen = CreatePen(
                        PS_SOLID,
                        if sel || c.is_active { 2 } else { 1 },
                        if sel || c.is_active {
                            accent
                        } else {
                            rgb(90, 96, 110)
                        },
                    );
                    let ob = SelectObject(hdc, br);
                    let op = SelectObject(hdc, pen);
                    let _ = RoundRect(
                        hdc,
                        c.card_rect.left,
                        c.card_rect.top,
                        c.card_rect.right,
                        c.card_rect.bottom,
                        rad,
                        rad,
                    );
                    SelectObject(hdc, ob);
                    SelectObject(hdc, op);
                    let _ = DeleteObject(br);
                    let _ = DeleteObject(pen);

                    if c.thumb == 0 {
                        let tb = CreateSolidBrush(if st.is_dark {
                            rgb(18, 20, 26)
                        } else {
                            rgb(226, 228, 234)
                        });
                        FillRect(hdc, &c.thumb_rect, tb);
                        let _ = DeleteObject(tb);
                    }

                    let mut tr = RECT {
                        left: c.card_rect.left + (10.0 * st.scale) as i32,
                        top: c.card_rect.top + (2.0 * st.scale) as i32,
                        right: c.close_rect.left - (6.0 * st.scale) as i32,
                        bottom: c.card_rect.top + (28.0 * st.scale) as i32,
                    };
                    let _ = SetTextColor(hdc, fg);
                    let mut tw: Vec<u16> = c.title.encode_utf16().collect();
                    let _ = DrawTextW(
                        hdc,
                        &mut tw,
                        &mut tr,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );

                    if st.hover_idx == Some(i) {
                        let chov = st.hover_close == Some(i);
                        let cb = CreateSolidBrush(if chov {
                            rgb(232, 72, 66)
                        } else {
                            rgb(120, 126, 140)
                        });
                        let cp = CreatePen(
                            PS_SOLID,
                            1,
                            if chov {
                                rgb(232, 72, 66)
                            } else {
                                rgb(120, 126, 140)
                            },
                        );
                        let ocb = SelectObject(hdc, cb);
                        let ocp = SelectObject(hdc, cp);
                        let _ = RoundRect(
                            hdc,
                            c.close_rect.left,
                            c.close_rect.top,
                            c.close_rect.right,
                            c.close_rect.bottom,
                            6,
                            6,
                        );
                        SelectObject(hdc, ocb);
                        SelectObject(hdc, ocp);
                        let _ = DeleteObject(cb);
                        let _ = DeleteObject(cp);
                        let mut xr = c.close_rect;
                        let _ = SetTextColor(hdc, rgb(255, 255, 255));
                        let mut xw: Vec<u16> = "×".encode_utf16().collect();
                        let _ = DrawTextW(
                            hdc,
                            &mut xw,
                            &mut xr,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );
                    }
                }
                SelectObject(hdc, old_f);
                let _ = DeleteObject(fc);
                let _ = DeleteObject(ft);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            clear_thumbs(st);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

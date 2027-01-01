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
    FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, PostMessageW,
    RegisterClassW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_USERDATA, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNA, WM_CLOSE, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::renderer::is_dark_theme;
use crate::models::{DockConfig, MonitorInfo, WindowInfo};
use crate::windows::window_manager;

const PREVIEW_CLASS: PCWSTR = w!("MacDockPreviewWindow");
const MAX_PREVIEWS: usize = 5;

#[derive(Clone)]
struct PreviewCard {
    hwnd: isize,
    title: String,
    thumb: isize, // HTHUMBNAIL
    card_rect: RECT,
    close_rect: RECT,
    thumb_rect: RECT,
}

struct PreviewState {
    is_dark: bool,
    scale: f32,
    app_id: String,
    cards: Vec<PreviewCard>,
    hover_card: Option<usize>,
    hover_close: Option<usize>,
    pointer_inside: bool,
    tracking_leave: bool,
}

/// Live GPU-composited hover preview strip powered by Windows DWM (`DwmRegisterThumbnail`).
/// Zero CPU screenshot polling — DWM mirrors each window surface directly.
pub struct WindowPreviewStrip {
    hwnd: HWND,
}

impl WindowPreviewStrip {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(preview_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PREVIEW_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PREVIEW_CLASS,
                w!("MacDock Previews"),
                WS_POPUP,
                0,
                0,
                200,
                140,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            // Enable native Windows 11 rounded corners.
            let corner: u32 = DWMWCP_ROUND.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of::<u32>() as u32,
            );

            let st = Box::new(PreviewState {
                is_dark: true,
                scale: 1.0,
                app_id: String::new(),
                cards: Vec::new(),
                hover_card: None,
                hover_close: None,
                pointer_inside: false,
                tracking_leave: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            Some(Self { hwnd })
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd).as_bool() }
    }

    pub fn current_app_id(&self) -> Option<String> {
        if !self.is_visible() {
            return None;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const PreviewState;
            if ptr.is_null() {
                None
            } else {
                Some((*ptr).app_id.clone())
            }
        }
    }

    pub fn is_pointer_inside(&self) -> bool {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const PreviewState;
            if ptr.is_null() {
                false
            } else {
                (*ptr).pointer_inside && self.is_visible()
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PreviewState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                clear_thumbnails(st);
                st.app_id.clear();
                st.hover_card = None;
                st.hover_close = None;
                st.pointer_inside = false;
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn show_for_app(
        &self,
        app_id: &str,
        windows: &[WindowInfo],
        anchor_cx: i32,
        anchor_top: i32,
        monitor: &MonitorInfo,
        cfg: &DockConfig,
    ) {
        if windows.is_empty() {
            self.hide();
            return;
        }

        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PreviewState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;

            // Avoid re-registering identical thumbnails if already showing this app.
            if self.is_visible()
                && st.app_id == app_id
                && st.cards.len() == windows.len().min(MAX_PREVIEWS)
            {
                return;
            }

            clear_thumbnails(st);
            st.app_id = app_id.to_string();
            st.is_dark = is_dark_theme(cfg.theme);
            st.scale = monitor.scale_factor();
            st.hover_card = None;
            st.hover_close = None;

            let dark_val: i32 = if st.is_dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                size_of::<i32>() as u32,
            );

            let s = st.scale;
            let count = windows.len().min(MAX_PREVIEWS);
            let card_w = (196.0 * s).round() as i32;
            let card_h = (138.0 * s).round() as i32;
            let header_h = (26.0 * s).round() as i32;
            let pad = (10.0 * s).round() as i32;
            let gap = (10.0 * s).round() as i32;
            let total_w = pad * 2 + count as i32 * card_w + (count as i32 - 1) * gap;
            let total_h = pad * 2 + card_h;

            let mut win_x = anchor_cx - total_w / 2;
            let mut win_y = anchor_top - total_h - (8.0 * s).round() as i32;
            if win_x + total_w > monitor.bounds.right - 6 {
                win_x = monitor.bounds.right - total_w - 6;
            }
            if win_x < monitor.bounds.left + 6 {
                win_x = monitor.bounds.left + 6;
            }
            if win_y < monitor.bounds.top + 32 {
                win_y = monitor.bounds.top + 32;
            }

            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                win_x,
                win_y,
                total_w,
                total_h,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);

            let close_sz = (18.0 * s).round() as i32;
            let inner_pad = (6.0 * s).round() as i32;

            for (i, winfo) in windows.iter().take(MAX_PREVIEWS).enumerate() {
                let cx0 = pad + i as i32 * (card_w + gap);
                let cy0 = pad;
                let card_rect = RECT {
                    left: cx0,
                    top: cy0,
                    right: cx0 + card_w,
                    bottom: cy0 + card_h,
                };
                let close_rect = RECT {
                    left: card_rect.right - close_sz - inner_pad,
                    top: card_rect.top + (header_h - close_sz) / 2,
                    right: card_rect.right - inner_pad,
                    bottom: card_rect.top + (header_h + close_sz) / 2,
                };
                let avail_rect = RECT {
                    left: card_rect.left + inner_pad,
                    top: card_rect.top + header_h,
                    right: card_rect.right - inner_pad,
                    bottom: card_rect.bottom - inner_pad,
                };

                let src_hwnd = HWND(winfo.hwnd as *mut _);
                let mut thumb_handle: isize = 0;
                let mut dst_rect = avail_rect;

                if let Ok(h) = DwmRegisterThumbnail(self.hwnd, src_hwnd) {
                    thumb_handle = h;
                    if let Ok(src_sz) = DwmQueryThumbnailSourceSize(h) {
                        dst_rect = fit_aspect(avail_rect, src_sz);
                    }
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_OPACITY
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: dst_rect,
                        opacity: 255,
                        fVisible: windows::Win32::Foundation::BOOL(1),
                        fSourceClientAreaOnly: windows::Win32::Foundation::BOOL(1),
                        ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(h, &props);
                }

                st.cards.push(PreviewCard {
                    hwnd: winfo.hwnd,
                    title: if winfo.title.is_empty() {
                        "Window".to_string()
                    } else {
                        winfo.title.clone()
                    },
                    thumb: thumb_handle,
                    card_rect,
                    close_rect,
                    thumb_rect: dst_rect,
                });
            }

            let _ = InvalidateRect(self.hwnd, None, true);
        }
    }
}

impl Drop for WindowPreviewStrip {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn clear_thumbnails(st: &mut PreviewState) {
    for card in st.cards.drain(..) {
        if card.thumb != 0 {
            let _ = DwmUnregisterThumbnail(card.thumb);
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

fn pt_in_rect(x: i32, y: i32, r: &RECT) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe extern "system" fn preview_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PreviewState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let bg_c = if st.is_dark {
                    rgb(30, 32, 38)
                } else {
                    rgb(242, 244, 248)
                };
                let card_bg = if st.is_dark {
                    rgb(44, 47, 56)
                } else {
                    rgb(255, 255, 255)
                };
                let card_hov = if st.is_dark {
                    rgb(62, 68, 82)
                } else {
                    rgb(230, 238, 250)
                };
                let border_c = if st.is_dark {
                    rgb(72, 76, 88)
                } else {
                    rgb(210, 214, 222)
                };
                let fg_c = if st.is_dark {
                    rgb(242, 244, 248)
                } else {
                    rgb(28, 30, 36)
                };

                let bg_br = CreateSolidBrush(bg_c);
                FillRect(hdc, &ps.rcPaint, bg_br);
                let _ = DeleteObject(bg_br);

                let font_h = -(11.5 * st.scale).round() as i32;
                let font = CreateFontW(
                    font_h,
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
                let old_font = SelectObject(hdc, font);
                let _ = SetBkMode(hdc, TRANSPARENT);
                let rad = (10.0 * st.scale).round() as i32;

                for (i, card) in st.cards.iter().enumerate() {
                    let hov = st.hover_card == Some(i);
                    let br = CreateSolidBrush(if hov { card_hov } else { card_bg });
                    let pen = CreatePen(PS_SOLID, 1, border_c);
                    let ob = SelectObject(hdc, br);
                    let op = SelectObject(hdc, pen);
                    let _ = RoundRect(
                        hdc,
                        card.card_rect.left,
                        card.card_rect.top,
                        card.card_rect.right,
                        card.card_rect.bottom,
                        rad,
                        rad,
                    );
                    SelectObject(hdc, ob);
                    SelectObject(hdc, op);
                    let _ = DeleteObject(br);
                    let _ = DeleteObject(pen);

                    // Subtle dark backing under thumbnail for non-matching aspect ratios.
                    if card.thumb == 0 {
                        let tb = CreateSolidBrush(if st.is_dark {
                            rgb(20, 22, 26)
                        } else {
                            rgb(225, 228, 234)
                        });
                        FillRect(hdc, &card.thumb_rect, tb);
                        let _ = DeleteObject(tb);
                    }

                    // Title text
                    let mut tr = RECT {
                        left: card.card_rect.left + (8.0 * st.scale).round() as i32,
                        top: card.card_rect.top + (2.0 * st.scale).round() as i32,
                        right: card.close_rect.left - (4.0 * st.scale).round() as i32,
                        bottom: card.card_rect.top + (26.0 * st.scale).round() as i32,
                    };
                    let _ = SetTextColor(hdc, fg_c);
                    let mut wide: Vec<u16> = card.title.encode_utf16().collect();
                    let _ = DrawTextW(
                        hdc,
                        &mut wide,
                        &mut tr,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );

                    // Close `×` badge (visible when hovering the card)
                    if hov {
                        let close_hov = st.hover_close == Some(i);
                        let cb = CreateSolidBrush(if close_hov {
                            rgb(232, 72, 66)
                        } else {
                            rgb(120, 124, 134)
                        });
                        let cp = CreatePen(
                            PS_SOLID,
                            1,
                            if close_hov {
                                rgb(232, 72, 66)
                            } else {
                                rgb(120, 124, 134)
                            },
                        );
                        let ocb = SelectObject(hdc, cb);
                        let ocp = SelectObject(hdc, cp);
                        let cr = &card.close_rect;
                        let _ = RoundRect(hdc, cr.left, cr.top, cr.right, cr.bottom, 6, 6);
                        SelectObject(hdc, ocb);
                        SelectObject(hdc, ocp);
                        let _ = DeleteObject(cb);
                        let _ = DeleteObject(cp);

                        let mut xr = *cr;
                        let _ = SetTextColor(hdc, rgb(255, 255, 255));
                        let mut xw: Vec<u16> = "×".encode_utf16().collect();
                        let _ = DrawTextW(
                            hdc,
                            &mut xw,
                            &mut xr,
                            windows::Win32::Graphics::Gdi::DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );
                    }
                }

                SelectObject(hdc, old_font);
                let _ = DeleteObject(font);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            st.pointer_inside = true;
            if !st.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    st.tracking_leave = true;
                }
            }
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            let next_card = st.cards.iter().position(|c| pt_in_rect(x, y, &c.card_rect));
            let next_close = next_card.filter(|&i| pt_in_rect(x, y, &st.cards[i].close_rect));
            if next_card != st.hover_card || next_close != st.hover_close {
                st.hover_card = next_card;
                st.hover_close = next_close;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            st.tracking_leave = false;
            st.pointer_inside = false;
            st.hover_card = None;
            st.hover_close = None;
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            if let Some(idx) = st.cards.iter().position(|c| pt_in_rect(x, y, &c.card_rect)) {
                let target_hwnd = st.cards[idx].hwnd;
                if pt_in_rect(x, y, &st.cards[idx].close_rect) {
                    let _ =
                        PostMessageW(HWND(target_hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    clear_thumbnails(st);
                } else {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    clear_thumbnails(st);
                    window_manager::activate_window(target_hwnd);
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            clear_thumbnails(st);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

use std::collections::VecDeque;
use std::mem::size_of;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, KillTimer, LoadCursorW,
    RegisterClassW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow,
    UpdateLayeredWindow, GWLP_USERDATA, IDC_ARROW, SW_HIDE, SW_SHOW, SW_SHOWNA, ULW_ALPHA,
    WA_INACTIVE, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::{shortcut_resolver, system_status};

const NOTIF_CLASS: PCWSTR = w!("MacDockNotifyWindow");
const TIMER_AUTO_HIDE: usize = 1;
const SHADOW_PAD: f32 = 14.0;
const MAX_HISTORY: usize = 10;

#[derive(Debug, Clone)]
pub struct NoticeItem {
    pub title: String,
    pub body: String,
    pub kind: NoticeKind,
    pub time_label: String,
    pub action_target: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Wifi,
    Battery,
    Audio,
    Download,
    Display,
    Info,
}

impl NoticeKind {
    fn accent(self) -> D2D1_COLOR_F {
        match self {
            NoticeKind::Wifi => color(0.18, 0.56, 0.98, 1.0),
            NoticeKind::Battery => color(0.20, 0.78, 0.42, 1.0),
            NoticeKind::Audio => color(0.62, 0.42, 0.96, 1.0),
            NoticeKind::Download => color(0.16, 0.66, 0.96, 1.0),
            NoticeKind::Display => color(0.98, 0.60, 0.16, 1.0),
            NoticeKind::Info => color(0.32, 0.58, 0.98, 1.0),
        }
    }
    fn symbol(self) -> &'static str {
        match self {
            NoticeKind::Wifi => "W",
            NoticeKind::Battery => "B",
            NoticeKind::Audio => "S",
            NoticeKind::Download => "D",
            NoticeKind::Display => "M",
            NoticeKind::Info => "i",
        }
    }
}

#[derive(Clone)]
enum HitAction {
    OpenTarget(String),
    Dismiss,
    ClearAll,
    OpenWindowsNotifications,
}

struct HitBox {
    r: D2D_RECT_F,
    action: HitAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Banner,
    Center,
}

struct NotifState {
    mode: ViewMode,
    is_dark: bool,
    scale: f32,
    dnd: bool,
    history: VecDeque<NoticeItem>,
    unread: usize,
    active_banner: Option<NoticeItem>,
    hits: Vec<HitBox>,
    win_x: i32,
    win_y: i32,
    w_dip: f32,
    h_dip: f32,
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_meta: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
}

/// Automatic macOS-style Notification Banner & clickable Notification Center drawer.
/// Surfaces live Wi-Fi, Battery, Audio, Download, and Display events automatically
/// without requiring user permission dialogs or network access.
pub struct NotificationManager {
    hwnd: HWND,
}

impl NotificationManager {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(notif_wndproc),
                hInstance: hinst.into(),
                lpszClassName: NOTIF_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                NOTIF_CLASS,
                w!("MacDock Notifications"),
                WS_POPUP,
                0,
                0,
                340,
                96,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                ..Default::default()
            };
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let mem_dc = CreateCompatibleDC(None);

            let fmt_title = make_fmt(
                &dw,
                13.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_body = make_fmt(
                &dw,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_meta = make_fmt(
                &dw,
                10.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;
            let fmt_center = make_fmt(
                &dw,
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;

            let st = Box::new(NotifState {
                mode: ViewMode::Banner,
                is_dark: true,
                scale: 1.0,
                dnd: false,
                history: VecDeque::new(),
                unread: 0,
                active_banner: None,
                hits: Vec::new(),
                win_x: 0,
                win_y: 0,
                w_dip: 344.0,
                h_dip: 96.0,
                _d2d: d2d,
                _dw: dw,
                rt,
                fmt_title,
                fmt_body,
                fmt_meta,
                fmt_center,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            Some(Self { hwnd })
        }
    }

    pub fn unread_count(&self) -> usize {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const NotifState;
            if ptr.is_null() {
                0
            } else {
                (*ptr).unread
            }
        }
    }

    pub fn set_dnd(&self, dnd: bool) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut NotifState;
            if !ptr.is_null() {
                (*ptr).dnd = dnd;
            }
        }
    }

    pub fn push(
        &self,
        title: impl Into<String>,
        body: impl Into<String>,
        kind: NoticeKind,
        action_target: Option<String>,
        monitor: &MonitorInfo,
        cfg: &DockConfig,
    ) {
        let now_str = system_status::SystemStatus::capture().time_text;
        let item = NoticeItem {
            title: title.into(),
            body: body.into(),
            kind,
            time_label: now_str,
            action_target,
        };
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut NotifState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;
            st.history.push_front(item.clone());
            while st.history.len() > MAX_HISTORY {
                st.history.pop_back();
            }
            st.unread = (st.unread + 1).min(99);

            // Respect Do Not Disturb & master auto-notification flag.
            if st.dnd || !cfg.auto_notifications_enabled {
                return;
            }

            st.mode = ViewMode::Banner;
            st.active_banner = Some(item);
            st.is_dark = is_dark_theme(cfg.theme);
            st.scale = monitor.scale_factor();
            st.w_dip = 340.0 + SHADOW_PAD * 2.0;
            st.h_dip = 74.0 + SHADOW_PAD * 2.0;

            let phys_w = (st.w_dip * st.scale).ceil() as i32;
            let top_offset = if cfg.taskbar_mode == crate::models::TaskbarMode::HideNative {
                (34.0 * st.scale) as i32
            } else {
                (12.0 * st.scale) as i32
            };
            st.win_x = monitor.bounds.right - phys_w + (SHADOW_PAD * st.scale) as i32
                - (10.0 * st.scale) as i32;
            st.win_y = monitor.bounds.top + top_offset - (SHADOW_PAD * st.scale) as i32;

            paint_notif(self.hwnd, st);
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            let dur_ms = cfg.notification_duration_secs.clamp(2, 10) * 1000;
            let _ = SetTimer(self.hwnd, TIMER_AUTO_HIDE, dur_ms, None);
        }
    }

    pub fn toggle_center(&self, monitor: &MonitorInfo, cfg: &DockConfig) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut NotifState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;
            let vis = windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd).as_bool();
            if vis && st.mode == ViewMode::Center {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                release_notif_dib(st);
                return;
            }
            let _ = KillTimer(self.hwnd, TIMER_AUTO_HIDE);
            st.mode = ViewMode::Center;
            st.unread = 0;
            st.is_dark = is_dark_theme(cfg.theme);
            st.scale = monitor.scale_factor();

            let rows = st.history.len().clamp(1, 7) as f32;
            st.w_dip = 340.0 + SHADOW_PAD * 2.0;
            st.h_dip = (44.0 + rows * 60.0 + 46.0) + SHADOW_PAD * 2.0;

            let phys_w = (st.w_dip * st.scale).ceil() as i32;
            let top_offset = if cfg.taskbar_mode == crate::models::TaskbarMode::HideNative {
                (34.0 * st.scale) as i32
            } else {
                (12.0 * st.scale) as i32
            };
            st.win_x = monitor.bounds.right - phys_w + (SHADOW_PAD * st.scale) as i32
                - (10.0 * st.scale) as i32;
            st.win_y = monitor.bounds.top + top_offset - (SHADOW_PAD * st.scale) as i32;

            paint_notif(self.hwnd, st);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AUTO_HIDE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for NotificationManager {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Snapshot helper for detecting real system notification events without polling OS toast databases.
#[derive(Clone, Debug, Default)]
pub struct SystemSnapshot {
    pub wifi_connected: bool,
    pub wifi_ssid: String,
    pub battery_pct: Option<u32>,
    pub battery_charging: bool,
    pub volume_muted: bool,
    pub monitor_count: usize,
    pub latest_download: Option<(String, u64)>,
}

pub fn latest_download_marker() -> Option<(String, u64)> {
    let dir = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))?;
    let rd = std::fs::read_dir(&dir).ok()?;
    let mut best: Option<(String, u64)> = None;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if name.starts_with('.')
            || lower == "desktop.ini"
            || lower.ends_with(".crdownload")
            || lower.ends_with(".part")
            || lower.ends_with(".tmp")
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(mod_t) = meta.modified() else { continue };
        let secs = mod_t
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let path_str = entry.path().to_string_lossy().to_string();
        if best.as_ref().map(|b| secs > b.1).unwrap_or(true) {
            best = Some((path_str, secs));
        }
    }
    best
}

pub fn diff_notifications(
    prev: &SystemSnapshot,
    cur: &SystemSnapshot,
) -> Vec<(String, String, NoticeKind, Option<String>)> {
    let mut out = Vec::new();
    // Wi-Fi transitions
    if prev.wifi_connected != cur.wifi_connected
        || (cur.wifi_connected && prev.wifi_ssid != cur.wifi_ssid)
    {
        if cur.wifi_connected {
            let ssid = if cur.wifi_ssid.is_empty() {
                "Wi-Fi"
            } else {
                &cur.wifi_ssid
            };
            out.push((
                "Wi-Fi Connected".to_string(),
                format!("Connected to {}", ssid),
                NoticeKind::Wifi,
                Some("ms-settings:network-wifi".to_string()),
            ));
        } else {
            out.push((
                "Wi-Fi Disconnected".to_string(),
                "No wireless network connected".to_string(),
                NoticeKind::Wifi,
                Some("ms-settings:network-wifi".to_string()),
            ));
        }
    }
    // Battery transitions
    if let (Some(pb), Some(cb)) = (prev.battery_pct, cur.battery_pct) {
        if prev.battery_charging != cur.battery_charging {
            if cur.battery_charging {
                out.push((
                    "Charging Started".to_string(),
                    format!("Battery at {}% • Plugged in", cb),
                    NoticeKind::Battery,
                    Some("ms-settings:powersleep".to_string()),
                ));
            } else {
                out.push((
                    "On Battery Power".to_string(),
                    format!("{}% remaining", cb),
                    NoticeKind::Battery,
                    Some("ms-settings:powersleep".to_string()),
                ));
            }
        } else if !cur.battery_charging && pb > 20 && cb <= 20 {
            out.push((
                "Low Battery".to_string(),
                format!("{}% left — connect your charger", cb),
                NoticeKind::Battery,
                Some("ms-settings:powersleep".to_string()),
            ));
        } else if cur.battery_charging && pb < 100 && cb == 100 {
            out.push((
                "Battery Fully Charged".to_string(),
                "100% charged • Ready to unplug".to_string(),
                NoticeKind::Battery,
                None,
            ));
        }
    }
    // Mute toggle
    if prev.volume_muted != cur.volume_muted {
        let body = if cur.volume_muted {
            "System audio is muted"
        } else {
            "System audio unmuted"
        };
        out.push((
            "Sound".to_string(),
            body.to_string(),
            NoticeKind::Audio,
            Some("ms-settings:sound".to_string()),
        ));
    }
    // Monitor connect/disconnect
    if prev.monitor_count != cur.monitor_count && prev.monitor_count > 0 {
        let title = if cur.monitor_count > prev.monitor_count {
            "Display Connected"
        } else {
            "Display Disconnected"
        };
        out.push((
            title.to_string(),
            format!("{} active monitor(s) detected", cur.monitor_count),
            NoticeKind::Display,
            Some("ms-settings:display".to_string()),
        ));
    }
    // New download completed!
    if let Some((ref cur_p, cur_t)) = cur.latest_download {
        let is_new = match &prev.latest_download {
            Some((prev_p, prev_t)) => cur_p != prev_p && cur_t >= *prev_t,
            None => true,
        };
        if is_new && prev.monitor_count > 0 {
            let fname = std::path::Path::new(cur_p)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("New file");
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if now_secs.saturating_sub(cur_t) < 60 {
                out.push((
                    "Download Complete".to_string(),
                    fname.to_string(),
                    NoticeKind::Download,
                    Some(cur_p.clone()),
                ));
            }
        }
    }
    out
}

unsafe fn ensure_dib(st: &mut NotifState, phys_w: i32, phys_h: i32) -> bool {
    let w = phys_w.max(1);
    let h = phys_h.max(1);
    if st.dib_w == w && st.dib_h == h && !st.dib.0.is_null() {
        return true;
    }
    if !st.dib.0.is_null() {
        let _ = DeleteObject(st.dib);
        st.dib = HBITMAP(std::ptr::null_mut());
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let Ok(dib) = CreateDIBSection(st.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        return false;
    };
    SelectObject(st.mem_dc, dib);
    st.dib = dib;
    st.dib_w = w;
    st.dib_h = h;
    true
}

unsafe fn paint_notif(hwnd: HWND, st: &mut NotifState) {
    let phys_w = (st.w_dip * st.scale).ceil() as i32;
    let phys_h = (st.h_dip * st.scale).ceil() as i32;
    if !ensure_dib(st, phys_w, phys_h) {
        return;
    }
    let rc = RECT {
        left: 0,
        top: 0,
        right: phys_w,
        bottom: phys_h,
    };
    let dpi = st.scale * 96.0;
    st.rt.SetDpi(dpi, dpi);
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    st.hits.clear();
    let x0 = SHADOW_PAD;
    let y0 = SHADOW_PAD;
    let cw = st.w_dip - SHADOW_PAD * 2.0;
    let ch = st.h_dip - SHADOW_PAD * 2.0;

    let bg = if st.is_dark {
        color(0.14, 0.15, 0.19, 0.94)
    } else {
        color(0.97, 0.98, 1.0, 0.96)
    };
    let card_sub = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.08)
    } else {
        color(0.0, 0.0, 0.0, 0.05)
    };
    let border = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.18)
    } else {
        color(0.0, 0.0, 0.0, 0.12)
    };
    let fg = if st.is_dark {
        color(0.96, 0.97, 0.99, 1.0)
    } else {
        color(0.09, 0.10, 0.13, 1.0)
    };
    let muted = if st.is_dark {
        color(0.72, 0.75, 0.80, 0.92)
    } else {
        color(0.40, 0.43, 0.49, 0.92)
    };

    st.rt.BeginDraw();
    st.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    // Soft outer shadow
    for i in 1..=3 {
        let o = i as f32 * 2.6;
        if let Ok(sb) = st
            .rt
            .CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.10), None)
        {
            st.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x0 - o * 0.4,
                        top: y0 + o * 0.5,
                        right: x0 + cw + o * 0.4,
                        bottom: y0 + ch + o,
                    },
                    radiusX: 16.0 + o * 0.3,
                    radiusY: 16.0 + o * 0.3,
                },
                &sb,
            );
        }
    }

    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: x0,
            top: y0,
            right: x0 + cw,
            bottom: y0 + ch,
        },
        radiusX: 14.0,
        radiusY: 14.0,
    };
    if let Ok(b) = st.rt.CreateSolidColorBrush(&bg, None) {
        st.rt.FillRoundedRectangle(&rr, &b);
    }
    if let Ok(bb) = st.rt.CreateSolidColorBrush(&border, None) {
        st.rt.DrawRoundedRectangle(&rr, &bb, 1.0, None);
    }

    match st.mode {
        ViewMode::Banner => {
            if let Some(ref item) = st.active_banner {
                draw_notice_row(
                    &st.rt,
                    &st.fmt_title,
                    &st.fmt_body,
                    &st.fmt_meta,
                    &st.fmt_center,
                    item,
                    x0 + 10.0,
                    y0 + 8.0,
                    cw - 42.0,
                    fg,
                    muted,
                );
                let close_r = D2D_RECT_F {
                    left: x0 + cw - 30.0,
                    top: y0 + 8.0,
                    right: x0 + cw - 8.0,
                    bottom: y0 + 30.0,
                };
                draw_txt(&st.rt, "×", close_r, &st.fmt_center, muted);
                st.hits.push(HitBox {
                    r: close_r,
                    action: HitAction::Dismiss,
                });
                if let Some(ref tgt) = item.action_target {
                    st.hits.push(HitBox {
                        r: D2D_RECT_F {
                            left: x0,
                            top: y0,
                            right: x0 + cw - 32.0,
                            bottom: y0 + ch,
                        },
                        action: HitAction::OpenTarget(tgt.clone()),
                    });
                } else {
                    st.hits.push(HitBox {
                        r: D2D_RECT_F {
                            left: x0,
                            top: y0,
                            right: x0 + cw - 32.0,
                            bottom: y0 + ch,
                        },
                        action: HitAction::Dismiss,
                    });
                }
            }
        }
        ViewMode::Center => {
            draw_txt(
                &st.rt,
                "Notifications",
                D2D_RECT_F {
                    left: x0 + 14.0,
                    top: y0 + 8.0,
                    right: x0 + cw - 90.0,
                    bottom: y0 + 36.0,
                },
                &st.fmt_title,
                fg,
            );
            if !st.history.is_empty() {
                let clr = D2D_RECT_F {
                    left: x0 + cw - 76.0,
                    top: y0 + 10.0,
                    right: x0 + cw - 12.0,
                    bottom: y0 + 34.0,
                };
                if let Ok(b) = st.rt.CreateSolidColorBrush(&card_sub, None) {
                    st.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: clr,
                            radiusX: 8.0,
                            radiusY: 8.0,
                        },
                        &b,
                    );
                }
                draw_txt(&st.rt, "Clear", clr, &st.fmt_center, fg);
                st.hits.push(HitBox {
                    r: clr,
                    action: HitAction::ClearAll,
                });
            }

            let mut ry = y0 + 44.0;
            if st.history.is_empty() {
                draw_txt(
                    &st.rt,
                    "No recent notifications",
                    D2D_RECT_F {
                        left: x0 + 14.0,
                        top: ry,
                        right: x0 + cw - 14.0,
                        bottom: ry + 48.0,
                    },
                    &st.fmt_body,
                    muted,
                );
            } else {
                for item in st.history.iter().take(7) {
                    let row_r = D2D_RECT_F {
                        left: x0 + 8.0,
                        top: ry,
                        right: x0 + cw - 8.0,
                        bottom: ry + 54.0,
                    };
                    if let Ok(b) = st.rt.CreateSolidColorBrush(&card_sub, None) {
                        st.rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row_r,
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            &b,
                        );
                    }
                    draw_notice_row(
                        &st.rt,
                        &st.fmt_title,
                        &st.fmt_body,
                        &st.fmt_meta,
                        &st.fmt_center,
                        item,
                        row_r.left + 8.0,
                        ry + 4.0,
                        cw - 32.0,
                        fg,
                        muted,
                    );
                    if let Some(ref tgt) = item.action_target {
                        st.hits.push(HitBox {
                            r: row_r,
                            action: HitAction::OpenTarget(tgt.clone()),
                        });
                    }
                    ry += 60.0;
                }
            }

            let btn = D2D_RECT_F {
                left: x0 + 10.0,
                top: y0 + ch - 38.0,
                right: x0 + cw - 10.0,
                bottom: y0 + ch - 10.0,
            };
            if let Ok(b) = st
                .rt
                .CreateSolidColorBrush(&color(0.16, 0.52, 0.98, 0.92), None)
            {
                st.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: btn,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    &b,
                );
            }
            draw_txt(
                &st.rt,
                "Open Windows Notifications (Win+N)",
                btn,
                &st.fmt_center,
                color(1.0, 1.0, 1.0, 1.0),
            );
            st.hits.push(HitBox {
                r: btn,
                action: HitAction::OpenWindowsNotifications,
            });
        }
    }

    let _ = st.rt.EndDraw(None, None);
    let dst_pt = POINT {
        x: st.win_x,
        y: st.win_y,
    };
    let src_pt = POINT { x: 0, y: 0 };
    let sz = SIZE {
        cx: phys_w,
        cy: phys_h,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = UpdateLayeredWindow(
        hwnd,
        None,
        Some(&dst_pt),
        Some(&sz),
        st.mem_dc,
        Some(&src_pt),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_notice_row(
    rt: &ID2D1DCRenderTarget,
    fmt_title: &IDWriteTextFormat,
    fmt_body: &IDWriteTextFormat,
    fmt_meta: &IDWriteTextFormat,
    fmt_center: &IDWriteTextFormat,
    item: &NoticeItem,
    x: f32,
    y: f32,
    w: f32,
    fg: D2D1_COLOR_F,
    muted: D2D1_COLOR_F,
) {
    let cx = x + 18.0;
    let cy = y + 25.0;
    if let Ok(b) = rt.CreateSolidColorBrush(&item.kind.accent(), None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 16.0,
                radiusY: 16.0,
            },
            &b,
        );
    }
    draw_txt(
        rt,
        item.kind.symbol(),
        D2D_RECT_F {
            left: cx - 16.0,
            top: cy - 16.0,
            right: cx + 16.0,
            bottom: cy + 16.0,
        },
        fmt_center,
        color(1.0, 1.0, 1.0, 1.0),
    );
    draw_txt(
        rt,
        &item.title,
        D2D_RECT_F {
            left: x + 44.0,
            top: y + 4.0,
            right: x + w - 58.0,
            bottom: y + 24.0,
        },
        fmt_title,
        fg,
    );
    draw_txt(
        rt,
        &item.time_label,
        D2D_RECT_F {
            left: x + w - 62.0,
            top: y + 4.0,
            right: x + w - 2.0,
            bottom: y + 24.0,
        },
        fmt_meta,
        muted,
    );
    draw_txt(
        rt,
        &item.body,
        D2D_RECT_F {
            left: x + 44.0,
            top: y + 24.0,
            right: x + w - 2.0,
            bottom: y + 46.0,
        },
        fmt_body,
        muted,
    );
}

unsafe fn release_notif_dib(st: &mut NotifState) {
    if !st.dib.0.is_null() {
        let _ = DeleteObject(st.dib);
        st.dib = HBITMAP(std::ptr::null_mut());
        st.dib_w = 0;
        st.dib_h = 0;
    }
}

unsafe extern "system" fn notif_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NotifState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        WM_TIMER if wparam.0 == TIMER_AUTO_HIDE => {
            let _ = KillTimer(hwnd, TIMER_AUTO_HIDE);
            if st.mode == ViewMode::Banner {
                let _ = ShowWindow(hwnd, SW_HIDE);
                release_notif_dib(st);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize && st.mode == ViewMode::Center {
                let _ = ShowWindow(hwnd, SW_HIDE);
                release_notif_dib(st);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == 0x1B => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            release_notif_dib(st);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            if let Some(hit) = st
                .hits
                .iter()
                .find(|h| x >= h.r.left && x <= h.r.right && y >= h.r.top && y <= h.r.bottom)
            {
                match hit.action.clone() {
                    HitAction::Dismiss => {
                        let _ = KillTimer(hwnd, TIMER_AUTO_HIDE);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    HitAction::ClearAll => {
                        st.history.clear();
                        st.unread = 0;
                        paint_notif(hwnd, st);
                    }
                    HitAction::OpenWindowsNotifications => {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        system_status::open_notifications();
                    }
                    HitAction::OpenTarget(tgt) => {
                        let _ = KillTimer(hwnd, TIMER_AUTO_HIDE);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        let _ = shortcut_resolver::launch_target(&tgt, "");
                    }
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_AUTO_HIDE);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !st.dib.0.is_null() {
                let _ = DeleteObject(st.dib);
            }
            if !st.mem_dc.0.is_null() {
                let _ = DeleteDC(st.mem_dc);
            }
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn make_fmt(
    dw: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) -> Option<IDWriteTextFormat> {
    let f = dw
        .CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )
        .or_else(|_| {
            dw.CreateTextFormat(
                w!("Segoe UI"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        })
        .ok()?;
    let _ = f.SetTextAlignment(align);
    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    Some(f)
}

unsafe fn draw_txt(
    rt: &ID2D1DCRenderTarget,
    text: &str,
    r: D2D_RECT_F,
    fmt: &IDWriteTextFormat,
    c: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawText(
            &wide,
            fmt,
            &r,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

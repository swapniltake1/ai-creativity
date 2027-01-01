use std::mem::size_of;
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
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetWindowLongPtrW, LoadCursorW, PostMessageW, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu,
    UpdateLayeredWindow, GWLP_USERDATA, HWND_BOTTOM, HWND_TOPMOST, IDC_ARROW, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNA,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, ULW_ALPHA, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_POPUP,
};

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo, WidgetStyle};
use crate::windows::system_status::{
    day_of_week, days_in_month, local_hms, local_ymd, SystemStatus,
};

pub const WM_MACDOCK_WIDGET_CMD: u32 = WM_APP + 110;
pub const WDG_CMD_NOTES: usize = 4001;
pub const WDG_CMD_FOCUS: usize = 4002;
pub const WDG_CMD_AWAKE: usize = 4003;
pub const WDG_CMD_SEARCH: usize = 4004;
pub const WDG_CMD_STYLE_NEXT: usize = 4010;
pub const WDG_CMD_TOGGLE_TOP: usize = 4011;
pub const WDG_CMD_RESET_POS: usize = 4012;
pub const WDG_CMD_HIDE: usize = 4013;
pub const WDG_CMD_MOVED: usize = 4020; // lparam packs (x as i16 | (y as i16 << 16))

const WIDGET_CLASS: PCWSTR = w!("MacDockWidgetWindow");
const SHADOW_PAD: f32 = 14.0;

#[derive(Clone)]
struct HitBtn {
    r: D2D_RECT_F,
    cmd: usize,
}

struct WidgetState {
    dock_hwnd: HWND,
    scale: f32,
    is_dark: bool,
    style: WidgetStyle,
    opacity: f32,
    accent_rgb: (f32, f32, f32),
    always_on_top: bool,
    keep_awake_on: bool,
    focus_secs: Option<u32>,
    clock_24h: bool,
    win_x: i32,
    win_y: i32,
    w_dip: f32,
    h_dip: f32,
    dragging: bool,
    drag_moved: bool,
    drag_offset_x: i32,
    drag_offset_y: i32,
    hits: Vec<HitBtn>,
    status: SystemStatus,
    last_paint_sig: u64,
    last_z_top: Option<bool>,
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_clock: IDWriteTextFormat,
    fmt_greet: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_right: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
}

/// Draggable macOS Sonoma/Sequoia-style Desktop Widget showing Live Clock, Greeting,
/// Mini Month Calendar, CPU/RAM/Battery Health Gauges, Uptime, and Quick Actions.
/// Sits gracefully on the desktop (`HWND_BOTTOM`) unless Always-on-Top is toggled.
pub struct DesktopWidget {
    hwnd: HWND,
    visible: bool,
}

impl DesktopWidget {
    pub fn new(dock_hwnd: HWND) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(widget_wndproc),
                hInstance: hinst.into(),
                lpszClassName: WIDGET_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                WIDGET_CLASS,
                w!("MacDock Widget"),
                WS_POPUP,
                0,
                0,
                100,
                100,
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

            let st = Box::new(WidgetState {
                dock_hwnd,
                scale: 1.0,
                is_dark: true,
                style: WidgetStyle::Full,
                opacity: 0.82,
                accent_rgb: (0.04, 0.52, 1.0),
                always_on_top: false,
                keep_awake_on: false,
                focus_secs: None,
                clock_24h: false,
                win_x: 0,
                win_y: 0,
                w_dip: 276.0,
                h_dip: 336.0,
                dragging: false,
                drag_moved: false,
                drag_offset_x: 0,
                drag_offset_y: 0,
                hits: Vec::new(),
                status: SystemStatus::capture(),
                last_paint_sig: 0,
                last_z_top: None,
                _d2d: d2d,
                _dw: dw.clone(),
                rt,
                fmt_clock: make_fmt(
                    &dw,
                    32.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_greet: make_fmt(
                    &dw,
                    11.5,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_label: make_fmt(
                    &dw,
                    11.0,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_small: make_fmt(
                    &dw,
                    10.2,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_right: make_fmt(
                    &dw,
                    10.2,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )?,
                fmt_center: make_fmt(
                    &dw,
                    10.6,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            Some(Self {
                hwnd,
                visible: false,
            })
        }
    }

    pub fn sync(
        &mut self,
        cfg: &DockConfig,
        monitor: &MonitorInfo,
        status: &SystemStatus,
        focus_secs: Option<u32>,
    ) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WidgetState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;

            if !cfg.show_desktop_widget || !cfg.visible {
                if self.visible {
                    self.visible = false;
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    if !st.dib.0.is_null() {
                        let _ = DeleteObject(st.dib);
                        st.dib = HBITMAP(std::ptr::null_mut());
                        st.dib_w = 0;
                        st.dib_h = 0;
                    }
                }
                return;
            }

            st.scale = monitor.scale_factor();
            st.is_dark = is_dark_theme(cfg.theme);
            st.style = cfg.widget_style;
            st.opacity = cfg.widget_opacity.clamp(0.35, 0.96);
            st.accent_rgb = cfg.accent_color.rgb();
            st.always_on_top = cfg.widget_always_on_top;
            st.keep_awake_on = cfg.keep_awake_enabled;
            st.focus_secs = focus_secs;
            st.clock_24h = cfg.clock_format_24h;
            st.status = status.clone();

            let (cw, ch) = widget_card_size(st.style);
            st.w_dip = cw + SHADOW_PAD * 2.0;
            st.h_dip = ch + SHADOW_PAD * 2.0;

            let phys_w = (st.w_dip * st.scale).ceil() as i32;
            let phys_h = (st.h_dip * st.scale).ceil() as i32;
            let def_x = monitor.bounds.right - phys_w + (SHADOW_PAD * st.scale) as i32
                - (22.0 * st.scale) as i32;
            let def_y = monitor.bounds.top
                + (if cfg.show_menu_bar
                    && cfg.taskbar_mode == crate::models::TaskbarMode::HideNative
                {
                    44.0
                } else {
                    20.0
                } * st.scale) as i32
                - (SHADOW_PAD * st.scale) as i32;

            st.win_x = cfg.widget_x.unwrap_or(def_x);
            st.win_y = cfg.widget_y.unwrap_or(def_y);
            // Keep safely inside monitor bounds after display disconnects/changes.
            st.win_x = st.win_x.clamp(
                monitor.bounds.left - 8,
                (monitor.bounds.right - 80).max(monitor.bounds.left),
            );
            st.win_y = st.win_y.clamp(
                monitor.bounds.top - 8,
                (monitor.bounds.bottom - phys_h.min(120)).max(monitor.bounds.top),
            );

            // Compute a lightweight signature of all visible fields so idle 2s ticks skip
            // D2D repaints, UpdateLayeredWindow, and SetWindowPos completely when nothing changed.
            let sig = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                st.is_dark.hash(&mut h);
                (st.style as u8).hash(&mut h);
                (st.opacity * 100.0).round().to_bits().hash(&mut h);
                st.accent_rgb.0.to_bits().hash(&mut h);
                st.accent_rgb.1.to_bits().hash(&mut h);
                st.accent_rgb.2.to_bits().hash(&mut h);
                st.keep_awake_on.hash(&mut h);
                st.focus_secs.hash(&mut h);
                st.clock_24h.hash(&mut h);
                st.status.time_text.hash(&mut h);
                st.status.date_text.hash(&mut h);
                st.status.cpu_percent.hash(&mut h);
                st.status.ram_percent.hash(&mut h);
                st.status.battery_percent.hash(&mut h);
                st.status.battery_charging.hash(&mut h);
                st.status.wifi_signal.hash(&mut h);
                st.status.uptime_text.hash(&mut h);
                st.win_x.hash(&mut h);
                st.win_y.hash(&mut h);
                phys_w.hash(&mut h);
                phys_h.hash(&mut h);
                h.finish()
            };

            if sig != st.last_paint_sig || !self.visible {
                st.last_paint_sig = sig;
                paint_widget(self.hwnd, st);
            }

            if st.last_z_top != Some(st.always_on_top) || !self.visible {
                st.last_z_top = Some(st.always_on_top);
                let z_order = if st.always_on_top {
                    HWND_TOPMOST
                } else {
                    HWND_BOTTOM
                };
                let _ = SetWindowPos(
                    self.hwnd,
                    z_order,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            if !self.visible {
                self.visible = true;
                let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            }
        }
    }
}

impl Drop for DesktopWidget {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn widget_card_size(style: WidgetStyle) -> (f32, f32) {
    match style {
        WidgetStyle::Full => (258.0, 342.0),
        WidgetStyle::Compact => (258.0, 178.0),
        WidgetStyle::Minimal => (232.0, 98.0),
    }
}

fn greeting_for_hour(hour: u32) -> &'static str {
    match hour {
        5..=11 => "GOOD MORNING",
        12..=16 => "GOOD AFTERNOON",
        17..=21 => "GOOD EVENING",
        _ => "GOOD NIGHT",
    }
}

fn month_short(m: u32) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

unsafe fn ensure_dib(st: &mut WidgetState, w: i32, h: i32) -> bool {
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
    if let Ok(hbm) = CreateDIBSection(st.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        SelectObject(st.mem_dc, hbm);
        st.dib = hbm;
        st.dib_w = w;
        st.dib_h = h;
        true
    } else {
        false
    }
}

unsafe fn paint_widget(hwnd: HWND, st: &mut WidgetState) {
    let phys_w = (st.w_dip * st.scale).ceil() as i32;
    let phys_h = (st.h_dip * st.scale).ceil() as i32;
    if !ensure_dib(st, phys_w, phys_h) {
        return;
    }
    st.rt.SetDpi(st.scale * 96.0, st.scale * 96.0);
    st.hits.clear();

    let rc = RECT {
        left: 0,
        top: 0,
        right: phys_w,
        bottom: phys_h,
    };
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    let x0 = SHADOW_PAD;
    let y0 = SHADOW_PAD;
    let (cw, ch) = widget_card_size(st.style);
    let (ar, ag, ab) = st.accent_rgb;
    let accent = color(ar, ag, ab, 1.0);

    let bg = if st.is_dark {
        color(0.11, 0.12, 0.16, st.opacity)
    } else {
        color(0.96, 0.97, 0.99, st.opacity)
    };
    let sub_bg = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.08)
    } else {
        color(0.0, 0.0, 0.0, 0.06)
    };
    let border = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.18)
    } else {
        color(0.0, 0.0, 0.0, 0.12)
    };
    let fg = if st.is_dark {
        color(0.97, 0.98, 1.0, 0.98)
    } else {
        color(0.09, 0.10, 0.13, 0.96)
    };
    let muted = if st.is_dark {
        color(0.72, 0.75, 0.82, 0.86)
    } else {
        color(0.38, 0.40, 0.46, 0.88)
    };

    st.rt.BeginDraw();
    st.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    // Soft macOS ambient drop shadow
    for i in (1..=4).rev() {
        let sp = i as f32 * 2.2;
        fill_rr(
            &st.rt,
            r(
                x0 - sp * 0.6,
                y0 + sp * 0.5,
                x0 + cw + sp * 0.6,
                y0 + ch + sp * 0.9,
            ),
            22.0 + sp * 0.4,
            color(
                0.0,
                0.0,
                0.0,
                (if st.is_dark { 0.12 } else { 0.06 }) * (1.0 - i as f32 / 5.0),
            ),
        );
    }

    let card = r(x0, y0, x0 + cw, y0 + ch);
    fill_rr(&st.rt, card, 20.0, bg);
    stroke_rr(&st.rt, card, 20.0, border, 1.0);

    // Header: Greeting + Big Clock + Date (present in ALL styles)
    let (hr, _, _) = local_hms();
    let (yr, mo, dy) = local_ymd();
    draw_txt(
        &st.rt,
        greeting_for_hour(hr),
        r(x0 + 18.0, y0 + 14.0, x0 + cw - 18.0, y0 + 30.0),
        &st.fmt_greet,
        accent,
    );

    let big_time = st.status.formatted_clock(st.clock_24h, false, false);
    draw_txt(
        &st.rt,
        &big_time,
        r(x0 + 16.0, y0 + 28.0, x0 + cw - 16.0, y0 + 68.0),
        &st.fmt_clock,
        fg,
    );

    let date_line = format!(
        "{} {} {}  ·  Up {}",
        dy,
        month_short(mo),
        yr,
        st.status.uptime_text
    );
    draw_txt(
        &st.rt,
        &date_line,
        r(x0 + 18.0, y0 + 68.0, x0 + cw - 18.0, y0 + 86.0),
        &st.fmt_small,
        muted,
    );

    if st.style != WidgetStyle::Minimal {
        // Subtle separator
        draw_line(&st.rt, x0 + 16.0, x0 + cw - 16.0, y0 + 92.0, border);

        // Live CPU / RAM / Battery progress bars
        let mut gy = y0 + 102.0;
        let gauge_w = cw - 36.0;
        draw_gauge(
            &st.rt,
            x0 + 18.0,
            gy,
            gauge_w,
            "CPU",
            &format!("{}%", st.status.cpu_percent),
            st.status.cpu_percent as f32 / 100.0,
            accent,
            sub_bg,
            fg,
            muted,
            &st.fmt_label,
            &st.fmt_right,
        );
        gy += 24.0;
        draw_gauge(
            &st.rt,
            x0 + 18.0,
            gy,
            gauge_w,
            "RAM",
            &format!(
                "{:.1}/{:.0}G",
                st.status.ram_used_gb, st.status.ram_total_gb
            ),
            st.status.ram_percent as f32 / 100.0,
            color(0.62, 0.38, 0.96, 1.0),
            sub_bg,
            fg,
            muted,
            &st.fmt_label,
            &st.fmt_right,
        );
        gy += 24.0;
        if let Some(pct) = st.status.battery_percent {
            let bc = if st.status.battery_charging {
                color(0.18, 0.78, 0.42, 1.0)
            } else if pct <= 20 {
                color(0.95, 0.28, 0.26, 1.0)
            } else {
                color(0.24, 0.76, 0.56, 1.0)
            };
            let blbl = if st.status.battery_charging {
                format!("{}% ⚡", pct)
            } else {
                format!("{}%", pct)
            };
            draw_gauge(
                &st.rt,
                x0 + 18.0,
                gy,
                gauge_w,
                "Battery",
                &blbl,
                pct as f32 / 100.0,
                bc,
                sub_bg,
                fg,
                muted,
                &st.fmt_label,
                &st.fmt_right,
            );
        } else {
            let wlbl = if st.status.wifi_connected {
                format!("Wi-Fi {}%", st.status.wifi_signal)
            } else {
                "Offline".to_string()
            };
            draw_gauge(
                &st.rt,
                x0 + 18.0,
                gy,
                gauge_w,
                "Network",
                &wlbl,
                st.status.wifi_signal as f32 / 100.0,
                accent,
                sub_bg,
                fg,
                muted,
                &st.fmt_label,
                &st.fmt_right,
            );
        }
    }

    if st.style == WidgetStyle::Full {
        // Mini Live Month Calendar
        let cal_y = y0 + 182.0;
        draw_line(&st.rt, x0 + 16.0, x0 + cw - 16.0, cal_y - 6.0, border);
        draw_txt(
            &st.rt,
            &format!("{} {}", month_short(mo), yr),
            r(x0 + 18.0, cal_y, x0 + cw - 18.0, cal_y + 18.0),
            &st.fmt_label,
            fg,
        );
        let cell_w = (cw - 32.0) / 7.0;
        let hdr = ["S", "M", "T", "W", "T", "F", "S"];
        for (i, d) in hdr.iter().enumerate() {
            let lx = x0 + 16.0 + i as f32 * cell_w;
            draw_txt(
                &st.rt,
                d,
                r(lx, cal_y + 18.0, lx + cell_w, cal_y + 32.0),
                &st.fmt_center,
                muted,
            );
        }
        let first_dow = day_of_week(yr, mo, 1);
        let total_days = days_in_month(yr, mo);
        for d in 1..=total_days {
            let slot = first_dow + (d - 1);
            let ci = slot % 7;
            let ri = slot / 7;
            if ri >= 6 {
                break;
            }
            let cx = x0 + 16.0 + ci as f32 * cell_w + cell_w * 0.5;
            let cy = cal_y + 40.0 + ri as f32 * 14.5;
            let today = d == dy;
            if today {
                if let Ok(ab) = st.rt.CreateSolidColorBrush(&accent, None) {
                    st.rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 7.4,
                            radiusY: 7.4,
                        },
                        &ab,
                    );
                }
            }
            draw_txt(
                &st.rt,
                &d.to_string(),
                r(cx - 10.0, cy - 8.0, cx + 10.0, cy + 8.0),
                &st.fmt_center,
                if today { color(1.0, 1.0, 1.0, 1.0) } else { fg },
            );
        }

        // Bottom 4 Quick Utility Buttons: Notes, Focus, Awake, Search
        let by = y0 + ch - 42.0;
        let bw = (cw - 32.0 - 15.0) / 4.0;
        let flbl = match st.focus_secs {
            Some(s) => format!("{:02}:{:02}", s / 60, s % 60),
            None => "Focus".to_string(),
        };
        let btns = [
            ("Notes", false, WDG_CMD_NOTES),
            (flbl.as_str(), st.focus_secs.is_some(), WDG_CMD_FOCUS),
            ("Awake", st.keep_awake_on, WDG_CMD_AWAKE),
            ("Search", false, WDG_CMD_SEARCH),
        ];
        for (i, (lbl, on, cmd)) in btns.into_iter().enumerate() {
            let bx = x0 + 16.0 + i as f32 * (bw + 5.0);
            let br = r(bx, by, bx + bw, by + 26.0);
            fill_rr(&st.rt, br, 8.0, if on { accent } else { sub_bg });
            draw_txt(
                &st.rt,
                lbl,
                br,
                &st.fmt_center,
                if on { color(1.0, 1.0, 1.0, 1.0) } else { fg },
            );
            st.hits.push(HitBtn { r: br, cmd });
        }
    }

    let _ = st.rt.EndDraw(None, None);
    let dst = POINT {
        x: st.win_x,
        y: st.win_y,
    };
    let src = POINT { x: 0, y: 0 };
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
        Some(&dst),
        Some(&sz),
        st.mem_dc,
        Some(&src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_gauge(
    rt: &ID2D1DCRenderTarget,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    val_txt: &str,
    frac: f32,
    fill_col: D2D1_COLOR_F,
    track_col: D2D1_COLOR_F,
    fg: D2D1_COLOR_F,
    muted: D2D1_COLOR_F,
    fmt_l: &IDWriteTextFormat,
    fmt_r: &IDWriteTextFormat,
) {
    draw_txt(rt, label, r(x, y, x + 76.0, y + 12.0), fmt_l, fg);
    draw_txt(rt, val_txt, r(x + 70.0, y, x + w, y + 12.0), fmt_r, muted);
    let tr = r(x, y + 14.0, x + w, y + 19.0);
    fill_rr(rt, tr, 2.5, track_col);
    let fw = (w * frac.clamp(0.03, 1.0)).max(6.0);
    fill_rr(rt, r(x, y + 14.0, x + fw, y + 19.0), 2.5, fill_col);
}

unsafe extern "system" fn widget_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WidgetState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_LBUTTONDOWN => {
            let lx = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let ly = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            if let Some(btn) = st
                .hits
                .iter()
                .find(|b| lx >= b.r.left && lx <= b.r.right && ly >= b.r.top && ly <= b.r.bottom)
            {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_WIDGET_CMD,
                    WPARAM(btn.cmd),
                    LPARAM(0),
                );
                return LRESULT(0);
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            st.dragging = true;
            st.drag_moved = false;
            st.drag_offset_x = pt.x - st.win_x;
            st.drag_offset_y = pt.y - st.win_y;
            SetCapture(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE if st.dragging => {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let nx = pt.x - st.drag_offset_x;
                let ny = pt.y - st.drag_offset_y;
                if (nx - st.win_x).abs() > 2 || (ny - st.win_y).abs() > 2 {
                    st.drag_moved = true;
                }
                st.win_x = nx;
                st.win_y = ny;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
                );
            }
            LRESULT(0)
        }
        WM_LBUTTONUP if st.dragging => {
            st.dragging = false;
            let _ = ReleaseCapture();
            if st.drag_moved {
                let packed =
                    ((st.win_y as i16 as u16 as isize) << 16) | (st.win_x as i16 as u16 as isize);
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_WIDGET_CMD,
                    WPARAM(WDG_CMD_MOVED),
                    LPARAM(packed),
                );
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            if let Ok(menu) = CreatePopupMenu() {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    WDG_CMD_STYLE_NEXT,
                    w!("Switch Widget Style (Full / Compact / Minimal)"),
                );
                let top_flags = if st.always_on_top {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                let _ = AppendMenuW(menu, top_flags, WDG_CMD_TOGGLE_TOP, w!("Always on Top"));
                let _ = AppendMenuW(menu, MF_STRING, WDG_CMD_RESET_POS, w!("Reset Position"));
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                let _ = AppendMenuW(menu, MF_STRING, WDG_CMD_HIDE, w!("Hide Desktop Widget"));
                let _ = SetForegroundWindow(hwnd);
                let cmd = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
                    pt.x,
                    pt.y,
                    0,
                    hwnd,
                    None,
                )
                .0 as usize;
                let _ = DestroyMenu(menu);
                if cmd != 0 {
                    let _ =
                        PostMessageW(st.dock_hwnd, WM_MACDOCK_WIDGET_CMD, WPARAM(cmd), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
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

unsafe fn fill_rr(rt: &ID2D1DCRenderTarget, rect: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: rad,
                radiusY: rad,
            },
            &b,
        );
    }
}

unsafe fn stroke_rr(rt: &ID2D1DCRenderTarget, rect: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F, w: f32) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: rad,
                radiusY: rad,
            },
            &b,
            w,
            None,
        );
    }
}

unsafe fn draw_line(rt: &ID2D1DCRenderTarget, x0: f32, x1: f32, y: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawLine(
            D2D_POINT_2F { x: x0, y },
            D2D_POINT_2F { x: x1, y },
            &b,
            0.9,
            None,
        );
    }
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

fn r(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

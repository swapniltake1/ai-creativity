use std::mem::size_of;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, PostMessageW,
    RegisterClassW, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow, GWLP_USERDATA, IDC_HAND,
    SW_HIDE, SW_SHOWNA, ULW_ALPHA, WM_APP, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::system_status::{self, SystemStatus};

pub const WM_MACDOCK_STATUS_MENU: u32 = WM_APP + 55;

const STATUS_CLASS: PCWSTR = w!("MacDockStatusPillWindow");
const SHADOW_PAD: f32 = 12.0;
const PILL_H: f32 = 42.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PillSection {
    Wifi,
    Volume,
    Battery,
    Clock,
    Menu,
}

/// Floating frosted-glass macOS-style System Status Pill displayed in the
/// bottom-right corner when Mode B hides the native Windows taskbar.
/// Shows real live Wi-Fi, Volume, Battery %, and Date/Time.
pub struct StatusTrayPill {
    hwnd: HWND,
    dock_hwnd: HWND,
    _d2d_factory: ID2D1Factory,
    _dwrite_factory: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_time: IDWriteTextFormat,
    fmt_date: IDWriteTextFormat,
    fmt_pct: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    current_dpi: f32,
    status: SystemStatus,
    visible: bool,
    width_dip: f32,
    sections: Vec<(f32, f32, PillSection)>,
}

struct PillCallbackCtx {
    dock_hwnd: HWND,
    hover_section: Option<PillSection>,
    sections: Vec<(f32, f32, PillSection)>,
    scale: f32,
    tracking_leave: bool,
}

impl StatusTrayPill {
    pub fn new(dock_hwnd: HWND) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(pill_wndproc),
                hInstance: hinst.into(),
                lpszClassName: STATUS_CLASS,
                hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                STATUS_CLASS,
                w!("MacDock Status"),
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            let ctx = Box::new(PillCallbackCtx {
                dock_hwnd,
                hover_section: None,
                sections: Vec::new(),
                scale: 1.0,
                tracking_leave: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);

            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: Default::default(),
            };
            let rt = d2d_factory.CreateDCRenderTarget(&props).ok()?;

            let fmt_time = make_fmt(&dwrite_factory, 11.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let fmt_date = make_fmt(&dwrite_factory, 9.8, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            let fmt_pct = make_fmt(&dwrite_factory, 10.2, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?;

            let mem_dc = CreateCompatibleDC(None);

            Some(Self {
                hwnd,
                dock_hwnd,
                _d2d_factory: d2d_factory,
                _dwrite_factory: dwrite_factory,
                rt,
                fmt_time,
                fmt_date,
                fmt_pct,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
                current_dpi: 96.0,
                status: SystemStatus::capture(),
                visible: false,
                width_dip: 220.0,
                sections: Vec::new(),
            })
        }
    }

    pub fn set_visible(&mut self, show: bool) {
        if self.visible == show {
            return;
        }
        self.visible = show;
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOWNA } else { SW_HIDE });
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn refresh_status_and_render(&mut self, cfg: &DockConfig, monitor: &MonitorInfo) {
        if !self.visible {
            return;
        }
        let next = SystemStatus::capture();
        self.status = next;
        self.render(cfg, monitor);
    }

    pub fn render(&mut self, cfg: &DockConfig, monitor: &MonitorInfo) {
        if !self.visible {
            return;
        }

        let has_battery = self.status.battery_percent.is_some();
        let pill_w: f32 = if has_battery { 238.0 } else { 184.0 };
        self.width_dip = pill_w;

        let surf_w_dip = pill_w + SHADOW_PAD * 2.0;
        let surf_h_dip = PILL_H + SHADOW_PAD * 2.0;

        let dpi_f = monitor.dpi_x.max(96) as f32;
        let scale = dpi_f / 96.0;
        let phys_w = (surf_w_dip * scale).ceil() as i32;
        let phys_h = (surf_h_dip * scale).ceil() as i32;

        if !self.ensure_surface(phys_w, phys_h) {
            return;
        }

        if (self.current_dpi - dpi_f).abs() > 0.5 {
            self.current_dpi = dpi_f;
            unsafe {
                self.rt.SetDpi(dpi_f, dpi_f);
            }
        }

        let is_dark = is_dark_theme(cfg.theme);
        let rc = RECT {
            left: 0,
            top: 0,
            right: phys_w,
            bottom: phys_h,
        };

        let mut sections = Vec::new();
        let px0 = SHADOW_PAD;
        let py0 = SHADOW_PAD;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: px0,
                top: py0,
                right: px0 + pill_w,
                bottom: py0 + PILL_H,
            },
            radiusX: 16.0,
            radiusY: 16.0,
        };

        let fg = if is_dark {
            color(0.95, 0.96, 0.98, 0.96)
        } else {
            color(0.11, 0.12, 0.15, 0.92)
        };
        let fg_muted = if is_dark {
            color(0.76, 0.78, 0.84, 0.82)
        } else {
            color(0.32, 0.34, 0.40, 0.82)
        };

        unsafe {
            let hover_section = {
                let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const PillCallbackCtx;
                if !ptr.is_null() { (*ptr).hover_section } else { None }
            };

            if self.rt.BindDC(self.mem_dc, &rc).is_err() {
                return;
            }
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

            // Soft drop shadow matching Dock shelf.
            let sh_base = if is_dark { 0.14 } else { 0.07 };
            for i in (1..=4).rev() {
                let sp = i as f32 * 1.9;
                let sh_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rr.rect.left - sp,
                        top: rr.rect.top - sp * 0.4 + i as f32,
                        right: rr.rect.right + sp,
                        bottom: rr.rect.bottom + sp * 0.7 + i as f32,
                    },
                    radiusX: 16.0 + sp,
                    radiusY: 16.0 + sp,
                };
                if let Ok(b) = self.rt.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, sh_base * (1.0 - i as f32 / 5.5)), None) {
                    self.rt.FillRoundedRectangle(&sh_rr, &b);
                }
            }

            // Frosted glass body.
            let alpha = cfg.transparency.clamp(0.25, 0.96);
            let bg = if is_dark {
                color(0.12, 0.13, 0.16, alpha * 0.94)
            } else {
                color(0.95, 0.96, 0.98, alpha * 0.92)
            };
            if let Ok(b) = self.rt.CreateSolidColorBrush(&bg, None) {
                self.rt.FillRoundedRectangle(&rr, &b);
            }

            // Smooth vertical sheen matching Dock shelf.
            let stops = if is_dark {
                [
                    D2D1_GRADIENT_STOP { position: 0.0, color: color(1.0, 1.0, 1.0, 0.11) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: color(0.0, 0.0, 0.0, 0.08) },
                ]
            } else {
                [
                    D2D1_GRADIENT_STOP { position: 0.0, color: color(1.0, 1.0, 1.0, 0.36) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: color(0.0, 0.0, 0.0, 0.04) },
                ]
            };
            if let Ok(sc) = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: rr.rect.left, y: rr.rect.top },
                    endPoint: D2D_POINT_2F { x: rr.rect.left, y: rr.rect.bottom },
                };
                if let Ok(gb) = self.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                    self.rt.FillRoundedRectangle(&rr, &gb);
                }
            }

            let border_col = if is_dark {
                color(1.0, 1.0, 1.0, 0.20)
            } else {
                color(0.0, 0.0, 0.0, 0.13)
            };
            if let Ok(bd) = self.rt.CreateSolidColorBrush(&border_col, None) {
                self.rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
            }

            let cy = py0 + PILL_H * 0.5;
            let mut x = px0 + 10.0;

            // 1. Wi-Fi icon
            let wifi_w = 28.0;
            if hover_section == Some(PillSection::Wifi) {
                self.draw_hover_pill(x, py0 + 6.0, wifi_w, PILL_H - 12.0, is_dark);
            }
            self.draw_wifi_icon(x + wifi_w * 0.5, cy, fg, fg_muted);
            sections.push((x, x + wifi_w, PillSection::Wifi));
            x += wifi_w + 4.0;

            // 2. Volume icon
            let vol_w = 28.0;
            if hover_section == Some(PillSection::Volume) {
                self.draw_hover_pill(x, py0 + 6.0, vol_w, PILL_H - 12.0, is_dark);
            }
            self.draw_volume_icon(x + vol_w * 0.5, cy, fg, fg_muted);
            sections.push((x, x + vol_w, PillSection::Volume));
            x += vol_w + 4.0;

            // 3. Battery icon + %
            if let Some(pct) = self.status.battery_percent {
                let bat_w = 50.0;
                if hover_section == Some(PillSection::Battery) {
                    self.draw_hover_pill(x, py0 + 6.0, bat_w, PILL_H - 12.0, is_dark);
                }
                self.draw_battery_icon(x + 2.0, cy, pct, self.status.battery_charging, fg, is_dark);
                sections.push((x, x + bat_w, PillSection::Battery));
                x += bat_w + 4.0;
            }

            // Thin divider before clock
            if let Ok(div) = self.rt.CreateSolidColorBrush(&border_col, None) {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: x + 1.0, y: py0 + 10.0 },
                    D2D_POINT_2F { x: x + 1.0, y: py0 + PILL_H - 10.0 },
                    &div,
                    1.0,
                    None,
                );
            }
            x += 7.0;

            // 4. Date & Time
            let clk_w = 68.0;
            if hover_section == Some(PillSection::Clock) {
                self.draw_hover_pill(x - 2.0, py0 + 5.0, clk_w + 4.0, PILL_H - 10.0, is_dark);
            }
            draw_str(
                &self.rt,
                &self.status.time_text,
                D2D_RECT_F {
                    left: x,
                    top: py0 + 4.0,
                    right: x + clk_w,
                    bottom: py0 + 23.0,
                },
                &self.fmt_time,
                fg,
            );
            draw_str(
                &self.rt,
                &self.status.date_text,
                D2D_RECT_F {
                    left: x,
                    top: py0 + 20.0,
                    right: x + clk_w,
                    bottom: py0 + 37.0,
                },
                &self.fmt_date,
                fg_muted,
            );
            sections.push((x, x + clk_w, PillSection::Clock));
            x += clk_w + 6.0;

            // 5. MacDock / Taskbar menu chevron button
            let menu_w = 24.0;
            if hover_section == Some(PillSection::Menu) {
                self.draw_hover_pill(x, py0 + 6.0, menu_w, PILL_H - 12.0, is_dark);
            }
            self.draw_chevron_icon(x + menu_w * 0.5, cy, fg);
            sections.push((x, x + menu_w, PillSection::Menu));

            let _ = self.rt.EndDraw(None, None);

            // Sync hit regions into window callback state.
            self.sections = sections.clone();
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PillCallbackCtx;
            if !ptr.is_null() {
                (*ptr).sections = sections;
                (*ptr).scale = scale;
                (*ptr).dock_hwnd = self.dock_hwnd;
            }

            let margin_px = (cfg.screen_margin.max(8.0) * scale) as i32;
            let shadow_px = (SHADOW_PAD * scale) as i32;
            let win_x = monitor.bounds.right - phys_w + shadow_px - margin_px;
            let win_y = monitor.bounds.bottom - phys_h + shadow_px - margin_px;

            let dst_pt = POINT { x: win_x, y: win_y };
            let src_pt = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: phys_w, cy: phys_h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst_pt),
                Some(&sz),
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    unsafe fn draw_hover_pill(&self, x: f32, y: f32, w: f32, h: f32, is_dark: bool) {
        let c = if is_dark {
            color(1.0, 1.0, 1.0, 0.14)
        } else {
            color(0.0, 0.0, 0.0, 0.08)
        };
        if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                },
                &b,
            );
        }
    }

    unsafe fn draw_wifi_icon(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F, muted: D2D1_COLOR_F) {
        let connected = self.status.wifi_connected;
        let sig = self.status.wifi_signal;
        let active_bars = if !connected {
            0
        } else if sig >= 70 {
            3
        } else if sig >= 35 {
            2
        } else {
            1
        };

        let dot_col = if connected { fg } else { muted };
        if let Ok(b) = self.rt.CreateSolidColorBrush(&dot_col, None) {
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy + 5.5 },
                    radiusX: 1.8,
                    radiusY: 1.8,
                },
                &b,
            );
        }

        // Draw 3 clean rising Wi-Fi signal arcs approximated by small crisp polylines.
        let radii = [5.2_f32, 8.6, 12.0];
        for (idx, &rad) in radii.iter().enumerate() {
            let bar_col = if idx < active_bars { fg } else { muted };
            if let Ok(b) = self.rt.CreateSolidColorBrush(&bar_col, None) {
                let segs = 6;
                let a0 = -std::f32::consts::FRAC_PI_4 - 0.12;
                let a1 = -3.0 * std::f32::consts::FRAC_PI_4 + 0.12;
                for s in 0..segs {
                    let t0 = s as f32 / segs as f32;
                    let t1 = (s + 1) as f32 / segs as f32;
                    let ang0 = a1 + (a0 - a1) * t0;
                    let ang1 = a1 + (a0 - a1) * t1;
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: cx + ang0.cos() * rad,
                            y: cy + 5.8 + ang0.sin() * rad,
                        },
                        D2D_POINT_2F {
                            x: cx + ang1.cos() * rad,
                            y: cy + 5.8 + ang1.sin() * rad,
                        },
                        &b,
                        1.5,
                        None,
                    );
                }
            }
        }
        if !connected {
            if let Ok(rb) = self.rt.CreateSolidColorBrush(&color(0.92, 0.28, 0.28, 0.95), None) {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: cx - 7.0, y: cy + 6.5 },
                    D2D_POINT_2F { x: cx + 7.0, y: cy - 6.5 },
                    &rb,
                    1.6,
                    None,
                );
            }
        }
    }

    unsafe fn draw_volume_icon(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F, muted: D2D1_COLOR_F) {
        let is_muted = self.status.volume_muted || self.status.volume_percent == Some(0);
        let c = if is_muted { muted } else { fg };
        if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
            // Speaker body + cone.
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: cx - 7.5,
                    top: cy - 3.0,
                    right: cx - 3.5,
                    bottom: cy + 3.0,
                },
                &b,
            );
            self.rt.DrawLine(D2D_POINT_2F { x: cx - 4.0, y: cy - 2.6 }, D2D_POINT_2F { x: cx - 0.3, y: cy - 6.2 }, &b, 1.7, None);
            self.rt.DrawLine(D2D_POINT_2F { x: cx - 4.0, y: cy + 2.6 }, D2D_POINT_2F { x: cx - 0.3, y: cy + 6.2 }, &b, 1.7, None);
            self.rt.DrawLine(D2D_POINT_2F { x: cx - 0.3, y: cy - 6.2 }, D2D_POINT_2F { x: cx - 0.3, y: cy + 6.2 }, &b, 1.7, None);

            if is_muted {
                if let Ok(rb) = self.rt.CreateSolidColorBrush(&color(0.92, 0.28, 0.28, 0.95), None) {
                    self.rt.DrawLine(D2D_POINT_2F { x: cx + 2.5, y: cy - 3.2 }, D2D_POINT_2F { x: cx + 7.5, y: cy + 3.2 }, &rb, 1.5, None);
                    self.rt.DrawLine(D2D_POINT_2F { x: cx + 7.5, y: cy - 3.2 }, D2D_POINT_2F { x: cx + 2.5, y: cy + 3.2 }, &rb, 1.5, None);
                }
            } else {
                let pct = self.status.volume_percent.unwrap_or(50);
                self.rt.DrawLine(D2D_POINT_2F { x: cx + 3.0, y: cy - 2.5 }, D2D_POINT_2F { x: cx + 3.0, y: cy + 2.5 }, &b, 1.5, None);
                if pct >= 40 {
                    self.rt.DrawLine(D2D_POINT_2F { x: cx + 6.0, y: cy - 4.8 }, D2D_POINT_2F { x: cx + 6.0, y: cy + 4.8 }, &b, 1.5, None);
                }
            }
        }
    }

    unsafe fn draw_battery_icon(&self, x: f32, cy: f32, pct: u32, charging: bool, fg: D2D1_COLOR_F, is_dark: bool) {
        let bw = 20.0;
        let bh = 11.0;
        let bx = x;
        let by = cy - bh * 0.5;
        let outline_col = if is_dark {
            color(1.0, 1.0, 1.0, 0.65)
        } else {
            color(0.15, 0.16, 0.20, 0.65)
        };
        if let Ok(ob) = self.rt.CreateSolidColorBrush(&outline_col, None) {
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + bw,
                        bottom: by + bh,
                    },
                    radiusX: 2.6,
                    radiusY: 2.6,
                },
                &ob,
                1.1,
                None,
            );
            // Terminal nub
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: bx + bw + 1.0,
                    top: cy - 2.4,
                    right: bx + bw + 2.6,
                    bottom: cy + 2.4,
                },
                &ob,
            );
        }

        let fill_col = if charging {
            color(0.18, 0.78, 0.42, 0.96)
        } else if pct <= 20 {
            color(0.95, 0.28, 0.26, 0.96)
        } else if is_dark {
            color(0.94, 0.96, 0.99, 0.92)
        } else {
            color(0.16, 0.18, 0.22, 0.88)
        };
        let fill_w = ((bw - 3.6) * (pct as f32 / 100.0)).max(2.0);
        if let Ok(fb) = self.rt.CreateSolidColorBrush(&fill_col, None) {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bx + 1.8,
                        top: by + 1.8,
                        right: bx + 1.8 + fill_w,
                        bottom: by + bh - 1.8,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                &fb,
            );
        }

        let label = if charging {
            format!("{}%", pct)
        } else {
            format!("{}%", pct)
        };
        draw_str(
            &self.rt,
            &label,
            D2D_RECT_F {
                left: bx + bw + 3.0,
                top: cy - 9.0,
                right: bx + bw + 31.0,
                bottom: cy + 9.0,
            },
            &self.fmt_pct,
            fg,
        );
    }

    unsafe fn draw_chevron_icon(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F) {
        if let Ok(b) = self.rt.CreateSolidColorBrush(&fg, None) {
            self.rt.DrawLine(D2D_POINT_2F { x: cx - 4.2, y: cy + 2.0 }, D2D_POINT_2F { x: cx, y: cy - 2.4 }, &b, 1.6, None);
            self.rt.DrawLine(D2D_POINT_2F { x: cx, y: cy - 2.4 }, D2D_POINT_2F { x: cx + 4.2, y: cy + 2.0 }, &b, 1.6, None);
        }
    }

    fn ensure_surface(&mut self, phys_w: i32, phys_h: i32) -> bool {
        let w = phys_w.max(1);
        let h = phys_h.max(1);
        if self.dib_w == w && self.dib_h == h && !self.dib.0.is_null() {
            return true;
        }
        unsafe {
            if !self.dib.0.is_null() {
                let _ = DeleteObject(self.dib);
                self.dib = HBITMAP(std::ptr::null_mut());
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
            if let Ok(hbm) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                SelectObject(self.mem_dc, hbm);
                self.dib = hbm;
                self.dib_w = w;
                self.dib_h = h;
                true
            } else {
                false
            }
        }
    }
}

impl Drop for StatusTrayPill {
    fn drop(&mut self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PillCallbackCtx;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            let _ = DestroyWindow(self.hwnd);
            if !self.dib.0.is_null() {
                let _ = DeleteObject(self.dib);
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

unsafe extern "system" fn pill_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PillCallbackCtx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctx = &mut *ptr;

    match msg {
        WM_MOUSEMOVE => {
            if !ctx.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    ctx.tracking_leave = true;
                }
            }
            let x = (lparam.0 as i16) as f32 / ctx.scale.max(1.0);
            let next = ctx
                .sections
                .iter()
                .find(|(l, r, _)| x >= *l && x <= *r)
                .map(|(_, _, s)| *s);
            if next != ctx.hover_section {
                ctx.hover_section = next;
                let _ = PostMessageW(ctx.dock_hwnd, WM_MACDOCK_STATUS_MENU, WPARAM(99), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ctx.tracking_leave = false;
            ctx.hover_section = None;
            let _ = PostMessageW(ctx.dock_hwnd, WM_MACDOCK_STATUS_MENU, WPARAM(99), LPARAM(0));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / ctx.scale.max(1.0);
            if let Some((_, _, sec)) = ctx.sections.iter().find(|(l, r, _)| x >= *l && x <= *r) {
                match sec {
                    PillSection::Wifi | PillSection::Volume | PillSection::Battery => {
                        system_status::open_quick_settings();
                    }
                    PillSection::Clock => {
                        system_status::open_notifications();
                    }
                    PillSection::Menu => {
                        let _ = PostMessageW(ctx.dock_hwnd, WM_MACDOCK_STATUS_MENU, WPARAM(1), LPARAM(0));
                    }
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let _ = PostMessageW(ctx.dock_hwnd, WM_MACDOCK_STATUS_MENU, WPARAM(1), LPARAM(0));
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
    Some(f)
}

unsafe fn draw_str(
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

use std::mem::size_of;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::dock::application_icons::{fallback_badge_color, ApplicationIconCache};
use crate::dock::magnification::{BarAction, DockLayout};
use crate::models::{DockConfig, DockItem, DockPosition, DotStyle, IconStyle, ThemeMode};
use crate::windows::system_status::SystemStatus;

use std::sync::atomic::{AtomicBool, Ordering};
static TRASH_NONEMPTY: AtomicBool = AtomicBool::new(false);
static FOCUS_HIDE_BADGES: AtomicBool = AtomicBool::new(false);

pub fn set_trash_nonempty(nonempty: bool) {
    TRASH_NONEMPTY.store(nonempty, Ordering::Relaxed);
}

pub fn set_focus_hide_badges(hide: bool) {
    FOCUS_HIDE_BADGES.store(hide, Ordering::Relaxed);
}

/// Direct2D + DirectWrite premultiplied ARGB layered renderer for the Dock shelf.
pub struct DockRenderer {
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    tooltip_format: IDWriteTextFormat,
    badge_format: IDWriteTextFormat,
    status_time_format: IDWriteTextFormat,
    status_date_format: IDWriteTextFormat,
    status_pct_format: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    current_dpi: f32,
    pub icons: ApplicationIconCache,
}

impl DockRenderer {
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: Creating single-threaded D2D and shared DirectWrite factories.
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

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
            let rt = d2d_factory.CreateDCRenderTarget(&props)?;

            let tooltip_format = dwrite_factory
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    12.5,
                    w!("en-us"),
                )
                .or_else(|_| {
                    dwrite_factory.CreateTextFormat(
                        w!("Segoe UI"),
                        None,
                        DWRITE_FONT_WEIGHT_MEDIUM,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        12.5,
                        w!("en-us"),
                    )
                })?;
            let _ = tooltip_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = tooltip_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let badge_format = dwrite_factory.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                20.0,
                w!("en-us"),
            )?;
            let _ = badge_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = badge_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let status_time_format = dwrite_factory
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    12.0,
                    w!("en-us"),
                )
                .or_else(|_| {
                    dwrite_factory.CreateTextFormat(
                        w!("Segoe UI"),
                        None,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        12.0,
                        w!("en-us"),
                    )
                })?;
            let _ = status_time_format.SetTextAlignment(
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
            let _ = status_time_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let status_date_format = dwrite_factory
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    10.0,
                    w!("en-us"),
                )
                .or_else(|_| {
                    dwrite_factory.CreateTextFormat(
                        w!("Segoe UI"),
                        None,
                        DWRITE_FONT_WEIGHT_MEDIUM,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        10.0,
                        w!("en-us"),
                    )
                })?;
            let _ = status_date_format.SetTextAlignment(
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
            let _ = status_date_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let status_pct_format = dwrite_factory
                .CreateTextFormat(
                    w!("Segoe UI Variable Text"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    10.5,
                    w!("en-us"),
                )
                .or_else(|_| {
                    dwrite_factory.CreateTextFormat(
                        w!("Segoe UI"),
                        None,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        10.5,
                        w!("en-us"),
                    )
                })?;
            let _ = status_pct_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = status_pct_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let mem_dc = CreateCompatibleDC(None);

            Ok(Self {
                d2d_factory,
                dwrite_factory,
                rt,
                tooltip_format,
                badge_format,
                status_time_format,
                status_date_format,
                status_pct_format,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
                current_dpi: 96.0,
                icons: ApplicationIconCache::new(),
            })
        }
    }

    pub fn d2d_factory(&self) -> &ID2D1Factory {
        &self.d2d_factory
    }

    pub fn dwrite_factory(&self) -> &IDWriteFactory {
        &self.dwrite_factory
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
                    biHeight: -h, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let hbm = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0);
            if let Ok(bitmap) = hbm {
                SelectObject(self.mem_dc, bitmap);
                self.dib = bitmap;
                self.dib_w = w;
                self.dib_h = h;
                true
            } else {
                false
            }
        }
    }

    /// Renders a complete Dock frame onto the layered window at `(win_x, win_y)`
    /// in physical screen coordinates.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        hwnd: HWND,
        win_x: i32,
        win_y: i32,
        dpi: u32,
        config: &DockConfig,
        items: &[DockItem],
        layout: &DockLayout,
        hovered_index: Option<usize>,
        hovered_bar_action: Option<BarAction>,
        status: &SystemStatus,
    ) {
        let dpi_f = dpi.max(96) as f32;
        let scale = dpi_f / 96.0;
        let phys_w = (layout.surface_width * scale).ceil() as i32;
        let phys_h = (layout.surface_height * scale).ceil() as i32;

        if !self.ensure_surface(phys_w, phys_h) {
            return;
        }

        if (self.current_dpi - dpi_f).abs() > 0.5 {
            self.current_dpi = dpi_f;
            unsafe {
                self.rt.SetDpi(dpi_f, dpi_f);
            }
        }

        let is_dark = is_dark_theme(config.theme);
        let rc = RECT {
            left: 0,
            top: 0,
            right: phys_w,
            bottom: phys_h,
        };

        unsafe {
            if self.rt.BindDC(self.mem_dc, &rc).is_err() {
                return;
            }
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

            if layout.full_width_bar {
                self.draw_full_width_bar(layout, config, is_dark);
                self.draw_bar_controls(
                    layout,
                    status,
                    hovered_bar_action,
                    is_dark,
                    config.show_status_tray,
                );
            } else {
                self.draw_shadow(layout, is_dark);
            }
            self.draw_glass_capsule(layout, config, is_dark);
            self.draw_separators(layout, config, is_dark);
            self.draw_icons(items, layout, config, hovered_index, is_dark);
            if config.show_tooltips {
                if let Some(idx) = hovered_index {
                    if let (Some(item), Some(slot)) = (
                        items.get(idx),
                        layout.slots.iter().find(|s| s.item_index == idx),
                    ) {
                        self.draw_tooltip(item, slot, config.position, is_dark);
                    }
                }
            }

            if self.rt.EndDraw(None, None).is_err() {
                self.icons.drop_bitmaps();
                return;
            }

            // Push premultiplied ARGB surface atomically to the DWM compositor.
            let dst_pt = POINT { x: win_x, y: win_y };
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
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    unsafe fn draw_full_width_bar(&self, layout: &DockLayout, config: &DockConfig, is_dark: bool) {
        let bar_rect = D2D_RECT_F {
            left: 0.0,
            top: layout.bar_top_y,
            right: layout.surface_width,
            bottom: layout.surface_height,
        };
        let opacity = (config.transparency.clamp(0.45, 0.98) * 0.98).max(0.82);
        let base_col = if is_dark {
            color(0.09, 0.10, 0.12, opacity)
        } else {
            color(0.94, 0.95, 0.97, opacity)
        };
        if let Ok(bg) = self.rt.CreateSolidColorBrush(&base_col, None) {
            self.rt.FillRectangle(&bar_rect, &bg);
        }

        // Subtle Liquid Glass gradient across the full-width shelf.
        let stops = if is_dark {
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color(1.0, 1.0, 1.0, 0.08),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.5,
                    color: color(1.0, 1.0, 1.0, 0.02),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color(0.0, 0.0, 0.0, 0.10),
                },
            ]
        } else {
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color(1.0, 1.0, 1.0, 0.45),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.5,
                    color: color(1.0, 1.0, 1.0, 0.10),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color(0.0, 0.0, 0.0, 0.03),
                },
            ]
        };
        if let Ok(sc) =
            self.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: 0.0,
                    y: bar_rect.top,
                },
                endPoint: D2D_POINT_2F {
                    x: 0.0,
                    y: bar_rect.bottom,
                },
            };
            if let Ok(gb) = self.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                self.rt.FillRectangle(&bar_rect, &gb);
            }
        }

        // Crisp 1px top hairline divider separating maximized windows cleanly from MacDock bar.
        let border_col = if is_dark {
            color(1.0, 1.0, 1.0, 0.14)
        } else {
            color(0.0, 0.0, 0.0, 0.10)
        };
        if let Ok(bd) = self.rt.CreateSolidColorBrush(&border_col, None) {
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: 0.0,
                    y: layout.bar_top_y + 0.5,
                },
                D2D_POINT_2F {
                    x: layout.surface_width,
                    y: layout.bar_top_y + 0.5,
                },
                &bd,
                1.0,
                None,
            );
        }

        // Subtle shadow directly beneath the centered macOS Dock capsule inside the bar.
        let sh_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: layout.capsule_x - 3.0,
                top: layout.capsule_y - 1.0,
                right: layout.capsule_x + layout.capsule_w + 3.0,
                bottom: layout.capsule_y + layout.capsule_h + 2.5,
            },
            radiusX: layout.corner_radius + 3.0,
            radiusY: layout.corner_radius + 3.0,
        };
        if let Ok(sh) = self.rt.CreateSolidColorBrush(
            &color(0.0, 0.0, 0.0, if is_dark { 0.22 } else { 0.07 }),
            None,
        ) {
            self.rt.FillRoundedRectangle(&sh_rr, &sh);
        }
    }

    unsafe fn draw_bar_controls(
        &self,
        layout: &DockLayout,
        status: &SystemStatus,
        hovered: Option<BarAction>,
        is_dark: bool,
        show_status: bool,
    ) {
        let fg = if is_dark {
            color(0.95, 0.96, 0.99, 0.95)
        } else {
            color(0.11, 0.12, 0.15, 0.90)
        };
        let fg_muted = if is_dark {
            color(0.76, 0.78, 0.84, 0.72)
        } else {
            color(0.35, 0.37, 0.43, 0.72)
        };
        let hover_col = if is_dark {
            color(1.0, 1.0, 1.0, 0.13)
        } else {
            color(0.0, 0.0, 0.0, 0.07)
        };

        for z in &layout.bar_zones {
            let is_right_status = matches!(
                z.action,
                BarAction::QuickSettings | BarAction::Notifications
            );
            if is_right_status && !show_status {
                continue;
            }

            if hovered == Some(z.action) {
                if let Ok(hb) = self.rt.CreateSolidColorBrush(&hover_col, None) {
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: z.x,
                                top: z.y,
                                right: z.x + z.w,
                                bottom: z.y + z.h,
                            },
                            radiusX: 10.0,
                            radiusY: 10.0,
                        },
                        &hb,
                    );
                }
            }

            let cx = z.x + z.w * 0.5;
            let cy = z.y + z.h * 0.5;

            match z.action {
                BarAction::Launchpad => {
                    // Colorful macOS Launchpad 3x3 rounded dot grid -> opens Start Menu.
                    const DOTS: [(f32, f32, (f32, f32, f32)); 9] = [
                        (-6.5, -6.5, (0.98, 0.36, 0.34)),
                        (0.0, -6.5, (0.98, 0.64, 0.18)),
                        (6.5, -6.5, (0.28, 0.80, 0.46)),
                        (-6.5, 0.0, (0.20, 0.74, 0.96)),
                        (0.0, 0.0, (0.20, 0.52, 0.98)),
                        (6.5, 0.0, (0.64, 0.42, 0.94)),
                        (-6.5, 6.5, (0.96, 0.42, 0.68)),
                        (0.0, 6.5, (0.38, 0.84, 0.76)),
                        (6.5, 6.5, (0.58, 0.64, 0.74)),
                    ];
                    for (dx, dy, (r, g, b)) in DOTS {
                        if let Ok(db) = self.rt.CreateSolidColorBrush(&color(r, g, b, 0.96), None) {
                            self.rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: cx + dx - 2.3,
                                        top: cy + dy - 2.3,
                                        right: cx + dx + 2.3,
                                        bottom: cy + dy + 2.3,
                                    },
                                    radiusX: 1.4,
                                    radiusY: 1.4,
                                },
                                &db,
                            );
                        }
                    }
                }
                BarAction::Search => {
                    // Crisp Spotlight magnifying glass icon.
                    if let Ok(sb) = self.rt.CreateSolidColorBrush(&fg, None) {
                        let ring = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: cx - 1.8,
                                y: cy - 1.8,
                            },
                            radiusX: 6.2,
                            radiusY: 6.2,
                        };
                        self.rt.DrawEllipse(&ring, &sb, 1.75, None);
                        self.rt.DrawLine(
                            D2D_POINT_2F {
                                x: cx + 2.8,
                                y: cy + 2.8,
                            },
                            D2D_POINT_2F {
                                x: cx + 7.2,
                                y: cy + 7.2,
                            },
                            &sb,
                            1.85,
                            None,
                        );
                    }
                }
                BarAction::QuickSettings => {
                    // Wi-Fi + Volume + Battery strip.
                    let wifi_cx = z.x + 19.0;
                    self.draw_status_wifi(
                        wifi_cx,
                        cy,
                        status.wifi_connected,
                        status.wifi_signal,
                        fg,
                        fg_muted,
                    );
                    let vol_cx = z.x + 48.0;
                    self.draw_status_volume(
                        vol_cx,
                        cy,
                        status.volume_percent,
                        status.volume_muted,
                        fg,
                        fg_muted,
                    );
                    if let Some(pct) = status.battery_percent {
                        self.draw_status_battery(
                            z.x + 68.0,
                            cy,
                            pct,
                            status.battery_charging,
                            fg,
                            is_dark,
                        );
                    }
                }
                BarAction::Notifications => {
                    let wide_t: Vec<u16> = status.time_text.encode_utf16().collect();
                    let wide_d: Vec<u16> = status.date_text.encode_utf16().collect();
                    if let Ok(tb) = self.rt.CreateSolidColorBrush(&fg, None) {
                        self.rt.DrawText(
                            &wide_t,
                            &self.status_time_format,
                            &D2D_RECT_F {
                                left: z.x,
                                top: z.y + 1.0,
                                right: z.x + z.w - 4.0,
                                bottom: z.y + z.h * 0.56,
                            },
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    if let Ok(db) = self.rt.CreateSolidColorBrush(&fg_muted, None) {
                        self.rt.DrawText(
                            &wide_d,
                            &self.status_date_format,
                            &D2D_RECT_F {
                                left: z.x,
                                top: z.y + z.h * 0.44,
                                right: z.x + z.w - 4.0,
                                bottom: z.y + z.h - 1.0,
                            },
                            &db,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                BarAction::TrayMenu => {
                    if let Ok(cb) = self.rt.CreateSolidColorBrush(&fg, None) {
                        self.rt.DrawLine(
                            D2D_POINT_2F {
                                x: cx - 4.2,
                                y: cy + 2.0,
                            },
                            D2D_POINT_2F { x: cx, y: cy - 2.4 },
                            &cb,
                            1.65,
                            None,
                        );
                        self.rt.DrawLine(
                            D2D_POINT_2F { x: cx, y: cy - 2.4 },
                            D2D_POINT_2F {
                                x: cx + 4.2,
                                y: cy + 2.0,
                            },
                            &cb,
                            1.65,
                            None,
                        );
                    }
                }
            }
        }
    }

    unsafe fn draw_status_wifi(
        &self,
        cx: f32,
        cy: f32,
        connected: bool,
        sig: u32,
        fg: D2D1_COLOR_F,
        muted: D2D1_COLOR_F,
    ) {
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
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy + 5.5 },
                    radiusX: 1.8,
                    radiusY: 1.8,
                },
                &b,
            );
        }
        for (idx, &rad) in [5.0_f32, 8.2, 11.4].iter().enumerate() {
            let bc = if idx < active_bars { fg } else { muted };
            if let Ok(b) = self.rt.CreateSolidColorBrush(&bc, None) {
                let segs = 6;
                let a0 = -std::f32::consts::FRAC_PI_4 - 0.12;
                let a1 = -3.0 * std::f32::consts::FRAC_PI_4 + 0.12;
                for s in 0..segs {
                    let ang0 = a1 + (a0 - a1) * (s as f32 / segs as f32);
                    let ang1 = a1 + (a0 - a1) * ((s + 1) as f32 / segs as f32);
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
                        1.45,
                        None,
                    );
                }
            }
        }
    }

    unsafe fn draw_status_volume(
        &self,
        cx: f32,
        cy: f32,
        level: Option<u32>,
        muted_flag: bool,
        fg: D2D1_COLOR_F,
        muted: D2D1_COLOR_F,
    ) {
        let is_muted = muted_flag || level == Some(0);
        let c = if is_muted { muted } else { fg };
        if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: cx - 7.5,
                    top: cy - 3.0,
                    right: cx - 3.5,
                    bottom: cy + 3.0,
                },
                &b,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - 4.0,
                    y: cy - 2.6,
                },
                D2D_POINT_2F {
                    x: cx - 0.3,
                    y: cy - 6.0,
                },
                &b,
                1.65,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - 4.0,
                    y: cy + 2.6,
                },
                D2D_POINT_2F {
                    x: cx - 0.3,
                    y: cy + 6.0,
                },
                &b,
                1.65,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - 0.3,
                    y: cy - 6.0,
                },
                D2D_POINT_2F {
                    x: cx - 0.3,
                    y: cy + 6.0,
                },
                &b,
                1.65,
                None,
            );
            if is_muted {
                if let Ok(rb) = self
                    .rt
                    .CreateSolidColorBrush(&color(0.92, 0.28, 0.28, 0.95), None)
                {
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: cx + 2.5,
                            y: cy - 3.2,
                        },
                        D2D_POINT_2F {
                            x: cx + 7.2,
                            y: cy + 3.2,
                        },
                        &rb,
                        1.5,
                        None,
                    );
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: cx + 7.2,
                            y: cy - 3.2,
                        },
                        D2D_POINT_2F {
                            x: cx + 2.5,
                            y: cy + 3.2,
                        },
                        &rb,
                        1.5,
                        None,
                    );
                }
            } else {
                let pct = level.unwrap_or(50);
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx + 2.8,
                        y: cy - 2.5,
                    },
                    D2D_POINT_2F {
                        x: cx + 2.8,
                        y: cy + 2.5,
                    },
                    &b,
                    1.45,
                    None,
                );
                if pct >= 40 {
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: cx + 5.8,
                            y: cy - 4.8,
                        },
                        D2D_POINT_2F {
                            x: cx + 5.8,
                            y: cy + 4.8,
                        },
                        &b,
                        1.45,
                        None,
                    );
                }
            }
        }
    }

    unsafe fn draw_status_battery(
        &self,
        x: f32,
        cy: f32,
        pct: u32,
        charging: bool,
        fg: D2D1_COLOR_F,
        is_dark: bool,
    ) {
        let bw = 20.0;
        let bh = 11.0;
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
                        left: x,
                        top: by,
                        right: x + bw,
                        bottom: by + bh,
                    },
                    radiusX: 2.6,
                    radiusY: 2.6,
                },
                &ob,
                1.1,
                None,
            );
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: x + bw + 1.0,
                    top: cy - 2.3,
                    right: x + bw + 2.6,
                    bottom: cy + 2.3,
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
        let fw = ((bw - 3.6) * (pct as f32 / 100.0)).max(2.0);
        if let Ok(fb) = self.rt.CreateSolidColorBrush(&fill_col, None) {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 1.8,
                        top: by + 1.8,
                        right: x + 1.8 + fw,
                        bottom: by + bh - 1.8,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                &fb,
            );
        }
        let label = format!("{}%", pct);
        let wide: Vec<u16> = label.encode_utf16().collect();
        if let Ok(tb) = self.rt.CreateSolidColorBrush(&fg, None) {
            self.rt.DrawText(
                &wide,
                &self.status_pct_format,
                &D2D_RECT_F {
                    left: x + bw + 3.0,
                    top: cy - 9.0,
                    right: x + bw + 31.0,
                    bottom: cy + 9.0,
                },
                &tb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    unsafe fn draw_shadow(&self, layout: &DockLayout, is_dark: bool) {
        let base_alpha = if is_dark { 0.14 } else { 0.07 };
        for i in (1..=6).rev() {
            let spread = i as f32 * 2.1;
            let drop_y = i as f32 * 1.1;
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: layout.capsule_x - spread,
                    top: layout.capsule_y - spread * 0.45 + drop_y,
                    right: layout.capsule_x + layout.capsule_w + spread,
                    bottom: layout.capsule_y + layout.capsule_h + spread * 0.8 + drop_y,
                },
                radiusX: layout.corner_radius + spread,
                radiusY: layout.corner_radius + spread,
            };
            let alpha = base_alpha * (1.0 - (i as f32 / 7.5));
            if let Ok(brush) = self
                .rt
                .CreateSolidColorBrush(&color(0.0, 0.0, 0.0, alpha), None)
            {
                self.rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    unsafe fn draw_glass_capsule(&self, layout: &DockLayout, config: &DockConfig, is_dark: bool) {
        let rect = D2D_RECT_F {
            left: layout.capsule_x,
            top: layout.capsule_y,
            right: layout.capsule_x + layout.capsule_w,
            bottom: layout.capsule_y + layout.capsule_h,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: layout.corner_radius,
            radiusY: layout.corner_radius,
        };

        let alpha = config.transparency.clamp(0.15, 0.98);
        let fill_color = if is_dark {
            color(0.12, 0.13, 0.16, alpha * 0.92)
        } else {
            color(0.95, 0.96, 0.98, alpha * 0.90)
        };
        if let Ok(fill) = self.rt.CreateSolidColorBrush(&fill_color, None) {
            self.rt.FillRoundedRectangle(&rr, &fill);
        }

        // Smooth vertical frosted-glass gradient sheen (no hard horizontal seam).
        let stops = if is_dark {
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color(1.0, 1.0, 1.0, 0.11),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: color(1.0, 1.0, 1.0, 0.03),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color(0.0, 0.0, 0.0, 0.08),
                },
            ]
        } else {
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color(1.0, 1.0, 1.0, 0.36),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.50,
                    color: color(1.0, 1.0, 1.0, 0.08),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color(0.0, 0.0, 0.0, 0.04),
                },
            ]
        };
        if let Ok(stop_coll) =
            self.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let lg_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                endPoint: D2D_POINT_2F {
                    x: rect.left,
                    y: rect.bottom,
                },
            };
            if let Ok(grad) = self
                .rt
                .CreateLinearGradientBrush(&lg_props, None, &stop_coll)
            {
                self.rt.FillRoundedRectangle(&rr, &grad);
            }
        }

        // Outer subtle hairline border.
        let border_col = if is_dark {
            color(1.0, 1.0, 1.0, 0.18)
        } else {
            color(0.0, 0.0, 0.0, 0.12)
        };
        if let Ok(border) = self.rt.CreateSolidColorBrush(&border_col, None) {
            self.rt.DrawRoundedRectangle(&rr, &border, 1.0, None);
        }

        // Inner crisp specular rim highlight.
        let inner_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left + 1.0,
                top: rect.top + 1.0,
                right: rect.right - 1.0,
                bottom: rect.bottom - 1.0,
            },
            radiusX: (layout.corner_radius - 1.0).max(4.0),
            radiusY: (layout.corner_radius - 1.0).max(4.0),
        };
        let rim_col = if is_dark {
            color(1.0, 1.0, 1.0, 0.07)
        } else {
            color(1.0, 1.0, 1.0, 0.55)
        };
        if let Ok(rim) = self.rt.CreateSolidColorBrush(&rim_col, None) {
            self.rt.DrawRoundedRectangle(&inner_rr, &rim, 0.9, None);
        }
    }

    unsafe fn draw_separators(&self, layout: &DockLayout, config: &DockConfig, is_dark: bool) {
        let sep_col = if is_dark {
            color(1.0, 1.0, 1.0, 0.28)
        } else {
            color(0.0, 0.0, 0.0, 0.24)
        };
        let Ok(brush) = self.rt.CreateSolidColorBrush(&sep_col, None) else {
            return;
        };

        for &main_coord in &layout.separators {
            match config.position {
                DockPosition::Bottom => {
                    let y0 = layout.capsule_y + 11.0;
                    let y1 = layout.capsule_y + layout.capsule_h - 13.0;
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: main_coord,
                            y: y0,
                        },
                        D2D_POINT_2F {
                            x: main_coord,
                            y: y1,
                        },
                        &brush,
                        1.1,
                        None,
                    );
                }
                DockPosition::Left | DockPosition::Right => {
                    let x0 = layout.capsule_x + 11.0;
                    let x1 = layout.capsule_x + layout.capsule_w - 11.0;
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: x0,
                            y: main_coord,
                        },
                        D2D_POINT_2F {
                            x: x1,
                            y: main_coord,
                        },
                        &brush,
                        1.1,
                        None,
                    );
                }
            }
        }
    }

    unsafe fn draw_icons(
        &mut self,
        items: &[DockItem],
        layout: &DockLayout,
        config: &DockConfig,
        hovered_index: Option<usize>,
        is_dark: bool,
    ) {
        for slot in &layout.slots {
            let Some(item) = items.get(slot.item_index) else {
                continue;
            };

            let dst = D2D_RECT_F {
                left: slot.x,
                top: slot.y,
                right: slot.x + slot.size,
                bottom: slot.y + slot.size,
            };

            // Subtle grounding shadow when magnified or bouncing.
            let shadow_boost =
                ((slot.scale - 1.0) * 1.4 + slot.bounce_offset * 0.03).clamp(0.0, 1.0);
            if shadow_boost > 0.05 {
                let sh_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: dst.left + 3.0,
                        top: dst.top + 5.0 + shadow_boost * 2.0,
                        right: dst.right - 3.0,
                        bottom: dst.bottom + 3.0 + shadow_boost * 2.0,
                    },
                    radiusX: slot.size * 0.22,
                    radiusY: slot.size * 0.22,
                };
                if let Ok(sh_brush) = self
                    .rt
                    .CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.14 * shadow_boost), None)
                {
                    self.rt.FillRoundedRectangle(&sh_rr, &sh_brush);
                }
            }

            // Unified macOS Big Sur / Sequoia squircle icons (customizable via IconStyle).
            let target_lower = item.target.to_ascii_lowercase();
            let name_lower = item.name.to_ascii_lowercase();
            let allow_builtin_vec = config.icon_style != IconStyle::NativeOnly;
            let wrap_third_party = config.icon_style == IconStyle::SquircleAll;
            if target_lower == "macdock:launchpad" {
                self.draw_launchpad_icon(dst);
            } else if target_lower == "macdock:downloads" {
                self.draw_downloads_icon(dst);
            } else if item.is_trash {
                self.draw_trash_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "file explorer" || target_lower.ends_with("\\explorer.exe"))
            {
                self.draw_finder_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "google chrome" || target_lower.ends_with("\\chrome.exe"))
            {
                self.draw_chrome_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "microsoft edge" || target_lower.ends_with("\\msedge.exe"))
            {
                self.draw_edge_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "vs code" || target_lower.ends_with("\\code.exe"))
            {
                self.draw_vscode_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "notepad" || target_lower.ends_with("\\notepad.exe"))
            {
                self.draw_notes_icon(dst);
            } else if allow_builtin_vec && target_lower == "ms-settings:" {
                self.draw_settings_icon(dst);
            } else if allow_builtin_vec && target_lower.ends_with("\\wt.exe") {
                self.draw_terminal_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "copilot" || target_lower.contains("microsoftofficehub"))
            {
                self.draw_copilot_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "outlook" || target_lower.contains("outlookforwindows"))
            {
                self.draw_outlook_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "photos" || target_lower.contains("onedrive.photos"))
            {
                self.draw_photos_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "snipping tool" || target_lower.contains("screensketch"))
            {
                self.draw_snip_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "microsoft store" || target_lower.contains("windowsstore"))
            {
                self.draw_store_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "clock" || target_lower.contains("windowsalarms"))
            {
                self.draw_clock_icon(dst);
            } else if allow_builtin_vec
                && (name_lower == "calculator" || target_lower.ends_with("\\calc.exe"))
            {
                self.draw_calculator_icon(dst);
            } else {
                let bmp = self
                    .icons
                    .get_or_load(
                        &self.rt,
                        &item.id,
                        &item.target,
                        item.icon_path.as_deref(),
                        item.icon_index,
                        item.primary_hwnd(),
                    )
                    .cloned();

                // Wrap third-party app icons inside a matching glossy macOS Big Sur squircle tile
                // when IconStyle::SquircleAll is active.
                if let Some(bitmap) = bmp {
                    if wrap_third_party {
                        let (top_c, bot_c, rim_a) = if is_dark {
                            (
                                color(0.24, 0.26, 0.31, 0.96),
                                color(0.14, 0.15, 0.19, 0.96),
                                0.24,
                            )
                        } else {
                            (
                                color(1.0, 1.0, 1.0, 0.98),
                                color(0.90, 0.92, 0.96, 0.98),
                                0.38,
                            )
                        };
                        let (sq, w) = self.draw_squircle_bg(dst, top_c, bot_c, rim_a);
                        let inset = w * 0.14;
                        let inner = D2D_RECT_F {
                            left: sq.left + inset,
                            top: sq.top + inset,
                            right: sq.right - inset,
                            bottom: sq.bottom - inset,
                        };
                        self.rt.DrawBitmap(
                            &bitmap,
                            Some(&inner),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    } else {
                        let pad = (dst.right - dst.left) * 0.05;
                        let inner = D2D_RECT_F {
                            left: dst.left + pad,
                            top: dst.top + pad,
                            right: dst.right - pad,
                            bottom: dst.bottom - pad,
                        };
                        self.rt.DrawBitmap(
                            &bitmap,
                            Some(&inner),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                } else {
                    self.draw_fallback_badge(item, dst);
                }
            }

            // Soft hover glow rim when pointer is directly over this icon.
            if hovered_index == Some(slot.item_index) && !config.magnification_enabled {
                let glow_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: dst.left - 2.0,
                        top: dst.top - 2.0,
                        right: dst.right + 2.0,
                        bottom: dst.bottom + 2.0,
                    },
                    radiusX: slot.size * 0.22,
                    radiusY: slot.size * 0.22,
                };
                let (ar, ag, ab) = config.accent_color.rgb();
                let gcol = color(ar, ag, ab, if is_dark { 0.26 } else { 0.16 });
                if let Ok(gb) = self.rt.CreateSolidColorBrush(&gcol, None) {
                    self.rt.FillRoundedRectangle(&glow_rr, &gb);
                }
            }

            // Classic macOS multi-window count badge (2, 3, ...) on top-right when an app has multiple windows.
            // Suppressed cleanly during active Focus Mode when `focus_suppress_badges` is enabled.
            if config.show_window_count_badge
                && !FOCUS_HIDE_BADGES.load(Ordering::Relaxed)
                && item.windows.len() > 1
            {
                let badge_txt = if item.windows.len() > 9 {
                    "9+".to_string()
                } else {
                    item.windows.len().to_string()
                };
                let br = (slot.size * 0.21).clamp(7.5, 10.5);
                let bcx = dst.right - br * 0.55;
                let bcy = dst.top + br * 0.55;
                if let Ok(bgb) = self
                    .rt
                    .CreateSolidColorBrush(&color(0.94, 0.28, 0.26, 0.98), None)
                {
                    self.rt.FillEllipse(
                        &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: bcx, y: bcy },
                            radiusX: br,
                            radiusY: br,
                        },
                        &bgb,
                    );
                }
                if let Ok(wb) = self
                    .rt
                    .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None)
                {
                    self.rt.DrawEllipse(
                        &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: bcx, y: bcy },
                            radiusX: br,
                            radiusY: br,
                        },
                        &wb,
                        1.1,
                        None,
                    );
                    let wide: Vec<u16> = badge_txt.encode_utf16().collect();
                    self.rt.DrawText(
                        &wide,
                        &self.status_pct_format,
                        &D2D_RECT_F {
                            left: bcx - br,
                            top: bcy - br,
                            right: bcx + br,
                            bottom: bcy + br,
                        },
                        &wb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Customizable running indicator tucked neatly beneath each icon (Dot / Pill / Line / Glow).
            if config.show_running_indicators && item.is_running {
                let (dot_w, dot_h) = match (config.dot_style, item.is_active) {
                    (DotStyle::Dot, true) => (4.2, 4.2),
                    (DotStyle::Dot, false) => (3.2, 3.2),
                    (DotStyle::Pill, true) => (14.0, 3.4),
                    (DotStyle::Pill, false) => (6.0, 3.0),
                    (DotStyle::Line, true) => (slot.size * 0.44, 2.2),
                    (DotStyle::Line, false) => (slot.size * 0.22, 2.0),
                    (DotStyle::Glow, true) => (6.0, 6.0),
                    (DotStyle::Glow, false) => (3.6, 3.6),
                };
                let dot_alpha = if item.is_active {
                    if is_dark {
                        0.98
                    } else {
                        0.94
                    }
                } else {
                    if is_dark {
                        0.65
                    } else {
                        0.50
                    }
                };
                let dot_rect = match config.position {
                    DockPosition::Bottom => {
                        let cx = slot.x + slot.size * 0.5;
                        let cy = layout.capsule_y + layout.capsule_h - 3.6;
                        D2D_RECT_F {
                            left: cx - dot_w * 0.5,
                            top: cy - dot_h * 0.5,
                            right: cx + dot_w * 0.5,
                            bottom: cy + dot_h * 0.5,
                        }
                    }
                    DockPosition::Left => {
                        let cx = layout.capsule_x + 3.6;
                        let cy = slot.y + slot.size * 0.5;
                        D2D_RECT_F {
                            left: cx - dot_h * 0.5,
                            top: cy - dot_w * 0.5,
                            right: cx + dot_h * 0.5,
                            bottom: cy + dot_w * 0.5,
                        }
                    }
                    DockPosition::Right => {
                        let cx = layout.capsule_x + layout.capsule_w - 3.6;
                        let cy = slot.y + slot.size * 0.5;
                        D2D_RECT_F {
                            left: cx - dot_h * 0.5,
                            top: cy - dot_w * 0.5,
                            right: cx + dot_h * 0.5,
                            bottom: cy + dot_w * 0.5,
                        }
                    }
                };
                let (ar, ag, ab) = config.accent_color.rgb();
                let dot_col = if config.dot_style == DotStyle::Glow && item.is_active {
                    color(ar, ag, ab, 1.0)
                } else if config.dot_style == DotStyle::Line && item.is_active {
                    color(ar, ag, ab, dot_alpha)
                } else if is_dark {
                    color(1.0, 1.0, 1.0, dot_alpha)
                } else {
                    color(0.08, 0.09, 0.12, dot_alpha)
                };
                if config.dot_style == DotStyle::Glow && item.is_active {
                    let halo = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: dot_rect.left - 3.0,
                            top: dot_rect.top - 2.0,
                            right: dot_rect.right + 3.0,
                            bottom: dot_rect.bottom + 2.0,
                        },
                        radiusX: 5.0,
                        radiusY: 5.0,
                    };
                    if let Ok(hb) = self
                        .rt
                        .CreateSolidColorBrush(&color(ar, ag, ab, 0.36), None)
                    {
                        self.rt.FillRoundedRectangle(&halo, &hb);
                    }
                }
                if let Ok(db) = self.rt.CreateSolidColorBrush(&dot_col, None) {
                    let dot_rr = D2D1_ROUNDED_RECT {
                        rect: dot_rect,
                        radiusX: 3.0,
                        radiusY: 3.0,
                    };
                    self.rt.FillRoundedRectangle(&dot_rr, &db);
                }
            }
        }
    }

    unsafe fn draw_squircle_bg(
        &self,
        dst: D2D_RECT_F,
        top: D2D1_COLOR_F,
        bot: D2D1_COLOR_F,
        rim_alpha: f32,
    ) -> (D2D_RECT_F, f32) {
        let sz = (dst.right - dst.left).max(16.0);
        let pad = sz * 0.06;
        let sq = D2D_RECT_F {
            left: dst.left + pad,
            top: dst.top + pad,
            right: dst.right - pad,
            bottom: dst.bottom - pad,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: sq,
            radiusX: sz * 0.22,
            radiusY: sz * 0.22,
        };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: top,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: bot,
            },
        ];
        if let Ok(sc) =
            self.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.top,
                },
                endPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.bottom,
                },
            };
            if let Ok(gb) = self.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                self.rt.FillRoundedRectangle(&rr, &gb);
            }
        }
        if let Ok(rim) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, rim_alpha), None)
        {
            self.rt.DrawRoundedRectangle(&rr, &rim, 0.9, None);
        }
        (sq, sq.right - sq.left)
    }

    unsafe fn draw_finder_icon(&self, dst: D2D_RECT_F) {
        // Iconic macOS Big Sur / Sequoia dual-tone smiling Finder face squircle.
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.24, 0.72, 1.0, 1.0),
            color(0.08, 0.44, 0.96, 1.0),
            0.28,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        // Soft ice-white right half creating the signature split face silhouette.
        let right_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - w * 0.03,
                top: sq.top,
                right: sq.right,
                bottom: sq.bottom,
            },
            radiusX: w * 0.20,
            radiusY: w * 0.20,
        };
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(0.92, 0.96, 1.0, 0.96), None)
        {
            self.rt.FillRoundedRectangle(&right_rr, &wb);
            // Flatten the inner left edge cleanly so split line is crisp.
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: cx - w * 0.03,
                    top: sq.top + w * 0.01,
                    right: cx + w * 0.14,
                    bottom: sq.bottom - w * 0.01,
                },
                &wb,
            );
        }
        // Subtle blue diagonal nose bridge seam
        if let Ok(nb) = self
            .rt
            .CreateSolidColorBrush(&color(0.08, 0.40, 0.88, 0.92), None)
        {
            let sw = (w * 0.048).max(1.3);
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx + w * 0.02,
                    y: sq.top + w * 0.16,
                },
                D2D_POINT_2F {
                    x: cx - w * 0.04,
                    y: cy + w * 0.08,
                },
                &nb,
                sw,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - w * 0.04,
                    y: cy + w * 0.08,
                },
                D2D_POINT_2F {
                    x: cx + w * 0.05,
                    y: cy + w * 0.10,
                },
                &nb,
                sw,
                None,
            );
        }
        // Dark crisp eyes & warm smile curve
        if let Ok(kb) = self
            .rt
            .CreateSolidColorBrush(&color(0.09, 0.12, 0.18, 0.92), None)
        {
            let ew = (w * 0.052).max(1.4);
            // Left eye
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - w * 0.22,
                    y: sq.top + w * 0.28,
                },
                D2D_POINT_2F {
                    x: cx - w * 0.22,
                    y: sq.top + w * 0.42,
                },
                &kb,
                ew,
                None,
            );
            // Right eye
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx + w * 0.22,
                    y: sq.top + w * 0.28,
                },
                D2D_POINT_2F {
                    x: cx + w * 0.22,
                    y: sq.top + w * 0.42,
                },
                &kb,
                ew,
                None,
            );
            // Smooth smiling arc across both halves
            let segs = 16;
            let sw = (w * 0.050).max(1.4);
            for i in 0..segs {
                let t0 = i as f32 / segs as f32;
                let t1 = (i + 1) as f32 / segs as f32;
                let a0 = 0.20 + t0 * (std::f32::consts::PI - 0.40);
                let a1 = 0.20 + t1 * (std::f32::consts::PI - 0.40);
                let rx = w * 0.30;
                let ry = w * 0.18;
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx - a0.cos() * rx,
                        y: cy + w * 0.09 + a0.sin() * ry,
                    },
                    D2D_POINT_2F {
                        x: cx - a1.cos() * rx,
                        y: cy + w * 0.09 + a1.sin() * ry,
                    },
                    &kb,
                    sw,
                    None,
                );
            }
        }
    }

    unsafe fn draw_chrome_icon(&self, dst: D2D_RECT_F) {
        // Glossy white macOS Big Sur squircle featuring the crisp tri-color Chrome wheel.
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(1.0, 1.0, 1.0, 0.99),
            color(0.92, 0.93, 0.96, 0.99),
            0.35,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let r_mid = w * 0.265;
        let stroke = w * 0.175;
        let seg_cols = [
            (
                -std::f32::consts::FRAC_PI_2 - 0.6,
                2.094,
                color(0.92, 0.26, 0.21, 1.0),
            ), // Red
            (0.0 - 0.05, 2.094, color(0.98, 0.74, 0.02, 1.0)), // Yellow
            (2.05, 2.094, color(0.20, 0.66, 0.33, 1.0)),       // Green
        ];
        for (start, span, col) in seg_cols {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&col, None) {
                let steps = 14;
                for i in 0..steps {
                    let a0 = start + (i as f32 / steps as f32) * span;
                    let a1 = start + ((i + 1) as f32 / steps as f32) * span;
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: cx + a0.cos() * r_mid,
                            y: cy + a0.sin() * r_mid,
                        },
                        D2D_POINT_2F {
                            x: cx + a1.cos() * r_mid,
                            y: cy + a1.sin() * r_mid,
                        },
                        &b,
                        stroke,
                        None,
                    );
                }
            }
        }
        // White center ring + glossy blue orb
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: w * 0.185,
                    radiusY: w * 0.185,
                },
                &wb,
            );
        }
        if let Ok(bb) = self
            .rt
            .CreateSolidColorBrush(&color(0.26, 0.52, 0.96, 1.0), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: w * 0.145,
                    radiusY: w * 0.145,
                },
                &bb,
            );
        }
    }

    unsafe fn draw_edge_icon(&self, dst: D2D_RECT_F) {
        // Glossy white macOS Big Sur squircle with vibrant blue-teal wave compass swirl.
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(1.0, 1.0, 1.0, 0.99),
            color(0.92, 0.94, 0.98, 0.99),
            0.35,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        // Outer ocean blue-to-teal crescent ring
        let r = w * 0.28;
        let sw = w * 0.16;
        let steps = 28;
        for i in 0..steps {
            let t = i as f32 / steps as f32;
            let a0 = -std::f32::consts::PI * 0.85 + t * std::f32::consts::TAU * 0.92;
            let a1 = a0 + (std::f32::consts::TAU * 0.92 / steps as f32) + 0.04;
            let col = if t < 0.45 {
                color(0.14 + t * 0.1, 0.80 - t * 0.2, 0.72 + t * 0.4, 1.0)
            } else {
                color(0.06, 0.46 + (1.0 - t) * 0.3, 0.94, 1.0)
            };
            if let Ok(b) = self.rt.CreateSolidColorBrush(&col, None) {
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx + a0.cos() * r,
                        y: cy + a0.sin() * r,
                    },
                    D2D_POINT_2F {
                        x: cx + a1.cos() * r,
                        y: cy + a1.sin() * r,
                    },
                    &b,
                    sw,
                    None,
                );
            }
        }
        // Clean inner teal crest
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.98), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx + w * 0.03,
                        y: cy + w * 0.02,
                    },
                    radiusX: w * 0.145,
                    radiusY: w * 0.145,
                },
                &wb,
            );
        }
    }

    unsafe fn draw_vscode_icon(&self, dst: D2D_RECT_F) {
        // Deep slate-navy macOS squircle with the crisp sky-blue VS Code ribbon.
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.16, 0.19, 0.28, 1.0),
            color(0.09, 0.11, 0.17, 1.0),
            0.25,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let sw = (w * 0.135).max(3.2);
        if let Ok(b1) = self
            .rt
            .CreateSolidColorBrush(&color(0.08, 0.54, 0.96, 1.0), None)
        {
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - w * 0.26,
                    y: cy + w * 0.16,
                },
                D2D_POINT_2F {
                    x: cx + w * 0.18,
                    y: cy - w * 0.24,
                },
                &b1,
                sw,
                None,
            );
        }
        if let Ok(b2) = self
            .rt
            .CreateSolidColorBrush(&color(0.18, 0.68, 1.0, 1.0), None)
        {
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - w * 0.26,
                    y: cy - w * 0.16,
                },
                D2D_POINT_2F {
                    x: cx + w * 0.18,
                    y: cy + w * 0.24,
                },
                &b2,
                sw,
                None,
            );
            // Vertical right spine
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx + w * 0.22,
                    y: cy - w * 0.24,
                },
                D2D_POINT_2F {
                    x: cx + w * 0.22,
                    y: cy + w * 0.24,
                },
                &b2,
                sw * 1.15,
                None,
            );
        }
    }

    unsafe fn draw_notes_icon(&self, dst: D2D_RECT_F) {
        // Iconic macOS Big Sur Notes squircle: warm amber header over crisp lined paper.
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(1.0, 0.99, 0.95, 1.0),
            color(0.95, 0.93, 0.88, 1.0),
            0.30,
        );
        // Warm golden header band across top 26%
        let header_h = w * 0.27;
        let hdr_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: sq.left,
                top: sq.top,
                right: sq.right,
                bottom: sq.top + header_h,
            },
            radiusX: w * 0.20,
            radiusY: w * 0.20,
        };
        if let Ok(yb) = self
            .rt
            .CreateSolidColorBrush(&color(0.99, 0.78, 0.16, 1.0), None)
        {
            self.rt.FillRoundedRectangle(&hdr_rr, &yb);
            // Square off bottom edge of header band
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: sq.left,
                    top: sq.top + header_h * 0.55,
                    right: sq.right,
                    bottom: sq.top + header_h,
                },
                &yb,
            );
        }
        // Subtle dashed perforation & clean horizontal notebook lines
        if let Ok(lb) = self
            .rt
            .CreateSolidColorBrush(&color(0.76, 0.74, 0.68, 0.65), None)
        {
            for r_i in 0..3 {
                let ly = sq.top + header_h + w * (0.17 + r_i as f32 * 0.19);
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: sq.left + w * 0.14,
                        y: ly,
                    },
                    D2D_POINT_2F {
                        x: sq.right - w * 0.14,
                        y: ly,
                    },
                    &lb,
                    (w * 0.028).max(1.0),
                    None,
                );
            }
        }
    }

    unsafe fn draw_trash_icon(&self, dst: D2D_RECT_F) {
        // Authentic macOS frosted-silver tapered mesh Trash Can (with crumpled paper when non-empty).
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.96, 0.97, 0.99, 0.96),
            color(0.82, 0.85, 0.90, 0.96),
            0.35,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let top = sq.top + w * 0.24;
        let bot = sq.bottom - w * 0.14;
        let tw = w * 0.50;
        let bw = w * 0.40;

        // Crumpled paper hints peeking out when Recycle Bin has items (cached — zero per-frame Win32 calls)
        if TRASH_NONEMPTY.load(Ordering::Relaxed) {
            if let Ok(pb) = self
                .rt
                .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.96), None)
            {
                self.rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx - w * 0.07,
                            y: top - w * 0.01,
                        },
                        radiusX: w * 0.11,
                        radiusY: w * 0.09,
                    },
                    &pb,
                );
                self.rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + w * 0.09,
                            y: top + w * 0.01,
                        },
                        radiusX: w * 0.09,
                        radiusY: w * 0.08,
                    },
                    &pb,
                );
            }
        }

        // Tapered silver basket body
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - bw * 0.54,
                top: top + w * 0.04,
                right: cx + bw * 0.54,
                bottom: bot,
            },
            radiusX: w * 0.08,
            radiusY: w * 0.08,
        };
        if let Ok(sb) = self
            .rt
            .CreateSolidColorBrush(&color(0.74, 0.77, 0.83, 0.95), None)
        {
            self.rt.FillRoundedRectangle(&body, &sb);
        }
        // Subtle vertical metallic ribs
        if let Ok(rb) = self
            .rt
            .CreateSolidColorBrush(&color(0.95, 0.96, 0.98, 0.72), None)
        {
            for k in -2..=2 {
                let lx = cx + k as f32 * (w * 0.085);
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: lx,
                        y: top + w * 0.10,
                    },
                    D2D_POINT_2F {
                        x: lx,
                        y: bot - w * 0.06,
                    },
                    &rb,
                    (w * 0.025).max(0.9),
                    None,
                );
            }
        }
        // Glossy metallic oval rim at the top of the basket
        if let Ok(rim) = self
            .rt
            .CreateSolidColorBrush(&color(0.62, 0.66, 0.73, 0.95), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx,
                        y: top + w * 0.03,
                    },
                    radiusX: tw * 0.48,
                    radiusY: w * 0.065,
                },
                &rim,
            );
        }
        if let Ok(inner) = self
            .rt
            .CreateSolidColorBrush(&color(0.42, 0.46, 0.52, 0.85), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx,
                        y: top + w * 0.03,
                    },
                    radiusX: tw * 0.38,
                    radiusY: w * 0.042,
                },
                &inner,
            );
        }
    }

    unsafe fn draw_copilot_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(1.0, 1.0, 1.0, 0.99),
            color(0.92, 0.94, 0.99, 0.99),
            0.35,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        // Vibrant Copilot overlapping dual-lobe ribbon mark (blue/teal/purple/coral).
        let lobes: [(f32, f32, f32, f32, D2D1_COLOR_F); 4] = [
            (
                -w * 0.14,
                -w * 0.10,
                w * 0.19,
                w * 0.19,
                color(0.18, 0.80, 0.72, 0.95),
            ),
            (
                w * 0.12,
                -w * 0.12,
                w * 0.19,
                w * 0.19,
                color(0.24, 0.52, 0.98, 0.95),
            ),
            (
                -w * 0.12,
                w * 0.12,
                w * 0.19,
                w * 0.19,
                color(0.98, 0.42, 0.56, 0.94),
            ),
            (
                w * 0.14,
                w * 0.10,
                w * 0.19,
                w * 0.19,
                color(0.62, 0.38, 0.96, 0.95),
            ),
        ];
        for (dx, dy, rx, ry, c) in lobes {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + dx,
                            y: cy + dy,
                        },
                        radiusX: rx,
                        radiusY: ry,
                    },
                    &b,
                );
            }
        }
        // Center cutout highlight giving the signature ribbon twist.
        if let Ok(cb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.92), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: w * 0.11,
                    radiusY: w * 0.08,
                },
                &cb,
            );
        }
    }

    unsafe fn draw_outlook_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.20, 0.66, 1.0, 1.0),
            color(0.06, 0.42, 0.92, 1.0),
            0.25,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let ew = w * 0.62;
        let eh = w * 0.44;
        let er = D2D_RECT_F {
            left: cx - ew * 0.5,
            top: cy - eh * 0.5,
            right: cx + ew * 0.5,
            bottom: cy + eh * 0.5,
        };
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.98), None)
        {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: er,
                    radiusX: w * 0.06,
                    radiusY: w * 0.06,
                },
                &wb,
            );
        }
        if let Ok(lb) = self
            .rt
            .CreateSolidColorBrush(&color(0.08, 0.46, 0.92, 0.85), None)
        {
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: er.left + w * 0.04,
                    y: er.top + w * 0.05,
                },
                D2D_POINT_2F {
                    x: cx,
                    y: cy + w * 0.03,
                },
                &lb,
                (w * 0.042).max(1.2),
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: er.right - w * 0.04,
                    y: er.top + w * 0.05,
                },
                D2D_POINT_2F {
                    x: cx,
                    y: cy + w * 0.03,
                },
                &lb,
                (w * 0.042).max(1.2),
                None,
            );
        }
    }

    unsafe fn draw_photos_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(1.0, 1.0, 1.0, 0.99),
            color(0.93, 0.94, 0.97, 0.99),
            0.35,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let petal_colors: [(f32, f32, f32); 8] = [
            (0.98, 0.62, 0.14),
            (0.98, 0.82, 0.16),
            (0.48, 0.82, 0.32),
            (0.18, 0.72, 0.68),
            (0.18, 0.54, 0.96),
            (0.58, 0.38, 0.92),
            (0.92, 0.32, 0.64),
            (0.96, 0.36, 0.32),
        ];
        let dist = w * 0.185;
        for (i, (r, g, b)) in petal_colors.iter().enumerate() {
            let a = (i as f32) * std::f32::consts::FRAC_PI_4;
            if let Ok(pb) = self
                .rt
                .CreateSolidColorBrush(&color(*r, *g, *b, 0.78), None)
            {
                self.rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + a.cos() * dist,
                            y: cy + a.sin() * dist,
                        },
                        radiusX: w * 0.135,
                        radiusY: w * 0.135,
                    },
                    &pb,
                );
            }
        }
    }

    unsafe fn draw_snip_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.98, 0.36, 0.52, 1.0),
            color(0.84, 0.20, 0.42, 1.0),
            0.28,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let b = w * 0.25;
        let sw = (w * 0.065).max(1.8);
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.97), None)
        {
            // Dashed-feel crop frame corners
            let corners = [
                (cx - b, cy - b, 1.0, 1.0),
                (cx + b, cy - b, -1.0, 1.0),
                (cx - b, cy + b, 1.0, -1.0),
                (cx + b, cy + b, -1.0, -1.0),
            ];
            let arm = w * 0.16;
            for (px, py, dx, dy) in corners {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: px, y: py },
                    D2D_POINT_2F {
                        x: px + dx * arm,
                        y: py,
                    },
                    &wb,
                    sw,
                    None,
                );
                self.rt.DrawLine(
                    D2D_POINT_2F { x: px, y: py },
                    D2D_POINT_2F {
                        x: px,
                        y: py + dy * arm,
                    },
                    &wb,
                    sw,
                    None,
                );
            }
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: w * 0.09,
                    radiusY: w * 0.09,
                },
                &wb,
            );
        }
    }

    unsafe fn draw_store_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.14, 0.72, 1.0, 1.0),
            color(0.06, 0.44, 0.96, 1.0),
            0.28,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let bw = w * 0.54;
        let bh = w * 0.44;
        let br = D2D_RECT_F {
            left: cx - bw * 0.5,
            top: cy - bh * 0.34,
            right: cx + bw * 0.5,
            bottom: cy + bh * 0.66,
        };
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.96), None)
        {
            // Shopping bag handle arc
            let hr = w * 0.14;
            for s in 0..8 {
                let a0 = std::f32::consts::PI * (s as f32 / 8.0);
                let a1 = std::f32::consts::PI * ((s + 1) as f32 / 8.0);
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx + a0.cos() * hr,
                        y: br.top - a0.sin() * hr,
                    },
                    D2D_POINT_2F {
                        x: cx + a1.cos() * hr,
                        y: br.top - a1.sin() * hr,
                    },
                    &wb,
                    (w * 0.055).max(1.5),
                    None,
                );
            }
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: w * 0.07,
                    radiusY: w * 0.07,
                },
                &wb,
            );
        }
        // 2x2 playful tile squares inside bag
        let tiles = [
            (-0.10, -0.02, color(0.96, 0.36, 0.32, 1.0)),
            (0.04, -0.02, color(0.32, 0.80, 0.42, 1.0)),
            (-0.10, 0.12, color(0.18, 0.56, 0.96, 1.0)),
            (0.04, 0.12, color(0.98, 0.72, 0.16, 1.0)),
        ];
        for (dx, dy, tc) in tiles {
            if let Ok(tb) = self.rt.CreateSolidColorBrush(&tc, None) {
                let s = w * 0.11;
                self.rt.FillRectangle(
                    &D2D_RECT_F {
                        left: cx + dx * w,
                        top: br.top + (0.14 + dy) * w,
                        right: cx + dx * w + s,
                        bottom: br.top + (0.14 + dy) * w + s,
                    },
                    &tb,
                );
            }
        }
    }

    unsafe fn draw_downloads_icon(&self, dst: D2D_RECT_F) {
        // Authentic macOS Big Sur / Sequoia blue Downloads folder icon with crisp down-arrow.
        let sz = (dst.right - dst.left).max(16.0);
        let left = dst.left + sz * 0.08;
        let right = dst.right - sz * 0.08;
        let w = right - left;
        let top = dst.top + sz * 0.17;
        let bottom = dst.bottom - sz * 0.12;

        // Back folder tab
        let tab = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right: left + w * 0.44,
                bottom: top + sz * 0.22,
            },
            radiusX: sz * 0.06,
            radiusY: sz * 0.06,
        };
        if let Ok(tb) = self
            .rt
            .CreateSolidColorBrush(&color(0.22, 0.56, 0.92, 1.0), None)
        {
            self.rt.FillRoundedRectangle(&tab, &tb);
        }
        // Back body
        let back = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top: top + sz * 0.08,
                right,
                bottom,
            },
            radiusX: sz * 0.09,
            radiusY: sz * 0.09,
        };
        if let Ok(bb) = self
            .rt
            .CreateSolidColorBrush(&color(0.18, 0.50, 0.86, 1.0), None)
        {
            self.rt.FillRoundedRectangle(&back, &bb);
        }
        // Front sky-blue folder sheet
        let front = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top: top + sz * 0.18,
                right,
                bottom,
            },
            radiusX: sz * 0.09,
            radiusY: sz * 0.09,
        };
        if let Ok(fb) = self
            .rt
            .CreateSolidColorBrush(&color(0.42, 0.75, 0.98, 1.0), None)
        {
            self.rt.FillRoundedRectangle(&front, &fb);
        }
        // Subtle glossy top rim on front sheet
        if let Ok(hb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.35), None)
        {
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: left + sz * 0.07,
                    y: top + sz * 0.19,
                },
                D2D_POINT_2F {
                    x: right - sz * 0.07,
                    y: top + sz * 0.19,
                },
                &hb,
                1.0,
                None,
            );
        }
        // Engraved down-arrow glyph
        let cx = (left + right) * 0.5;
        let cy = (top + sz * 0.18 + bottom) * 0.5;
        let ar = w * 0.18;
        let sw = (sz * 0.065).max(1.8);
        if let Ok(ab) = self
            .rt
            .CreateSolidColorBrush(&color(0.10, 0.36, 0.68, 0.88), None)
        {
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx,
                    y: cy - ar * 0.95,
                },
                D2D_POINT_2F {
                    x: cx,
                    y: cy + ar * 0.65,
                },
                &ab,
                sw,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - ar * 0.72,
                    y: cy + ar * 0.05,
                },
                D2D_POINT_2F {
                    x: cx,
                    y: cy + ar * 0.78,
                },
                &ab,
                sw,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx + ar * 0.72,
                    y: cy + ar * 0.05,
                },
                D2D_POINT_2F {
                    x: cx,
                    y: cy + ar * 0.78,
                },
                &ab,
                sw,
                None,
            );
        }
    }

    unsafe fn draw_clock_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.14, 0.15, 0.18, 1.0),
            color(0.08, 0.09, 0.11, 1.0),
            0.22,
        );
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let rad = w * 0.38;
        if let Ok(wb) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.98), None)
        {
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: rad,
                    radiusY: rad,
                },
                &wb,
            );
        }
        // Subtle 12/3/6/9 dial ticks
        if let Ok(tb) = self
            .rt
            .CreateSolidColorBrush(&color(0.45, 0.47, 0.52, 0.8), None)
        {
            for k in 0..4 {
                let ang = k as f32 * std::f32::consts::FRAC_PI_2;
                let (sa, ca) = ang.sin_cos();
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx + ca * rad * 0.74,
                        y: cy + sa * rad * 0.74,
                    },
                    D2D_POINT_2F {
                        x: cx + ca * rad * 0.90,
                        y: cy + sa * rad * 0.90,
                    },
                    &tb,
                    (w * 0.025).max(0.8),
                    None,
                );
            }
        }
        // Live real-time hour, minute, and second hands from local system clock!
        let (hr24, min, sec) = crate::windows::system_status::local_hms();
        let hr_f = (hr24 % 12) as f32 + (min as f32) / 60.0;
        let min_f = min as f32 + (sec as f32) / 60.0;
        let sec_f = sec as f32;
        let pi2 = std::f32::consts::TAU;
        let hr_ang = (hr_f / 12.0) * pi2 - std::f32::consts::FRAC_PI_2;
        let min_ang = (min_f / 60.0) * pi2 - std::f32::consts::FRAC_PI_2;
        let sec_ang = (sec_f / 60.0) * pi2 - std::f32::consts::FRAC_PI_2;

        if let Ok(kb) = self
            .rt
            .CreateSolidColorBrush(&color(0.10, 0.11, 0.14, 1.0), None)
        {
            let sw = (w * 0.052).max(1.4);
            self.rt.DrawLine(
                D2D_POINT_2F { x: cx, y: cy },
                D2D_POINT_2F {
                    x: cx + hr_ang.cos() * rad * 0.50,
                    y: cy + hr_ang.sin() * rad * 0.50,
                },
                &kb,
                sw,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F { x: cx, y: cy },
                D2D_POINT_2F {
                    x: cx + min_ang.cos() * rad * 0.74,
                    y: cy + min_ang.sin() * rad * 0.74,
                },
                &kb,
                (sw * 0.80).max(1.2),
                None,
            );
        }
        if let Ok(ob) = self
            .rt
            .CreateSolidColorBrush(&color(0.98, 0.54, 0.14, 1.0), None)
        {
            self.rt.DrawLine(
                D2D_POINT_2F { x: cx, y: cy },
                D2D_POINT_2F {
                    x: cx + sec_ang.cos() * rad * 0.80,
                    y: cy + sec_ang.sin() * rad * 0.80,
                },
                &ob,
                (w * 0.026).max(0.9),
                None,
            );
            self.rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: w * 0.045,
                    radiusY: w * 0.045,
                },
                &ob,
            );
        }
    }

    unsafe fn draw_calculator_icon(&self, dst: D2D_RECT_F) {
        let (sq, w) = self.draw_squircle_bg(
            dst,
            color(0.28, 0.29, 0.33, 1.0),
            color(0.16, 0.17, 0.20, 1.0),
            0.22,
        );
        let pad = w * 0.16;
        let disp = D2D_RECT_F {
            left: sq.left + pad,
            top: sq.top + pad,
            right: sq.right - pad,
            bottom: sq.top + pad + w * 0.20,
        };
        if let Ok(db) = self
            .rt
            .CreateSolidColorBrush(&color(0.10, 0.11, 0.13, 0.90), None)
        {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: disp,
                    radiusX: w * 0.05,
                    radiusY: w * 0.05,
                },
                &db,
            );
        }
        let cols = 3;
        let rows = 3;
        let gap = w * 0.06;
        let btn = (w - pad * 2.0 - gap * (cols - 1) as f32) / cols as f32;
        let start_y = disp.bottom + w * 0.08;
        for r_i in 0..rows {
            for c_i in 0..cols {
                let bx = sq.left + pad + c_i as f32 * (btn + gap);
                let by = start_y + r_i as f32 * (btn * 0.72 + gap * 0.8);
                let bc = if c_i == 2 {
                    color(0.98, 0.60, 0.14, 1.0) // iconic macOS Calculator orange column!
                } else {
                    color(0.56, 0.58, 0.62, 0.95)
                };
                if let Ok(bb) = self.rt.CreateSolidColorBrush(&bc, None) {
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: bx,
                                top: by,
                                right: bx + btn,
                                bottom: by + btn * 0.68,
                            },
                            radiusX: w * 0.04,
                            radiusY: w * 0.04,
                        },
                        &bb,
                    );
                }
            }
        }
    }

    unsafe fn draw_launchpad_icon(&self, dst: D2D_RECT_F) {
        let sz = (dst.right - dst.left).max(16.0);
        let pad = sz * 0.06;
        let sq = D2D_RECT_F {
            left: dst.left + pad,
            top: dst.top + pad,
            right: dst.right - pad,
            bottom: dst.bottom - pad,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: sq,
            radiusX: sz * 0.22,
            radiusY: sz * 0.22,
        };
        // Frosted silver-white Apple Big Sur Launchpad squircle.
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color(0.98, 0.99, 1.0, 0.98),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color(0.86, 0.88, 0.92, 0.98),
            },
        ];
        if let Ok(sc) =
            self.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.top,
                },
                endPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.bottom,
                },
            };
            if let Ok(gb) = self.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                self.rt.FillRoundedRectangle(&rr, &gb);
            }
        }
        if let Ok(rim) = self
            .rt
            .CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.12), None)
        {
            self.rt.DrawRoundedRectangle(&rr, &rim, 0.9, None);
        }
        let w = sq.right - sq.left;
        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let step = w * 0.245;
        let cell = w * 0.18;
        let colors: [(f32, f32, f32); 9] = [
            (0.98, 0.36, 0.34),
            (0.98, 0.62, 0.16),
            (0.28, 0.80, 0.44),
            (0.20, 0.72, 0.96),
            (0.20, 0.50, 0.98),
            (0.64, 0.40, 0.94),
            (0.96, 0.40, 0.68),
            (0.36, 0.82, 0.76),
            (0.58, 0.64, 0.72),
        ];
        for row in 0..3 {
            for col in 0..3 {
                let (r, g, b) = colors[row * 3 + col];
                let px = cx + (col as f32 - 1.0) * step;
                let py = cy + (row as f32 - 1.0) * step;
                if let Ok(db) = self.rt.CreateSolidColorBrush(&color(r, g, b, 1.0), None) {
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: px - cell * 0.5,
                                top: py - cell * 0.5,
                                right: px + cell * 0.5,
                                bottom: py + cell * 0.5,
                            },
                            radiusX: cell * 0.28,
                            radiusY: cell * 0.28,
                        },
                        &db,
                    );
                }
            }
        }
    }

    unsafe fn draw_terminal_icon(&self, dst: D2D_RECT_F) {
        let sz = (dst.right - dst.left).max(16.0);
        let pad = sz * 0.06;
        let sq = D2D_RECT_F {
            left: dst.left + pad,
            top: dst.top + pad,
            right: dst.right - pad,
            bottom: dst.bottom - pad,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: sq,
            radiusX: sz * 0.22,
            radiusY: sz * 0.22,
        };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color(0.20, 0.22, 0.26, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color(0.08, 0.09, 0.11, 1.0),
            },
        ];
        if let Ok(sc) =
            self.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.top,
                },
                endPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.bottom,
                },
            };
            if let Ok(gb) = self.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                self.rt.FillRoundedRectangle(&rr, &gb);
            }
        }
        if let Ok(rim) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.22), None)
        {
            self.rt.DrawRoundedRectangle(&rr, &rim, 1.1, None);
        }
        let w = sq.right - sq.left;
        let h = sq.bottom - sq.top;
        if let Ok(fg) = self
            .rt
            .CreateSolidColorBrush(&color(0.95, 0.97, 1.0, 0.98), None)
        {
            let x0 = sq.left + w * 0.24;
            let x1 = sq.left + w * 0.42;
            let y0 = sq.top + h * 0.30;
            let ym = sq.top + h * 0.45;
            let y1 = sq.top + h * 0.60;
            let sw = (sz * 0.068).max(2.0);
            self.rt.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: ym },
                &fg,
                sw,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F { x: x1, y: ym },
                D2D_POINT_2F { x: x0, y: y1 },
                &fg,
                sw,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: sq.left + w * 0.48,
                    y: y1,
                },
                D2D_POINT_2F {
                    x: sq.left + w * 0.72,
                    y: y1,
                },
                &fg,
                sw,
                None,
            );
        }
    }

    unsafe fn draw_settings_icon(&self, dst: D2D_RECT_F) {
        let sz = (dst.right - dst.left).max(16.0);
        let pad = sz * 0.06;
        let sq = D2D_RECT_F {
            left: dst.left + pad,
            top: dst.top + pad,
            right: dst.right - pad,
            bottom: dst.bottom - pad,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: sq,
            radiusX: sz * 0.22,
            radiusY: sz * 0.22,
        };
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color(0.62, 0.65, 0.70, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color(0.36, 0.39, 0.44, 1.0),
            },
        ];
        if let Ok(sc) =
            self.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.top,
                },
                endPoint: D2D_POINT_2F {
                    x: sq.left,
                    y: sq.bottom,
                },
            };
            if let Ok(gb) = self.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                self.rt.FillRoundedRectangle(&rr, &gb);
            }
        }
        if let Ok(rim) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.28), None)
        {
            self.rt.DrawRoundedRectangle(&rr, &rim, 1.0, None);
        }

        let cx = (sq.left + sq.right) * 0.5;
        let cy = (sq.top + sq.bottom) * 0.5;
        let outer_r = (sq.right - sq.left) * 0.29;
        let inner_r = (sq.right - sq.left) * 0.125;

        if let Ok(gear_brush) = self
            .rt
            .CreateSolidColorBrush(&color(0.95, 0.96, 0.98, 0.98), None)
        {
            // 8 gear teeth radiating cleanly around the ring.
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let tx = cx + ang.cos() * (outer_r * 0.95);
                let ty = cy + ang.sin() * (outer_r * 0.95);
                let tooth = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: tx, y: ty },
                    radiusX: outer_r * 0.26,
                    radiusY: outer_r * 0.26,
                };
                self.rt.FillEllipse(&tooth, &gear_brush);
            }
            let ring = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: outer_r,
                radiusY: outer_r,
            };
            self.rt.FillEllipse(&ring, &gear_brush);
        }
        if let Ok(hole_brush) = self
            .rt
            .CreateSolidColorBrush(&color(0.42, 0.45, 0.50, 1.0), None)
        {
            let hole = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: inner_r,
                radiusY: inner_r,
            };
            self.rt.FillEllipse(&hole, &hole_brush);
        }
    }

    unsafe fn draw_fallback_badge(&self, item: &DockItem, dst: D2D_RECT_F) {
        let (r, g, b) = fallback_badge_color(&item.name);
        let sz = (dst.right - dst.left).max(16.0);
        let pad = sz * 0.08;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: dst.left + pad,
                top: dst.top + pad,
                right: dst.right - pad,
                bottom: dst.bottom - pad,
            },
            radiusX: sz * 0.22,
            radiusY: sz * 0.22,
        };
        if let Ok(fill) = self.rt.CreateSolidColorBrush(&color(r, g, b, 0.96), None) {
            self.rt.FillRoundedRectangle(&rr, &fill);
        }
        let initial: String = item
            .name
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "A".to_string());
        let wide: Vec<u16> = initial.encode_utf16().collect();
        if let Ok(txt_brush) = self
            .rt
            .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.98), None)
        {
            self.rt.DrawText(
                &wide,
                &self.badge_format,
                &rr.rect,
                &txt_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    unsafe fn draw_tooltip(
        &self,
        item: &DockItem,
        slot: &crate::dock::magnification::IconSlot,
        position: DockPosition,
        is_dark: bool,
    ) {
        let label = if item.windows.len() > 1 {
            format!("{} ({})", item.name, item.windows.len())
        } else {
            item.name.clone()
        };
        let wide: Vec<u16> = label.encode_utf16().collect();
        let approx_w = (label.chars().count() as f32 * 7.2 + 24.0).clamp(62.0, 230.0);
        let pill_h = 25.0;

        let (px, py) = match position {
            DockPosition::Bottom => (
                slot.x + slot.size * 0.5 - approx_w * 0.5,
                (slot.y - pill_h - 9.0).max(2.0),
            ),
            DockPosition::Left => (
                slot.x + slot.size + 10.0,
                slot.y + slot.size * 0.5 - pill_h * 0.5,
            ),
            DockPosition::Right => (
                (slot.x - approx_w - 10.0).max(2.0),
                slot.y + slot.size * 0.5 - pill_h * 0.5,
            ),
        };

        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: px,
                top: py,
                right: px + approx_w,
                bottom: py + pill_h,
            },
            radiusX: 7.0,
            radiusY: 7.0,
        };
        let bg = if is_dark {
            color(0.14, 0.15, 0.18, 0.92)
        } else {
            color(0.98, 0.98, 0.99, 0.94)
        };
        let border = if is_dark {
            color(1.0, 1.0, 1.0, 0.18)
        } else {
            color(0.0, 0.0, 0.0, 0.13)
        };
        let fg = if is_dark {
            color(0.96, 0.97, 0.99, 0.98)
        } else {
            color(0.10, 0.11, 0.14, 0.98)
        };

        if let Ok(b) = self.rt.CreateSolidColorBrush(&bg, None) {
            self.rt.FillRoundedRectangle(&rr, &b);
        }
        if let Ok(bd) = self.rt.CreateSolidColorBrush(&border, None) {
            self.rt.DrawRoundedRectangle(&rr, &bd, 0.9, None);
        }
        if let Ok(tb) = self.rt.CreateSolidColorBrush(&fg, None) {
            self.rt.DrawText(
                &wide,
                &self.tooltip_format,
                &rr.rect,
                &tb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

impl Drop for DockRenderer {
    fn drop(&mut self) {
        self.icons.drop_bitmaps();
        unsafe {
            if !self.dib.0.is_null() {
                let _ = DeleteObject(self.dib);
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

pub fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

/// Resolves `ThemeMode` into a concrete `is_dark` boolean by querying Windows 11
/// `AppsUseLightTheme` when `ThemeMode::Auto` is active.
pub fn is_dark_theme(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::Auto => {
            unsafe {
                let mut hkey = HKEY::default();
                let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
                if RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_QUERY_VALUE, &mut hkey).is_ok() {
                    let mut value: u32 = 1;
                    let mut size = size_of::<u32>() as u32;
                    let res = RegQueryValueExW(
                        hkey,
                        w!("AppsUseLightTheme"),
                        None,
                        None,
                        Some(&mut value as *mut _ as *mut u8),
                        Some(&mut size),
                    );
                    let _ = RegCloseKey(hkey);
                    if res.is_ok() {
                        return value == 0;
                    }
                }
            }
            true
        }
    }
}

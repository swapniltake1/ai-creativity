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
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetWindowLongPtrW, LoadCursorW, PostMessageW, RegisterClassW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TrackPopupMenu, UpdateLayeredWindow, GWLP_USERDATA, IDC_ARROW,
    MF_SEPARATOR, MF_STRING, SW_HIDE, SW_SHOWNA, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN,
    ULW_ALPHA, WM_APP, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::system_status::{self, SystemStatus};

pub const WM_MACDOCK_MENUBAR_CMD: u32 = WM_APP + 70;
pub const WM_MACDOCK_MENUBAR_APPBAR: u32 = WM_APP + 71;

pub const MB_CMD_SETTINGS: usize = 2001;
pub const MB_CMD_TOGGLE_THEME: usize = 2002;
pub const MB_CMD_RESTORE_TASKBAR: usize = 2003;
pub const MB_CMD_QUIT: usize = 2004;
pub const MB_CMD_OPEN_CC: usize = 2010;
pub const MB_CMD_OPEN_WIFI: usize = 2011;
pub const MB_CMD_OPEN_BATTERY: usize = 2012;
pub const MB_CMD_OPEN_CALENDAR: usize = 2013;
pub const MB_CMD_OPEN_SPOTLIGHT: usize = 2014;
pub const MB_CMD_OPEN_NOTIFS: usize = 2015;
pub const MB_CMD_OPEN_EXPOSE: usize = 2016;
pub const MB_CMD_TOGGLE_FOCUS: usize = 2017;
pub const MB_CMD_OPEN_SCRATCHPAD: usize = 2018;
pub const MB_CMD_VOL_UP: usize = 2019;
pub const MB_CMD_VOL_DOWN: usize = 2020;
pub const MB_CMD_REPAINT: usize = 2099;

const MENUBAR_CLASS: PCWSTR = w!("MacDockMenuBarWindow");
pub const MENUBAR_HEIGHT_DIP: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuZone {
    Logo,
    AppName,
    File,
    Edit,
    View,
    Window,
    Help,
    Battery,
    Wifi,
    Search,
    Notifications,
    ControlCenter,
    Clock,
    SysStats,
    FocusPill,
}

#[derive(Debug, Clone)]
struct HitItem {
    x0: f32,
    x1: f32,
    zone: MenuZone,
}

struct MenuBarCtx {
    dock_hwnd: HWND,
    hover: Option<MenuZone>,
    items: Vec<HitItem>,
    scale: f32,
    tracking_leave: bool,
    bar_bottom_screen: i32,
    bar_left_screen: i32,
}

/// Authentic macOS Big Sur / Sequoia Top Menu Bar implemented as a native Direct2D
/// `ABE_TOP` Win32 AppBar (reserves 28 DIPs so no maximized window overlaps it).
pub struct MacMenuBar {
    hwnd: HWND,
    dock_hwnd: HWND,
    appbar_registered: bool,
    visible: bool,
    active_app_name: String,
    status: SystemStatus,
    unread_notifs: usize,
    focus_remaining_secs: Option<u32>,
    keep_awake_on: bool,
    _d2d: ID2D1Factory,
    _dwrite: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_bold: IDWriteTextFormat,
    fmt_menu: IDWriteTextFormat,
    fmt_clock: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    current_dpi: f32,
}

impl MacMenuBar {
    pub fn new(dock_hwnd: HWND) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(menubar_wndproc),
                hInstance: hinst.into(),
                lpszClassName: MENUBAR_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                MENUBAR_CLASS,
                w!("MacDock Menu Bar"),
                WS_POPUP,
                0,
                0,
                100,
                28,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            let ctx = Box::new(MenuBarCtx {
                dock_hwnd,
                hover: None,
                items: Vec::new(),
                scale: 1.0,
                tracking_leave: false,
                bar_bottom_screen: 28,
                bar_left_screen: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);

            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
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
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;

            let fmt_bold = make_fmt(
                &dwrite,
                13.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_menu = make_fmt(
                &dwrite,
                12.8,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_clock = make_fmt(
                &dwrite,
                12.6,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;

            let mem_dc = CreateCompatibleDC(None);

            Some(Self {
                hwnd,
                dock_hwnd,
                appbar_registered: false,
                visible: false,
                active_app_name: "Finder".to_string(),
                status: SystemStatus::capture(),
                unread_notifs: 0,
                focus_remaining_secs: None,
                keep_awake_on: false,
                _d2d: d2d,
                _dwrite: dwrite,
                rt,
                fmt_bold,
                fmt_menu,
                fmt_clock,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
                current_dpi: 96.0,
            })
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_active_app(&mut self, name: String) -> bool {
        let clean = if name.trim().is_empty() {
            "Desktop".to_string()
        } else {
            name.chars().take(28).collect()
        };
        if self.active_app_name != clean {
            self.active_app_name = clean;
            true
        } else {
            false
        }
    }

    pub fn set_status(&mut self, status: SystemStatus) {
        self.status = status;
    }

    pub fn set_unread_notifs(&mut self, count: usize) -> bool {
        if self.unread_notifs != count {
            self.unread_notifs = count;
            true
        } else {
            false
        }
    }

    pub fn set_focus_and_awake(&mut self, focus_secs: Option<u32>, awake: bool) -> bool {
        let changed = self.focus_remaining_secs != focus_secs || self.keep_awake_on != awake;
        self.focus_remaining_secs = focus_secs;
        self.keep_awake_on = awake;
        changed
    }

    pub fn sync_visibility(&mut self, show: bool, monitor: &MonitorInfo, cfg: &DockConfig) {
        if show {
            self.reserve_top_appbar(monitor);
            if !self.visible {
                self.visible = true;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNA);
                }
            }
            self.render(monitor, cfg);
        } else {
            if self.visible {
                self.visible = false;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            self.release_top_appbar();
        }
    }

    pub fn reserve_top_appbar(&mut self, monitor: &MonitorInfo) {
        let scale = monitor.scale_factor();
        let height_px = (MENUBAR_HEIGHT_DIP * scale).ceil() as i32;
        unsafe {
            if !self.appbar_registered {
                let mut abd = APPBARDATA {
                    cbSize: size_of::<APPBARDATA>() as u32,
                    hWnd: self.hwnd,
                    uCallbackMessage: WM_MACDOCK_MENUBAR_APPBAR,
                    ..Default::default()
                };
                if SHAppBarMessage(ABM_NEW, &mut abd) != 0 {
                    self.appbar_registered = true;
                }
            }
            if self.appbar_registered {
                let rc = RECT {
                    left: monitor.bounds.left,
                    top: monitor.bounds.top,
                    right: monitor.bounds.right,
                    bottom: monitor.bounds.top + height_px,
                };
                let mut abd = APPBARDATA {
                    cbSize: size_of::<APPBARDATA>() as u32,
                    hWnd: self.hwnd,
                    uEdge: ABE_TOP,
                    rc,
                    ..Default::default()
                };
                let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
                abd.rc.bottom = abd.rc.top + height_px;
                let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
            }
        }
    }

    pub fn release_top_appbar(&mut self) {
        if !self.appbar_registered {
            return;
        }
        unsafe {
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
        self.appbar_registered = false;
    }

    pub fn render(&mut self, monitor: &MonitorInfo, cfg: &DockConfig) {
        if !self.visible {
            return;
        }
        let dpi_f = monitor.dpi_x.max(96) as f32;
        let scale = dpi_f / 96.0;
        let phys_w = monitor.bounds.width().max(1);
        let phys_h = (MENUBAR_HEIGHT_DIP * scale).ceil() as i32;
        let w_dip = phys_w as f32 / scale;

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
        let mb_alpha = cfg.menubar_opacity.clamp(0.35, 0.98);
        let (ar, ag, ab) = cfg.accent_color.rgb();
        let accent = color(ar, ag, ab, 1.0);
        let bg = if is_dark {
            color(0.11, 0.12, 0.15, mb_alpha)
        } else {
            color(0.95, 0.96, 0.98, mb_alpha)
        };
        let fg = if is_dark {
            color(0.98, 0.99, 1.0, 0.96)
        } else {
            color(0.08, 0.09, 0.11, 0.94)
        };
        let fg_muted = if is_dark {
            color(0.82, 0.84, 0.88, 0.65)
        } else {
            color(0.25, 0.27, 0.32, 0.60)
        };
        let hover_bg = if is_dark {
            color(1.0, 1.0, 1.0, 0.16)
        } else {
            color(0.0, 0.0, 0.0, 0.09)
        };
        let hairline = if is_dark {
            color(1.0, 1.0, 1.0, 0.12)
        } else {
            color(0.0, 0.0, 0.0, 0.08)
        };

        let mut items = Vec::new();

        unsafe {
            let hover = {
                let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *const MenuBarCtx;
                if !ptr.is_null() {
                    (*ptr).hover
                } else {
                    None
                }
            };

            let rc = RECT {
                left: 0,
                top: 0,
                right: phys_w,
                bottom: phys_h,
            };
            if self.rt.BindDC(self.mem_dc, &rc).is_err() {
                return;
            }
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

            // Translucent full-width macOS menu bar surface.
            if let Ok(b) = self.rt.CreateSolidColorBrush(&bg, None) {
                self.rt.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w_dip,
                        bottom: MENUBAR_HEIGHT_DIP,
                    },
                    &b,
                );
            }
            // Subtle bottom 1px hairline.
            if let Ok(lb) = self.rt.CreateSolidColorBrush(&hairline, None) {
                self.rt.DrawLine(
                    D2D_POINT_2F {
                        x: 0.0,
                        y: MENUBAR_HEIGHT_DIP - 0.5,
                    },
                    D2D_POINT_2F {
                        x: w_dip,
                        y: MENUBAR_HEIGHT_DIP - 0.5,
                    },
                    &lb,
                    1.0,
                    None,
                );
            }

            let cy = MENUBAR_HEIGHT_DIP * 0.5;
            let mut x = 10.0;

            // Left 1: Minimalist system mark (classic macOS top-left menu slot).
            let logo_w = 30.0;
            if hover == Some(MenuZone::Logo) {
                self.draw_hover(x, logo_w, hover_bg);
            }
            self.draw_logo_mark(x + logo_w * 0.5, cy, fg);
            items.push(HitItem {
                x0: x,
                x1: x + logo_w,
                zone: MenuZone::Logo,
            });
            x += logo_w + 4.0;

            // Left 2: Active application name (bold, like "Finder" / "Messages" / "Chrome").
            let app_w =
                (self.active_app_name.chars().count() as f32 * 7.8 + 16.0).clamp(52.0, 210.0);
            if hover == Some(MenuZone::AppName) {
                self.draw_hover(x, app_w, hover_bg);
            }
            draw_text(
                &self.rt,
                &self.active_app_name,
                x + 8.0,
                app_w - 12.0,
                &self.fmt_bold,
                fg,
            );
            items.push(HitItem {
                x0: x,
                x1: x + app_w,
                zone: MenuZone::AppName,
            });
            x += app_w + 2.0;

            // Left 3: macOS menu labels (File, Edit, View, Window, Help) — customizable!
            if cfg.show_menubar_menus {
                let menus = [
                    ("File", 38.0, MenuZone::File),
                    ("Edit", 38.0, MenuZone::Edit),
                    ("View", 44.0, MenuZone::View),
                    ("Window", 62.0, MenuZone::Window),
                    ("Help", 44.0, MenuZone::Help),
                ];
                for (lbl, mw, zone) in menus {
                    if hover == Some(zone) {
                        self.draw_hover(x, mw, hover_bg);
                    }
                    draw_text(&self.rt, lbl, x + 8.0, mw - 12.0, &self.fmt_menu, fg);
                    items.push(HitItem {
                        x0: x,
                        x1: x + mw,
                        zone,
                    });
                    x += mw;
                }
            }

            // Right side (right-to-left layout matching Apple's Big Sur / Sequoia screenshots).
            let mut rx = w_dip - 10.0;

            // Right 1: Customizable macOS Date & Time ("Wed 30 Dec  11:03 AM", 24h, seconds, date toggle).
            let clock_str = self.status.formatted_clock(
                cfg.clock_format_24h,
                cfg.show_clock_seconds,
                cfg.show_clock_date,
            );
            let clk_w = (clock_str.chars().count() as f32 * 6.9 + 18.0).clamp(64.0, 210.0);
            rx -= clk_w;
            if hover == Some(MenuZone::Clock) {
                self.draw_hover(rx, clk_w, hover_bg);
            }
            draw_text(
                &self.rt,
                &clock_str,
                rx + 4.0,
                clk_w - 10.0,
                &self.fmt_clock,
                fg,
            );
            items.push(HitItem {
                x0: rx,
                x1: rx + clk_w,
                zone: MenuZone::Clock,
            });
            rx -= 2.0;

            // Right 1.5: Notification Center bell icon (with accent unread dot!).
            if cfg.show_menubar_bell {
                let bl_w = 26.0;
                rx -= bl_w;
                if hover == Some(MenuZone::Notifications) {
                    self.draw_hover(rx, bl_w, hover_bg);
                }
                self.draw_bell_icon(rx + bl_w * 0.5, cy, fg, self.unread_notifs > 0, accent);
                items.push(HitItem {
                    x0: rx,
                    x1: rx + bl_w,
                    zone: MenuZone::Notifications,
                });
                rx -= 2.0;
            }

            // Right 2: Iconic macOS Control Center double-toggle icon.
            let cc_w = 28.0;
            rx -= cc_w;
            if hover == Some(MenuZone::ControlCenter) {
                self.draw_hover(rx, cc_w, hover_bg);
            }
            self.draw_control_center_icon(rx + cc_w * 0.5, cy, fg);
            items.push(HitItem {
                x0: rx,
                x1: rx + cc_w,
                zone: MenuZone::ControlCenter,
            });
            rx -= 4.0;

            // Right 3: Spotlight magnifying glass.
            if cfg.show_menubar_spotlight {
                let sp_w = 28.0;
                rx -= sp_w;
                if hover == Some(MenuZone::Search) {
                    self.draw_hover(rx, sp_w, hover_bg);
                }
                self.draw_search_icon(rx + sp_w * 0.5, cy, fg);
                items.push(HitItem {
                    x0: rx,
                    x1: rx + sp_w,
                    zone: MenuZone::Search,
                });
                rx -= 4.0;
            }

            // Right 4: Wi-Fi arcs.
            if cfg.show_menubar_wifi {
                let wf_w = 28.0;
                rx -= wf_w;
                if hover == Some(MenuZone::Wifi) {
                    self.draw_hover(rx, wf_w, hover_bg);
                }
                self.draw_wifi_icon(rx + wf_w * 0.5, cy, fg, fg_muted);
                items.push(HitItem {
                    x0: rx,
                    x1: rx + wf_w,
                    zone: MenuZone::Wifi,
                });
                rx -= 4.0;
            }

            // Right 5: Battery (if laptop has battery).
            if cfg.show_menubar_battery {
                if let Some(pct) = self.status.battery_percent {
                    let bat_w = 34.0;
                    rx -= bat_w;
                    if hover == Some(MenuZone::Battery) {
                        self.draw_hover(rx, bat_w, hover_bg);
                    }
                    self.draw_battery_icon(
                        rx + 5.0,
                        cy,
                        pct,
                        self.status.battery_charging,
                        fg,
                        is_dark,
                    );
                    items.push(HitItem {
                        x0: rx,
                        x1: rx + bat_w,
                        zone: MenuZone::Battery,
                    });
                    rx -= 4.0;
                }
            }

            // Right 6: Live Focus / Pomodoro countdown pill (shown only when timer is running).
            if let Some(rem) = self.focus_remaining_secs {
                let mins = rem / 60;
                let secs = rem % 60;
                let ftxt = format!("● {:02}:{:02}", mins, secs);
                let fw = 64.0;
                rx -= fw;
                if let Ok(fb) = self
                    .rt
                    .CreateSolidColorBrush(&color(ar, ag, ab, 0.22), None)
                {
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: rx,
                                top: 4.0,
                                right: rx + fw,
                                bottom: MENUBAR_HEIGHT_DIP - 4.0,
                            },
                            radiusX: 9.0,
                            radiusY: 9.0,
                        },
                        &fb,
                    );
                }
                draw_text(&self.rt, &ftxt, rx + 4.0, fw - 8.0, &self.fmt_clock, accent);
                items.push(HitItem {
                    x0: rx,
                    x1: rx + fw,
                    zone: MenuZone::FocusPill,
                });
                rx -= 6.0;
            }

            // Right 7: Live CPU / RAM chip (`CPU 6% · 7.4G`) + Caffeine dot when awake.
            if cfg.show_cpu_ram_in_menubar {
                let sys_txt = if self.keep_awake_on {
                    format!("☕ {}", self.status.compact_sys_label())
                } else {
                    self.status.compact_sys_label()
                };
                let sw = (sys_txt.chars().count() as f32 * 6.5 + 14.0).clamp(86.0, 148.0);
                rx -= sw;
                if hover == Some(MenuZone::SysStats) {
                    self.draw_hover(rx, sw, hover_bg);
                }
                draw_text(
                    &self.rt,
                    &sys_txt,
                    rx + 2.0,
                    sw - 6.0,
                    &self.fmt_clock,
                    fg_muted,
                );
                items.push(HitItem {
                    x0: rx,
                    x1: rx + sw,
                    zone: MenuZone::SysStats,
                });
            } else if self.keep_awake_on {
                let cw = 26.0;
                rx -= cw;
                draw_text(&self.rt, "☕", rx + 2.0, cw - 4.0, &self.fmt_clock, accent);
                items.push(HitItem {
                    x0: rx,
                    x1: rx + cw,
                    zone: MenuZone::ControlCenter,
                });
            }

            let _ = self.rt.EndDraw(None, None);

            // Sync hit regions for mouse events.
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut MenuBarCtx;
            if !ptr.is_null() {
                (*ptr).items = items;
                (*ptr).scale = scale;
                (*ptr).dock_hwnd = self.dock_hwnd;
                (*ptr).bar_left_screen = monitor.bounds.left;
                (*ptr).bar_bottom_screen = monitor.bounds.top + phys_h;
            }

            let dst_pt = POINT {
                x: monitor.bounds.left,
                y: monitor.bounds.top,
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

    unsafe fn draw_hover(&self, x: f32, w: f32, c: D2D1_COLOR_F) {
        if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: 3.0,
                        right: x + w,
                        bottom: MENUBAR_HEIGHT_DIP - 3.0,
                    },
                    radiusX: 5.0,
                    radiusY: 5.0,
                },
                &b,
            );
        }
    }

    unsafe fn draw_logo_mark(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F) {
        // Sleek monochrome minimalist 2x2 diamond-rounded emblem inspired by macOS system menu.
        if let Ok(b) = self.rt.CreateSolidColorBrush(&fg, None) {
            let s = 5.4_f32;
            let gap = 1.6_f32;
            for (dx, dy) in [
                (-s - gap * 0.5, -s - gap * 0.5),
                (gap * 0.5, -s - gap * 0.5),
                (-s - gap * 0.5, gap * 0.5),
                (gap * 0.5, gap * 0.5),
            ] {
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx + dx,
                            top: cy + dy,
                            right: cx + dx + s,
                            bottom: cy + dy + s,
                        },
                        radiusX: 1.4,
                        radiusY: 1.4,
                    },
                    &b,
                );
            }
        }
    }

    unsafe fn draw_control_center_icon(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F) {
        // Iconic macOS Big Sur / Sequoia two-pill Control Center toggle glyph.
        if let Ok(b) = self.rt.CreateSolidColorBrush(&fg, None) {
            // Top pill outline + left filled dot
            let top_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 7.0,
                    top: cy - 6.0,
                    right: cx + 7.0,
                    bottom: cy - 1.0,
                },
                radiusX: 2.5,
                radiusY: 2.5,
            };
            self.rt.DrawRoundedRectangle(&top_rr, &b, 1.15, None);
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx - 4.3,
                        y: cy - 3.5,
                    },
                    radiusX: 1.9,
                    radiusY: 1.9,
                },
                &b,
            );
            // Bottom pill filled bar with right white/hollow dot (classic Apple toggle).
            let bot_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 7.0,
                    top: cy + 1.0,
                    right: cx + 7.0,
                    bottom: cy + 6.0,
                },
                radiusX: 2.5,
                radiusY: 2.5,
            };
            self.rt.DrawRoundedRectangle(&bot_rr, &b, 1.15, None);
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx + 4.3,
                        y: cy + 3.5,
                    },
                    radiusX: 1.9,
                    radiusY: 1.9,
                },
                &b,
            );
        }
    }

    unsafe fn draw_search_icon(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F) {
        if let Ok(b) = self.rt.CreateSolidColorBrush(&fg, None) {
            self.rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: cx - 1.5,
                        y: cy - 1.5,
                    },
                    radiusX: 5.0,
                    radiusY: 5.0,
                },
                &b,
                1.45,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx + 2.2,
                    y: cy + 2.2,
                },
                D2D_POINT_2F {
                    x: cx + 5.8,
                    y: cy + 5.8,
                },
                &b,
                1.55,
                None,
            );
        }
    }

    unsafe fn draw_wifi_icon(&self, cx: f32, cy: f32, fg: D2D1_COLOR_F, muted: D2D1_COLOR_F) {
        let connected = self.status.wifi_connected;
        let sig = self.status.wifi_signal;
        let bars = if !connected {
            0
        } else if sig >= 70 {
            3
        } else if sig >= 35 {
            2
        } else {
            1
        };
        let dc = if connected { fg } else { muted };
        if let Ok(b) = self.rt.CreateSolidColorBrush(&dc, None) {
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy + 4.6 },
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                &b,
            );
        }
        for (idx, &rad) in [4.2_f32, 7.0, 9.8].iter().enumerate() {
            let bc = if idx < bars { fg } else { muted };
            if let Ok(b) = self.rt.CreateSolidColorBrush(&bc, None) {
                let segs = 6;
                let a0 = -std::f32::consts::FRAC_PI_4 - 0.1;
                let a1 = -3.0 * std::f32::consts::FRAC_PI_4 + 0.1;
                for s in 0..segs {
                    let ang0 = a1 + (a0 - a1) * (s as f32 / segs as f32);
                    let ang1 = a1 + (a0 - a1) * ((s + 1) as f32 / segs as f32);
                    self.rt.DrawLine(
                        D2D_POINT_2F {
                            x: cx + ang0.cos() * rad,
                            y: cy + 4.8 + ang0.sin() * rad,
                        },
                        D2D_POINT_2F {
                            x: cx + ang1.cos() * rad,
                            y: cy + 4.8 + ang1.sin() * rad,
                        },
                        &b,
                        1.35,
                        None,
                    );
                }
            }
        }
    }

    unsafe fn draw_bell_icon(
        &self,
        cx: f32,
        cy: f32,
        fg: D2D1_COLOR_F,
        has_unread: bool,
        accent: D2D1_COLOR_F,
    ) {
        if let Ok(b) = self.rt.CreateSolidColorBrush(&fg, None) {
            // Simple crisp bell dome + brim + clapper dot
            self.rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy - 1.2 },
                    radiusX: 4.5,
                    radiusY: 4.8,
                },
                &b,
                1.35,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F {
                    x: cx - 6.0,
                    y: cy + 3.4,
                },
                D2D_POINT_2F {
                    x: cx + 6.0,
                    y: cy + 3.4,
                },
                &b,
                1.4,
                None,
            );
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy + 5.6 },
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                &b,
            );
        }
        if has_unread {
            if let Ok(dot) = self.rt.CreateSolidColorBrush(&accent, None) {
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: cx + 5.2,
                            y: cy - 5.2,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    },
                    &dot,
                );
            }
        }
    }

    unsafe fn draw_battery_icon(
        &self,
        x: f32,
        cy: f32,
        pct: u32,
        charging: bool,
        fg: D2D1_COLOR_F,
        is_dark: bool,
    ) {
        let bw = 21.0;
        let bh = 11.0;
        let by = cy - bh * 0.5;
        let outline = if is_dark {
            color(1.0, 1.0, 1.0, 0.55)
        } else {
            color(0.08, 0.09, 0.12, 0.50)
        };
        if let Ok(ob) = self.rt.CreateSolidColorBrush(&outline, None) {
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: by,
                        right: x + bw,
                        bottom: by + bh,
                    },
                    radiusX: 2.8,
                    radiusY: 2.8,
                },
                &ob,
                1.1,
                None,
            );
            self.rt.FillRectangle(
                &D2D_RECT_F {
                    left: x + bw + 1.0,
                    top: cy - 2.2,
                    right: x + bw + 2.5,
                    bottom: cy + 2.2,
                },
                &ob,
            );
        }
        let fc = if charging {
            color(0.20, 0.78, 0.35, 0.96)
        } else if pct <= 20 {
            color(0.95, 0.28, 0.26, 0.96)
        } else {
            fg
        };
        let fw = ((bw - 3.6) * (pct as f32 / 100.0)).max(2.0);
        if let Ok(fb) = self.rt.CreateSolidColorBrush(&fc, None) {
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
            if let Ok(hbm) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            {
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

impl Drop for MacMenuBar {
    fn drop(&mut self) {
        self.release_top_appbar();
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut MenuBarCtx;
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

unsafe extern "system" fn menubar_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MenuBarCtx;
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
                .items
                .iter()
                .find(|it| x >= it.x0 && x <= it.x1)
                .map(|it| it.zone);
            if next != ctx.hover {
                ctx.hover = next;
                let _ = PostMessageW(
                    ctx.dock_hwnd,
                    WM_MACDOCK_MENUBAR_CMD,
                    WPARAM(MB_CMD_REPAINT),
                    LPARAM(0),
                );
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ctx.tracking_leave = false;
            ctx.hover = None;
            let _ = PostMessageW(
                ctx.dock_hwnd,
                WM_MACDOCK_MENUBAR_CMD,
                WPARAM(MB_CMD_REPAINT),
                LPARAM(0),
            );
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / ctx.scale.max(1.0);
            if let Some(hit) = ctx
                .items
                .iter()
                .find(|it| x >= it.x0 && x <= it.x1)
                .cloned()
            {
                let screen_x = ctx.bar_left_screen + (hit.x0 * ctx.scale) as i32;
                let screen_y = ctx.bar_bottom_screen;
                match hit.zone {
                    MenuZone::Logo | MenuZone::AppName => {
                        show_popup(hwnd, ctx.dock_hwnd, screen_x, screen_y, hit.zone);
                    }
                    MenuZone::File
                    | MenuZone::Edit
                    | MenuZone::View
                    | MenuZone::Window
                    | MenuZone::Help => {
                        show_popup(hwnd, ctx.dock_hwnd, screen_x, screen_y, hit.zone);
                    }
                    MenuZone::Battery => {
                        let right_px = ctx.bar_left_screen + (hit.x1 * ctx.scale) as i32;
                        let packed = ((screen_y as isize) << 16) | ((right_px as isize) & 0xFFFF);
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_OPEN_BATTERY),
                            LPARAM(packed),
                        );
                    }
                    MenuZone::Wifi => {
                        let right_px = ctx.bar_left_screen + (hit.x1 * ctx.scale) as i32;
                        let packed = ((screen_y as isize) << 16) | ((right_px as isize) & 0xFFFF);
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_OPEN_WIFI),
                            LPARAM(packed),
                        );
                    }
                    MenuZone::ControlCenter => {
                        let right_px = ctx.bar_left_screen + (hit.x1 * ctx.scale) as i32;
                        let packed = ((screen_y as isize) << 16) | ((right_px as isize) & 0xFFFF);
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_OPEN_CC),
                            LPARAM(packed),
                        );
                    }
                    MenuZone::Search => {
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_OPEN_SPOTLIGHT),
                            LPARAM(0),
                        );
                    }
                    MenuZone::Clock => {
                        let right_px = ctx.bar_left_screen + (hit.x1 * ctx.scale) as i32;
                        let packed = ((screen_y as isize) << 16) | ((right_px as isize) & 0xFFFF);
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_OPEN_CALENDAR),
                            LPARAM(packed),
                        );
                    }
                    MenuZone::Notifications => {
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_OPEN_NOTIFS),
                            LPARAM(0),
                        );
                    }
                    MenuZone::SysStats => {
                        let _ = crate::windows::shortcut_resolver::launch_target("taskmgr.exe", "");
                    }
                    MenuZone::FocusPill => {
                        let _ = PostMessageW(
                            ctx.dock_hwnd,
                            WM_MACDOCK_MENUBAR_CMD,
                            WPARAM(MB_CMD_TOGGLE_FOCUS),
                            LPARAM(0),
                        );
                    }
                }
            }
            LRESULT(0)
        }
        0x020A => {
            // WM_MOUSEWHEEL on Top Menu Bar adjusts system volume smoothly!
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let cmd = if delta > 0 {
                MB_CMD_VOL_UP
            } else {
                MB_CMD_VOL_DOWN
            };
            let _ = PostMessageW(
                ctx.dock_hwnd,
                WM_MACDOCK_MENUBAR_CMD,
                WPARAM(cmd),
                LPARAM(0),
            );
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_popup(hwnd: HWND, dock_hwnd: HWND, x: i32, y: i32, zone: MenuZone) {
    let Ok(menu) = CreatePopupMenu() else { return };
    match zone {
        MenuZone::Logo | MenuZone::AppName => {
            let _ = AppendMenuW(menu, MF_STRING, 1, w!("About This PC"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MB_CMD_SETTINGS,
                w!("System Settings... (MacDock)"),
            );
            let _ = AppendMenuW(menu, MF_STRING, 2, w!("Open Start Menu"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MB_CMD_RESTORE_TASKBAR,
                w!("Restore Windows Taskbar"),
            );
            let _ = AppendMenuW(menu, MF_STRING, MB_CMD_QUIT, w!("Quit MacDock"));
        }
        MenuZone::File => {
            let _ = AppendMenuW(menu, MF_STRING, 13, w!("New Window / Tab (Ctrl+N)"));
            let _ = AppendMenuW(menu, MF_STRING, 14, w!("Open... (Ctrl+O)"));
            let _ = AppendMenuW(menu, MF_STRING, 15, w!("Save (Ctrl+S)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 10, w!("New File Explorer Window"));
            let _ = AppendMenuW(menu, MF_STRING, 11, w!("Open Windows Settings"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 16, w!("Close Tab (Ctrl+W)"));
            let _ = AppendMenuW(menu, MF_STRING, 12, w!("Close Active Window (Alt+F4)"));
        }
        MenuZone::Edit => {
            let _ = AppendMenuW(menu, MF_STRING, 20, w!("Undo (Ctrl+Z)"));
            let _ = AppendMenuW(menu, MF_STRING, 25, w!("Redo (Ctrl+Y)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 21, w!("Cut (Ctrl+X)"));
            let _ = AppendMenuW(menu, MF_STRING, 22, w!("Copy (Ctrl+C)"));
            let _ = AppendMenuW(menu, MF_STRING, 23, w!("Paste (Ctrl+V)"));
            let _ = AppendMenuW(menu, MF_STRING, 24, w!("Select All (Ctrl+A)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 26, w!("Find (Ctrl+F)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 27, w!("Clipboard History (Win+V)"));
            let _ = AppendMenuW(menu, MF_STRING, 28, w!("Emoji & Symbols (Win+.)"));
        }
        MenuZone::View => {
            let _ = AppendMenuW(menu, MF_STRING, 40, w!("Zoom In (Ctrl++)"));
            let _ = AppendMenuW(menu, MF_STRING, 41, w!("Zoom Out (Ctrl+-)"));
            let _ = AppendMenuW(menu, MF_STRING, 42, w!("Actual Size (Ctrl+0)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 43, w!("Toggle Full Screen (F11)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MB_CMD_TOGGLE_THEME,
                w!("Toggle Light / Dark Theme"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MB_CMD_SETTINGS,
                w!("Customize Dock & Appearance..."),
            );
        }
        MenuZone::Window => {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                50,
                w!("Mission Control / All Windows (Ctrl+Alt+W)"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 33, w!("Minimize Active Window"));
            let _ = AppendMenuW(menu, MF_STRING, 34, w!("Maximize / Restore"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 35, w!("Tile Left Half (Ctrl+Alt+←)"));
            let _ = AppendMenuW(menu, MF_STRING, 36, w!("Tile Right Half (Ctrl+Alt+→)"));
            let _ = AppendMenuW(menu, MF_STRING, 51, w!("Tile Top Half"));
            let _ = AppendMenuW(menu, MF_STRING, 52, w!("Tile Bottom Half"));
            let _ = AppendMenuW(menu, MF_STRING, 53, w!("Center Large (Ctrl+Alt+C)"));
            let _ = AppendMenuW(menu, MF_STRING, 54, w!("Move to Next Monitor (Ctrl+Alt+N)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, 37, w!("Next Window (Alt+Tab)"));
            let _ = AppendMenuW(menu, MF_STRING, 30, w!("Show Desktop (Win+D)"));
            let _ = AppendMenuW(menu, MF_STRING, 31, w!("Task View (Win+Tab)"));
            let _ = AppendMenuW(menu, MF_STRING, 32, w!("Open Control Center"));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MB_CMD_OPEN_NOTIFS,
                w!("Notifications Center"),
            );
        }
        MenuZone::Help => {
            let _ = AppendMenuW(menu, MF_STRING, MB_CMD_SETTINGS, w!("MacDock Settings..."));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MB_CMD_RESTORE_TASKBAR,
                w!("Restore Windows Taskbar"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, MB_CMD_QUIT, w!("Quit MacDock"));
        }
        _ => {}
    }

    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
        x,
        y,
        0,
        hwnd,
        None,
    )
    .0 as usize;
    let _ = DestroyMenu(menu);

    match cmd {
        1 => {
            let _ = crate::windows::shortcut_resolver::launch_target("ms-settings:about", "");
        }
        2 => system_status::open_start_menu(),
        10 => {
            let _ = crate::windows::shortcut_resolver::launch_target("explorer.exe", "");
        }
        11 => {
            let _ = crate::windows::shortcut_resolver::launch_target("ms-settings:", "");
        }
        12 => system_status::send_alt_f4(),
        13 => system_status::send_ctrl_key(b'N'),
        14 => system_status::send_ctrl_key(b'O'),
        15 => system_status::send_ctrl_key(b'S'),
        16 => system_status::send_ctrl_key(b'W'),
        20 => system_status::send_ctrl_key(b'Z'),
        21 => system_status::send_ctrl_key(b'X'),
        22 => system_status::send_ctrl_key(b'C'),
        23 => system_status::send_ctrl_key(b'V'),
        24 => system_status::send_ctrl_key(b'A'),
        25 => system_status::send_ctrl_key(b'Y'),
        26 => system_status::send_ctrl_key(b'F'),
        27 => system_status::open_clipboard_history(),
        28 => system_status::open_emoji_picker(),
        30 => system_status::send_win_key(b'D'),
        31 => system_status::open_task_view(),
        32 => {
            let _ = PostMessageW(
                dock_hwnd,
                WM_MACDOCK_MENUBAR_CMD,
                WPARAM(MB_CMD_OPEN_CC),
                LPARAM(0),
            );
        }
        33 => crate::windows::window_manager::minimize_foreground_window(),
        34 => crate::windows::window_manager::toggle_maximize_foreground_window(),
        35 => crate::windows::window_manager::snap_foreground_window(
            crate::windows::window_manager::WindowSnap::LeftHalf,
        ),
        36 => crate::windows::window_manager::snap_foreground_window(
            crate::windows::window_manager::WindowSnap::RightHalf,
        ),
        37 => system_status::send_alt_tab(),
        40 => system_status::send_ctrl_key(0xBB), // VK_OEM_PLUS
        41 => system_status::send_ctrl_key(0xBD), // VK_OEM_MINUS
        42 => system_status::send_ctrl_key(b'0'),
        43 => system_status::send_vk(0x7A), // VK_F11
        50 => {
            let _ = PostMessageW(
                dock_hwnd,
                WM_MACDOCK_MENUBAR_CMD,
                WPARAM(MB_CMD_OPEN_EXPOSE),
                LPARAM(0),
            );
        }
        51 => crate::windows::window_manager::snap_foreground_window(
            crate::windows::window_manager::WindowSnap::TopHalf,
        ),
        52 => crate::windows::window_manager::snap_foreground_window(
            crate::windows::window_manager::WindowSnap::BottomHalf,
        ),
        53 => crate::windows::window_manager::snap_foreground_window(
            crate::windows::window_manager::WindowSnap::CenterLarge,
        ),
        54 => crate::windows::window_manager::snap_foreground_window(
            crate::windows::window_manager::WindowSnap::NextMonitor,
        ),
        MB_CMD_OPEN_NOTIFS
        | MB_CMD_SETTINGS
        | MB_CMD_TOGGLE_THEME
        | MB_CMD_RESTORE_TASKBAR
        | MB_CMD_QUIT => {
            let _ = PostMessageW(dock_hwnd, WM_MACDOCK_MENUBAR_CMD, WPARAM(cmd), LPARAM(0));
        }
        _ => {}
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

unsafe fn draw_text(
    rt: &ID2D1DCRenderTarget,
    text: &str,
    x: f32,
    w: f32,
    fmt: &IDWriteTextFormat,
    c: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawText(
            &wide,
            fmt,
            &D2D_RECT_F {
                left: x,
                top: 0.0,
                right: x + w.max(4.0),
                bottom: MENUBAR_HEIGHT_DIP,
            },
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

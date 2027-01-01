use std::mem::size_of;
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1HwndRenderTarget, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect, HBRUSH};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetCapture;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW,
    PostMessageW, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, IDC_ARROW, SW_SHOW, WM_APP, WM_CLOSE, WM_CREATE,
    WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SIZE, WNDCLASSW,
    WS_CAPTION, WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

use crate::dock::renderer::is_dark_theme;
use crate::models::application::normalize_app_id;
use crate::models::{
    AccentColor, AnimationSpeed, AppearanceProfile, CornerStyle, DockConfig, DockPosition,
    IconStyle, MonitorInfo, MonitorTarget, PinnedApp, TaskbarMode, ThemeMode, WidgetStyle,
};
use crate::services::{configuration, logging, recovery};
use crate::windows::{display_manager, shortcut_resolver, startup_manager};

pub const WM_MACDOCK_CONFIG_UPDATED: u32 = WM_APP + 40;
pub const WM_MACDOCK_SETTINGS_CLOSED: u32 = WM_APP + 41;
pub const WM_MACDOCK_RESTORE_TASKBAR: u32 = WM_APP + 42;

const WIN_CLASS: PCWSTR = w!("MacDockSettingsWindow");
const WIN_W: i32 = 810;
const WIN_H: i32 = 668;
const SIDEBAR_W: f32 = 196.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    General = 0,
    Appearance = 1,
    MenuBar = 2,
    Widget = 3,
    Alerts = 4,
    Taskbar = 5,
    Pinned = 6,
    Displays = 7,
    About = 8,
}

impl Tab {
    fn all() -> &'static [Tab] {
        &[
            Tab::General,
            Tab::Appearance,
            Tab::MenuBar,
            Tab::Widget,
            Tab::Alerts,
            Tab::Taskbar,
            Tab::Pinned,
            Tab::Displays,
            Tab::About,
        ]
    }
    fn label(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Appearance => "Appearance",
            Tab::MenuBar => "Menu Bar",
            Tab::Widget => "Desktop Widget",
            Tab::Alerts => "Alerts & Corners",
            Tab::Taskbar => "Taskbar & Hide",
            Tab::Pinned => "Pinned Apps",
            Tab::Displays => "Displays",
            Tab::About => "About & Reset",
        }
    }
}

#[derive(Clone)]
enum HitAction {
    SwitchTab(Tab),
    ToggleStartup,
    ToggleVisible,
    ToggleClickMinimize,
    ToggleBounce,
    ToggleTooltips,
    ToggleIndicators,
    ToggleShowRunning,
    ToggleRecycleBin,
    ToggleDownloads,
    ToggleWindowPreviews,
    ToggleSmartFullscreen,
    ToggleSecondaryFilter,
    ToggleAutoHide,
    ToggleStatusTray,
    ToggleMagnification,
    ToggleSeparators,
    ToggleWindowBadge,
    ToggleScrollCycle,
    ToggleScrollVol,
    ToggleAutoTrimRam,
    SetTheme(ThemeMode),
    SetAccent(AccentColor),
    ApplyProfile(AppearanceProfile),
    SetCornerStyle(CornerStyle),
    SetIconStyle(IconStyle),
    CycleDotStyle,
    SetPosition(DockPosition),
    SetAnimSpeed(AnimationSpeed),
    // Menu Bar
    ToggleShowMenuBar,
    ToggleMbMenus,
    ToggleMbCpuRam,
    ToggleMbWifi,
    ToggleMbBattery,
    ToggleMbSpotlight,
    ToggleMbBell,
    ToggleClock24h,
    ToggleClockSeconds,
    ToggleClockDate,
    ToggleKeepAwake,
    ToggleFocusBadges,
    // Desktop Widget
    ToggleWidget,
    SetWidgetStyle(WidgetStyle),
    ToggleWidgetOnTop,
    ResetWidgetPos,
    // Alerts, Clipboard & Hot Corners
    ToggleAutoNotifs,
    ToggleNotifySystem,
    ToggleNotifyDownloads,
    ToggleClipEnabled,
    ToggleClipSensitive,
    ToggleClipClearExit,
    ToggleHotCorners,
    CycleCorner(u8),
    // Taskbar & Displays
    SetTaskbarMode(TaskbarMode),
    RestoreTaskbarNow,
    SetMonitor(MonitorTarget),
    MovePinUp(usize),
    MovePinDown(usize),
    RemovePin(usize),
    PinScrollUp,
    PinScrollDown,
    AddPinDialog,
    WinClose,
    WinMinimize,
    WinToggleMax,
    TrimRamNow,
    ExportConfig,
    ImportConfig,
    OpenConfigFolder,
    OpenLogsFolder,
    RestoreDefaults,
}

#[derive(Clone)]
struct HitRegion {
    rect: D2D_RECT_F,
    action: HitAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SliderId {
    IconSize,
    IconSpacing,
    Magnification,
    Transparency,
    ScreenMargin,
    MenuBarOpacity,
    WidgetOpacity,
    FocusMinutes,
    NotifDuration,
    HotCornerDelay,
}

#[derive(Clone)]
struct SliderRegion {
    rect: D2D_RECT_F,
    id: SliderId,
    min: f32,
    max: f32,
}

struct SettingsState {
    dock_hwnd: HWND,
    config: Arc<Mutex<DockConfig>>,
    active_tab: Tab,
    pins_scroll: usize,
    tl_hover: bool,
    monitors: Vec<MonitorInfo>,
    hits: Vec<HitRegion>,
    sliders: Vec<SliderRegion>,
    dragging_slider: Option<SliderRegion>,
    rt: Option<ID2D1HwndRenderTarget>,
    dwrite: Option<IDWriteFactory>,
    fmt_title: Option<IDWriteTextFormat>,
    fmt_section: Option<IDWriteTextFormat>,
    fmt_body: Option<IDWriteTextFormat>,
    fmt_body_right: Option<IDWriteTextFormat>,
    fmt_small: Option<IDWriteTextFormat>,
    fmt_center: Option<IDWriteTextFormat>,
    dpi: f32,
}

impl SettingsState {
    fn new(dock_hwnd: HWND, config: Arc<Mutex<DockConfig>>) -> Self {
        let monitors = display_manager::enumerate_monitors();
        Self {
            dock_hwnd,
            config,
            active_tab: Tab::General,
            pins_scroll: 0,
            tl_hover: false,
            monitors,
            hits: Vec::new(),
            sliders: Vec::new(),
            dragging_slider: None,
            rt: None,
            dwrite: None,
            fmt_title: None,
            fmt_section: None,
            fmt_body: None,
            fmt_body_right: None,
            fmt_small: None,
            fmt_center: None,
            dpi: 96.0,
        }
    }

    fn init_graphics(&mut self, hwnd: HWND) {
        unsafe {
            let Ok(factory) = D2D1CreateFactory::<windows::Win32::Graphics::Direct2D::ID2D1Factory>(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                None,
            ) else {
                return;
            };
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            self.dpi = dpi;

            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: Default::default(),
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: (rc.right - rc.left).max(1) as u32,
                    height: (rc.bottom - rc.top).max(1) as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            self.rt = factory.CreateHwndRenderTarget(&props, &hprops).ok();

            if let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) {
                self.fmt_title = make_fmt(
                    &dw,
                    21.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                self.fmt_section = make_fmt(
                    &dw,
                    12.0,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                self.fmt_body = make_fmt(
                    &dw,
                    13.5,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                self.fmt_body_right = make_fmt(
                    &dw,
                    12.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                );
                self.fmt_small = make_fmt(
                    &dw,
                    11.5,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                self.fmt_center = make_fmt(
                    &dw,
                    12.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
                self.dwrite = Some(dw);
            }
        }
    }

    fn apply_dwm_theme(&self, hwnd: HWND) {
        let mode = self.config.lock().unwrap().theme;
        let dark = if is_dark_theme(mode) { 1i32 } else { 0i32 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                size_of::<i32>() as u32,
            );
        }
    }

    fn notify_change(&self) {
        let cfg = self.config.lock().unwrap().clone();
        let _ = configuration::save_config(&cfg);
        unsafe {
            let _ = PostMessageW(
                self.dock_hwnd,
                WM_MACDOCK_CONFIG_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        }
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

/// Opens the native MacDock Settings window. Returns the HWND if created.
pub fn open_settings_window(dock_hwnd: HWND, config: Arc<Mutex<DockConfig>>) -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wndproc),
            hInstance: hinst.into(),
            lpszClassName: WIN_CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                hinst,
                windows::core::PCWSTR(std::ptr::dangling::<u16>()),
            )
            .unwrap_or_default(),
            hbrBackground: HBRUSH(std::ptr::null_mut()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let dpi = GetDpiForWindow(dock_hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let phys_w = (WIN_W as f32 * scale) as i32;
        let phys_h = (WIN_H as f32 * scale) as i32;

        let boxed = Box::new(SettingsState::new(dock_hwnd, config));
        let ptr = Box::into_raw(boxed);

        let hwnd = CreateWindowExW(
            Default::default(),
            WIN_CLASS,
            w!("MacDock Settings"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            phys_w,
            phys_h,
            None,
            None,
            hinst,
            Some(ptr as *const _),
        )
        .ok()?;

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
            0,
            0,
            0,
            0,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
        );
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
        );
        let _ = SetForegroundWindow(hwnd);
        Some(hwnd)
    }
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            if let Some(state) = get_state(hwnd) {
                state.init_graphics(hwnd);
                state.apply_dwm_theme(hwnd);
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(state) = get_state(hwnd) {
                if let Some(rt) = &state.rt {
                    let w = (lparam.0 & 0xFFFF) as u32;
                    let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                    let _ = rt.Resize(&D2D_SIZE_U {
                        width: w.max(1),
                        height: h.max(1),
                    });
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            if let Some(state) = get_state(hwnd) {
                paint_settings(hwnd, state);
            }
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some(state) = get_state(hwnd) {
                let (x, y) = ptr_dip(lparam, state.dpi);
                if let Some(slider) = state
                    .sliders
                    .iter()
                    .find(|s| {
                        x >= s.rect.left - 8.0
                            && x <= s.rect.right + 8.0
                            && y >= s.rect.top - 8.0
                            && y <= s.rect.bottom + 8.0
                    })
                    .cloned()
                {
                    SetCapture(hwnd);
                    apply_slider(state, &slider, x);
                    state.dragging_slider = Some(slider);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }

                if let Some(hit) = state
                    .hits
                    .iter()
                    .find(|h| {
                        x >= h.rect.left
                            && x <= h.rect.right
                            && y >= h.rect.top
                            && y <= h.rect.bottom
                    })
                    .cloned()
                {
                    handle_hit(hwnd, state, hit.action);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(state) = get_state(hwnd) {
                let (x, y) = ptr_dip(lparam, state.dpi);
                let now_tl = (12.0..=76.0).contains(&x) && (8.0..=34.0).contains(&y);
                if now_tl != state.tl_hover {
                    state.tl_hover = now_tl;
                    let _ = InvalidateRect(hwnd, None, false);
                }
                if let Some(slider) = state.dragging_slider.clone() {
                    apply_slider(state, &slider, x);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        0x020A => {
            // WM_MOUSEWHEEL: scroll Pinned Apps smoothly.
            if let Some(state) = get_state(hwnd) {
                if state.active_tab == Tab::Pinned {
                    let delta = ((wparam.0 >> 16) as u16) as i16;
                    let len = state.config.lock().unwrap().pinned_apps.len();
                    let max_scroll = len.saturating_sub(7);
                    if delta < 0 && state.pins_scroll < max_scroll {
                        state.pins_scroll += 1;
                    } else if delta > 0 && state.pins_scroll > 0 {
                        state.pins_scroll -= 1;
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(state) = get_state(hwnd) {
                if state.dragging_slider.take().is_some() {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                    state.notify_change();
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
            if !ptr.is_null() {
                let state = Box::from_raw(ptr);
                let _ = PostMessageW(
                    state.dock_hwnd,
                    WM_MACDOCK_SETTINGS_CLOSED,
                    WPARAM(0),
                    LPARAM(0),
                );
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn get_state<'a>(hwnd: HWND) -> Option<&'a mut SettingsState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
    if ptr.is_null() {
        None
    } else {
        Some(&mut *ptr)
    }
}

fn ptr_dip(lparam: LPARAM, dpi: f32) -> (f32, f32) {
    let scale = dpi.max(96.0) / 96.0;
    let x = (lparam.0 as i16) as f32 / scale;
    let y = ((lparam.0 >> 16) as i16) as f32 / scale;
    (x, y)
}

fn apply_slider(state: &mut SettingsState, slider: &SliderRegion, x: f32) {
    let t =
        ((x - slider.rect.left) / (slider.rect.right - slider.rect.left).max(1.0)).clamp(0.0, 1.0);
    let val = slider.min + t * (slider.max - slider.min);
    {
        let mut cfg = state.config.lock().unwrap();
        match slider.id {
            SliderId::IconSize => cfg.icon_size = val.round(),
            SliderId::IconSpacing => cfg.icon_spacing_scale = (val * 20.0).round() / 20.0,
            SliderId::Magnification => cfg.magnification_intensity = (val * 20.0).round() / 20.0,
            SliderId::Transparency => cfg.transparency = (val * 100.0).round() / 100.0,
            SliderId::ScreenMargin => cfg.screen_margin = val.round(),
            SliderId::MenuBarOpacity => cfg.menubar_opacity = (val * 100.0).round() / 100.0,
            SliderId::WidgetOpacity => cfg.widget_opacity = (val * 100.0).round() / 100.0,
            SliderId::FocusMinutes => cfg.focus_timer_minutes = val.round() as u32,
            SliderId::NotifDuration => cfg.notification_duration_secs = val.round() as u32,
            SliderId::HotCornerDelay => cfg.hot_corner_delay_ms = (val / 50.0).round() as u32 * 50,
        }
        cfg.sanitize();
    }
    unsafe {
        let _ = PostMessageW(
            state.dock_hwnd,
            WM_MACDOCK_CONFIG_UPDATED,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

fn handle_hit(hwnd: HWND, state: &mut SettingsState, action: HitAction) {
    let mut should_notify = true;
    match action {
        HitAction::SwitchTab(tab) => {
            state.active_tab = tab;
            if tab == Tab::Displays {
                state.monitors = display_manager::enumerate_monitors();
            }
            should_notify = false;
        }
        HitAction::ToggleStartup => {
            let new_val = {
                let mut cfg = state.config.lock().unwrap();
                cfg.launch_at_startup = !cfg.launch_at_startup;
                cfg.launch_at_startup
            };
            let _ = startup_manager::sync_startup(new_val);
        }
        HitAction::ToggleVisible => {
            let mut cfg = state.config.lock().unwrap();
            cfg.visible = !cfg.visible;
        }
        HitAction::ToggleClickMinimize => {
            let mut cfg = state.config.lock().unwrap();
            cfg.click_active_to_minimize = !cfg.click_active_to_minimize;
        }
        HitAction::ToggleBounce => {
            let mut cfg = state.config.lock().unwrap();
            cfg.bounce_on_launch = !cfg.bounce_on_launch;
        }
        HitAction::ToggleTooltips => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_tooltips = !cfg.show_tooltips;
        }
        HitAction::ToggleIndicators => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_running_indicators = !cfg.show_running_indicators;
        }
        HitAction::ToggleShowRunning => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_running_apps = !cfg.show_running_apps;
        }
        HitAction::ToggleRecycleBin => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_recycle_bin = !cfg.show_recycle_bin;
        }
        HitAction::ToggleDownloads => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_downloads_stack = !cfg.show_downloads_stack;
        }
        HitAction::ToggleWindowPreviews => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_window_previews = !cfg.show_window_previews;
        }
        HitAction::ToggleSmartFullscreen => {
            let mut cfg = state.config.lock().unwrap();
            cfg.smart_fullscreen_hide = !cfg.smart_fullscreen_hide;
        }
        HitAction::ToggleSecondaryFilter => {
            let mut cfg = state.config.lock().unwrap();
            cfg.secondary_monitor_filter = !cfg.secondary_monitor_filter;
        }
        HitAction::ToggleAutoHide => {
            let mut cfg = state.config.lock().unwrap();
            cfg.auto_hide = !cfg.auto_hide;
        }
        HitAction::ToggleStatusTray => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_status_tray = !cfg.show_status_tray;
        }
        HitAction::ToggleMagnification => {
            let mut cfg = state.config.lock().unwrap();
            cfg.magnification_enabled = !cfg.magnification_enabled;
        }
        HitAction::ToggleSeparators => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_separators = !cfg.show_separators;
        }
        HitAction::ToggleWindowBadge => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_window_count_badge = !cfg.show_window_count_badge;
        }
        HitAction::ToggleScrollCycle => {
            let mut cfg = state.config.lock().unwrap();
            cfg.scroll_wheel_cycles_windows = !cfg.scroll_wheel_cycles_windows;
        }
        HitAction::ToggleScrollVol => {
            let mut cfg = state.config.lock().unwrap();
            cfg.scroll_wheel_volume = !cfg.scroll_wheel_volume;
        }
        HitAction::ToggleAutoTrimRam => {
            let mut cfg = state.config.lock().unwrap();
            cfg.auto_trim_ram = !cfg.auto_trim_ram;
        }
        HitAction::SetTheme(theme) => {
            state.config.lock().unwrap().theme = theme;
            state.apply_dwm_theme(hwnd);
        }
        HitAction::SetAccent(ac) => {
            state.config.lock().unwrap().accent_color = ac;
        }
        HitAction::ApplyProfile(prof) => {
            {
                let mut cfg = state.config.lock().unwrap();
                prof.apply(&mut cfg);
            }
            state.apply_dwm_theme(hwnd);
        }
        HitAction::SetCornerStyle(cs) => {
            state.config.lock().unwrap().corner_style = cs;
        }
        HitAction::SetIconStyle(is) => {
            state.config.lock().unwrap().icon_style = is;
        }
        HitAction::CycleDotStyle => {
            let mut cfg = state.config.lock().unwrap();
            cfg.dot_style = cfg.dot_style.next();
        }
        HitAction::ToggleShowMenuBar => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_menu_bar = !cfg.show_menu_bar;
        }
        HitAction::ToggleMbMenus => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_menubar_menus = !cfg.show_menubar_menus;
        }
        HitAction::ToggleMbCpuRam => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_cpu_ram_in_menubar = !cfg.show_cpu_ram_in_menubar;
        }
        HitAction::ToggleMbWifi => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_menubar_wifi = !cfg.show_menubar_wifi;
        }
        HitAction::ToggleMbBattery => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_menubar_battery = !cfg.show_menubar_battery;
        }
        HitAction::ToggleMbSpotlight => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_menubar_spotlight = !cfg.show_menubar_spotlight;
        }
        HitAction::ToggleMbBell => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_menubar_bell = !cfg.show_menubar_bell;
        }
        HitAction::ToggleClock24h => {
            let mut cfg = state.config.lock().unwrap();
            cfg.clock_format_24h = !cfg.clock_format_24h;
        }
        HitAction::ToggleClockSeconds => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_clock_seconds = !cfg.show_clock_seconds;
        }
        HitAction::ToggleClockDate => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_clock_date = !cfg.show_clock_date;
        }
        HitAction::ToggleKeepAwake => {
            let next = {
                let mut cfg = state.config.lock().unwrap();
                cfg.keep_awake_enabled = !cfg.keep_awake_enabled;
                cfg.keep_awake_enabled
            };
            crate::windows::system_status::set_keep_awake(next);
        }
        HitAction::ToggleFocusBadges => {
            let mut cfg = state.config.lock().unwrap();
            cfg.focus_suppress_badges = !cfg.focus_suppress_badges;
        }
        HitAction::ToggleClipEnabled => {
            let mut cfg = state.config.lock().unwrap();
            cfg.clipboard_history_enabled = !cfg.clipboard_history_enabled;
        }
        HitAction::ToggleClipSensitive => {
            let mut cfg = state.config.lock().unwrap();
            cfg.clipboard_skip_sensitive = !cfg.clipboard_skip_sensitive;
        }
        HitAction::ToggleClipClearExit => {
            let mut cfg = state.config.lock().unwrap();
            cfg.clipboard_clear_on_exit = !cfg.clipboard_clear_on_exit;
        }
        HitAction::ToggleWidget => {
            let mut cfg = state.config.lock().unwrap();
            cfg.show_desktop_widget = !cfg.show_desktop_widget;
        }
        HitAction::SetWidgetStyle(ws) => {
            state.config.lock().unwrap().widget_style = ws;
        }
        HitAction::ToggleWidgetOnTop => {
            let mut cfg = state.config.lock().unwrap();
            cfg.widget_always_on_top = !cfg.widget_always_on_top;
        }
        HitAction::ResetWidgetPos => {
            let mut cfg = state.config.lock().unwrap();
            cfg.widget_x = None;
            cfg.widget_y = None;
        }
        HitAction::ToggleAutoNotifs => {
            let mut cfg = state.config.lock().unwrap();
            cfg.auto_notifications_enabled = !cfg.auto_notifications_enabled;
        }
        HitAction::ToggleNotifySystem => {
            let mut cfg = state.config.lock().unwrap();
            let next = !(cfg.notify_wifi && cfg.notify_battery && cfg.notify_audio);
            cfg.notify_wifi = next;
            cfg.notify_battery = next;
            cfg.notify_audio = next;
            cfg.notify_displays = next;
        }
        HitAction::ToggleNotifyDownloads => {
            let mut cfg = state.config.lock().unwrap();
            cfg.notify_downloads = !cfg.notify_downloads;
        }
        HitAction::ToggleHotCorners => {
            let mut cfg = state.config.lock().unwrap();
            cfg.hot_corners_enabled = !cfg.hot_corners_enabled;
        }
        HitAction::CycleCorner(c) => {
            let mut cfg = state.config.lock().unwrap();
            match c {
                0 => cfg.hot_corner_tl = cfg.hot_corner_tl.next(),
                1 => cfg.hot_corner_tr = cfg.hot_corner_tr.next(),
                2 => cfg.hot_corner_bl = cfg.hot_corner_bl.next(),
                _ => cfg.hot_corner_br = cfg.hot_corner_br.next(),
            }
        }
        HitAction::TrimRamNow => {
            should_notify = false;
            let _ = crate::windows::system_status::trim_working_set();
        }
        HitAction::ExportConfig => {
            should_notify = false;
            let cfg_snap = state.config.lock().unwrap().clone();
            if let Some(dir) = configuration::config_path().parent() {
                let dst = dir.join("config-backup.json");
                if let Ok(json) = serde_json::to_string_pretty(&cfg_snap) {
                    let _ = std::fs::write(&dst, json);
                    let _ = shortcut_resolver::launch_target(&dir.to_string_lossy(), "");
                }
            }
        }
        HitAction::ImportConfig => {
            should_notify = false;
            if let Some(path) = pick_application_file(hwnd) {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    if let Ok(mut parsed) = serde_json::from_str::<DockConfig>(&raw) {
                        parsed.sanitize();
                        *state.config.lock().unwrap() = parsed;
                        state.apply_dwm_theme(hwnd);
                        should_notify = true;
                    }
                }
            }
        }
        HitAction::SetPosition(pos) => {
            state.config.lock().unwrap().position = pos;
        }
        HitAction::SetAnimSpeed(speed) => {
            state.config.lock().unwrap().animation_speed = speed;
        }
        HitAction::SetTaskbarMode(mode) => {
            state.config.lock().unwrap().taskbar_mode = mode;
        }
        HitAction::RestoreTaskbarNow => {
            state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
            recovery::restore_taskbar_safely();
            unsafe {
                let _ = PostMessageW(
                    state.dock_hwnd,
                    WM_MACDOCK_RESTORE_TASKBAR,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        HitAction::SetMonitor(target) => {
            state.config.lock().unwrap().monitor = target;
        }
        HitAction::MovePinUp(idx) => {
            let mut cfg = state.config.lock().unwrap();
            if idx > 0 && idx < cfg.pinned_apps.len() {
                cfg.pinned_apps.swap(idx, idx - 1);
            }
        }
        HitAction::MovePinDown(idx) => {
            let mut cfg = state.config.lock().unwrap();
            if idx + 1 < cfg.pinned_apps.len() {
                cfg.pinned_apps.swap(idx, idx + 1);
            }
        }
        HitAction::RemovePin(idx) => {
            let mut cfg = state.config.lock().unwrap();
            if idx < cfg.pinned_apps.len() {
                cfg.pinned_apps.remove(idx);
            }
            let max_s = cfg.pinned_apps.len().saturating_sub(7);
            if state.pins_scroll > max_s {
                state.pins_scroll = max_s;
            }
        }
        HitAction::PinScrollUp => {
            should_notify = false;
            state.pins_scroll = state.pins_scroll.saturating_sub(1);
        }
        HitAction::PinScrollDown => {
            should_notify = false;
            let max_s = state
                .config
                .lock()
                .unwrap()
                .pinned_apps
                .len()
                .saturating_sub(7);
            state.pins_scroll = (state.pins_scroll + 1).min(max_s);
        }
        HitAction::WinClose => {
            should_notify = false;
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        HitAction::WinMinimize => {
            should_notify = false;
            unsafe {
                let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE);
            }
        }
        HitAction::WinToggleMax => {
            should_notify = false;
            unsafe {
                if windows::Win32::UI::WindowsAndMessaging::IsZoomed(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_MAXIMIZE);
                }
            }
        }
        HitAction::AddPinDialog => {
            should_notify = false;
            if let Some(path) = pick_application_file(hwnd) {
                let name = Path::new(&path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("App")
                    .to_string();
                let mut entry = PinnedApp::new(name, &path);
                if path.to_ascii_lowercase().ends_with(".lnk") {
                    if let Some(res) = shortcut_resolver::resolve_lnk(Path::new(&path)) {
                        entry.target = res.target.clone();
                        entry.id = normalize_app_id(&res.target);
                        entry.arguments = res.arguments;
                        entry.icon_path = res.icon_path;
                        entry.icon_index = res.icon_index;
                    }
                }
                {
                    let mut cfg = state.config.lock().unwrap();
                    if !cfg.pinned_apps.iter().any(|p| p.id == entry.id) {
                        cfg.pinned_apps.push(entry);
                    }
                }
                should_notify = true;
            }
        }
        HitAction::OpenConfigFolder => {
            should_notify = false;
            if let Some(parent) = configuration::config_path().parent() {
                let _ = shortcut_resolver::launch_target(&parent.to_string_lossy(), "");
            }
        }
        HitAction::OpenLogsFolder => {
            should_notify = false;
            let dir = logging::log_directory();
            let _ = std::fs::create_dir_all(&dir);
            let _ = shortcut_resolver::launch_target(&dir.to_string_lossy(), "");
        }
        HitAction::RestoreDefaults => {
            let _ = configuration::delete_config();
            let fresh = DockConfig {
                pinned_apps: crate::core::startup::discover_default_pinned_apps(),
                ..Default::default()
            };
            *state.config.lock().unwrap() = fresh;
            let _ = startup_manager::sync_startup(true);
            recovery::restore_taskbar_safely();
            state.apply_dwm_theme(hwnd);
        }
    }

    if should_notify {
        state.notify_change();
    }
}

fn pick_application_file(hwnd: HWND) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        let _ = dialog.SetOptions(opts | FOS_FILEMUSTEXIST);
        let _ = dialog.SetTitle(w!("Select Application or Shortcut to Pin"));
        if dialog.Show(hwnd).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let path_pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = path_pwstr.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(path_pwstr.0 as *const _));
        path
    }
}

unsafe fn paint_settings(hwnd: HWND, state: &mut SettingsState) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let scale = state.dpi.max(96.0) / 96.0;
    let w = (rc.right - rc.left) as f32 / scale;
    let h = (rc.bottom - rc.top) as f32 / scale;

    let cfg = state.config.lock().unwrap().clone();
    let is_dark = is_dark_theme(cfg.theme);

    state.hits.clear();
    state.sliders.clear();

    let Some(rt) = state.rt.clone() else {
        return;
    };

    let bg = if is_dark {
        col(0.11, 0.11, 0.13, 1.0)
    } else {
        col(0.96, 0.96, 0.97, 1.0)
    };
    let sidebar_bg = if is_dark {
        col(0.15, 0.15, 0.17, 1.0)
    } else {
        col(0.91, 0.92, 0.94, 1.0)
    };
    let card_bg = if is_dark {
        col(0.17, 0.17, 0.20, 1.0)
    } else {
        col(1.0, 1.0, 1.0, 1.0)
    };
    let border_col = if is_dark {
        col(1.0, 1.0, 1.0, 0.09)
    } else {
        col(0.0, 0.0, 0.0, 0.08)
    };
    let text_primary = if is_dark {
        col(0.95, 0.96, 0.98, 1.0)
    } else {
        col(0.10, 0.11, 0.13, 1.0)
    };
    let text_muted = if is_dark {
        col(0.64, 0.66, 0.72, 1.0)
    } else {
        col(0.42, 0.44, 0.49, 1.0)
    };
    let (ar, ag, ab) = cfg.accent_color.rgb();
    let accent = col(ar, ag, ab, 1.0);

    rt.BeginDraw();
    rt.Clear(Some(&bg));

    // Sidebar background
    if let Ok(sb) = rt.CreateSolidColorBrush(&sidebar_bg, None) {
        rt.FillRectangle(&rect(0.0, 0.0, SIDEBAR_W, h), &sb);
    }
    if let Ok(bd) = rt.CreateSolidColorBrush(&border_col, None) {
        rt.DrawLine(
            D2D_POINT_2F {
                x: SIDEBAR_W,
                y: 0.0,
            },
            D2D_POINT_2F { x: SIDEBAR_W, y: h },
            &bd,
            1.0,
            None,
        );
    }

    // Sidebar macOS traffic-light buttons (Red=Close, Yellow=Minimize, Green=Zoom)
    let tl_lights = [
        (
            24.0_f32,
            col(1.0, 0.37, 0.34, 1.0),
            col(0.82, 0.22, 0.19, 1.0),
            HitAction::WinClose,
        ),
        (
            44.0_f32,
            col(1.0, 0.74, 0.18, 1.0),
            col(0.84, 0.58, 0.08, 1.0),
            HitAction::WinMinimize,
        ),
        (
            64.0_f32,
            col(0.16, 0.79, 0.25, 1.0),
            col(0.10, 0.62, 0.18, 1.0),
            HitAction::WinToggleMax,
        ),
    ];
    for (lx, fc, rc_col, act) in tl_lights {
        if let Ok(fb) = rt.CreateSolidColorBrush(&fc, None) {
            rt.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: lx, y: 18.0 },
                    radiusX: 6.2,
                    radiusY: 6.2,
                },
                &fb,
            );
        }
        if let Ok(rb) = rt.CreateSolidColorBrush(&rc_col, None) {
            rt.DrawEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: lx, y: 18.0 },
                    radiusX: 6.2,
                    radiusY: 6.2,
                },
                &rb,
                0.8,
                None,
            );
        }
        if state.tl_hover {
            if let Ok(gb) = rt.CreateSolidColorBrush(&col(0.18, 0.06, 0.06, 0.78), None) {
                match act {
                    HitAction::WinClose => {
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: lx - 2.4,
                                y: 15.6,
                            },
                            D2D_POINT_2F {
                                x: lx + 2.4,
                                y: 20.4,
                            },
                            &gb,
                            1.2,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: lx + 2.4,
                                y: 15.6,
                            },
                            D2D_POINT_2F {
                                x: lx - 2.4,
                                y: 20.4,
                            },
                            &gb,
                            1.2,
                            None,
                        );
                    }
                    HitAction::WinMinimize => {
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: lx - 2.7,
                                y: 18.0,
                            },
                            D2D_POINT_2F {
                                x: lx + 2.7,
                                y: 18.0,
                            },
                            &gb,
                            1.2,
                            None,
                        );
                    }
                    _ => {
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: lx - 2.7,
                                y: 18.0,
                            },
                            D2D_POINT_2F {
                                x: lx + 2.7,
                                y: 18.0,
                            },
                            &gb,
                            1.2,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F { x: lx, y: 15.3 },
                            D2D_POINT_2F { x: lx, y: 20.7 },
                            &gb,
                            1.2,
                            None,
                        );
                    }
                }
            }
        }
        state.hits.push(HitRegion {
            rect: rect(lx - 8.0, 10.0, lx + 8.0, 26.0),
            action: act,
        });
    }

    // Sidebar header
    if let Some(fmt) = &state.fmt_title {
        draw_text(
            &rt,
            "MacDock",
            rect(20.0, 32.0, SIDEBAR_W - 12.0, 58.0),
            fmt,
            text_primary,
        );
    }
    if let Some(fmt) = &state.fmt_small {
        draw_text(
            &rt,
            "v4.0.0 · macOS for Win 11",
            rect(20.0, 56.0, SIDEBAR_W - 12.0, 72.0),
            fmt,
            text_muted,
        );
    }

    // Sidebar tabs
    for (i, &tab) in Tab::all().iter().enumerate() {
        let ty = 84.0 + i as f32 * 38.0;
        let r = rect(12.0, ty, SIDEBAR_W - 12.0, ty + 32.0);
        let active = state.active_tab == tab;
        if active {
            fill_rr(&rt, r, 8.0, accent);
        }
        let tc = if active {
            col(1.0, 1.0, 1.0, 1.0)
        } else {
            text_primary
        };
        if let Some(fmt) = &state.fmt_body {
            draw_text(
                &rt,
                tab.label(),
                rect(24.0, ty, SIDEBAR_W - 18.0, ty + 32.0),
                fmt,
                tc,
            );
        }
        state.hits.push(HitRegion {
            rect: r,
            action: HitAction::SwitchTab(tab),
        });
    }

    // Main content pane
    let cx = SIDEBAR_W + 28.0;
    let cw = (w - cx - 28.0).max(200.0);
    if let Some(fmt) = &state.fmt_title {
        draw_text(
            &rt,
            state.active_tab.label(),
            rect(cx, 18.0, cx + cw, 50.0),
            fmt,
            text_primary,
        );
    }

    let mut y = 64.0;
    let fmt_body = state.fmt_body.clone();
    let fmt_right = state.fmt_body_right.clone();
    let fmt_small = state.fmt_small.clone();
    let fmt_sec = state.fmt_section.clone();
    let fmt_center = state.fmt_center.clone();

    let ctx = PaintCtx {
        rt: &rt,
        card_bg,
        border_col,
        text_primary,
        text_muted,
        accent,
        is_dark,
        fmt_body: fmt_body.as_ref(),
        fmt_right: fmt_right.as_ref(),
        fmt_small: fmt_small.as_ref(),
        fmt_sec: fmt_sec.as_ref(),
        fmt_center: fmt_center.as_ref(),
    };

    match state.active_tab {
        Tab::General => {
            draw_section_label(&ctx, "STARTUP & VISIBILITY", cx, &mut y, cw);
            let card_top = y;
            let card_h = 44.0 * 2.0;
            fill_card(&ctx, rect(cx, card_top, cx + cw, card_top + card_h));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Launch MacDock when Windows starts",
                cfg.launch_at_startup,
                HitAction::ToggleStartup,
                true,
            );
            y += 44.0;
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Show Dock on screen",
                cfg.visible,
                HitAction::ToggleVisible,
                false,
            );
            y += 58.0;

            draw_section_label(&ctx, "INTERACTION", cx, &mut y, cw);
            let card2_top = y;
            let rows = [
                (
                    "Click active app to minimize",
                    cfg.click_active_to_minimize,
                    HitAction::ToggleClickMinimize,
                ),
                (
                    "Scroll wheel on Dock icon cycles windows",
                    cfg.scroll_wheel_cycles_windows,
                    HitAction::ToggleScrollCycle,
                ),
                (
                    "Scroll wheel on Menu Bar / empty Dock adjusts volume",
                    cfg.scroll_wheel_volume,
                    HitAction::ToggleScrollVol,
                ),
                (
                    "Bounce icon while launching",
                    cfg.bounce_on_launch,
                    HitAction::ToggleBounce,
                ),
                (
                    "Show running indicator dots",
                    cfg.show_running_indicators,
                    HitAction::ToggleIndicators,
                ),
                (
                    "Show multi-window count badge (2, 3...)",
                    cfg.show_window_count_badge,
                    HitAction::ToggleWindowBadge,
                ),
                (
                    "Show unpinned running apps",
                    cfg.show_running_apps,
                    HitAction::ToggleShowRunning,
                ),
                (
                    "Live window preview thumbnails on hover",
                    cfg.show_window_previews,
                    HitAction::ToggleWindowPreviews,
                ),
                (
                    "Show hover tooltips",
                    cfg.show_tooltips,
                    HitAction::ToggleTooltips,
                ),
                (
                    "Show Downloads Stack next to Recycle Bin",
                    cfg.show_downloads_stack,
                    HitAction::ToggleDownloads,
                ),
                (
                    "Show Recycle Bin on Dock",
                    cfg.show_recycle_bin,
                    HitAction::ToggleRecycleBin,
                ),
                (
                    "Auto-trim idle RAM every 60s (low memory mode)",
                    cfg.auto_trim_ram,
                    HitAction::ToggleAutoTrimRam,
                ),
            ];
            let rh = 34.0;
            fill_card(
                &ctx,
                rect(cx, card2_top, cx + cw, card2_top + rh * rows.len() as f32),
            );
            let total_rows = rows.len();
            for (idx, (lbl, val, act)) in rows.into_iter().enumerate() {
                if let Some(fmt) = ctx.fmt_body {
                    draw_text(
                        &rt,
                        lbl,
                        rect(cx + 16.0, y, cx + cw - 72.0, y + rh),
                        fmt,
                        ctx.text_primary,
                    );
                }
                let sw = rect(cx + cw - 58.0, y + 6.0, cx + cw - 16.0, y + 28.0);
                let track_col = if val {
                    ctx.accent
                } else if ctx.is_dark {
                    col(0.32, 0.33, 0.37, 1.0)
                } else {
                    col(0.80, 0.81, 0.84, 1.0)
                };
                fill_rr(&rt, sw, 11.0, track_col);
                let knob_x = if val { sw.right - 20.0 } else { sw.left + 2.0 };
                fill_rr(
                    &rt,
                    rect(knob_x, sw.top + 2.0, knob_x + 18.0, sw.bottom - 2.0),
                    9.0,
                    col(1.0, 1.0, 1.0, 1.0),
                );
                state.hits.push(HitRegion {
                    rect: rect(cx, y, cx + cw, y + rh),
                    action: act,
                });
                if idx + 1 < total_rows {
                    draw_divider(&ctx, cx + 16.0, cx + cw - 16.0, y + rh);
                }
                y += rh;
            }
        }
        Tab::Appearance => {
            draw_section_label(
                &ctx,
                "APPEARANCE PROFILES (ONE-CLICK PRESETS)",
                cx,
                &mut y,
                cw,
            );
            fill_card(&ctx, rect(cx, y, cx + cw, y + 44.0));
            let pw = (cw - 24.0 - 5.0 * 6.0) / 6.0;
            for (pi, &prof) in AppearanceProfile::presets().iter().enumerate() {
                let px = cx + 12.0 + pi as f32 * (pw + 6.0);
                let pr = rect(px, y + 8.0, px + pw, y + 36.0);
                let active = cfg.appearance_profile == prof;
                if active {
                    fill_rr(&rt, pr, 7.0, ctx.accent);
                    if let Some(fmt) = ctx.fmt_center {
                        draw_text(&rt, prof.label(), pr, fmt, col(1.0, 1.0, 1.0, 1.0));
                    }
                } else {
                    draw_small_btn(&ctx, pr, prof.label(), false);
                }
                state.hits.push(HitRegion {
                    rect: pr,
                    action: HitAction::ApplyProfile(prof),
                });
            }
            y += 52.0;

            draw_section_label(&ctx, "THEME, ACCENT & POSITION", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 44.0 * 3.0));
            draw_segmented_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Theme",
                &[
                    (
                        "Auto",
                        cfg.theme == ThemeMode::Auto,
                        HitAction::SetTheme(ThemeMode::Auto),
                    ),
                    (
                        "Light",
                        cfg.theme == ThemeMode::Light,
                        HitAction::SetTheme(ThemeMode::Light),
                    ),
                    (
                        "Dark",
                        cfg.theme == ThemeMode::Dark,
                        HitAction::SetTheme(ThemeMode::Dark),
                    ),
                ],
                true,
            );
            y += 44.0;
            // Accent Color swatch picker row
            if let Some(fmt) = ctx.fmt_body {
                draw_text(
                    &rt,
                    "Accent Color",
                    rect(cx + 16.0, y, cx + 160.0, y + 44.0),
                    fmt,
                    ctx.text_primary,
                );
            }
            for (si, &ac) in AccentColor::all().iter().enumerate() {
                let (sr, sg, sb) = ac.rgb();
                let sx = cx + cw - 224.0 + si as f32 * 36.0;
                let sy = y + 22.0;
                let active = cfg.accent_color == ac;
                if active {
                    stroke_rr(
                        &rt,
                        rect(sx - 13.0, sy - 13.0, sx + 13.0, sy + 13.0),
                        13.0,
                        text_primary,
                        1.8,
                    );
                }
                fill_rr(
                    &rt,
                    rect(sx - 9.5, sy - 9.5, sx + 9.5, sy + 9.5),
                    9.5,
                    col(sr, sg, sb, 1.0),
                );
                state.hits.push(HitRegion {
                    rect: rect(sx - 14.0, sy - 14.0, sx + 14.0, sy + 14.0),
                    action: HitAction::SetAccent(ac),
                });
            }
            draw_divider(&ctx, cx + 16.0, cx + cw - 16.0, y + 44.0);
            y += 44.0;
            draw_segmented_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Dock Position",
                &[
                    (
                        "Bottom",
                        cfg.position == DockPosition::Bottom,
                        HitAction::SetPosition(DockPosition::Bottom),
                    ),
                    (
                        "Left",
                        cfg.position == DockPosition::Left,
                        HitAction::SetPosition(DockPosition::Left),
                    ),
                    (
                        "Right",
                        cfg.position == DockPosition::Right,
                        HitAction::SetPosition(DockPosition::Right),
                    ),
                ],
                false,
            );
            y += 56.0;

            draw_section_label(&ctx, "STYLE & GEOMETRY", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 44.0 * 4.0));
            draw_segmented_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Icon Style",
                &[
                    (
                        "All macOS",
                        cfg.icon_style == IconStyle::SquircleAll,
                        HitAction::SetIconStyle(IconStyle::SquircleAll),
                    ),
                    (
                        "Mixed",
                        cfg.icon_style == IconStyle::SquircleBuiltIn,
                        HitAction::SetIconStyle(IconStyle::SquircleBuiltIn),
                    ),
                    (
                        "Native",
                        cfg.icon_style == IconStyle::NativeOnly,
                        HitAction::SetIconStyle(IconStyle::NativeOnly),
                    ),
                ],
                true,
            );
            y += 44.0;
            draw_segmented_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Corner Style",
                &[
                    (
                        "Rounded",
                        cfg.corner_style == CornerStyle::Rounded,
                        HitAction::SetCornerStyle(CornerStyle::Rounded),
                    ),
                    (
                        "Sharp",
                        cfg.corner_style == CornerStyle::Sharp,
                        HitAction::SetCornerStyle(CornerStyle::Sharp),
                    ),
                    (
                        "Pill",
                        cfg.corner_style == CornerStyle::Pill,
                        HitAction::SetCornerStyle(CornerStyle::Pill),
                    ),
                ],
                true,
            );
            y += 44.0;
            // Dot Style cycler
            if let Some(fmt) = ctx.fmt_body {
                draw_text(
                    &rt,
                    "Running Indicator Style",
                    rect(cx + 16.0, y, cx + cw - 150.0, y + 44.0),
                    fmt,
                    ctx.text_primary,
                );
            }
            let db_r = rect(cx + cw - 132.0, y + 8.0, cx + cw - 16.0, y + 36.0);
            draw_small_btn(&ctx, db_r, &format!("{}  ↻", cfg.dot_style.label()), false);
            state.hits.push(HitRegion {
                rect: db_r,
                action: HitAction::CycleDotStyle,
            });
            draw_divider(&ctx, cx + 16.0, cx + cw - 16.0, y + 44.0);
            y += 44.0;
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Show divider separators",
                cfg.show_separators,
                HitAction::ToggleSeparators,
                false,
            );
            y += 56.0;

            draw_section_label(&ctx, "SIZE, SPACING & MAGNIFICATION", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 40.0 * 7.0));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Enable hover magnification",
                cfg.magnification_enabled,
                HitAction::ToggleMagnification,
                true,
            );
            y += 40.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Icon Size",
                &format!("{:.0} px", cfg.icon_size),
                cfg.icon_size,
                32.0,
                96.0,
                SliderId::IconSize,
                true,
            );
            y += 40.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Icon Spacing",
                &format!("{:.2}x", cfg.icon_spacing_scale),
                cfg.icon_spacing_scale,
                0.6,
                1.8,
                SliderId::IconSpacing,
                true,
            );
            y += 40.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Magnification",
                &format!("{:.2}x", cfg.magnification_intensity),
                cfg.magnification_intensity,
                1.0,
                2.2,
                SliderId::Magnification,
                true,
            );
            y += 40.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Glass Opacity",
                &format!("{:.0}%", cfg.transparency * 100.0),
                cfg.transparency,
                0.15,
                0.98,
                SliderId::Transparency,
                true,
            );
            y += 40.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Screen Edge Margin",
                &format!("{:.0} px", cfg.screen_margin),
                cfg.screen_margin,
                0.0,
                48.0,
                SliderId::ScreenMargin,
                true,
            );
            y += 40.0;
            draw_segmented_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Animation Speed",
                &[
                    (
                        "Smooth",
                        cfg.animation_speed == AnimationSpeed::Slow,
                        HitAction::SetAnimSpeed(AnimationSpeed::Slow),
                    ),
                    (
                        "Balanced",
                        cfg.animation_speed == AnimationSpeed::Normal,
                        HitAction::SetAnimSpeed(AnimationSpeed::Normal),
                    ),
                    (
                        "Snappy",
                        cfg.animation_speed == AnimationSpeed::Fast,
                        HitAction::SetAnimSpeed(AnimationSpeed::Fast),
                    ),
                ],
                false,
            );
        }
        Tab::MenuBar => {
            draw_section_label(
                &ctx,
                "STATUS BAR VISIBILITY & BOTTOM-RIGHT PILL",
                cx,
                &mut y,
                cw,
            );
            fill_card(&ctx, rect(cx, y, cx + cw, y + 44.0));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Show Top Menu Bar (off = Wi-Fi, Battery & Time on right)",
                cfg.show_menu_bar,
                HitAction::ToggleShowMenuBar,
                false,
            );
            y += 54.0;

            draw_section_label(
                &ctx,
                "TOP MENU BAR ITEMS (PRIMARY DISPLAY ONLY)",
                cx,
                &mut y,
                cw,
            );
            let rows = [
                (
                    "Show File / Edit / View / Window / Help menus",
                    cfg.show_menubar_menus,
                    HitAction::ToggleMbMenus,
                ),
                (
                    "Show live CPU & RAM chip (CPU % · GB)",
                    cfg.show_cpu_ram_in_menubar,
                    HitAction::ToggleMbCpuRam,
                ),
                (
                    "Show Wi-Fi icon",
                    cfg.show_menubar_wifi,
                    HitAction::ToggleMbWifi,
                ),
                (
                    "Show Battery icon",
                    cfg.show_menubar_battery,
                    HitAction::ToggleMbBattery,
                ),
                (
                    "Show Spotlight magnifying glass",
                    cfg.show_menubar_spotlight,
                    HitAction::ToggleMbSpotlight,
                ),
                (
                    "Show Notifications Bell icon",
                    cfg.show_menubar_bell,
                    HitAction::ToggleMbBell,
                ),
                (
                    "Use 24-hour clock format",
                    cfg.clock_format_24h,
                    HitAction::ToggleClock24h,
                ),
                (
                    "Show seconds in clock",
                    cfg.show_clock_seconds,
                    HitAction::ToggleClockSeconds,
                ),
                (
                    "Show date next to time",
                    cfg.show_clock_date,
                    HitAction::ToggleClockDate,
                ),
                (
                    "Keep Awake / Caffeine mode (prevent sleep)",
                    cfg.keep_awake_enabled,
                    HitAction::ToggleKeepAwake,
                ),
                (
                    "Focus Mode: hide Dock red count badges",
                    cfg.focus_suppress_badges,
                    HitAction::ToggleFocusBadges,
                ),
            ];
            let rh = 33.0;
            fill_card(&ctx, rect(cx, y, cx + cw, y + rh * rows.len() as f32));
            let total_r = rows.len();
            for (idx, (lbl, val, act)) in rows.into_iter().enumerate() {
                if let Some(fmt) = ctx.fmt_body {
                    draw_text(
                        &rt,
                        lbl,
                        rect(cx + 16.0, y, cx + cw - 72.0, y + rh),
                        fmt,
                        ctx.text_primary,
                    );
                }
                let sw = rect(cx + cw - 58.0, y + 5.5, cx + cw - 16.0, y + 27.5);
                let tc = if val {
                    ctx.accent
                } else if ctx.is_dark {
                    col(0.32, 0.33, 0.37, 1.0)
                } else {
                    col(0.80, 0.81, 0.84, 1.0)
                };
                fill_rr(&rt, sw, 11.0, tc);
                let kx = if val { sw.right - 20.0 } else { sw.left + 2.0 };
                fill_rr(
                    &rt,
                    rect(kx, sw.top + 2.0, kx + 18.0, sw.bottom - 2.0),
                    9.0,
                    col(1.0, 1.0, 1.0, 1.0),
                );
                state.hits.push(HitRegion {
                    rect: rect(cx, y, cx + cw, y + rh),
                    action: act,
                });
                if idx + 1 < total_r {
                    draw_divider(&ctx, cx + 16.0, cx + cw - 16.0, y + rh);
                }
                y += rh;
            }
            y += 12.0;
            fill_card(&ctx, rect(cx, y, cx + cw, y + 48.0 * 2.0));
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Menu Bar Opacity",
                &format!("{:.0}%", cfg.menubar_opacity * 100.0),
                cfg.menubar_opacity,
                0.35,
                0.98,
                SliderId::MenuBarOpacity,
                true,
            );
            y += 48.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Focus Timer Default",
                &format!("{} min", cfg.focus_timer_minutes),
                cfg.focus_timer_minutes as f32,
                5.0,
                90.0,
                SliderId::FocusMinutes,
                false,
            );
        }
        Tab::Widget => {
            draw_section_label(
                &ctx,
                "MACOS-STYLE DESKTOP WIDGET (DRAGGABLE ANYWHERE)",
                cx,
                &mut y,
                cw,
            );
            fill_card(&ctx, rect(cx, y, cx + cw, y + 44.0 * 2.0 + 48.0 * 2.0));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Show Desktop Widget on screen",
                cfg.show_desktop_widget,
                HitAction::ToggleWidget,
                true,
            );
            y += 44.0;
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Keep widget floating Always on Top",
                cfg.widget_always_on_top,
                HitAction::ToggleWidgetOnTop,
                true,
            );
            y += 44.0;
            draw_segmented_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Widget Style",
                &[
                    (
                        "Full",
                        cfg.widget_style == WidgetStyle::Full,
                        HitAction::SetWidgetStyle(WidgetStyle::Full),
                    ),
                    (
                        "Compact",
                        cfg.widget_style == WidgetStyle::Compact,
                        HitAction::SetWidgetStyle(WidgetStyle::Compact),
                    ),
                    (
                        "Minimal",
                        cfg.widget_style == WidgetStyle::Minimal,
                        HitAction::SetWidgetStyle(WidgetStyle::Minimal),
                    ),
                ],
                true,
            );
            y += 48.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Widget Opacity",
                &format!("{:.0}%", cfg.widget_opacity * 100.0),
                cfg.widget_opacity,
                0.35,
                0.96,
                SliderId::WidgetOpacity,
                false,
            );
            y += 62.0;

            fill_card(&ctx, rect(cx, y, cx + cw, y + 114.0));
            if let Some(fmt) = ctx.fmt_small {
                draw_text(
                    &rt,
                    "Drag the widget anywhere on your desktop to place it — MacDock remembers its position automatically.\nFull shows Clock, Date, CPU/RAM/Battery gauges, Mini Calendar, and Notes/Focus/Awake/Search quick buttons.",
                    rect(cx + 16.0, y + 10.0, cx + cw - 16.0, y + 60.0),
                    fmt,
                    text_muted,
                );
            }
            let rst = rect(cx + 16.0, y + 68.0, cx + 210.0, y + 100.0);
            draw_small_btn(&ctx, rst, "Reset Widget Position", false);
            state.hits.push(HitRegion {
                rect: rst,
                action: HitAction::ResetWidgetPos,
            });
        }
        Tab::Alerts => {
            draw_section_label(
                &ctx,
                "NOTIFICATIONS & LOCAL CLIPBOARD HISTORY",
                cx,
                &mut y,
                cw,
            );
            let arows = [
                (
                    "Enable automatic notification banners",
                    cfg.auto_notifications_enabled,
                    HitAction::ToggleAutoNotifs,
                ),
                (
                    "Notify on Wi-Fi / Battery / Audio / Displays",
                    cfg.notify_wifi
                        && cfg.notify_battery
                        && cfg.notify_audio
                        && cfg.notify_displays,
                    HitAction::ToggleNotifySystem,
                ),
                (
                    "Notify when Downloads finish",
                    cfg.notify_downloads,
                    HitAction::ToggleNotifyDownloads,
                ),
                (
                    "Enable local Clipboard History (alt+space → clip)",
                    cfg.clipboard_history_enabled,
                    HitAction::ToggleClipEnabled,
                ),
                (
                    "Skip likely passwords / API keys in clipboard",
                    cfg.clipboard_skip_sensitive,
                    HitAction::ToggleClipSensitive,
                ),
                (
                    "Auto-clear clipboard history on exit",
                    cfg.clipboard_clear_on_exit,
                    HitAction::ToggleClipClearExit,
                ),
            ];
            let rh = 32.0;
            fill_card(
                &ctx,
                rect(cx, y, cx + cw, y + rh * arows.len() as f32 + 44.0),
            );
            for (lbl, val, act) in arows {
                if let Some(fmt) = ctx.fmt_body {
                    draw_text(
                        &rt,
                        lbl,
                        rect(cx + 16.0, y, cx + cw - 72.0, y + rh),
                        fmt,
                        ctx.text_primary,
                    );
                }
                let sw = rect(cx + cw - 58.0, y + 5.0, cx + cw - 16.0, y + 27.0);
                let tc = if val {
                    ctx.accent
                } else if ctx.is_dark {
                    col(0.32, 0.33, 0.37, 1.0)
                } else {
                    col(0.80, 0.81, 0.84, 1.0)
                };
                fill_rr(&rt, sw, 11.0, tc);
                let kx = if val { sw.right - 20.0 } else { sw.left + 2.0 };
                fill_rr(
                    &rt,
                    rect(kx, sw.top + 2.0, kx + 18.0, sw.bottom - 2.0),
                    9.0,
                    col(1.0, 1.0, 1.0, 1.0),
                );
                state.hits.push(HitRegion {
                    rect: rect(cx, y, cx + cw, y + rh),
                    action: act,
                });
                draw_divider(&ctx, cx + 16.0, cx + cw - 16.0, y + rh);
                y += rh;
            }
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Banner Auto-Hide",
                &format!("{} s", cfg.notification_duration_secs),
                cfg.notification_duration_secs as f32,
                2.0,
                10.0,
                SliderId::NotifDuration,
                false,
            );
            y += 56.0;

            draw_section_label(
                &ctx,
                "HOT CORNERS (MOVE MOUSE INTO SCREEN CORNER TO TRIGGER)",
                cx,
                &mut y,
                cw,
            );
            fill_card(&ctx, rect(cx, y, cx + cw, y + 36.0 + 44.0 + 38.0 * 4.0));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Enable Screen Hot Corners",
                cfg.hot_corners_enabled,
                HitAction::ToggleHotCorners,
                true,
            );
            y += 38.0;
            draw_slider_row(
                &ctx,
                &mut state.sliders,
                cx,
                y,
                cw,
                "Corner Dwell Delay",
                &format!("{} ms", cfg.hot_corner_delay_ms),
                cfg.hot_corner_delay_ms as f32,
                0.0,
                1500.0,
                SliderId::HotCornerDelay,
                true,
            );
            y += 42.0;
            let corners = [
                ("Top-Left Corner", cfg.hot_corner_tl, 0u8),
                ("Top-Right Corner", cfg.hot_corner_tr, 1u8),
                ("Bottom-Left Corner", cfg.hot_corner_bl, 2u8),
                ("Bottom-Right Corner", cfg.hot_corner_br, 3u8),
            ];
            for (ci, (lbl, act_val, id)) in corners.into_iter().enumerate() {
                if let Some(fmt) = ctx.fmt_body {
                    draw_text(
                        &rt,
                        lbl,
                        rect(cx + 16.0, y, cx + cw - 170.0, y + 38.0),
                        fmt,
                        ctx.text_primary,
                    );
                }
                let br = rect(cx + cw - 154.0, y + 5.0, cx + cw - 16.0, y + 33.0);
                draw_small_btn(&ctx, br, &format!("{}  ↻", act_val.label()), false);
                state.hits.push(HitRegion {
                    rect: br,
                    action: HitAction::CycleCorner(id),
                });
                if ci < 3 {
                    draw_divider(&ctx, cx + 16.0, cx + cw - 16.0, y + 38.0);
                }
                y += 38.0;
            }
        }
        Tab::Taskbar => {
            draw_section_label(&ctx, "AUTO-HIDE & FULL-SCREEN", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 132.0));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Automatically hide and show the Dock",
                cfg.auto_hide,
                HitAction::ToggleAutoHide,
                true,
            );
            y += 44.0;
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Smart auto-hide in full-screen apps, videos & games",
                cfg.smart_fullscreen_hide,
                HitAction::ToggleSmartFullscreen,
                true,
            );
            y += 44.0;
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Show Wi-Fi, Volume, Battery & Clock pill in Mode B",
                cfg.show_status_tray,
                HitAction::ToggleStatusTray,
                false,
            );
            y += 60.0;

            draw_section_label(&ctx, "WINDOWS 11 TASKBAR INTEGRATION", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 104.0));
            draw_radio_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Mode A — Keep native Windows taskbar visible (Recommended)",
                cfg.taskbar_mode == TaskbarMode::Coexist,
                HitAction::SetTaskbarMode(TaskbarMode::Coexist),
                true,
            );
            y += 52.0;
            draw_radio_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Mode B — Hide native Windows taskbar (Reversible)",
                cfg.taskbar_mode == TaskbarMode::HideNative,
                HitAction::SetTaskbarMode(TaskbarMode::HideNative),
                false,
            );
            y += 68.0;

            draw_section_label(&ctx, "IMMEDIATE RECOVERY", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 92.0));
            if let Some(fmt) = ctx.fmt_small {
                draw_text(
                    &rt,
                    "MacDock never kills explorer.exe or alters system files. If the taskbar is ever hidden unexpectedly, click below or run `MacDock.exe --restore-taskbar`.",
                    rect(cx + 16.0, y + 8.0, cx + cw - 16.0, y + 44.0),
                    fmt,
                    text_muted,
                );
            }
            let btn_r = rect(cx + 16.0, y + 48.0, cx + 240.0, y + 80.0);
            fill_rr(&rt, btn_r, 8.0, col(0.18, 0.62, 0.36, 1.0));
            if let Some(fmt) = ctx.fmt_center {
                draw_text(
                    &rt,
                    "Restore Windows Taskbar Now",
                    btn_r,
                    fmt,
                    col(1.0, 1.0, 1.0, 1.0),
                );
            }
            state.hits.push(HitRegion {
                rect: btn_r,
                action: HitAction::RestoreTaskbarNow,
            });
        }
        Tab::Pinned => {
            draw_section_label(
                &ctx,
                "PINNED APPS (SCROLL TO SEE ALL • DRAG & DROP ON DOCK)",
                cx,
                &mut y,
                cw,
            );
            let max_show = 7usize;
            let total = cfg.pinned_apps.len();
            let max_scroll = total.saturating_sub(max_show);
            let start = state.pins_scroll.min(max_scroll);
            state.pins_scroll = start;
            let count = total.saturating_sub(start).min(max_show);
            let card_h = (count.max(1) as f32) * 44.0;
            fill_card(&ctx, rect(cx, y, cx + cw, y + card_h));
            if cfg.pinned_apps.is_empty() {
                if let Some(fmt) = ctx.fmt_body {
                    draw_text(
                        &rt,
                        "No pinned apps yet. Click 'Add Application...' below.",
                        rect(cx + 16.0, y, cx + cw - 16.0, y + 44.0),
                        fmt,
                        text_muted,
                    );
                }
                y += 44.0;
            } else {
                for (row_idx, app) in cfg
                    .pinned_apps
                    .iter()
                    .skip(start)
                    .take(max_show)
                    .enumerate()
                {
                    let i = start + row_idx;
                    if let Some(fmt) = ctx.fmt_body {
                        draw_text(
                            &rt,
                            &format!("{}. {}", i + 1, app.name),
                            rect(cx + 16.0, y, cx + cw - 170.0, y + 44.0),
                            fmt,
                            text_primary,
                        );
                    }
                    let up_r = rect(cx + cw - 148.0, y + 9.0, cx + cw - 116.0, y + 35.0);
                    let dn_r = rect(cx + cw - 110.0, y + 9.0, cx + cw - 78.0, y + 35.0);
                    let rm_r = rect(cx + cw - 70.0, y + 9.0, cx + cw - 14.0, y + 35.0);
                    draw_small_btn(&ctx, up_r, "▲", false);
                    draw_small_btn(&ctx, dn_r, "▼", false);
                    draw_small_btn(&ctx, rm_r, "Unpin", true);
                    state.hits.push(HitRegion {
                        rect: up_r,
                        action: HitAction::MovePinUp(i),
                    });
                    state.hits.push(HitRegion {
                        rect: dn_r,
                        action: HitAction::MovePinDown(i),
                    });
                    state.hits.push(HitRegion {
                        rect: rm_r,
                        action: HitAction::RemovePin(i),
                    });
                    if row_idx + 1 < count {
                        draw_divider(&ctx, cx + 14.0, cx + cw - 14.0, y + 44.0);
                    }
                    y += 44.0;
                }
            }
            y += 14.0;
            let add_r = rect(cx, y, cx + 178.0, y + 34.0);
            fill_rr(&rt, add_r, 8.0, accent);
            if let Some(fmt) = ctx.fmt_center {
                draw_text(
                    &rt,
                    "Add Application...",
                    add_r,
                    fmt,
                    col(1.0, 1.0, 1.0, 1.0),
                );
            }
            state.hits.push(HitRegion {
                rect: add_r,
                action: HitAction::AddPinDialog,
            });
            if total > max_show {
                let sc_up = rect(cx + cw - 112.0, y, cx + cw - 62.0, y + 34.0);
                let sc_dn = rect(cx + cw - 54.0, y, cx + cw - 4.0, y + 34.0);
                draw_small_btn(&ctx, sc_up, "Prev", false);
                draw_small_btn(&ctx, sc_dn, "Next", false);
                state.hits.push(HitRegion {
                    rect: sc_up,
                    action: HitAction::PinScrollUp,
                });
                state.hits.push(HitRegion {
                    rect: sc_dn,
                    action: HitAction::PinScrollDown,
                });
                if let Some(fmt) = ctx.fmt_small {
                    draw_text(
                        &rt,
                        &format!("{}-{} of {}", start + 1, start + count, total),
                        rect(cx + 190.0, y, cx + cw - 120.0, y + 34.0),
                        fmt,
                        text_muted,
                    );
                }
            }
        }
        Tab::Displays => {
            draw_section_label(
                &ctx,
                "MONITOR PLACEMENT (PER-MONITOR DPI AWARE)",
                cx,
                &mut y,
                cw,
            );
            let rows = 2 + state.monitors.len();
            fill_card(&ctx, rect(cx, y, cx + cw, y + rows as f32 * 48.0));
            draw_radio_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "All Monitors (Mirror Dock on all; Menu Bar on Primary only)",
                matches!(cfg.monitor, MonitorTarget::All),
                HitAction::SetMonitor(MonitorTarget::All),
                true,
            );
            y += 48.0;
            draw_radio_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "Primary Display Only",
                matches!(cfg.monitor, MonitorTarget::Primary),
                HitAction::SetMonitor(MonitorTarget::Primary),
                !state.monitors.is_empty(),
            );
            y += 48.0;
            for (i, m) in state.monitors.iter().enumerate() {
                let label = format!(
                    "Monitor {} — {}×{} @ {:.0}% DPI{}",
                    i + 1,
                    m.bounds.width(),
                    m.bounds.height(),
                    m.scale_factor() * 100.0,
                    if m.is_primary { " (Primary)" } else { "" }
                );
                let sel = matches!(&cfg.monitor, MonitorTarget::Device { name } if name.eq_ignore_ascii_case(&m.device_name));
                draw_radio_row(
                    &ctx,
                    &mut state.hits,
                    cx,
                    y,
                    cw,
                    &label,
                    sel,
                    HitAction::SetMonitor(MonitorTarget::Device {
                        name: m.device_name.clone(),
                    }),
                    i + 1 < state.monitors.len(),
                );
                y += 48.0;
            }
            y += 20.0;
            draw_section_label(&ctx, "SECONDARY MONITOR BEHAVIOR", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 44.0));
            draw_toggle_row(
                &ctx,
                &mut state.hits,
                cx,
                y,
                cw,
                "On secondary displays, only show apps open on that monitor",
                cfg.secondary_monitor_filter,
                HitAction::ToggleSecondaryFilter,
                false,
            );
        }
        Tab::About => {
            draw_section_label(&ctx, "MACDOCK FOR WINDOWS 11", cx, &mut y, cw);
            fill_card(&ctx, rect(cx, y, cx + cw, y + 150.0));
            if let Some(fmt) = ctx.fmt_body {
                draw_text(
                    &rt,
                    "MacDock v4.0.0 (Native Rust + Direct2D + Win32 API)",
                    rect(cx + 16.0, y + 10.0, cx + cw - 16.0, y + 34.0),
                    fmt,
                    text_primary,
                );
            }
            if let Some(fmt) = ctx.fmt_small {
                let startup_status = if startup_manager::is_startup_enabled() {
                    "Enabled"
                } else {
                    "Disabled"
                };
                let mem_mb = crate::windows::system_status::current_process_working_set_mb();
                let disk_info = crate::services::system_info::format_disk_summary(
                    crate::services::system_info::query_primary_disk(),
                );
                draw_text(
                    &rt,
                    &format!(
                        "RAM: {:.1} MB  |  {}  |  Auto-start: {}",
                        mem_mb, disk_info, startup_status
                    ),
                    rect(cx + 16.0, y + 36.0, cx + cw - 16.0, y + 58.0),
                    fmt,
                    text_muted,
                );
                draw_text(&rt, "Hotkeys: Alt+Space Spotlight · Ctrl+Alt+W Mission Control · Ctrl+Alt+S Quick Notes", rect(cx + 16.0, y + 58.0, cx + cw - 16.0, y + 80.0), fmt, text_muted);
                draw_text(&rt, "Ctrl+Alt+←/→/C/N Tile/Center/Move · Ctrl+Alt+K Awake · Ctrl+Alt+F Focus · Ctrl+Alt+R Restore", rect(cx + 16.0, y + 80.0, cx + cw - 16.0, y + 102.0), fmt, text_muted);
                draw_text(
                    &rt,
                    &format!("Config: {}", configuration::config_path().display()),
                    rect(cx + 16.0, y + 102.0, cx + cw - 16.0, y + 124.0),
                    fmt,
                    text_muted,
                );
                draw_text(
                    &rt,
                    &format!("Logs:   {}", logging::log_directory().display()),
                    rect(cx + 16.0, y + 124.0, cx + cw - 16.0, y + 146.0),
                    fmt,
                    text_muted,
                );
            }
            y += 166.0;

            let bw = 132.0;
            let gap = 10.0;
            let b_trim = rect(cx, y, cx + bw, y + 34.0);
            let b_exp = rect(cx + bw + gap, y, cx + bw * 2.0 + gap, y + 34.0);
            let b_imp = rect(
                cx + (bw + gap) * 2.0,
                y,
                cx + bw * 3.0 + gap * 2.0,
                y + 34.0,
            );
            draw_small_btn(&ctx, b_trim, "Trim RAM Now", false);
            draw_small_btn(&ctx, b_exp, "Export Config", false);
            draw_small_btn(&ctx, b_imp, "Import Config", false);
            state.hits.push(HitRegion {
                rect: b_trim,
                action: HitAction::TrimRamNow,
            });
            state.hits.push(HitRegion {
                rect: b_exp,
                action: HitAction::ExportConfig,
            });
            state.hits.push(HitRegion {
                rect: b_imp,
                action: HitAction::ImportConfig,
            });
            y += 44.0;

            let b1 = rect(cx, y, cx + 150.0, y + 34.0);
            let b2 = rect(cx + 162.0, y, cx + 312.0, y + 34.0);
            let b3 = rect(cx + cw - 160.0, y, cx + cw, y + 34.0);
            draw_small_btn(&ctx, b1, "Open Config Folder", false);
            draw_small_btn(&ctx, b2, "Open Logs Folder", false);
            draw_small_btn(&ctx, b3, "Restore Defaults", true);
            state.hits.push(HitRegion {
                rect: b1,
                action: HitAction::OpenConfigFolder,
            });
            state.hits.push(HitRegion {
                rect: b2,
                action: HitAction::OpenLogsFolder,
            });
            state.hits.push(HitRegion {
                rect: b3,
                action: HitAction::RestoreDefaults,
            });
        }
    }

    let _ = rt.EndDraw(None, None);
}

struct PaintCtx<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    card_bg: D2D1_COLOR_F,
    border_col: D2D1_COLOR_F,
    text_primary: D2D1_COLOR_F,
    text_muted: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    is_dark: bool,
    fmt_body: Option<&'a IDWriteTextFormat>,
    fmt_right: Option<&'a IDWriteTextFormat>,
    fmt_small: Option<&'a IDWriteTextFormat>,
    fmt_sec: Option<&'a IDWriteTextFormat>,
    fmt_center: Option<&'a IDWriteTextFormat>,
}

unsafe fn draw_section_label(ctx: &PaintCtx, label: &str, x: f32, y: &mut f32, w: f32) {
    if let Some(fmt) = ctx.fmt_sec {
        draw_text(
            ctx.rt,
            label,
            rect(x + 4.0, *y, x + w, *y + 20.0),
            fmt,
            ctx.text_muted,
        );
    }
    *y += 24.0;
}

unsafe fn fill_card(ctx: &PaintCtx, r: D2D_RECT_F) {
    fill_rr(ctx.rt, r, 11.0, ctx.card_bg);
    stroke_rr(ctx.rt, r, 11.0, ctx.border_col, 1.0);
}

unsafe fn draw_divider(ctx: &PaintCtx, x0: f32, x1: f32, y: f32) {
    if let Ok(b) = ctx.rt.CreateSolidColorBrush(&ctx.border_col, None) {
        ctx.rt.DrawLine(
            D2D_POINT_2F { x: x0, y },
            D2D_POINT_2F { x: x1, y },
            &b,
            1.0,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_toggle_row(
    ctx: &PaintCtx,
    hits: &mut Vec<HitRegion>,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    on: bool,
    action: HitAction,
    divider: bool,
) {
    if let Some(fmt) = ctx.fmt_body {
        draw_text(
            ctx.rt,
            label,
            rect(x + 16.0, y, x + w - 72.0, y + 44.0),
            fmt,
            ctx.text_primary,
        );
    }
    let sw = rect(x + w - 58.0, y + 10.5, x + w - 16.0, y + 33.5);
    let track_col = if on {
        ctx.accent
    } else if ctx.is_dark {
        col(0.32, 0.33, 0.37, 1.0)
    } else {
        col(0.80, 0.81, 0.84, 1.0)
    };
    fill_rr(ctx.rt, sw, 11.5, track_col);
    let knob_x = if on { sw.right - 20.5 } else { sw.left + 2.5 };
    fill_rr(
        ctx.rt,
        rect(knob_x, sw.top + 2.5, knob_x + 18.0, sw.bottom - 2.5),
        9.0,
        col(1.0, 1.0, 1.0, 1.0),
    );
    hits.push(HitRegion {
        rect: rect(x, y, x + w, y + 44.0),
        action,
    });
    if divider {
        draw_divider(ctx, x + 16.0, x + w - 16.0, y + 44.0);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_radio_row(
    ctx: &PaintCtx,
    hits: &mut Vec<HitRegion>,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    selected: bool,
    action: HitAction,
    divider: bool,
) {
    let cx = x + 26.0;
    let cy = y + 24.0;
    let outer = rect(cx - 8.5, cy - 8.5, cx + 8.5, cy + 8.5);
    stroke_rr(
        ctx.rt,
        outer,
        8.5,
        if selected { ctx.accent } else { ctx.text_muted },
        1.6,
    );
    if selected {
        fill_rr(
            ctx.rt,
            rect(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5),
            4.5,
            ctx.accent,
        );
    }
    if let Some(fmt) = ctx.fmt_body {
        draw_text(
            ctx.rt,
            label,
            rect(x + 44.0, y, x + w - 16.0, y + 48.0),
            fmt,
            ctx.text_primary,
        );
    }
    hits.push(HitRegion {
        rect: rect(x, y, x + w, y + 48.0),
        action,
    });
    if divider {
        draw_divider(ctx, x + 16.0, x + w - 16.0, y + 48.0);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_segmented_row(
    ctx: &PaintCtx,
    hits: &mut Vec<HitRegion>,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    options: &[(&str, bool, HitAction)],
    divider: bool,
) {
    if let Some(fmt) = ctx.fmt_body {
        draw_text(
            ctx.rt,
            label,
            rect(x + 16.0, y, x + 170.0, y + 48.0),
            fmt,
            ctx.text_primary,
        );
    }
    let seg_w = 240.0;
    let sx0 = x + w - seg_w - 16.0;
    let sr = rect(sx0, y + 9.5, sx0 + seg_w, y + 38.5);
    let tray = if ctx.is_dark {
        col(0.24, 0.25, 0.28, 1.0)
    } else {
        col(0.92, 0.92, 0.94, 1.0)
    };
    fill_rr(ctx.rt, sr, 7.5, tray);

    let each_w = seg_w / options.len().max(1) as f32;
    for (i, (opt_label, selected, act)) in options.iter().enumerate() {
        let r = rect(
            sx0 + i as f32 * each_w + 2.0,
            sr.top + 2.0,
            sx0 + (i + 1) as f32 * each_w - 2.0,
            sr.bottom - 2.0,
        );
        if *selected {
            fill_rr(ctx.rt, r, 6.0, ctx.accent);
        }
        if let Some(fmt) = ctx.fmt_center {
            draw_text(
                ctx.rt,
                opt_label,
                r,
                fmt,
                if *selected {
                    col(1.0, 1.0, 1.0, 1.0)
                } else {
                    ctx.text_primary
                },
            );
        }
        hits.push(HitRegion {
            rect: r,
            action: act.clone(),
        });
    }
    if divider {
        draw_divider(ctx, x + 16.0, x + w - 16.0, y + 48.0);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_slider_row(
    ctx: &PaintCtx,
    sliders: &mut Vec<SliderRegion>,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    value_text: &str,
    value: f32,
    min: f32,
    max: f32,
    id: SliderId,
    divider: bool,
) {
    if let Some(fmt) = ctx.fmt_body {
        draw_text(
            ctx.rt,
            label,
            rect(x + 16.0, y, x + 190.0, y + 48.0),
            fmt,
            ctx.text_primary,
        );
    }
    let track_l = x + w - 246.0;
    let track_r = x + w - 76.0;
    let cy = y + 24.0;
    let track_rect = rect(track_l, cy - 2.5, track_r, cy + 2.5);
    let track_bg = if ctx.is_dark {
        col(0.32, 0.33, 0.38, 1.0)
    } else {
        col(0.84, 0.85, 0.88, 1.0)
    };
    fill_rr(ctx.rt, track_rect, 2.5, track_bg);

    let frac = ((value - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
    let knob_x = track_l + frac * (track_r - track_l);
    fill_rr(
        ctx.rt,
        rect(track_l, cy - 2.5, knob_x, cy + 2.5),
        2.5,
        ctx.accent,
    );
    fill_rr(
        ctx.rt,
        rect(knob_x - 8.5, cy - 8.5, knob_x + 8.5, cy + 8.5),
        8.5,
        col(1.0, 1.0, 1.0, 1.0),
    );
    stroke_rr(
        ctx.rt,
        rect(knob_x - 8.5, cy - 8.5, knob_x + 8.5, cy + 8.5),
        8.5,
        col(0.0, 0.0, 0.0, 0.22),
        1.0,
    );

    if let Some(fmt) = ctx.fmt_right {
        draw_text(
            ctx.rt,
            value_text,
            rect(x + w - 68.0, y, x + w - 16.0, y + 48.0),
            fmt,
            ctx.text_muted,
        );
    }

    sliders.push(SliderRegion {
        rect: rect(track_l, cy - 10.0, track_r, cy + 10.0),
        id,
        min,
        max,
    });
    if divider {
        draw_divider(ctx, x + 16.0, x + w - 16.0, y + 48.0);
    }
}

unsafe fn draw_small_btn(ctx: &PaintCtx, r: D2D_RECT_F, label: &str, danger: bool) {
    let bg = if danger {
        col(0.86, 0.26, 0.26, if ctx.is_dark { 0.85 } else { 0.90 })
    } else if ctx.is_dark {
        col(0.26, 0.27, 0.31, 1.0)
    } else {
        col(0.91, 0.92, 0.94, 1.0)
    };
    fill_rr(ctx.rt, r, 6.5, bg);
    if let Some(fmt) = ctx.fmt_center {
        let fg = if danger {
            col(1.0, 1.0, 1.0, 1.0)
        } else {
            ctx.text_primary
        };
        draw_text(ctx.rt, label, r, fmt, fg);
    }
}

unsafe fn fill_rr(rt: &ID2D1HwndRenderTarget, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            },
            &b,
        );
    }
}

unsafe fn stroke_rr(
    rt: &ID2D1HwndRenderTarget,
    r: D2D_RECT_F,
    radius: f32,
    c: D2D1_COLOR_F,
    width: f32,
) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: radius,
                radiusY: radius,
            },
            &b,
            width,
            None,
        );
    }
}

unsafe fn draw_text(
    rt: &ID2D1HwndRenderTarget,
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

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

fn col(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

use std::mem::size_of;
use std::path::PathBuf;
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
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, PostMessageW,
    RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow,
    GWLP_USERDATA, IDC_ARROW, SW_HIDE, SW_SHOW, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::audio_mixer::{self, AppAudioSession};
use crate::windows::shortcut_resolver;
use crate::windows::system_status::{
    self, day_of_week, days_in_month, local_ymd, SystemStatus, WifiNetwork,
};

pub const WM_MACDOCK_POPOVER_CMD: u32 = WM_APP + 80;
pub const POP_CMD_OPEN_SETTINGS: usize = 3001;
pub const POP_CMD_RESTORE_TASKBAR: usize = 3002;
pub const POP_CMD_TOGGLE_THEME: usize = 3003;
pub const POP_CMD_OPEN_EXPOSE: usize = 3004;
pub const POP_CMD_OPEN_NOTIFS: usize = 3005;
pub const POP_CMD_COPY_NOTIFY: usize = 3006;
pub const POP_CMD_SYNC_DND: usize = 3007;
pub const POP_CMD_TOGGLE_AWAKE: usize = 3008;
pub const POP_CMD_TOGGLE_FOCUS: usize = 3009;
pub const POP_CMD_OPEN_SCRATCHPAD: usize = 3010;
pub const POP_CMD_TRIM_RAM: usize = 3011;
pub const POP_CMD_QUICK_LOOK: usize = 3012;

const POPOVER_CLASS: PCWSTR = w!("MacDockMacPopoverWindow");
const SHADOW_PAD: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverKind {
    ControlCenter,
    Wifi,
    VolumeMixer,
    Battery,
    Calendar,
    Spotlight,
}

#[derive(Clone)]
enum PopAction {
    OpenControlCenter,
    OpenWifiPanel,
    OpenVolumeMixer,
    ToggleAppMute(u32),
    OpenNetworkSettings,
    OpenBluetoothSettings,
    OpenDisplaySettings,
    OpenBatterySettings,
    ToggleMute,
    ToggleDnd,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    OpenScreenMirror,
    OpenMacDockSettings,
    ToggleTheme,
    RestoreTaskbar,
    ToggleKeepAwake,
    ToggleFocusTimer,
    OpenScratchpad,
    TrimRam,
    CalPrevMonth,
    CalNextMonth,
    LaunchTarget(String, String),
}

#[derive(Clone)]
struct HitBox {
    r: D2D_RECT_F,
    action: PopAction,
}

#[derive(Clone)]
struct SpotlightEntry {
    name: String,
    subtitle: String,
    target: String,
    args: String,
}

struct PopoverState {
    dock_hwnd: HWND,
    kind: PopoverKind,
    is_dark: bool,
    scale: f32,
    hits: Vec<HitBox>,
    bright_track: Option<D2D_RECT_F>,
    vol_track: Option<D2D_RECT_F>,
    dragging_bright: bool,
    dragging_vol: bool,
    audio_sessions: Vec<AppAudioSession>,
    app_vol_tracks: Vec<(u32, D2D_RECT_F)>,
    dragging_app_pid: Option<(u32, D2D_RECT_F)>,
    dnd_on: bool,
    keep_awake_on: bool,
    focus_remaining_secs: Option<u32>,
    focus_default_mins: u32,
    accent_rgb: (f32, f32, f32),
    status: SystemStatus,
    wifi_nets: Vec<WifiNetwork>,
    cal_year: i32,
    cal_month: u32,
    today: (i32, u32, u32),
    // Spotlight fields
    query: String,
    all_entries: Vec<SpotlightEntry>,
    selected_idx: usize,
    // Render resources
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_title: IDWriteTextFormat,
    fmt_bold: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_right: IDWriteTextFormat,
    fmt_big: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    win_x: i32,
    win_y: i32,
    visible: bool,
}

/// Manages the authentic macOS Big Sur Control Center, Wi-Fi, Battery, Calendar,
/// and Spotlight Search popovers directly under the Top Menu Bar.
pub struct MacPopover {
    hwnd: HWND,
}

impl MacPopover {
    pub fn new(dock_hwnd: HWND) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(popover_wndproc),
                hInstance: hinst.into(),
                lpszClassName: POPOVER_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                POPOVER_CLASS,
                w!("MacDock Control Center"),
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
                minLevel: Default::default(),
            };
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let mem_dc = CreateCompatibleDC(None);
            let today = local_ymd();

            let state = Box::new(PopoverState {
                dock_hwnd,
                kind: PopoverKind::ControlCenter,
                is_dark: false,
                scale: 1.0,
                hits: Vec::new(),
                bright_track: None,
                vol_track: None,
                dragging_bright: false,
                dragging_vol: false,
                audio_sessions: Vec::new(),
                app_vol_tracks: Vec::new(),
                dragging_app_pid: None,
                dnd_on: false,
                keep_awake_on: false,
                focus_remaining_secs: None,
                focus_default_mins: 25,
                accent_rgb: (0.04, 0.52, 1.0),
                status: SystemStatus::capture(),
                wifi_nets: Vec::new(),
                cal_year: today.0,
                cal_month: today.1,
                today,
                query: String::new(),
                all_entries: Vec::new(),
                selected_idx: 0,
                _d2d: d2d,
                _dw: dw.clone(),
                rt,
                fmt_title: make_fmt(
                    &dw,
                    14.5,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_bold: make_fmt(
                    &dw,
                    12.6,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_body: make_fmt(
                    &dw,
                    12.5,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_small: make_fmt(
                    &dw,
                    11.0,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                fmt_center: make_fmt(
                    &dw,
                    11.8,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?,
                fmt_right: make_fmt(
                    &dw,
                    11.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )?,
                fmt_big: make_fmt(
                    &dw,
                    28.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
                win_x: 0,
                win_y: 0,
                visible: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

            Some(Self { hwnd })
        }
    }

    pub fn toggle(
        &self,
        kind: PopoverKind,
        anchor_right_px: i32,
        anchor_top_px: i32,
        monitor: &MonitorInfo,
        cfg: &DockConfig,
    ) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PopoverState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;

            // Clicking the same menu bar icon closes the popover cleanly.
            if st.visible && st.kind == kind {
                st.visible = false;
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                release_pop_dib(st);
                return;
            }

            st.kind = kind;
            st.is_dark = is_dark_theme(cfg.theme);
            st.accent_rgb = cfg.accent_color.rgb();
            st.keep_awake_on = cfg.keep_awake_enabled;
            st.focus_default_mins = cfg.focus_timer_minutes;
            st.scale = monitor.scale_factor();
            st.status = SystemStatus::capture();
            st.today = local_ymd();
            st.cal_year = st.today.0;
            st.cal_month = st.today.1;

            if kind == PopoverKind::Wifi || kind == PopoverKind::ControlCenter {
                st.wifi_nets = system_status::list_wifi_networks();
            }
            if kind == PopoverKind::VolumeMixer {
                st.audio_sessions = audio_mixer::list_audio_sessions();
            }
            if kind == PopoverKind::Spotlight {
                st.query.clear();
                st.selected_idx = 0;
                st.all_entries = build_spotlight_catalog(cfg);
            }

            let (pw, ph) = popover_size_dip(kind, st);
            let phys_w = ((pw + SHADOW_PAD * 2.0) * st.scale).ceil() as i32;
            let phys_h = ((ph + SHADOW_PAD * 2.0) * st.scale).ceil() as i32;

            if kind == PopoverKind::Spotlight {
                st.win_x = monitor.bounds.left + (monitor.bounds.width() - phys_w) / 2;
                st.win_y =
                    monitor.bounds.top + ((monitor.bounds.height() - phys_h) as f32 * 0.22) as i32;
            } else {
                let desired_x = anchor_right_px - phys_w + (SHADOW_PAD * st.scale) as i32;
                let min_x = monitor.bounds.left + 8;
                let max_x = monitor.bounds.right - phys_w + (SHADOW_PAD * st.scale) as i32 - 6;
                st.win_x = desired_x.clamp(min_x, max_x.max(min_x));
                let raw_y =
                    anchor_top_px - (SHADOW_PAD * st.scale) as i32 + (4.0 * st.scale) as i32;
                // If anchored near bottom (e.g. from hidden-status-bar right-side pill), flip cleanly ABOVE the pill!
                if raw_y + phys_h > monitor.bounds.bottom - 8 {
                    let above_y = anchor_top_px - phys_h + (SHADOW_PAD * st.scale) as i32
                        - (8.0 * st.scale) as i32;
                    st.win_y = above_y.max(monitor.bounds.top + 8);
                } else {
                    st.win_y = raw_y.max(monitor.bounds.top + 8);
                }
            }

            st.visible = true;
            paint_popover(self.hwnd, st);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            force_focus_hwnd(self.hwnd);
        }
    }

    pub fn set_focus_remaining(&self, secs: Option<u32>) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PopoverState;
            if !ptr.is_null() {
                (*ptr).focus_remaining_secs = secs;
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PopoverState;
            if !ptr.is_null() {
                (*ptr).visible = false;
                release_pop_dib(&mut *ptr);
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

unsafe fn release_pop_dib(st: &mut PopoverState) {
    if !st.dib.0.is_null() {
        let _ = DeleteObject(st.dib);
        st.dib = HBITMAP(std::ptr::null_mut());
        st.dib_w = 0;
        st.dib_h = 0;
    }
}

impl Drop for MacPopover {
    fn drop(&mut self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut PopoverState;
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                if !st.dib.0.is_null() {
                    let _ = DeleteObject(st.dib);
                }
                if !st.mem_dc.0.is_null() {
                    let _ = DeleteDC(st.mem_dc);
                }
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn popover_size_dip(kind: PopoverKind, st: &PopoverState) -> (f32, f32) {
    match kind {
        PopoverKind::ControlCenter => (320.0, 562.0),
        PopoverKind::Wifi => {
            let rows = st.wifi_nets.len().clamp(1, 7) as f32;
            (296.0, 96.0 + rows * 34.0 + 44.0)
        }
        PopoverKind::VolumeMixer => {
            let rows = st.audio_sessions.len().clamp(1, 6) as f32;
            (312.0, 62.0 + rows * 56.0 + 40.0)
        }
        PopoverKind::Battery => (272.0, 166.0),
        PopoverKind::Calendar => (284.0, 296.0),
        PopoverKind::Spotlight => {
            let shown = filtered_spotlight(st).len().min(8) as f32;
            let extra = if shown > 0.0 {
                10.0 + shown * 46.0
            } else {
                0.0
            };
            (580.0, 58.0 + extra)
        }
    }
}

/// Safe, pure-Rust recursive-descent arithmetic evaluator for instant Spotlight math (`+ - * / ( )`).
pub fn eval_math_expr(expr: &str) -> Option<f64> {
    let clean: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() || !clean.chars().any(|c| "+-*/".contains(c)) {
        return None;
    }
    if !clean
        .chars()
        .all(|c| c.is_ascii_digit() || ".+-*/()".contains(c))
    {
        return None;
    }
    struct Parser<'a> {
        s: &'a [u8],
        i: usize,
    }
    impl<'a> Parser<'a> {
        fn parse_expr(&mut self) -> Option<f64> {
            let mut v = self.parse_term()?;
            while self.i < self.s.len() {
                match self.s[self.i] {
                    b'+' => {
                        self.i += 1;
                        v += self.parse_term()?;
                    }
                    b'-' => {
                        self.i += 1;
                        v -= self.parse_term()?;
                    }
                    _ => break,
                }
            }
            Some(v)
        }
        fn parse_term(&mut self) -> Option<f64> {
            let mut v = self.parse_factor()?;
            while self.i < self.s.len() {
                match self.s[self.i] {
                    b'*' => {
                        self.i += 1;
                        v *= self.parse_factor()?;
                    }
                    b'/' => {
                        self.i += 1;
                        let d = self.parse_factor()?;
                        if d == 0.0 {
                            return None;
                        }
                        v /= d;
                    }
                    _ => break,
                }
            }
            Some(v)
        }
        fn parse_factor(&mut self) -> Option<f64> {
            if self.i >= self.s.len() {
                return None;
            }
            if self.s[self.i] == b'(' {
                self.i += 1;
                let v = self.parse_expr()?;
                if self.i < self.s.len() && self.s[self.i] == b')' {
                    self.i += 1;
                    Some(v)
                } else {
                    None
                }
            } else if self.s[self.i] == b'-' {
                self.i += 1;
                Some(-self.parse_factor()?)
            } else {
                let start = self.i;
                while self.i < self.s.len()
                    && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.')
                {
                    self.i += 1;
                }
                if self.i == start {
                    return None;
                }
                std::str::from_utf8(&self.s[start..self.i])
                    .ok()?
                    .parse::<f64>()
                    .ok()
            }
        }
    }
    let mut p = Parser {
        s: clean.as_bytes(),
        i: 0,
    };
    let val = p.parse_expr()?;
    if p.i == p.s.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn filtered_spotlight(st: &PopoverState) -> Vec<SpotlightEntry> {
    let raw = st.query.trim();
    let q = raw.to_ascii_lowercase();
    if q.is_empty() {
        return st.all_entries.iter().take(8).cloned().collect();
    }

    let mut scored: Vec<(i32, SpotlightEntry)> = Vec::new();

    // 1. Instant Calculator result at top!
    if let Some(val) = eval_math_expr(raw) {
        let formatted = if (val - val.round()).abs() < 1e-9 {
            format!("{}", val.round() as i64)
        } else {
            format!("{:.4}", val)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        scored.push((
            1000,
            SpotlightEntry {
                name: format!("= {}", formatted),
                subtitle: "Calculator • Press Enter to copy answer".to_string(),
                target: format!("macdock:copy:{}", formatted),
                args: String::new(),
            },
        ));
    }

    // 2. Smart ranked match across open windows, pinned apps, Start Menu, downloads, and commands.
    for e in &st.all_entries {
        let nl = e.name.to_ascii_lowercase();
        let sl = e.subtitle.to_ascii_lowercase();
        let score = if nl == q {
            500
        } else if nl.starts_with(&q) {
            400
        } else if nl.split_whitespace().any(|w| w.starts_with(&q)) {
            300
        } else if nl.contains(&q) {
            200
        } else if sl.contains(&q) {
            100
        } else {
            0
        };
        if score > 0 {
            let bonus = if sl.starts_with("Open Window") {
                40
            } else if sl == "Application" {
                20
            } else {
                0
            };
            scored.push((score + bonus, e.clone()));
        }
    }

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.len().cmp(&b.1.name.len()))
    });
    let mut results: Vec<SpotlightEntry> = scored.into_iter().take(7).map(|(_, e)| e).collect();

    // 3. Always offer Web Search fallback at bottom so Enter never does nothing.
    let encoded: String = raw
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{:02X}", b),
        })
        .collect();
    results.push(SpotlightEntry {
        name: format!("Search Google for \"{}\"", raw),
        subtitle: "Web Search • Opens in your default browser".to_string(),
        target: format!("https://www.google.com/search?q={}", encoded),
        args: String::new(),
    });
    results.truncate(8);
    results
}

fn build_spotlight_catalog(cfg: &DockConfig) -> Vec<SpotlightEntry> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // 1. Live open windows (instant multi-window switcher!)
    for win in crate::windows::window_manager::enumerate_app_windows()
        .into_iter()
        .take(40)
    {
        let key = format!("win:{}", win.hwnd);
        if seen.insert(key) {
            out.push(SpotlightEntry {
                name: win.title,
                subtitle: "Open Window • Click or Enter to switch".to_string(),
                target: format!("macdock:hwnd:{}", win.hwnd),
                args: String::new(),
            });
        }
    }

    // 2. Pinned apps
    for p in &cfg.pinned_apps {
        let key = p.name.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(SpotlightEntry {
                name: p.name.clone(),
                subtitle: "Application".to_string(),
                target: p.target.clone(),
                args: p.arguments.clone(),
            });
        }
    }

    // 3. Rich Quick MacDock & Windows System Commands
    let quick = [
        (
            "Quick Notes Scratchpad",
            "Open floating persistent notes (Ctrl+Alt+S)",
            "macdock:scratchpad",
        ),
        (
            "Toggle Caffeine (Keep Awake)",
            "Prevent screen sleep (Ctrl+Alt+K)",
            "macdock:awake",
        ),
        (
            "Start / Stop Focus Timer",
            "Pomodoro timer in Menu Bar (Ctrl+Alt+F)",
            "macdock:focus",
        ),
        (
            "Per-App Volume Mixer",
            "Adjust individual app audio levels",
            "macdock:mixer",
        ),
        (
            "Trim MacDock Memory",
            "Free unused working-set RAM right now",
            "macdock:trimram",
        ),
        (
            "Mission Control (All Windows)",
            "View & switch all open windows (Ctrl+Alt+W)",
            "macdock:expose",
        ),
        (
            "Notifications Center",
            "View recent MacDock alerts & Win+N",
            "macdock:notifs",
        ),
        (
            "Clipboard History",
            "Open Windows clipboard history (Win+V)",
            "macdock:clipboard",
        ),
        (
            "Emoji Picker",
            "Insert emoji & symbols (Win+.)",
            "macdock:emoji",
        ),
        (
            "Toggle Light / Dark Theme",
            "Switch MacDock appearance immediately",
            "macdock:theme",
        ),
        (
            "MacDock Settings",
            "Customize Dock, Menu Bar & Multi-Monitor",
            "macdock:settings",
        ),
        (
            "Restore Windows Taskbar",
            "MacDock Recovery (Ctrl+Alt+R)",
            "macdock:restore",
        ),
        (
            "Downloads Folder",
            "Open your Downloads folder",
            "shell:Downloads",
        ),
        (
            "Task Manager",
            "Monitor CPU, RAM & running apps",
            "taskmgr.exe",
        ),
        (
            "Control Panel",
            "Classic Windows Control Panel",
            "control.exe",
        ),
        ("Lock Screen", "Lock Windows immediately", "macdock:lock"),
        (
            "Wi-Fi Settings",
            "System Settings › Network",
            "ms-settings:network-wifi",
        ),
        (
            "Bluetooth Settings",
            "System Settings › Bluetooth",
            "ms-settings:bluetooth",
        ),
        (
            "Display Settings",
            "System Settings › Display",
            "ms-settings:display",
        ),
        (
            "Sound Settings",
            "System Settings › Sound",
            "ms-settings:sound",
        ),
        (
            "Battery Settings",
            "System Settings › Power & Battery",
            "ms-settings:powersleep",
        ),
        (
            "Apps & Features",
            "Installed Windows applications",
            "ms-settings:appsfeatures",
        ),
        (
            "Windows Update",
            "Check for system updates",
            "ms-settings:windowsupdate",
        ),
    ];
    for (name, sub, tgt) in quick {
        if seen.insert(name.to_ascii_lowercase()) {
            out.push(SpotlightEntry {
                name: name.to_string(),
                subtitle: sub.to_string(),
                target: tgt.to_string(),
                args: String::new(),
            });
        }
    }

    // 4. Deep Start Menu + Desktop scan (up to depth 5, 550 shortcuts — never misses installed apps!)
    let roots = [
        dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs")),
        Some(PathBuf::from(
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
        )),
        dirs::desktop_dir(),
        Some(PathBuf::from(r"C:\Users\Public\Desktop")),
    ];
    for root_opt in roots.into_iter().flatten() {
        scan_shortcuts(&root_opt, 0, &mut seen, &mut out);
    }

    // 5. Quick Notes lines (searchable local notes from %APPDATA%\MacDock\notes.txt)
    if let Some(cfg_dir) = dirs::config_dir() {
        let notes_file = cfg_dir.join("MacDock").join("notes.txt");
        if let Ok(raw) = std::fs::read_to_string(&notes_file) {
            for line in raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take(30)
            {
                let preview: String = line.chars().take(64).collect();
                if seen.insert(format!("note:{}", preview.to_ascii_lowercase())) {
                    out.push(SpotlightEntry {
                        name: preview,
                        subtitle: "Quick Note • Press Enter to open Quick Notes".to_string(),
                        target: "macdock:scratchpad".to_string(),
                        args: String::new(),
                    });
                }
            }
        }
    }

    // 6. Local Clipboard History entries (only when feature enabled)
    if cfg.clipboard_history_enabled {
        let clip_entries = crate::services::clipboard_manager::load_from_path(
            &crate::services::clipboard_manager::clipboard_path(),
        );
        for entry in clip_entries.into_iter().take(25) {
            let preview: String = entry
                .text
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .chars()
                .take(60)
                .collect();
            if preview.is_empty() {
                continue;
            }
            let badge = if entry.pinned {
                "Clipboard ★"
            } else {
                "Clipboard"
            };
            if seen.insert(format!("clip:{}", preview.to_ascii_lowercase())) {
                out.push(SpotlightEntry {
                    name: preview,
                    subtitle: format!("{} • Press Enter to copy", badge),
                    target: format!("macdock:copy:{}", entry.text),
                    args: String::new(),
                });
            }
        }
    }

    // 7. Consolidated System Monitor quick info (disk / cpu / ram / uptime)
    let disk = crate::services::system_info::query_primary_disk();
    if disk.total_gb > 0.0 {
        out.push(SpotlightEntry {
            name: crate::services::system_info::format_disk_summary(disk),
            subtitle: "System Monitor • Storage (C:\\)".to_string(),
            target: "explorer.exe".to_string(),
            args: "C:\\".to_string(),
        });
    }

    // 8. Recent Downloads files (top 25) with inline size metadata preview
    if let Some(dl_dir) =
        dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
    {
        if let Ok(rd) = std::fs::read_dir(&dl_dir) {
            let mut files: Vec<_> = rd
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
                        return None;
                    }
                    let meta = e.metadata().ok()?;
                    let m = meta.modified().ok()?;
                    let sz_kb = meta.len() / 1024;
                    let sz_str = if meta.is_dir() {
                        "Folder".to_string()
                    } else if sz_kb >= 1024 {
                        format!("{:.1} MB", sz_kb as f64 / 1024.0)
                    } else {
                        format!("{} KB", sz_kb.max(1))
                    };
                    Some((m, name, sz_str, e.path()))
                })
                .collect();
            files.sort_by_key(|b| std::cmp::Reverse(b.0));
            for (_, name, sz_str, path) in files.into_iter().take(25) {
                if seen.insert(format!("dl:{}", name.to_ascii_lowercase())) {
                    out.push(SpotlightEntry {
                        name,
                        subtitle: format!("Downloads • {}", sz_str),
                        target: path.to_string_lossy().to_string(),
                        args: String::new(),
                    });
                }
            }
        }
    }

    out
}

fn scan_shortcuts(
    dir: &std::path::Path,
    depth: usize,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<SpotlightEntry>,
) {
    if depth > 5 || out.len() > 600 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_shortcuts(&path, depth + 1, seen, out);
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                let lower = stem.to_ascii_lowercase();
                if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help")
                {
                    continue;
                }
                if seen.insert(lower) {
                    out.push(SpotlightEntry {
                        name: stem.to_string(),
                        subtitle: "Application Shortcut".to_string(),
                        target: path.to_string_lossy().to_string(),
                        args: String::new(),
                    });
                }
            }
        }
    }
}

unsafe fn ensure_dib(st: &mut PopoverState, phys_w: i32, phys_h: i32) -> bool {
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

unsafe fn paint_popover(hwnd: HWND, st: &mut PopoverState) {
    let (pw, ph) = popover_size_dip(st.kind, st);
    let surf_w = pw + SHADOW_PAD * 2.0;
    let surf_h = ph + SHADOW_PAD * 2.0;
    let dpi_f = st.scale * 96.0;
    let phys_w = (surf_w * st.scale).ceil() as i32;
    let phys_h = (surf_h * st.scale).ceil() as i32;

    if !ensure_dib(st, phys_w, phys_h) {
        return;
    }
    st.rt.SetDpi(dpi_f, dpi_f);
    st.hits.clear();
    st.bright_track = None;
    st.vol_track = None;
    st.app_vol_tracks.clear();

    let rc = RECT {
        left: 0,
        top: 0,
        right: phys_w,
        bottom: phys_h,
    };
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    let is_dark = st.is_dark;
    let x0 = SHADOW_PAD;
    let y0 = SHADOW_PAD;
    let shell_rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: x0,
            top: y0,
            right: x0 + pw,
            bottom: y0 + ph,
        },
        radiusX: 18.0,
        radiusY: 18.0,
    };

    let bg = if is_dark {
        color(0.14, 0.15, 0.18, 0.94)
    } else {
        color(0.94, 0.95, 0.97, 0.94)
    };
    let card_bg = if is_dark {
        color(0.22, 0.23, 0.27, 0.88)
    } else {
        color(1.0, 1.0, 1.0, 0.78)
    };
    let border_col = if is_dark {
        color(1.0, 1.0, 1.0, 0.18)
    } else {
        color(0.0, 0.0, 0.0, 0.10)
    };
    let fg = if is_dark {
        color(0.96, 0.97, 0.99, 0.98)
    } else {
        color(0.09, 0.10, 0.13, 0.95)
    };
    let fg_muted = if is_dark {
        color(0.70, 0.72, 0.78, 0.85)
    } else {
        color(0.38, 0.40, 0.46, 0.85)
    };
    let (ar, ag, ab) = st.accent_rgb;
    let accent = color(ar, ag, ab, 1.0);

    st.rt.BeginDraw();
    st.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    // Soft ambient drop shadow
    for i in (1..=5).rev() {
        let sp = i as f32 * 2.4;
        let sr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x0 - sp,
                top: y0 - sp * 0.4 + i as f32 * 1.3,
                right: x0 + pw + sp,
                bottom: y0 + ph + sp * 0.75 + i as f32 * 1.3,
            },
            radiusX: 18.0 + sp,
            radiusY: 18.0 + sp,
        };
        let a = (if is_dark { 0.14 } else { 0.07 }) * (1.0 - i as f32 / 6.2);
        fill_rr(&st.rt, sr, color(0.0, 0.0, 0.0, a));
    }

    fill_rr(&st.rt, shell_rr, bg);
    stroke_rr(&st.rt, shell_rr, border_col, 1.0);

    match st.kind {
        PopoverKind::ControlCenter => {
            // Top-left connectivity card (Wi-Fi, Bluetooth, Focus)
            let c1 = r(x0 + 12.0, y0 + 12.0, x0 + 154.0, y0 + 154.0);
            fill_card(&st.rt, c1, card_bg, border_col);

            let wifi_sub = if st.status.wifi_connected {
                if st.status.wifi_ssid.is_empty() {
                    "Connected".to_string()
                } else {
                    st.status.wifi_ssid.clone()
                }
            } else {
                "Off".to_string()
            };
            let rows = [
                (
                    c1.top + 10.0,
                    "Wi-Fi",
                    wifi_sub.as_str(),
                    st.status.wifi_connected,
                    PopAction::OpenWifiPanel,
                    "W",
                ),
                (
                    c1.top + 56.0,
                    "Bluetooth",
                    "Settings",
                    false,
                    PopAction::OpenBluetoothSettings,
                    "B",
                ),
                (
                    c1.top + 102.0,
                    "Display",
                    "Brightness",
                    true,
                    PopAction::OpenDisplaySettings,
                    "D",
                ),
            ];
            for (ry, title, sub, active, act, glyph) in rows {
                let circle_col = if active {
                    accent
                } else if is_dark {
                    color(0.36, 0.37, 0.42, 1.0)
                } else {
                    color(0.82, 0.84, 0.88, 1.0)
                };
                let ic_fg = if active {
                    color(1.0, 1.0, 1.0, 1.0)
                } else {
                    fg
                };
                fill_circle(&st.rt, c1.left + 26.0, ry + 16.0, 14.0, circle_col);
                match glyph {
                    "W" => draw_mini_wifi(&st.rt, c1.left + 26.0, ry + 16.5, ic_fg),
                    "B" => draw_mini_bt(&st.rt, c1.left + 26.0, ry + 16.0, ic_fg),
                    _ => draw_mini_sun(&st.rt, c1.left + 26.0, ry + 16.0, ic_fg),
                }
                draw_txt(
                    &st.rt,
                    title,
                    r(c1.left + 48.0, ry + 2.0, c1.right - 8.0, ry + 18.0),
                    &st.fmt_bold,
                    fg,
                );
                draw_txt(
                    &st.rt,
                    sub,
                    r(c1.left + 48.0, ry + 16.0, c1.right - 8.0, ry + 32.0),
                    &st.fmt_small,
                    fg_muted,
                );
                st.hits.push(HitBox {
                    r: r(c1.left + 6.0, ry, c1.right - 6.0, ry + 38.0),
                    action: act,
                });
            }

            // Top-right cards: Do Not Disturb + Mirror/Settings
            let dnd_r = r(x0 + 164.0, y0 + 12.0, x0 + 308.0, y0 + 78.0);
            fill_card(
                &st.rt,
                dnd_r,
                if st.dnd_on {
                    color(0.36, 0.34, 0.86, 0.90)
                } else {
                    card_bg
                },
                border_col,
            );
            let dnd_fg = if st.dnd_on {
                color(1.0, 1.0, 1.0, 1.0)
            } else {
                fg
            };
            fill_circle(
                &st.rt,
                dnd_r.left + 26.0,
                dnd_r.top + 33.0,
                14.0,
                if st.dnd_on {
                    color(1.0, 1.0, 1.0, 0.28)
                } else {
                    color(0.36, 0.34, 0.86, 0.20)
                },
            );
            draw_txt(
                &st.rt,
                "☾",
                r(
                    dnd_r.left + 12.0,
                    dnd_r.top + 19.0,
                    dnd_r.left + 40.0,
                    dnd_r.top + 47.0,
                ),
                &st.fmt_center,
                if st.dnd_on {
                    dnd_fg
                } else {
                    color(0.36, 0.34, 0.86, 1.0)
                },
            );
            draw_txt(
                &st.rt,
                "Do Not\nDisturb",
                r(
                    dnd_r.left + 46.0,
                    dnd_r.top + 12.0,
                    dnd_r.right - 8.0,
                    dnd_r.bottom - 12.0,
                ),
                &st.fmt_bold,
                dnd_fg,
            );
            st.hits.push(HitBox {
                r: dnd_r,
                action: PopAction::ToggleDnd,
            });

            let mir_r = r(x0 + 164.0, y0 + 88.0, x0 + 232.0, y0 + 154.0);
            fill_card(&st.rt, mir_r, card_bg, border_col);
            draw_txt(
                &st.rt,
                "▣",
                r(mir_r.left, mir_r.top + 10.0, mir_r.right, mir_r.top + 34.0),
                &st.fmt_center,
                fg,
            );
            draw_txt(
                &st.rt,
                "Mirror",
                r(
                    mir_r.left,
                    mir_r.top + 34.0,
                    mir_r.right,
                    mir_r.bottom - 6.0,
                ),
                &st.fmt_center,
                fg,
            );
            st.hits.push(HitBox {
                r: mir_r,
                action: PopAction::OpenScreenMirror,
            });

            let thm_r = r(x0 + 240.0, y0 + 88.0, x0 + 308.0, y0 + 154.0);
            fill_card(&st.rt, thm_r, card_bg, border_col);
            draw_txt(
                &st.rt,
                if is_dark { "☀" } else { "◐" },
                r(thm_r.left, thm_r.top + 10.0, thm_r.right, thm_r.top + 34.0),
                &st.fmt_center,
                fg,
            );
            draw_txt(
                &st.rt,
                if is_dark { "Light" } else { "Dark" },
                r(
                    thm_r.left,
                    thm_r.top + 34.0,
                    thm_r.right,
                    thm_r.bottom - 6.0,
                ),
                &st.fmt_center,
                fg,
            );
            st.hits.push(HitBox {
                r: thm_r,
                action: PopAction::ToggleTheme,
            });

            // Display Brightness slider card (REAL LIVE native \\.\LCD brightness!)
            let br_r = r(x0 + 12.0, y0 + 166.0, x0 + 308.0, y0 + 232.0);
            fill_card(&st.rt, br_r, card_bg, border_col);
            let br_pct = st.status.brightness_percent.unwrap_or(50);
            let br_txt = if st.status.brightness_percent.is_some() {
                format!("{}%", br_pct)
            } else {
                "N/A".to_string()
            };
            draw_txt(
                &st.rt,
                "Display",
                r(
                    br_r.left + 14.0,
                    br_r.top + 8.0,
                    br_r.left + 120.0,
                    br_r.top + 28.0,
                ),
                &st.fmt_bold,
                fg,
            );
            draw_txt(
                &st.rt,
                &br_txt,
                r(
                    br_r.right - 84.0,
                    br_r.top + 8.0,
                    br_r.right - 14.0,
                    br_r.top + 28.0,
                ),
                &st.fmt_right,
                fg_muted,
            );
            draw_mini_sun(&st.rt, br_r.left + 26.0, br_r.top + 44.0, fg);

            let btr = r(
                br_r.left + 44.0,
                br_r.top + 35.0,
                br_r.right - 16.0,
                br_r.top + 53.0,
            );
            let bfrac = br_pct as f32 / 100.0;
            let track_bg = if is_dark {
                color(0.36, 0.37, 0.42, 0.85)
            } else {
                color(0.84, 0.85, 0.89, 1.0)
            };
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: btr,
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                track_bg,
            );
            let bfill_w = (bfrac * (btr.right - btr.left)).max(18.0);
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: r(
                        btr.left,
                        btr.top,
                        (btr.left + bfill_w).min(btr.right),
                        btr.bottom,
                    ),
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                accent,
            );
            let bknob_x = (btr.left + bfill_w - 9.0).clamp(btr.left + 9.0, btr.right - 9.0);
            fill_circle(
                &st.rt,
                bknob_x,
                (btr.top + btr.bottom) * 0.5,
                8.5,
                color(1.0, 1.0, 1.0, 1.0),
            );
            if st.status.brightness_percent.is_some() {
                st.bright_track = Some(btr);
            }

            // Sound slider card (REAL LIVE Windows master volume!)
            let snd_r = r(x0 + 12.0, y0 + 244.0, x0 + 308.0, y0 + 310.0);
            fill_card(&st.rt, snd_r, card_bg, border_col);
            let vol_pct = st.status.volume_percent.unwrap_or(50);
            let vol_txt = if st.status.volume_muted {
                "Muted".to_string()
            } else {
                format!("{}%", vol_pct)
            };
            draw_txt(
                &st.rt,
                "Sound",
                r(
                    snd_r.left + 14.0,
                    snd_r.top + 8.0,
                    snd_r.left + 72.0,
                    snd_r.top + 28.0,
                ),
                &st.fmt_bold,
                fg,
            );
            let mix_r = r(
                snd_r.left + 70.0,
                snd_r.top + 8.0,
                snd_r.left + 132.0,
                snd_r.top + 28.0,
            );
            draw_txt(&st.rt, "Mixer ›", mix_r, &st.fmt_small, accent);
            st.hits.push(HitBox {
                r: mix_r,
                action: PopAction::OpenVolumeMixer,
            });
            draw_txt(
                &st.rt,
                &vol_txt,
                r(
                    snd_r.right - 84.0,
                    snd_r.top + 8.0,
                    snd_r.right - 14.0,
                    snd_r.top + 28.0,
                ),
                &st.fmt_right,
                fg_muted,
            );

            let mute_r = r(
                snd_r.left + 12.0,
                snd_r.top + 32.0,
                snd_r.left + 40.0,
                snd_r.top + 56.0,
            );
            draw_txt(
                &st.rt,
                if st.status.volume_muted {
                    "🔇"
                } else {
                    "🔊"
                },
                mute_r,
                &st.fmt_center,
                fg,
            );
            st.hits.push(HitBox {
                r: mute_r,
                action: PopAction::ToggleMute,
            });

            let tr = r(
                snd_r.left + 44.0,
                snd_r.top + 35.0,
                snd_r.right - 16.0,
                snd_r.top + 53.0,
            );
            let frac = if st.status.volume_muted {
                0.0
            } else {
                vol_pct as f32 / 100.0
            };
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: tr,
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                track_bg,
            );
            let fill_w = (frac * (tr.right - tr.left)).max(18.0);
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: r(tr.left, tr.top, (tr.left + fill_w).min(tr.right), tr.bottom),
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                accent,
            );
            let knob_x = (tr.left + fill_w - 9.0).clamp(tr.left + 9.0, tr.right - 9.0);
            fill_circle(
                &st.rt,
                knob_x,
                (tr.top + tr.bottom) * 0.5,
                8.5,
                color(1.0, 1.0, 1.0, 1.0),
            );
            st.vol_track = Some(tr);

            // Now Playing Media Control card (controls Spotify, Chrome YouTube, Edge, VLC!)
            let med_r = r(x0 + 12.0, y0 + 322.0, x0 + 308.0, y0 + 378.0);
            fill_card(&st.rt, med_r, card_bg, border_col);
            draw_txt(
                &st.rt,
                "♫  Now Playing",
                r(
                    med_r.left + 14.0,
                    med_r.top + 8.0,
                    med_r.left + 150.0,
                    med_r.bottom - 8.0,
                ),
                &st.fmt_bold,
                fg,
            );
            let m_prev = r(
                med_r.right - 122.0,
                med_r.top + 10.0,
                med_r.right - 88.0,
                med_r.bottom - 10.0,
            );
            let m_play = r(
                med_r.right - 84.0,
                med_r.top + 10.0,
                med_r.right - 48.0,
                med_r.bottom - 10.0,
            );
            let m_next = r(
                med_r.right - 44.0,
                med_r.top + 10.0,
                med_r.right - 10.0,
                med_r.bottom - 10.0,
            );
            let mbtn_bg = if is_dark {
                color(0.32, 0.33, 0.38, 1.0)
            } else {
                color(0.91, 0.92, 0.95, 1.0)
            };
            for mr in [m_prev, m_play, m_next] {
                fill_rr(
                    &st.rt,
                    D2D1_ROUNDED_RECT {
                        rect: mr,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    mbtn_bg,
                );
            }
            draw_txt(&st.rt, "⏮", m_prev, &st.fmt_center, fg);
            draw_txt(&st.rt, "⏯", m_play, &st.fmt_center, fg);
            draw_txt(&st.rt, "⏭", m_next, &st.fmt_center, fg);
            st.hits.push(HitBox {
                r: m_prev,
                action: PopAction::MediaPrev,
            });
            st.hits.push(HitBox {
                r: m_play,
                action: PopAction::MediaPlayPause,
            });
            st.hits.push(HitBox {
                r: m_next,
                action: PopAction::MediaNext,
            });

            // Power Tools row: Caffeine, Focus Timer, Quick Notes, Trim RAM
            let tools_r = r(x0 + 12.0, y0 + 388.0, x0 + 308.0, y0 + 440.0);
            fill_card(&st.rt, tools_r, card_bg, border_col);
            let sub_bg = if is_dark {
                color(0.32, 0.33, 0.38, 1.0)
            } else {
                color(0.90, 0.91, 0.94, 1.0)
            };
            let tw = 67.0_f32;
            let tgap = 5.0_f32;
            let tx0 = tools_r.left + 7.0;
            let ty0 = tools_r.top + 8.0;
            let ty1 = tools_r.bottom - 8.0;
            let focus_lbl = match st.focus_remaining_secs {
                Some(sec) => format!("{:02}:{:02}", sec / 60, sec % 60),
                None => format!("{}m", st.focus_default_mins),
            };
            let tbtns = [
                ("Awake", st.keep_awake_on, PopAction::ToggleKeepAwake),
                (
                    focus_lbl.as_str(),
                    st.focus_remaining_secs.is_some(),
                    PopAction::ToggleFocusTimer,
                ),
                ("Notes", false, PopAction::OpenScratchpad),
                ("RAM", false, PopAction::TrimRam),
            ];
            for (bi, (lbl, on, act)) in tbtns.into_iter().enumerate() {
                let bx = tx0 + bi as f32 * (tw + tgap);
                let br = r(bx, ty0, bx + tw, ty1);
                fill_rr(
                    &st.rt,
                    D2D1_ROUNDED_RECT {
                        rect: br,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    if on { accent } else { sub_bg },
                );
                draw_txt(
                    &st.rt,
                    lbl,
                    br,
                    &st.fmt_center,
                    if on { color(1.0, 1.0, 1.0, 1.0) } else { fg },
                );
                st.hits.push(HitBox { r: br, action: act });
            }

            // Live System Stats strip (zero crates — pure Win32 telemetry)
            let stats_r = r(x0 + 12.0, y0 + 448.0, x0 + 308.0, y0 + 486.0);
            fill_card(&st.rt, stats_r, card_bg, border_col);
            let stats_txt = format!(
                "CPU {}%   ·   RAM {:.1}/{:.0} GB ({}%)   ·   Up {}",
                st.status.cpu_percent,
                st.status.ram_used_gb,
                st.status.ram_total_gb,
                st.status.ram_percent,
                st.status.uptime_text
            );
            draw_txt(&st.rt, &stats_txt, stats_r, &st.fmt_center, fg_muted);

            // Bottom quick action card (MacDock Settings / Restore Taskbar)
            let act_r = r(x0 + 12.0, y0 + 494.0, x0 + 308.0, y0 + 550.0);
            fill_card(&st.rt, act_r, card_bg, border_col);
            let b1 = r(
                act_r.left + 10.0,
                act_r.top + 11.0,
                act_r.left + 144.0,
                act_r.bottom - 11.0,
            );
            let b2 = r(
                act_r.left + 152.0,
                act_r.top + 11.0,
                act_r.right - 10.0,
                act_r.bottom - 11.0,
            );
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: b1,
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                sub_bg,
            );
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: b2,
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                sub_bg,
            );
            draw_txt(&st.rt, "MacDock Settings", b1, &st.fmt_center, fg);
            draw_txt(&st.rt, "Restore Taskbar", b2, &st.fmt_center, fg);
            st.hits.push(HitBox {
                r: b1,
                action: PopAction::OpenMacDockSettings,
            });
            st.hits.push(HitBox {
                r: b2,
                action: PopAction::RestoreTaskbar,
            });
        }

        PopoverKind::Wifi => {
            draw_txt(
                &st.rt,
                "Wi-Fi",
                r(x0 + 18.0, y0 + 12.0, x0 + 180.0, y0 + 38.0),
                &st.fmt_title,
                fg,
            );
            let state_lbl = if st.status.wifi_connected {
                "Connected"
            } else {
                "Disconnected"
            };
            draw_txt(
                &st.rt,
                state_lbl,
                r(x0 + 170.0, y0 + 12.0, x0 + pw - 18.0, y0 + 38.0),
                &st.fmt_right,
                if st.status.wifi_connected {
                    accent
                } else {
                    fg_muted
                },
            );
            draw_sep(&st.rt, x0 + 14.0, x0 + pw - 14.0, y0 + 44.0, border_col);

            draw_txt(
                &st.rt,
                "KNOWN & NEARBY NETWORKS",
                r(x0 + 18.0, y0 + 52.0, x0 + pw - 18.0, y0 + 70.0),
                &st.fmt_small,
                fg_muted,
            );
            let mut ry = y0 + 74.0;
            if st.wifi_nets.is_empty() {
                draw_txt(
                    &st.rt,
                    "No Wi-Fi networks found",
                    r(x0 + 18.0, ry, x0 + pw - 18.0, ry + 34.0),
                    &st.fmt_body,
                    fg_muted,
                );
                ry += 34.0;
            } else {
                for net in st.wifi_nets.clone().iter().take(7) {
                    let row_r = r(x0 + 10.0, ry, x0 + pw - 10.0, ry + 32.0);
                    if net.connected {
                        fill_rr(
                            &st.rt,
                            D2D1_ROUNDED_RECT {
                                rect: row_r,
                                radiusX: 8.0,
                                radiusY: 8.0,
                            },
                            if is_dark {
                                color(0.24, 0.28, 0.36, 0.9)
                            } else {
                                color(0.84, 0.91, 1.0, 0.9)
                            },
                        );
                    }
                    let dot_c = if net.connected {
                        accent
                    } else if is_dark {
                        color(0.38, 0.40, 0.46, 1.0)
                    } else {
                        color(0.82, 0.84, 0.88, 1.0)
                    };
                    fill_circle(&st.rt, row_r.left + 20.0, ry + 16.0, 11.0, dot_c);
                    draw_mini_wifi(
                        &st.rt,
                        row_r.left + 20.0,
                        ry + 16.5,
                        if net.connected {
                            color(1.0, 1.0, 1.0, 1.0)
                        } else {
                            fg
                        },
                    );
                    let name_short: String = net.ssid.chars().take(24).collect();
                    draw_txt(
                        &st.rt,
                        &name_short,
                        r(row_r.left + 38.0, ry, row_r.right - 56.0, ry + 32.0),
                        if net.connected {
                            &st.fmt_bold
                        } else {
                            &st.fmt_body
                        },
                        fg,
                    );
                    draw_txt(
                        &st.rt,
                        &format!("{}%", net.signal),
                        r(row_r.right - 52.0, ry, row_r.right - 10.0, ry + 32.0),
                        &st.fmt_right,
                        fg_muted,
                    );
                    st.hits.push(HitBox {
                        r: row_r,
                        action: PopAction::OpenNetworkSettings,
                    });
                    ry += 34.0;
                }
            }
            draw_sep(&st.rt, x0 + 14.0, x0 + pw - 14.0, ry + 6.0, border_col);
            let foot_r = r(x0 + 12.0, ry + 10.0, x0 + pw - 12.0, ry + 38.0);
            draw_txt(&st.rt, "Wi-Fi Settings...", foot_r, &st.fmt_bold, accent);
            st.hits.push(HitBox {
                r: foot_r,
                action: PopAction::OpenNetworkSettings,
            });
        }

        PopoverKind::VolumeMixer => {
            let back_r = r(x0 + 12.0, y0 + 12.0, x0 + 76.0, y0 + 36.0);
            draw_txt(&st.rt, "‹ Back", back_r, &st.fmt_bold, accent);
            st.hits.push(HitBox {
                r: back_r,
                action: PopAction::OpenControlCenter,
            });
            draw_txt(
                &st.rt,
                "Volume Mixer",
                r(x0 + 80.0, y0 + 12.0, x0 + pw - 18.0, y0 + 36.0),
                &st.fmt_right,
                fg,
            );
            draw_sep(&st.rt, x0 + 14.0, x0 + pw - 14.0, y0 + 44.0, border_col);

            let track_bg = if is_dark {
                color(0.36, 0.37, 0.42, 0.85)
            } else {
                color(0.84, 0.85, 0.89, 1.0)
            };

            let mut ry = y0 + 54.0;
            if st.audio_sessions.is_empty() {
                draw_txt(
                    &st.rt,
                    "No active app audio sessions",
                    r(x0 + 18.0, ry + 10.0, x0 + pw - 18.0, ry + 40.0),
                    &st.fmt_body,
                    fg_muted,
                );
                ry += 56.0;
            } else {
                for sess in st.audio_sessions.clone() {
                    let row_r = r(x0 + 12.0, ry, x0 + pw - 12.0, ry + 48.0);
                    fill_card(&st.rt, row_r, card_bg, border_col);
                    let lbl: String = sess.name.chars().take(24).collect();
                    draw_txt(
                        &st.rt,
                        &lbl,
                        r(row_r.left + 12.0, ry + 4.0, row_r.right - 58.0, ry + 22.0),
                        &st.fmt_bold,
                        fg,
                    );
                    let pct_lbl = if sess.muted {
                        "Muted".to_string()
                    } else {
                        format!("{}%", sess.volume_pct)
                    };
                    draw_txt(
                        &st.rt,
                        &pct_lbl,
                        r(row_r.right - 58.0, ry + 4.0, row_r.right - 12.0, ry + 22.0),
                        &st.fmt_right,
                        fg_muted,
                    );
                    let mute_r = r(row_r.left + 8.0, ry + 22.0, row_r.left + 34.0, ry + 44.0);
                    draw_txt(
                        &st.rt,
                        if sess.muted { "🔇" } else { "🔊" },
                        mute_r,
                        &st.fmt_center,
                        fg,
                    );
                    st.hits.push(HitBox {
                        r: mute_r,
                        action: PopAction::ToggleAppMute(sess.pid),
                    });

                    let tr = r(row_r.left + 38.0, ry + 26.0, row_r.right - 14.0, ry + 40.0);
                    let frac = if sess.muted {
                        0.0
                    } else {
                        sess.volume_pct as f32 / 100.0
                    };
                    fill_rr(
                        &st.rt,
                        D2D1_ROUNDED_RECT {
                            rect: tr,
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        track_bg,
                    );
                    let fw = (frac * (tr.right - tr.left)).max(14.0);
                    fill_rr(
                        &st.rt,
                        D2D1_ROUNDED_RECT {
                            rect: r(tr.left, tr.top, (tr.left + fw).min(tr.right), tr.bottom),
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        accent,
                    );
                    let kx = (tr.left + fw - 7.0).clamp(tr.left + 7.0, tr.right - 7.0);
                    fill_circle(
                        &st.rt,
                        kx,
                        (tr.top + tr.bottom) * 0.5,
                        6.8,
                        color(1.0, 1.0, 1.0, 1.0),
                    );
                    st.app_vol_tracks.push((sess.pid, tr));
                    ry += 56.0;
                }
            }
            draw_sep(&st.rt, x0 + 14.0, x0 + pw - 14.0, ry + 4.0, border_col);
            let foot_r = r(x0 + 12.0, ry + 8.0, x0 + pw - 12.0, ry + 34.0);
            draw_txt(&st.rt, "Sound Settings...", foot_r, &st.fmt_bold, accent);
            st.hits.push(HitBox {
                r: foot_r,
                action: PopAction::LaunchTarget("ms-settings:sound".to_string(), String::new()),
            });
        }

        PopoverKind::Battery => {
            let pct = st.status.battery_percent.unwrap_or(100);
            let chg = st.status.battery_charging;
            draw_txt(
                &st.rt,
                "Battery",
                r(x0 + 18.0, y0 + 12.0, x0 + 150.0, y0 + 36.0),
                &st.fmt_title,
                fg,
            );
            draw_txt(
                &st.rt,
                if chg { "Charging" } else { "On Battery" },
                r(x0 + 130.0, y0 + 12.0, x0 + pw - 18.0, y0 + 36.0),
                &st.fmt_right,
                if chg {
                    color(0.18, 0.76, 0.40, 1.0)
                } else {
                    fg_muted
                },
            );
            draw_txt(
                &st.rt,
                &format!("{}%", pct),
                r(x0 + 18.0, y0 + 40.0, x0 + pw - 18.0, y0 + 78.0),
                &st.fmt_big,
                fg,
            );
            let bar_r = r(x0 + 18.0, y0 + 84.0, x0 + pw - 18.0, y0 + 96.0);
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: bar_r,
                    radiusX: 6.0,
                    radiusY: 6.0,
                },
                if is_dark {
                    color(0.30, 0.31, 0.36, 1.0)
                } else {
                    color(0.84, 0.85, 0.88, 1.0)
                },
            );
            let fw = ((bar_r.right - bar_r.left) * (pct as f32 / 100.0)).max(10.0);
            let fc = if chg {
                color(0.18, 0.78, 0.42, 1.0)
            } else if pct <= 20 {
                color(0.95, 0.28, 0.26, 1.0)
            } else {
                accent
            };
            fill_rr(
                &st.rt,
                D2D1_ROUNDED_RECT {
                    rect: r(bar_r.left, bar_r.top, bar_r.left + fw, bar_r.bottom),
                    radiusX: 6.0,
                    radiusY: 6.0,
                },
                fc,
            );
            draw_txt(
                &st.rt,
                if chg {
                    "Power Source: Power Adapter"
                } else {
                    "Power Source: Battery"
                },
                r(x0 + 18.0, y0 + 104.0, x0 + pw - 18.0, y0 + 124.0),
                &st.fmt_small,
                fg_muted,
            );
            draw_sep(&st.rt, x0 + 14.0, x0 + pw - 14.0, y0 + 128.0, border_col);
            let foot_r = r(x0 + 16.0, y0 + 132.0, x0 + pw - 16.0, y0 + 158.0);
            draw_txt(&st.rt, "Battery Settings...", foot_r, &st.fmt_bold, accent);
            st.hits.push(HitBox {
                r: foot_r,
                action: PopAction::OpenBatterySettings,
            });
        }

        PopoverKind::Calendar => {
            let mname = month_name(st.cal_month);
            draw_txt(
                &st.rt,
                &format!("{} {}", mname, st.cal_year),
                r(x0 + 18.0, y0 + 14.0, x0 + pw - 74.0, y0 + 40.0),
                &st.fmt_title,
                fg,
            );
            let prev_r = r(x0 + pw - 68.0, y0 + 14.0, x0 + pw - 42.0, y0 + 40.0);
            let next_r = r(x0 + pw - 38.0, y0 + 14.0, x0 + pw - 12.0, y0 + 40.0);
            draw_txt(&st.rt, "‹", prev_r, &st.fmt_center, fg);
            draw_txt(&st.rt, "›", next_r, &st.fmt_center, fg);
            st.hits.push(HitBox {
                r: prev_r,
                action: PopAction::CalPrevMonth,
            });
            st.hits.push(HitBox {
                r: next_r,
                action: PopAction::CalNextMonth,
            });

            let days_hdr = ["S", "M", "T", "W", "T", "F", "S"];
            let cw = (pw - 24.0) / 7.0;
            for (i, d) in days_hdr.iter().enumerate() {
                let lx = x0 + 12.0 + i as f32 * cw;
                draw_txt(
                    &st.rt,
                    d,
                    r(lx, y0 + 46.0, lx + cw, y0 + 66.0),
                    &st.fmt_small,
                    fg_muted,
                );
            }

            let first_dow = day_of_week(st.cal_year, st.cal_month, 1);
            let total_days = days_in_month(st.cal_year, st.cal_month);
            for d in 1..=total_days {
                let slot = first_dow + (d - 1);
                let col_i = slot % 7;
                let row_i = slot / 7;
                let cx = x0 + 12.0 + col_i as f32 * cw + cw * 0.5;
                let cy = y0 + 82.0 + row_i as f32 * 30.0;
                let is_today =
                    st.cal_year == st.today.0 && st.cal_month == st.today.1 && d == st.today.2;
                if is_today {
                    fill_circle(&st.rt, cx, cy, 12.5, color(0.95, 0.28, 0.24, 1.0));
                }
                draw_txt(
                    &st.rt,
                    &d.to_string(),
                    r(cx - 14.0, cy - 12.0, cx + 14.0, cy + 12.0),
                    &st.fmt_center,
                    if is_today {
                        color(1.0, 1.0, 1.0, 1.0)
                    } else {
                        fg
                    },
                );
            }
            draw_sep(
                &st.rt,
                x0 + 14.0,
                x0 + pw - 14.0,
                y0 + ph - 38.0,
                border_col,
            );
            draw_txt(
                &st.rt,
                &st.status.macos_clock_text,
                r(x0 + 18.0, y0 + ph - 34.0, x0 + pw - 18.0, y0 + ph - 8.0),
                &st.fmt_center,
                fg_muted,
            );
        }

        PopoverKind::Spotlight => {
            // Crisp vector magnifying glass (replaces glitchy emoji glyph).
            if let Ok(sb) = st.rt.CreateSolidColorBrush(&fg_muted, None) {
                st.rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: x0 + 28.0,
                            y: y0 + 27.0,
                        },
                        radiusX: 7.5,
                        radiusY: 7.5,
                    },
                    &sb,
                    1.9,
                    None,
                );
                st.rt.DrawLine(
                    D2D_POINT_2F {
                        x: x0 + 33.5,
                        y: y0 + 32.5,
                    },
                    D2D_POINT_2F {
                        x: x0 + 39.5,
                        y: y0 + 38.5,
                    },
                    &sb,
                    2.0,
                    None,
                );
            }
            let display_text = if st.query.is_empty() {
                "Spotlight — Apps, windows, math (25*4), files, or web...".to_string()
            } else {
                format!("{}|", st.query)
            };
            draw_txt(
                &st.rt,
                &display_text,
                r(x0 + 50.0, y0 + 10.0, x0 + pw - 18.0, y0 + 48.0),
                &st.fmt_title,
                if st.query.is_empty() { fg_muted } else { fg },
            );

            let results = filtered_spotlight(st);
            if !results.is_empty() {
                draw_sep(&st.rt, x0 + 14.0, x0 + pw - 14.0, y0 + 58.0, border_col);
                let mut ry = y0 + 64.0;
                for (idx, item) in results.iter().enumerate() {
                    let row_r = r(x0 + 10.0, ry, x0 + pw - 10.0, ry + 42.0);
                    let sel = idx == st.selected_idx;
                    if sel {
                        fill_rr(
                            &st.rt,
                            D2D1_ROUNDED_RECT {
                                rect: row_r,
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            accent,
                        );
                    }
                    let tc = if sel { color(1.0, 1.0, 1.0, 1.0) } else { fg };
                    let sc = if sel {
                        color(1.0, 1.0, 1.0, 0.85)
                    } else {
                        fg_muted
                    };
                    draw_txt(
                        &st.rt,
                        &item.name,
                        r(row_r.left + 14.0, ry + 4.0, row_r.right - 14.0, ry + 22.0),
                        &st.fmt_bold,
                        tc,
                    );
                    draw_txt(
                        &st.rt,
                        &item.subtitle,
                        r(row_r.left + 14.0, ry + 20.0, row_r.right - 14.0, ry + 38.0),
                        &st.fmt_small,
                        sc,
                    );
                    st.hits.push(HitBox {
                        r: row_r,
                        action: PopAction::LaunchTarget(item.target.clone(), item.args.clone()),
                    });
                    ry += 46.0;
                }
            }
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

unsafe extern "system" fn popover_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopoverState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize && st.visible {
                st.visible = false;
                st.dragging_bright = false;
                st.dragging_vol = false;
                st.dragging_app_pid = None;
                let _ = ShowWindow(hwnd, SW_HIDE);
                release_pop_dib(st);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            if st.kind == PopoverKind::VolumeMixer {
                if let Some((pid, tr)) = st
                    .app_vol_tracks
                    .iter()
                    .find(|(_, tr)| {
                        x >= tr.left - 6.0
                            && x <= tr.right + 6.0
                            && y >= tr.top - 8.0
                            && y <= tr.bottom + 8.0
                    })
                    .copied()
                {
                    st.dragging_app_pid = Some((pid, tr));
                    SetCapture(hwnd);
                    apply_app_volume_from_x(st, pid, tr, x);
                    paint_popover(hwnd, st);
                    return LRESULT(0);
                }
            }
            if let Some(tr) = st.bright_track {
                if x >= tr.left - 6.0
                    && x <= tr.right + 6.0
                    && y >= tr.top - 8.0
                    && y <= tr.bottom + 8.0
                {
                    st.dragging_bright = true;
                    SetCapture(hwnd);
                    apply_brightness_from_x(st, tr, x);
                    paint_popover(hwnd, st);
                    return LRESULT(0);
                }
            }
            if let Some(tr) = st.vol_track {
                if x >= tr.left - 6.0
                    && x <= tr.right + 6.0
                    && y >= tr.top - 8.0
                    && y <= tr.bottom + 8.0
                {
                    st.dragging_vol = true;
                    SetCapture(hwnd);
                    apply_volume_from_x(st, tr, x);
                    paint_popover(hwnd, st);
                    return LRESULT(0);
                }
            }
            if let Some(hit) = st
                .hits
                .iter()
                .find(|h| x >= h.r.left && x <= h.r.right && y >= h.r.top && y <= h.r.bottom)
                .cloned()
            {
                run_action(hwnd, st, hit.action);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some((pid, tr)) = st.dragging_app_pid {
                let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
                apply_app_volume_from_x(st, pid, tr, x);
                paint_popover(hwnd, st);
            } else if st.dragging_bright {
                if let Some(tr) = st.bright_track {
                    let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
                    apply_brightness_from_x(st, tr, x);
                    paint_popover(hwnd, st);
                }
            } else if st.dragging_vol {
                if let Some(tr) = st.vol_track {
                    let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
                    apply_volume_from_x(st, tr, x);
                    paint_popover(hwnd, st);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if st.dragging_bright || st.dragging_vol || st.dragging_app_pid.is_some() {
                st.dragging_bright = false;
                st.dragging_vol = false;
                st.dragging_app_pid = None;
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match wparam.0 as u32 {
                0x1B => {
                    // Escape dismisses any popover.
                    st.visible = false;
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                0x26 if st.kind == PopoverKind::Spotlight => {
                    // Up arrow (wraps cleanly)
                    let len = filtered_spotlight(st).len();
                    if len > 0 {
                        st.selected_idx = if st.selected_idx == 0 {
                            len - 1
                        } else {
                            st.selected_idx - 1
                        };
                        paint_popover(hwnd, st);
                    }
                }
                0x28 | 0x09 if st.kind == PopoverKind::Spotlight => {
                    // Down arrow / Tab (wraps cleanly)
                    let len = filtered_spotlight(st).len();
                    if len > 0 {
                        st.selected_idx = (st.selected_idx + 1) % len;
                        paint_popover(hwnd, st);
                    }
                }
                0x0D if st.kind == PopoverKind::Spotlight => {
                    // Enter launches selected app, copies math result, or runs web search.
                    if let Some(item) = filtered_spotlight(st).get(st.selected_idx).cloned() {
                        run_action(hwnd, st, PopAction::LaunchTarget(item.target, item.args));
                    }
                }
                0x72 if st.kind == PopoverKind::Spotlight => {
                    // F3: graphical Quick Look preview for selected file/folder.
                    if let Some(item) = filtered_spotlight(st).get(st.selected_idx).cloned() {
                        trigger_quick_look_for_entry(hwnd, st, &item.target);
                    }
                }
                0x50 if st.kind == PopoverKind::Spotlight
                    && windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0 =>
                {
                    // Ctrl+P: graphical Quick Look preview for selected file/folder.
                    if let Some(item) = filtered_spotlight(st).get(st.selected_idx).cloned() {
                        trigger_quick_look_for_entry(hwnd, st, &item.target);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHAR if st.kind == PopoverKind::Spotlight => {
            let ch = char::from_u32(wparam.0 as u32).unwrap_or('\0');
            if ch == '\x7F' {
                // Ctrl+Backspace clears entire search box
                st.query.clear();
                st.selected_idx = 0;
                paint_popover(hwnd, st);
            } else if ch == '\x08' {
                st.query.pop();
                st.selected_idx = 0;
                paint_popover(hwnd, st);
            } else if !ch.is_control() {
                st.query.push(ch);
                st.selected_idx = 0;
                paint_popover(hwnd, st);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn apply_brightness_from_x(st: &mut PopoverState, tr: D2D_RECT_F, x: f32) {
    let frac = ((x - tr.left) / (tr.right - tr.left).max(1.0)).clamp(0.0, 1.0);
    let pct = (frac * 100.0).round() as u32;
    if system_status::set_display_brightness(pct) {
        st.status.brightness_percent = Some(pct);
    }
}

fn apply_volume_from_x(st: &mut PopoverState, tr: D2D_RECT_F, x: f32) {
    let frac = ((x - tr.left) / (tr.right - tr.left).max(1.0)).clamp(0.0, 1.0);
    if system_status::set_audio_volume(frac) {
        st.status.volume_percent = Some((frac * 100.0).round() as u32);
        st.status.volume_muted = false;
    }
}

fn apply_app_volume_from_x(st: &mut PopoverState, pid: u32, tr: D2D_RECT_F, x: f32) {
    let frac = ((x - tr.left) / (tr.right - tr.left).max(1.0)).clamp(0.0, 1.0);
    if audio_mixer::set_app_volume(pid, frac) {
        if let Some(s) = st.audio_sessions.iter_mut().find(|s| s.pid == pid) {
            s.volume_pct = (frac * 100.0).round() as u32;
            if frac > 0.01 {
                s.muted = false;
            }
        }
    }
}

unsafe fn trigger_quick_look_for_entry(hwnd: HWND, st: &mut PopoverState, target: &str) {
    if target.starts_with("macdock:")
        || target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("ms-settings:")
        || target.starts_with("shell:")
    {
        return;
    }
    let p = PathBuf::from(target);
    if p.exists() {
        crate::dock::quick_look::request_quick_look(p);
        st.visible = false;
        let _ = ShowWindow(hwnd, SW_HIDE);
        release_pop_dib(st);
        let _ = PostMessageW(
            st.dock_hwnd,
            WM_MACDOCK_POPOVER_CMD,
            WPARAM(POP_CMD_QUICK_LOOK),
            LPARAM(0),
        );
    }
}

unsafe fn run_action(hwnd: HWND, st: &mut PopoverState, action: PopAction) {
    match action {
        PopAction::OpenControlCenter => {
            st.kind = PopoverKind::ControlCenter;
            paint_popover(hwnd, st);
        }
        PopAction::OpenWifiPanel => {
            st.kind = PopoverKind::Wifi;
            st.wifi_nets = system_status::list_wifi_networks();
            paint_popover(hwnd, st);
        }
        PopAction::OpenVolumeMixer => {
            st.kind = PopoverKind::VolumeMixer;
            st.audio_sessions = audio_mixer::list_audio_sessions();
            paint_popover(hwnd, st);
        }
        PopAction::ToggleAppMute(pid) => {
            if let Some(muted) = audio_mixer::toggle_app_mute(pid) {
                if let Some(s) = st.audio_sessions.iter_mut().find(|s| s.pid == pid) {
                    s.muted = muted;
                }
                paint_popover(hwnd, st);
            }
        }
        PopAction::OpenNetworkSettings => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = shortcut_resolver::launch_target("ms-settings:network-wifi", "");
        }
        PopAction::OpenBluetoothSettings => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = shortcut_resolver::launch_target("ms-settings:bluetooth", "");
        }
        PopAction::OpenDisplaySettings => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = shortcut_resolver::launch_target("ms-settings:display", "");
        }
        PopAction::OpenBatterySettings => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = shortcut_resolver::launch_target("ms-settings:powersleep", "");
        }
        PopAction::ToggleMute => {
            if let Some(m) = system_status::toggle_audio_mute() {
                st.status.volume_muted = m;
                paint_popover(hwnd, st);
            }
        }
        PopAction::ToggleDnd => {
            st.dnd_on = !st.dnd_on;
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_SYNC_DND),
                LPARAM(if st.dnd_on { 1 } else { 0 }),
            );
            paint_popover(hwnd, st);
        }
        PopAction::MediaPrev => system_status::media_prev(),
        PopAction::MediaPlayPause => system_status::media_play_pause(),
        PopAction::MediaNext => system_status::media_next(),
        PopAction::OpenScreenMirror => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            system_status::send_win_key(b'K');
        }
        PopAction::OpenMacDockSettings => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_OPEN_SETTINGS),
                LPARAM(0),
            );
        }
        PopAction::ToggleTheme => {
            st.is_dark = !st.is_dark;
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_TOGGLE_THEME),
                LPARAM(0),
            );
            paint_popover(hwnd, st);
        }
        PopAction::RestoreTaskbar => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            release_pop_dib(st);
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_RESTORE_TASKBAR),
                LPARAM(0),
            );
        }
        PopAction::ToggleKeepAwake => {
            st.keep_awake_on = !st.keep_awake_on;
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_TOGGLE_AWAKE),
                LPARAM(0),
            );
            paint_popover(hwnd, st);
        }
        PopAction::ToggleFocusTimer => {
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_TOGGLE_FOCUS),
                LPARAM(0),
            );
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            release_pop_dib(st);
        }
        PopAction::OpenScratchpad => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            release_pop_dib(st);
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_OPEN_SCRATCHPAD),
                LPARAM(0),
            );
        }
        PopAction::TrimRam => {
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            release_pop_dib(st);
            let _ = PostMessageW(
                st.dock_hwnd,
                WM_MACDOCK_POPOVER_CMD,
                WPARAM(POP_CMD_TRIM_RAM),
                LPARAM(0),
            );
        }
        PopAction::CalPrevMonth => {
            if st.cal_month == 1 {
                st.cal_month = 12;
                st.cal_year -= 1;
            } else {
                st.cal_month -= 1;
            }
            paint_popover(hwnd, st);
        }
        PopAction::CalNextMonth => {
            if st.cal_month == 12 {
                st.cal_month = 1;
                st.cal_year += 1;
            } else {
                st.cal_month += 1;
            }
            paint_popover(hwnd, st);
        }
        PopAction::LaunchTarget(tgt, args) => {
            if tgt == "macdock:mixer" {
                st.kind = PopoverKind::VolumeMixer;
                st.audio_sessions = audio_mixer::list_audio_sessions();
                st.visible = true;
                paint_popover(hwnd, st);
                let _ = ShowWindow(hwnd, SW_SHOW);
                return;
            }
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            if tgt == "macdock:settings" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_OPEN_SETTINGS),
                    LPARAM(0),
                );
            } else if tgt == "macdock:restore" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_RESTORE_TASKBAR),
                    LPARAM(0),
                );
            } else if tgt == "macdock:theme" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_TOGGLE_THEME),
                    LPARAM(0),
                );
            } else if tgt == "macdock:expose" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_OPEN_EXPOSE),
                    LPARAM(0),
                );
            } else if tgt == "macdock:notifs" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_OPEN_NOTIFS),
                    LPARAM(0),
                );
            } else if tgt == "macdock:scratchpad" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_OPEN_SCRATCHPAD),
                    LPARAM(0),
                );
            } else if tgt == "macdock:awake" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_TOGGLE_AWAKE),
                    LPARAM(0),
                );
            } else if tgt == "macdock:focus" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_TOGGLE_FOCUS),
                    LPARAM(0),
                );
            } else if tgt == "macdock:trimram" {
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_TRIM_RAM),
                    LPARAM(0),
                );
            } else if tgt == "macdock:clipboard" {
                system_status::open_clipboard_history();
            } else if tgt == "macdock:emoji" {
                system_status::open_emoji_picker();
            } else if tgt == "macdock:lock" {
                system_status::lock_workstation();
            } else if let Some(raw_h) = tgt.strip_prefix("macdock:hwnd:") {
                if let Ok(hv) = raw_h.parse::<isize>() {
                    crate::windows::window_manager::activate_window(hv);
                }
            } else if let Some(ans) = tgt.strip_prefix("macdock:copy:") {
                system_status::copy_text_to_clipboard(ans);
                let _ = PostMessageW(
                    st.dock_hwnd,
                    WM_MACDOCK_POPOVER_CMD,
                    WPARAM(POP_CMD_COPY_NOTIFY),
                    LPARAM(0),
                );
            } else {
                let _ = shortcut_resolver::launch_target(&tgt, &args);
            }
        }
    }
}

/// Reliably grabs keyboard focus for Spotlight even when triggered from global hotkeys or no-activate bars.
unsafe fn force_focus_hwnd(hwnd: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId,
    };
    let fg = GetForegroundWindow();
    let cur_tid = GetCurrentThreadId();
    let fg_tid = if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    if fg_tid != 0 && fg_tid != cur_tid {
        let _ = AttachThreadInput(cur_tid, fg_tid, true);
    }
    let _ = BringWindowToTop(hwnd);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);
    if fg_tid != 0 && fg_tid != cur_tid {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
    }
}

unsafe fn draw_mini_wifi(rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy + 3.4 },
                radiusX: 1.3,
                radiusY: 1.3,
            },
            &b,
        );
        for rad in [3.8_f32, 6.4_f32] {
            let a0 = -std::f32::consts::FRAC_PI_4 - 0.1;
            let a1 = -3.0 * std::f32::consts::FRAC_PI_4 + 0.1;
            for s in 0..5 {
                let ang0 = a1 + (a0 - a1) * (s as f32 / 5.0);
                let ang1 = a1 + (a0 - a1) * ((s + 1) as f32 / 5.0);
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx + ang0.cos() * rad,
                        y: cy + 3.6 + ang0.sin() * rad,
                    },
                    D2D_POINT_2F {
                        x: cx + ang1.cos() * rad,
                        y: cy + 3.6 + ang1.sin() * rad,
                    },
                    &b,
                    1.3,
                    None,
                );
            }
        }
    }
}

unsafe fn draw_mini_bt(rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawLine(
            D2D_POINT_2F { x: cx, y: cy - 6.0 },
            D2D_POINT_2F { x: cx, y: cy + 6.0 },
            &b,
            1.3,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F { x: cx, y: cy - 6.0 },
            D2D_POINT_2F {
                x: cx + 3.8,
                y: cy - 2.6,
            },
            &b,
            1.3,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F {
                x: cx + 3.8,
                y: cy - 2.6,
            },
            D2D_POINT_2F {
                x: cx - 3.4,
                y: cy + 2.8,
            },
            &b,
            1.3,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F { x: cx, y: cy + 6.0 },
            D2D_POINT_2F {
                x: cx + 3.8,
                y: cy + 2.6,
            },
            &b,
            1.3,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F {
                x: cx + 3.8,
                y: cy + 2.6,
            },
            D2D_POINT_2F {
                x: cx - 3.4,
                y: cy - 2.8,
            },
            &b,
            1.3,
            None,
        );
    }
}

unsafe fn draw_mini_sun(rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 3.1,
                radiusY: 3.1,
            },
            &b,
        );
        for i in 0..8 {
            let a = (i as f32) * std::f32::consts::FRAC_PI_4;
            rt.DrawLine(
                D2D_POINT_2F {
                    x: cx + a.cos() * 4.7,
                    y: cy + a.sin() * 4.7,
                },
                D2D_POINT_2F {
                    x: cx + a.cos() * 6.8,
                    y: cy + a.sin() * 6.8,
                },
                &b,
                1.25,
                None,
            );
        }
    }
}

fn month_name(m: u32) -> &'static str {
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

unsafe fn fill_card(
    rt: &ID2D1DCRenderTarget,
    rect: D2D_RECT_F,
    bg: D2D1_COLOR_F,
    border: D2D1_COLOR_F,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: 14.0,
        radiusY: 14.0,
    };
    fill_rr(rt, rr, bg);
    stroke_rr(rt, rr, border, 0.9);
}

unsafe fn fill_rr(rt: &ID2D1DCRenderTarget, rr: D2D1_ROUNDED_RECT, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.FillRoundedRectangle(&rr, &b);
    }
}

unsafe fn stroke_rr(rt: &ID2D1DCRenderTarget, rr: D2D1_ROUNDED_RECT, c: D2D1_COLOR_F, w: f32) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawRoundedRectangle(&rr, &b, w, None);
    }
}

unsafe fn fill_circle(rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, rad: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: rad,
                radiusY: rad,
            },
            &b,
        );
    }
}

unsafe fn draw_sep(rt: &ID2D1DCRenderTarget, x0: f32, x1: f32, y: f32, c: D2D1_COLOR_F) {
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
    rect: D2D_RECT_F,
    fmt: &IDWriteTextFormat,
    c: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawText(
            &wide,
            fmt,
            &rect,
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

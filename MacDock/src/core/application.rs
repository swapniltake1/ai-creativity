use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    GetWindowLongPtrW, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    CREATESTRUCTW, GWLP_USERDATA, IDC_ARROW, MSG, SW_HIDE, SW_SHOWNA, WM_CREATE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::core::dock_manager::{
    build_dock_items, build_dock_items_for_monitor, pin_item, reorder_pinned, unpin_item,
};
use crate::core::settings;
use crate::dock::animation::DockAnimator;
use crate::dock::control_center::{
    MacPopover, PopoverKind, POP_CMD_COPY_NOTIFY, POP_CMD_OPEN_EXPOSE, POP_CMD_OPEN_NOTIFS,
    POP_CMD_OPEN_SCRATCHPAD, POP_CMD_OPEN_SETTINGS, POP_CMD_QUICK_LOOK, POP_CMD_RESTORE_TASKBAR,
    POP_CMD_SYNC_DND, POP_CMD_TOGGLE_AWAKE, POP_CMD_TOGGLE_FOCUS, POP_CMD_TOGGLE_THEME,
    POP_CMD_TRIM_RAM, WM_MACDOCK_POPOVER_CMD,
};
use crate::dock::desktop_widget::{
    DesktopWidget, WDG_CMD_AWAKE, WDG_CMD_FOCUS, WDG_CMD_HIDE, WDG_CMD_MOVED, WDG_CMD_NOTES,
    WDG_CMD_RESET_POS, WDG_CMD_SEARCH, WDG_CMD_STYLE_NEXT, WDG_CMD_TOGGLE_TOP,
    WM_MACDOCK_WIDGET_CMD,
};
use crate::dock::downloads_stack::DownloadsStack;
use crate::dock::expose::ExposeOverlay;
use crate::dock::interactions::DockInteractionState;
use crate::dock::launchpad::MacLaunchpad;
use crate::dock::magnification::{
    apply_drag_preview, compute_layout, hit_test_bar_zone, hit_test_icon, BarAction, DockLayout,
};
use crate::dock::menu_bar::{
    MacMenuBar, MB_CMD_OPEN_BATTERY, MB_CMD_OPEN_CALENDAR, MB_CMD_OPEN_CC, MB_CMD_OPEN_EXPOSE,
    MB_CMD_OPEN_NOTIFS, MB_CMD_OPEN_SCRATCHPAD, MB_CMD_OPEN_SPOTLIGHT, MB_CMD_OPEN_WIFI,
    MB_CMD_QUIT, MB_CMD_REPAINT, MB_CMD_RESTORE_TASKBAR, MB_CMD_SETTINGS, MB_CMD_TOGGLE_FOCUS,
    MB_CMD_TOGGLE_THEME, MB_CMD_VOL_DOWN, MB_CMD_VOL_UP, WM_MACDOCK_MENUBAR_APPBAR,
    WM_MACDOCK_MENUBAR_CMD,
};
use crate::dock::notifications::{
    diff_notifications, latest_download_marker, NoticeKind, NotificationManager, SystemSnapshot,
};
use crate::dock::quick_look::{self, QuickLook};
use crate::dock::renderer::{is_dark_theme, DockRenderer};
use crate::dock::scratchpad::QuickScratchpad;
use crate::dock::secondary_display::{
    ExtraDisplay, WM_MACDOCK_EXTRA_CLICK, WM_MACDOCK_EXTRA_LEAVE, WM_MACDOCK_EXTRA_MOVE,
    WM_MACDOCK_EXTRA_RCLICK,
};
use crate::dock::status_tray::{
    StatusTrayPill, PILL_CMD_BATTERY, PILL_CMD_CLOCK, PILL_CMD_REPAINT, PILL_CMD_VOL_DOWN,
    PILL_CMD_VOL_UP, PILL_CMD_WIFI, WM_MACDOCK_STATUS_MENU,
};
use crate::dock::window_preview::WindowPreviewStrip;
use crate::models::application::normalize_app_id;
use crate::models::{
    DockConfig, DockItem, DockPosition, HotCornerAction, MonitorInfo, MonitorTarget, PinnedApp,
    RunningApp, TaskbarMode,
};
use crate::services::clipboard_manager::ClipboardManager;
use crate::services::system_info::SystemInfoService;
use crate::services::{configuration, recovery};
use crate::ui::context_menu::{show_item_menu, ContextAction};
use crate::ui::settings_window::{
    open_settings_window, WM_MACDOCK_CONFIG_UPDATED, WM_MACDOCK_RESTORE_TASKBAR,
    WM_MACDOCK_SETTINGS_CLOSED,
};
use crate::windows::appbar::{DockAppBar, WM_MACDOCK_APPBAR_CALLBACK};
use crate::windows::process_monitor::{
    set_suppress_native_taskbar, ProcessMonitor, WM_MACDOCK_WINDOWS_CHANGED,
};
use crate::windows::system_status::{self, SystemStatus};
use crate::windows::tray_icon::{
    TrayIcon, TRAY_CMD_QUIT, TRAY_CMD_RESTORE_TASKBAR, TRAY_CMD_SETTINGS,
    TRAY_CMD_TOGGLE_TASKBAR_MODE, TRAY_CMD_TOGGLE_VISIBILITY, WM_MACDOCK_TRAY,
};
use crate::windows::{
    display_manager, shortcut_resolver, startup_manager, taskbar, window_manager,
};

const DOCK_CLASS: PCWSTR = w!("MacDockShelfWindow");
const SINGLE_INSTANCE_MUTEX: PCWSTR = w!("Local\\MacDockSingleInstanceMutex_v1");

const TIMER_ANIMATION: usize = 1;
const TIMER_REFRESH_DEBOUNCE: usize = 2;
const TIMER_RECYCLE_BIN_CHECK: usize = 3;
const TIMER_STATUS_TICK: usize = 4;
const TIMER_APPBAR_SETTLE: usize = 5;
const TIMER_FOCUS_TICK: usize = 6;
const TIMER_RAM_TRIM: usize = 7;
const TIMER_HOT_CORNERS: usize = 8;

const HOTKEY_SPOTLIGHT: i32 = 1; // Alt+Space
const HOTKEY_TOGGLE_MODE: i32 = 2; // Ctrl+Alt+M
const HOTKEY_RESTORE_TASKBAR: i32 = 3; // Ctrl+Alt+R
const HOTKEY_EXPOSE: i32 = 4; // Ctrl+Alt+W
const HOTKEY_TILE_LEFT: i32 = 5; // Ctrl+Alt+Left
const HOTKEY_TILE_RIGHT: i32 = 6; // Ctrl+Alt+Right
const HOTKEY_CENTER: i32 = 7; // Ctrl+Alt+C
const HOTKEY_NEXT_MON: i32 = 8; // Ctrl+Alt+N
const HOTKEY_SCRATCHPAD: i32 = 9; // Ctrl+Alt+S
const HOTKEY_KEEP_AWAKE: i32 = 10; // Ctrl+Alt+K
const HOTKEY_FOCUS_TIMER: i32 = 11; // Ctrl+Alt+F
const HOTKEY_PIN_TOP: i32 = 12; // Ctrl+Alt+P
const WM_HOTKEY_MSG: u32 = 0x0312;

const WM_IPC_OPEN_SETTINGS: &str = "MacDock_IPC_OpenSettings_v1";
const WM_IPC_RESTORE_TASKBAR: &str = "MacDock_IPC_RestoreTaskbar_v1";
const WM_IPC_QUIT: &str = "MacDock_IPC_Quit_v1";

/// RAII guard for single-instance enforcement.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// Returns `Ok(guard)` if this is the first running instance, or `Err(())`
    /// if another instance is already active.
    #[allow(clippy::result_unit_err)]
    pub fn acquire() -> Result<Self, ()> {
        unsafe {
            let handle = CreateMutexW(None, false, SINGLE_INSTANCE_MUTEX).map_err(|_| ())?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Err(());
            }
            Ok(Self { handle })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.0.is_null() {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Sends an IPC signal to an already-running MacDock window.
pub fn notify_existing_instance(command: &str) -> bool {
    let msg_name = match command {
        "settings" => WM_IPC_OPEN_SETTINGS,
        "restore" => WM_IPC_RESTORE_TASKBAR,
        "quit" => WM_IPC_QUIT,
        _ => return false,
    };
    let name_w = HSTRING::from(msg_name);
    unsafe {
        let msg = RegisterWindowMessageW(PCWSTR(name_w.as_ptr()));
        if msg == 0 {
            return false;
        }
        if let Ok(hwnd) = FindWindowW(DOCK_CLASS, PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0));
                return true;
            }
        }
    }
    false
}

struct DockAppState {
    hwnd: HWND,
    config: Arc<Mutex<DockConfig>>,
    monitors: Vec<MonitorInfo>,
    active_monitor: MonitorInfo,
    running_apps: Vec<RunningApp>,
    items: Vec<DockItem>,
    layout: DockLayout,
    animator: DockAnimator,
    interaction: DockInteractionState,
    renderer: DockRenderer,
    process_monitor: Option<ProcessMonitor>,
    tray: Option<TrayIcon>,
    status_pill: Option<StatusTrayPill>,
    menu_bar: Option<MacMenuBar>,
    popover: Option<MacPopover>,
    launchpad: Option<MacLaunchpad>,
    downloads_stack: Option<DownloadsStack>,
    preview_strip: Option<WindowPreviewStrip>,
    notifications: Option<NotificationManager>,
    expose: Option<ExposeOverlay>,
    scratchpad: Option<QuickScratchpad>,
    quick_look: Option<QuickLook>,
    widget: Option<DesktopWidget>,
    focus_remaining_secs: Option<u32>,
    last_hot_corner: Option<u8>,
    pending_hot_corner: Option<(u8, std::time::Instant)>,
    status_tick_count: u32,
    last_sys_snap: SystemSnapshot,
    sys_info: SystemInfoService,
    clipboard: ClipboardManager,
    extra_displays: Vec<ExtraDisplay>,
    appbar: DockAppBar,
    system_status: SystemStatus,
    hovered_bar_action: Option<BarAction>,
    settings_hwnd: Option<HWND>,
    tracking_leave: bool,
    anim_timer_running: bool,
    ipc_settings_msg: u32,
    ipc_restore_msg: u32,
    ipc_quit_msg: u32,
    taskbar_created_msg: u32,
    last_recycle_nonempty: bool,
    last_items_signature: u64,
    primary_fullscreen: bool,
    last_clock_minute: u32,
    last_is_dark: bool,
}

impl DockAppState {
    fn new(hwnd: HWND, config: Arc<Mutex<DockConfig>>, renderer: DockRenderer) -> Self {
        let monitors = display_manager::enumerate_monitors();
        let cfg_snapshot = config.lock().unwrap().clone();
        let active_monitor =
            display_manager::select_target_monitor(&cfg_snapshot.monitor, &monitors);
        let running_apps = window_manager::enumerate_running_apps();
        let items = build_dock_items(&cfg_snapshot, &running_apps);

        let mut animator = DockAnimator::new();
        animator.ensure_count(items.len());
        animator.target_hide = if cfg_snapshot.auto_hide { 1.0 } else { 0.0 };
        animator.hide_progress = animator.target_hide;

        let scale_f = active_monitor.scale_factor();
        let screen_w_dip = active_monitor.bounds.width() as f32 / scale_f;
        let screen_h_dip = active_monitor.bounds.height() as f32 / scale_f;
        let bounces = vec![0.0; items.len()];
        let layout = compute_layout(
            &items,
            &cfg_snapshot,
            animator.scales(),
            &bounces,
            screen_w_dip,
            screen_h_dip,
        );

        let ipc_settings_msg =
            unsafe { RegisterWindowMessageW(PCWSTR(HSTRING::from(WM_IPC_OPEN_SETTINGS).as_ptr())) };
        let ipc_restore_msg = unsafe {
            RegisterWindowMessageW(PCWSTR(HSTRING::from(WM_IPC_RESTORE_TASKBAR).as_ptr()))
        };
        let ipc_quit_msg =
            unsafe { RegisterWindowMessageW(PCWSTR(HSTRING::from(WM_IPC_QUIT).as_ptr())) };

        let last_recycle_nonempty = shortcut_resolver::is_recycle_bin_nonempty();
        crate::dock::renderer::set_trash_nonempty(last_recycle_nonempty);

        let last_items_signature = compute_items_signature(&items);

        Self {
            hwnd,
            config,
            monitors,
            active_monitor,
            running_apps,
            items,
            layout,
            animator,
            interaction: DockInteractionState::new(),
            renderer,
            process_monitor: None,
            tray: None,
            status_pill: None,
            menu_bar: None,
            popover: None,
            launchpad: None,
            downloads_stack: None,
            preview_strip: None,
            notifications: None,
            expose: None,
            scratchpad: None,
            quick_look: None,
            widget: None,
            focus_remaining_secs: None,
            last_hot_corner: None,
            pending_hot_corner: None,
            status_tick_count: 0,
            last_sys_snap: SystemSnapshot::default(),
            sys_info: SystemInfoService::new(std::time::Duration::from_millis(1800)),
            clipboard: ClipboardManager::new(
                cfg_snapshot.clipboard_max_entries,
                cfg_snapshot.clipboard_skip_sensitive,
            ),
            extra_displays: Vec::new(),
            appbar: DockAppBar::new(hwnd),
            system_status: SystemStatus::capture(),
            hovered_bar_action: None,
            settings_hwnd: None,
            tracking_leave: false,
            anim_timer_running: false,
            ipc_settings_msg,
            ipc_restore_msg,
            ipc_quit_msg,
            taskbar_created_msg: 0,
            last_recycle_nonempty,
            last_items_signature,
            primary_fullscreen: false,
            last_clock_minute: system_status::local_hms().1,
            last_is_dark: is_dark_theme(cfg_snapshot.theme),
        }
    }

    fn extra_items_for(&self, extra: &ExtraDisplay, cfg: &DockConfig) -> Vec<DockItem> {
        if cfg.secondary_monitor_filter {
            build_dock_items_for_monitor(
                cfg,
                &self.running_apps,
                extra.monitor.bounds.left,
                extra.monitor.bounds.top,
                extra.monitor.bounds.right,
                extra.monitor.bounds.bottom,
            )
        } else {
            self.items.clone()
        }
    }

    fn sync_fullscreen_state(&mut self, cfg: &DockConfig) {
        let want_fs = cfg.smart_fullscreen_hide && cfg.visible;
        let prim_fs = want_fs
            && window_manager::is_foreground_fullscreen(
                self.active_monitor.bounds.left,
                self.active_monitor.bounds.top,
                self.active_monitor.bounds.right,
                self.active_monitor.bounds.bottom,
            );
        if prim_fs != self.primary_fullscreen {
            self.primary_fullscreen = prim_fs;
            if prim_fs {
                if let Some(p) = &self.preview_strip {
                    p.hide();
                }
                if let Some(d) = &self.downloads_stack {
                    d.hide();
                }
            }
            unsafe {
                let _ = ShowWindow(
                    self.hwnd,
                    if cfg.visible && !prim_fs {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
            if let Some(mb) = &mut self.menu_bar {
                let show_top = cfg.visible
                    && !prim_fs
                    && cfg.taskbar_mode == TaskbarMode::HideNative
                    && cfg.show_menu_bar;
                mb.sync_visibility(show_top, &self.active_monitor, cfg);
            }
            if let Some(pill) = &mut self.status_pill {
                let show_pill = cfg.visible
                    && !prim_fs
                    && cfg.taskbar_mode == TaskbarMode::HideNative
                    && !cfg.show_menu_bar;
                pill.set_visible(show_pill);
                if show_pill {
                    pill.render(cfg, &self.active_monitor);
                }
            }
            if !prim_fs {
                self.render_frame();
            }
        }

        let active_name = self
            .running_apps
            .iter()
            .find(|r| r.is_active)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "Finder".to_string());
        for idx in 0..self.extra_displays.len() {
            let b = self.extra_displays[idx].monitor.bounds;
            let ex_fs = want_fs
                && window_manager::is_foreground_fullscreen(b.left, b.top, b.right, b.bottom);
            if ex_fs != self.extra_displays[idx].fullscreen_hidden {
                self.extra_displays[idx].fullscreen_hidden = ex_fs;
                let items = self.extra_items_for(&self.extra_displays[idx], cfg);
                self.extra_displays[idx].sync_bars_and_visibility(
                    cfg,
                    &items,
                    &self.system_status,
                    &active_name,
                );
            }
        }
    }

    fn refresh_monitors(&mut self) {
        self.monitors = display_manager::enumerate_monitors();
        let cfg = self.config.lock().unwrap().clone();
        self.active_monitor = display_manager::select_target_monitor(&cfg.monitor, &self.monitors);
    }

    fn refresh_running_apps(&mut self) {
        let cfg = self.config.lock().unwrap().clone();
        self.running_apps = window_manager::enumerate_running_apps();
        self.sync_fullscreen_state(&cfg);
        let new_items = build_dock_items(&cfg, &self.running_apps);

        // Stop continuous launch bounces as soon as the app opens a visible window.
        let mut stopped_bounce = false;
        for it in &new_items {
            if it.is_running && self.animator.stop_bounce(&it.id) {
                stopped_bounce = true;
            }
        }

        let sig = compute_items_signature(&new_items);
        if sig == self.last_items_signature && !stopped_bounce {
            return;
        }
        self.last_items_signature = sig;
        self.items = new_items;
        self.animator.ensure_count(self.items.len());
        self.sync_active_app_to_menubar(&cfg);
        self.render_frame();
        for idx in 0..self.extra_displays.len() {
            let ex_items = self.extra_items_for(&self.extra_displays[idx], &cfg);
            self.extra_displays[idx].render(&cfg, &ex_items, &self.system_status);
        }
    }

    fn apply_config_change(&mut self) {
        let cfg = self.config.lock().unwrap().clone();
        self.active_monitor = display_manager::select_target_monitor(&cfg.monitor, &self.monitors);
        self.items = build_dock_items(&cfg, &self.running_apps);
        self.last_items_signature = compute_items_signature(&self.items);
        self.animator.ensure_count(self.items.len());

        // Sync visibility and taskbar mode safely (never hide the native taskbar if Dock itself is hidden).
        unsafe {
            let _ = ShowWindow(self.hwnd, if cfg.visible { SW_SHOWNA } else { SW_HIDE });
        }
        let effective_mode = if cfg.visible {
            cfg.taskbar_mode
        } else {
            TaskbarMode::Coexist
        };
        set_suppress_native_taskbar(effective_mode == TaskbarMode::HideNative);
        taskbar::apply_taskbar_mode(effective_mode);
        self.refresh_monitors();
        self.sync_appbar(&cfg);
        self.sync_menu_bar(&cfg);
        self.sync_status_pill(&cfg);
        self.sync_extra_displays(&cfg);
        self.clipboard.set_options(
            cfg.clipboard_max_entries,
            !cfg.clipboard_history_enabled,
            cfg.clipboard_skip_sensitive,
        );
        crate::dock::renderer::set_focus_hide_badges(
            self.focus_remaining_secs.is_some() && cfg.focus_suppress_badges,
        );
        if let Some(w) = &mut self.widget {
            w.sync(
                &cfg,
                &self.active_monitor,
                &self.system_status,
                self.focus_remaining_secs,
            );
        }
        system_status::set_keep_awake(cfg.keep_awake_enabled);
        if let Some(mb) = &mut self.menu_bar {
            mb.set_focus_and_awake(self.focus_remaining_secs, cfg.keep_awake_enabled);
        }
        unsafe {
            if cfg.hot_corners_enabled {
                SetTimer(self.hwnd, TIMER_HOT_CORNERS, 350, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_HOT_CORNERS);
                self.last_hot_corner = None;
            }
        }
        if effective_mode == TaskbarMode::HideNative {
            unsafe {
                SetTimer(self.hwnd, TIMER_APPBAR_SETTLE, 800, None);
            }
        }

        // Update auto-hide target.
        self.animator.target_hide = if cfg.auto_hide && !self.interaction.hovering {
            1.0
        } else {
            0.0
        };
        if !cfg.magnification_enabled {
            self.animator.reset_targets();
        }
        self.start_animation();
        self.render_frame();
    }

    fn sync_appbar(&mut self, cfg: &DockConfig) {
        let wants_bar = cfg.visible
            && !cfg.auto_hide
            && cfg.taskbar_mode == TaskbarMode::HideNative
            && cfg.position == DockPosition::Bottom;

        if wants_bar {
            let scale_f = self.active_monitor.scale_factor();
            let ids: Vec<String> = self.items.iter().map(|i| i.id.clone()).collect();
            let bounces = self.animator.bounces_for(&ids);
            let screen_w_dip = self.active_monitor.bounds.width() as f32 / scale_f;
            let screen_h_dip = self.active_monitor.bounds.height() as f32 / scale_f;
            self.layout = compute_layout(
                &self.items,
                cfg,
                self.animator.scales(),
                &bounces,
                screen_w_dip,
                screen_h_dip,
            );
            let thickness_px = (self.layout.bar_height_dip * scale_f).ceil() as i32;
            if !self
                .appbar
                .is_flush_with(&self.active_monitor, cfg.position, thickness_px)
            {
                self.appbar
                    .reserve(&self.active_monitor, cfg.position, thickness_px);
            }
        } else {
            self.appbar.release();
        }
    }

    fn sync_menu_bar(&mut self, cfg: &DockConfig) {
        let show_top =
            cfg.visible && cfg.taskbar_mode == TaskbarMode::HideNative && cfg.show_menu_bar;
        if let Some(mb) = &mut self.menu_bar {
            if let Some(active) = self.running_apps.iter().find(|r| r.is_active) {
                mb.set_active_app(active.name.clone());
            } else {
                mb.set_active_app("Finder".to_string());
            }
            mb.set_status(self.system_status.clone());
            mb.sync_visibility(show_top, &self.active_monitor, cfg);
        }
    }

    fn sync_extra_displays(&mut self, cfg: &DockConfig) {
        if !matches!(cfg.monitor, MonitorTarget::All) {
            self.extra_displays.clear();
            return;
        }
        let target_monitors: Vec<MonitorInfo> = self
            .monitors
            .iter()
            .filter(|m| {
                !m.device_name
                    .eq_ignore_ascii_case(&self.active_monitor.device_name)
            })
            .cloned()
            .collect();

        let same_set = self.extra_displays.len() == target_monitors.len()
            && self
                .extra_displays
                .iter()
                .zip(target_monitors.iter())
                .all(|(e, m)| {
                    e.monitor.device_name.eq_ignore_ascii_case(&m.device_name)
                        && e.monitor.bounds == m.bounds
                        && e.monitor.dpi_x == m.dpi_x
                });

        let active_name = self
            .running_apps
            .iter()
            .find(|r| r.is_active)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "Finder".to_string());

        if same_set {
            for idx in 0..self.extra_displays.len() {
                let ex_items = self.extra_items_for(&self.extra_displays[idx], cfg);
                self.extra_displays[idx].set_index(idx);
                self.extra_displays[idx].sync_bars_and_visibility(
                    cfg,
                    &ex_items,
                    &self.system_status,
                    &active_name,
                );
            }
        } else {
            self.extra_displays.clear();
            for (idx, mon) in target_monitors.into_iter().enumerate() {
                if let Some(disp) = ExtraDisplay::new(self.hwnd, idx, mon, cfg, &self.items) {
                    self.extra_displays.push(disp);
                }
            }
            for idx in 0..self.extra_displays.len() {
                let ex_items = self.extra_items_for(&self.extra_displays[idx], cfg);
                self.extra_displays[idx].sync_bars_and_visibility(
                    cfg,
                    &ex_items,
                    &self.system_status,
                    &active_name,
                );
            }
        }
    }

    fn monitor_at_point(&self, x: i32, y: i32) -> MonitorInfo {
        self.monitors
            .iter()
            .find(|m| m.bounds.contains(x, y))
            .cloned()
            .unwrap_or_else(|| self.active_monitor.clone())
    }

    fn sync_active_app_to_menubar(&mut self, cfg: &DockConfig) {
        let name = self
            .running_apps
            .iter()
            .find(|r| r.is_active)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "Finder".to_string());
        if let Some(mb) = &mut self.menu_bar {
            if mb.is_visible() && mb.set_active_app(name.clone()) {
                mb.render(&self.active_monitor, cfg);
            }
        }
        for extra in &mut self.extra_displays {
            if let Some(mb) = &mut extra.menu_bar {
                if mb.is_visible() && mb.set_active_app(name.clone()) {
                    mb.render(&extra.monitor, cfg);
                }
            }
        }
    }

    fn sync_status_pill(&mut self, cfg: &DockConfig) {
        // When Top Menu Bar is hidden in Mode B, show the sleek bottom-right Wi-Fi · Battery · Time pill!
        let show_pill = cfg.visible
            && cfg.taskbar_mode == TaskbarMode::HideNative
            && !cfg.show_menu_bar
            && cfg.show_status_tray;
        if let Some(pill) = &mut self.status_pill {
            pill.set_visible(show_pill);
            if show_pill {
                pill.refresh_status_and_render(cfg, &self.active_monitor);
            }
        }
    }

    fn start_animation(&mut self) {
        if !self.anim_timer_running {
            self.animator.wake();
            unsafe {
                SetTimer(self.hwnd, TIMER_ANIMATION, 16, None);
            }
            self.anim_timer_running = true;
        }
    }

    fn stop_animation(&mut self) {
        if self.anim_timer_running {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIMATION);
            }
            self.anim_timer_running = false;
        }
    }

    fn render_frame(&mut self) {
        let cfg = self.config.lock().unwrap().clone();
        if !cfg.visible {
            return;
        }

        let ids: Vec<String> = self.items.iter().map(|i| i.id.clone()).collect();
        let bounces = self.animator.bounces_for(&ids);

        let scale_f = self.active_monitor.scale_factor();
        let screen_w_dip = self.active_monitor.bounds.width() as f32 / scale_f;
        let screen_h_dip = self.active_monitor.bounds.height() as f32 / scale_f;

        self.layout = compute_layout(
            &self.items,
            &cfg,
            self.animator.scales(),
            &bounces,
            screen_w_dip,
            screen_h_dip,
        );

        // Apply live smooth drag-to-reorder icon displacement while dragging a pinned item.
        if self.interaction.drag_started {
            if let Some(src) = self.interaction.drag_source_index {
                let pinned_count = cfg.pinned_apps.len();
                if src < pinned_count {
                    let dst = hit_test_icon(
                        &self.layout,
                        self.interaction.pointer_x,
                        self.interaction.pointer_y,
                    )
                    .unwrap_or(src)
                    .min(pinned_count.saturating_sub(1));
                    let delta = match cfg.position {
                        DockPosition::Bottom => {
                            self.interaction.pointer_x - self.interaction.drag_down_pos.0
                        }
                        DockPosition::Left | DockPosition::Right => {
                            self.interaction.pointer_y - self.interaction.drag_down_pos.1
                        }
                    };
                    apply_drag_preview(
                        &mut self.layout,
                        src,
                        dst,
                        cfg.position,
                        cfg.icon_size,
                        delta,
                    );
                }
            }
        }

        let (win_x, win_y) = self.compute_window_origin(&cfg, scale_f);
        let dpi = self.active_monitor.dpi_x;

        self.renderer.render(
            self.hwnd,
            win_x,
            win_y,
            dpi,
            &cfg,
            &self.items,
            &self.layout,
            self.interaction.hovered_index,
            self.hovered_bar_action,
            &self.system_status,
        );
    }

    fn compute_window_origin(&self, cfg: &DockConfig, scale: f32) -> (i32, i32) {
        // Use monitor bounds when native taskbar is hidden (Mode B), otherwise work area
        // so the Dock sits neatly right above the native Windows 11 taskbar!
        let area = match cfg.taskbar_mode {
            TaskbarMode::Coexist => self.active_monitor.work_area,
            TaskbarMode::HideNative => self.active_monitor.bounds,
        };
        let surf_w = (self.layout.surface_width * scale).ceil() as i32;
        let surf_h = (self.layout.surface_height * scale).ceil() as i32;
        let margin_px = (cfg.screen_margin * scale) as i32;
        let shadow_inset_px = (22.0 * scale) as i32;
        let slide_distance = ((self.layout.capsule_h + cfg.screen_margin + 4.0) * scale)
            * self.animator.hide_progress;

        match cfg.position {
            DockPosition::Bottom => {
                if self.layout.full_width_bar {
                    let x = self.active_monitor.bounds.left;
                    let y = self.active_monitor.bounds.bottom - surf_h + slide_distance as i32;
                    (x, y)
                } else {
                    let x = area.left + (area.width() - surf_w) / 2;
                    let y =
                        area.bottom - surf_h + shadow_inset_px - margin_px + slide_distance as i32;
                    (x, y)
                }
            }
            DockPosition::Left => {
                let x = area.left - (10.0 * scale) as i32 + margin_px - slide_distance as i32;
                let y = area.top + (area.height() - surf_h) / 2;
                (x, y)
            }
            DockPosition::Right => {
                let x =
                    area.right - surf_w + (10.0 * scale) as i32 - margin_px + slide_distance as i32;
                let y = area.top + (area.height() - surf_h) / 2;
                (x, y)
            }
        }
    }

    fn open_settings(&mut self) {
        if let Some(sh) = self.settings_hwnd {
            unsafe {
                let _ = ShowWindow(sh, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
                let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(sh);
            }
            return;
        }
        self.settings_hwnd = open_settings_window(self.hwnd, Arc::clone(&self.config));
    }

    fn handle_item_click(&mut self, idx: usize) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let cfg = self.config.lock().unwrap().clone();

        if item.target.eq_ignore_ascii_case("macdock:launchpad") {
            let cfg_snap = self.config.lock().unwrap().clone();
            if let Some(lp) = &self.launchpad {
                lp.toggle(&self.active_monitor, &cfg_snap);
            } else {
                system_status::open_start_menu();
            }
            if cfg.bounce_on_launch {
                self.animator.trigger_bounce(&item.id);
                self.start_animation();
            }
            return;
        }

        if item.is_downloads {
            let scale = self.active_monitor.scale_factor();
            let (win_x, win_y) = self.compute_window_origin(&cfg, scale);
            let slot_cx_dip = self
                .layout
                .slots
                .get(idx)
                .map(|s| s.x + s.size * 0.5)
                .unwrap_or(self.layout.surface_width * 0.5);
            let anchor_cx = win_x + (slot_cx_dip * scale) as i32;
            let anchor_top = win_y + (self.layout.capsule_y * scale) as i32;
            if let Some(dl) = &self.downloads_stack {
                dl.toggle(anchor_cx, anchor_top, &self.active_monitor, &cfg);
            } else {
                let dir = dirs::download_dir().unwrap_or_default();
                let _ = shortcut_resolver::launch_target(&dir.to_string_lossy(), "");
            }
            if cfg.bounce_on_launch {
                self.animator.trigger_bounce(&item.id);
                self.start_animation();
            }
            return;
        }

        if item.is_trash {
            let _ = shortcut_resolver::launch_target("shell:RecycleBinFolder", "");
            if cfg.bounce_on_launch {
                self.animator.trigger_bounce(&item.id);
                self.start_animation();
            }
            return;
        }

        if let Some(hwnd_val) = item.primary_hwnd() {
            if let Some(prev) = &self.preview_strip {
                prev.hide();
            }
            window_manager::toggle_or_activate_window(
                hwnd_val,
                item.is_active,
                cfg.click_active_to_minimize,
            );
        } else {
            if shortcut_resolver::launch_target(&item.target, &item.arguments).is_ok()
                && cfg.bounce_on_launch
            {
                self.animator.trigger_launch_bounce(&item.id, 5.0);
                self.start_animation();
            }
        }
    }

    fn handle_context_menu(&mut self, idx: Option<usize>) {
        let item_opt = idx.and_then(|i| self.items.get(i).cloned());
        let action = show_item_menu(self.hwnd, item_opt.as_ref());

        match action {
            ContextAction::None => {}
            ContextAction::Open => {
                if let Some(i) = idx {
                    self.handle_item_click(i);
                }
            }
            ContextAction::NewWindow => {
                if let Some(item) = item_opt {
                    if shortcut_resolver::launch_target(&item.target, &item.arguments).is_ok()
                        && self.config.lock().unwrap().bounce_on_launch
                    {
                        self.animator.trigger_bounce(&item.id);
                        self.start_animation();
                    }
                }
            }
            ContextAction::ActivateWindow(hwnd_val) => {
                window_manager::activate_window(hwnd_val);
            }
            ContextAction::ShowAllWindows => {
                let cfg = self.config.lock().unwrap().clone();
                let wins = item_opt
                    .filter(|it| it.windows.len() > 1)
                    .map(|it| it.windows.clone());
                if let Some(ex) = &self.expose {
                    ex.toggle(&self.active_monitor, &cfg, wins);
                }
            }
            ContextAction::Pin => {
                if let Some(item) = item_opt {
                    let changed = {
                        let mut cfg = self.config.lock().unwrap();
                        pin_item(&mut cfg, &item)
                    };
                    if changed {
                        let snap = self.config.lock().unwrap().clone();
                        let _ = configuration::save_config(&snap);
                        self.refresh_running_apps();
                    }
                }
            }
            ContextAction::Unpin => {
                if let Some(item) = item_opt {
                    let changed = {
                        let mut cfg = self.config.lock().unwrap();
                        unpin_item(&mut cfg, &item.id)
                    };
                    if changed {
                        let snap = self.config.lock().unwrap().clone();
                        let _ = configuration::save_config(&snap);
                        self.refresh_running_apps();
                    }
                }
            }
            ContextAction::OpenFileLocation => {
                if let Some(item) = item_opt {
                    shortcut_resolver::open_file_location(&item.target);
                }
            }
            ContextAction::Properties => {
                if let Some(item) = item_opt {
                    shortcut_resolver::show_properties(self.hwnd, &item.target);
                }
            }
            ContextAction::CloseWindow => {
                if let Some(item) = item_opt {
                    if let Some(h) = item.primary_hwnd() {
                        window_manager::close_window(h);
                    }
                }
            }
            ContextAction::QuitApp => {
                if let Some(item) = item_opt {
                    window_manager::quit_application(&item.windows, false);
                }
            }
            ContextAction::LaunchCustom(target, args) => {
                let _ = shortcut_resolver::launch_target(&target, &args);
            }
            ContextAction::EmptyTrash => {
                if shortcut_resolver::empty_recycle_bin(self.hwnd) {
                    let nonempty = shortcut_resolver::is_recycle_bin_nonempty();
                    self.last_recycle_nonempty = nonempty;
                    crate::dock::renderer::set_trash_nonempty(nonempty);
                    self.renderer.icons.drop_bitmaps();
                    self.render_frame();
                    let cfg = self.config.lock().unwrap().clone();
                    if let Some(notif) = &self.notifications {
                        notif.push(
                            "Recycle Bin",
                            if nonempty {
                                "Recycle Bin updated"
                            } else {
                                "Recycle Bin emptied"
                            },
                            NoticeKind::Info,
                            None,
                            &self.active_monitor,
                            &cfg,
                        );
                    }
                }
            }
            ContextAction::OpenSettings => {
                self.open_settings();
            }
            ContextAction::RestoreTaskbar => {
                self.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                let snap = self.config.lock().unwrap().clone();
                let _ = configuration::save_config(&snap);
                recovery::restore_taskbar_safely();
                self.apply_config_change();
            }
        }
    }

    fn handle_drop_files(&mut self, hdrop: HDROP) {
        let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
        let mut added = false;

        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, i, None) };
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            unsafe {
                DragQueryFileW(hdrop, i, Some(&mut buf));
            }
            let path_str = String::from_utf16_lossy(&buf[..len as usize]);
            let path = Path::new(&path_str);
            if !path.exists() {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string();
            let mut entry = PinnedApp::new(name, &path_str);
            if path_str.to_ascii_lowercase().ends_with(".lnk") {
                if let Some(res) = shortcut_resolver::resolve_lnk(path) {
                    entry.target = res.target.clone();
                    entry.id = normalize_app_id(&res.target);
                    entry.arguments = res.arguments;
                    entry.icon_path = res.icon_path;
                    entry.icon_index = res.icon_index;
                }
            }
            let mut cfg = self.config.lock().unwrap();
            if !cfg.pinned_apps.iter().any(|p| p.id == entry.id) {
                cfg.pinned_apps.push(entry);
                added = true;
            }
        }

        unsafe {
            DragFinish(hdrop);
        }

        if added {
            let snap = self.config.lock().unwrap().clone();
            let _ = configuration::save_config(&snap);
            self.refresh_running_apps();
        }
    }
}

fn compute_items_signature(items: &[DockItem]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    items.len().hash(&mut hasher);
    for it in items {
        it.id.hash(&mut hasher);
        it.is_active.hash(&mut hasher);
        it.is_running.hash(&mut hasher);
        it.is_pinned.hash(&mut hasher);
        it.windows.len().hash(&mut hasher);
        it.primary_hwnd().hash(&mut hasher);
    }
    hasher.finish()
}

/// Runs the main MacDock event loop until the user quits or Windows signs out.
pub fn run(open_settings_on_start: bool, is_startup_launch: bool) -> i32 {
    // 1. Recover immediately if a previous crash left the Windows taskbar hidden.
    recovery::recover_if_previous_crash();
    recovery::install_panic_hook();

    // 2. Load configuration (or generate smart defaults on first launch).
    let config = settings::load_or_init_config();

    // 3. Synchronize Windows automatic startup registration (enabled by default).
    let want_startup = config.lock().unwrap().launch_at_startup;
    if let Err(err) = startup_manager::sync_startup(want_startup) {
        tracing::warn!("Could not update startup registration: {}", err);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dock_wndproc),
            hInstance: hinst.into(),
            lpszClassName: DOCK_CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let renderer = match DockRenderer::new() {
            Ok(r) => r,
            Err(err) => {
                tracing::error!("Failed to initialize Direct2D renderer: {:?}", err);
                CoUninitialize();
                return 1;
            }
        };

        let hwnd = match CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            DOCK_CLASS,
            w!("MacDock"),
            WS_POPUP,
            0,
            0,
            100,
            100,
            None,
            None,
            hinst,
            None,
        ) {
            Ok(h) => h,
            Err(err) => {
                tracing::error!("Failed to create Dock window: {:?}", err);
                CoUninitialize();
                return 1;
            }
        };

        let mut state = Box::new(DockAppState::new(hwnd, Arc::clone(&config), renderer));
        let pm = ProcessMonitor::start(hwnd);
        state.taskbar_created_msg = pm.taskbar_created_msg();
        state.process_monitor = Some(pm);
        state.tray = Some(TrayIcon::add(hwnd));

        // Accept drag-and-drop pinning of `.exe` and `.lnk` shortcuts.
        DragAcceptFiles(hwnd, true);

        // Apply configured taskbar mode (default: Mode A coexist).
        // Safety rail: never hide native taskbar if Dock itself is set hidden.
        let cfg_snap = config.lock().unwrap().clone();
        let effective_mode = if cfg_snap.visible {
            cfg_snap.taskbar_mode
        } else {
            TaskbarMode::Coexist
        };
        set_suppress_native_taskbar(effective_mode == TaskbarMode::HideNative);
        taskbar::apply_taskbar_mode(effective_mode);
        state.refresh_monitors();
        state.sync_appbar(&cfg_snap);
        state.menu_bar = MacMenuBar::new(hwnd);
        state.popover = MacPopover::new(hwnd);
        state.launchpad = MacLaunchpad::new();
        state.downloads_stack = DownloadsStack::new();
        state.preview_strip = WindowPreviewStrip::new();
        state.notifications = NotificationManager::new();
        state.expose = ExposeOverlay::new();
        state.scratchpad = QuickScratchpad::new();
        state.quick_look = QuickLook::new();
        state.widget = DesktopWidget::new(hwnd);
        if let Some(w) = &mut state.widget {
            w.sync(
                &cfg_snap,
                &state.active_monitor,
                &state.system_status,
                state.focus_remaining_secs,
            );
        }
        system_status::set_keep_awake(cfg_snap.keep_awake_enabled);
        let init_st = SystemStatus::capture();
        state.last_sys_snap = SystemSnapshot {
            wifi_connected: init_st.wifi_connected,
            wifi_ssid: init_st.wifi_ssid.clone(),
            battery_pct: init_st.battery_percent,
            battery_charging: init_st.battery_charging,
            volume_muted: init_st.volume_muted,
            monitor_count: state.monitors.len(),
            latest_download: latest_download_marker(),
        };
        state.sync_menu_bar(&cfg_snap);
        state.status_pill = StatusTrayPill::new(hwnd);
        state.sync_status_pill(&cfg_snap);
        state.sync_extra_displays(&cfg_snap);

        // Register convenient global macOS hotkeys (best-effort; never fail startup if taken).
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        };
        let _ = RegisterHotKey(hwnd, HOTKEY_SPOTLIGHT, MOD_ALT | MOD_NOREPEAT, 0x20); // Alt+Space
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_MODE,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'M' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_RESTORE_TASKBAR,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'R' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_EXPOSE,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'W' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_TILE_LEFT,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            0x25,
        ); // Left
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_TILE_RIGHT,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            0x27,
        ); // Right
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_CENTER,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'C' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_NEXT_MON,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'N' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_SCRATCHPAD,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'S' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_KEEP_AWAKE,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'K' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_FOCUS_TIMER,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'F' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_PIN_TOP,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'P' as u32,
        );

        // Initial render & show.
        state.render_frame();
        if cfg_snap.visible {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }

        // Low-frequency Recycle Bin icon sync (once every 15s, tiny Win32 query).
        SetTimer(hwnd, TIMER_RECYCLE_BIN_CHECK, 15_000, None);
        // Lightweight 2s clock/Wi-Fi/Volume/Battery/CPU/RAM refresh.
        SetTimer(hwnd, TIMER_STATUS_TICK, 2_000, None);
        // Gentle idle RAM working-set trimmer (every 60s when enabled).
        SetTimer(hwnd, TIMER_RAM_TRIM, 60_000, None);
        // Hot Corners timer only runs when user explicitly enables Hot Corners.
        if cfg_snap.hot_corners_enabled {
            SetTimer(hwnd, TIMER_HOT_CORNERS, 350, None);
        }
        // One-shot settle pass so secondary monitor AppBars snap flush after Explorer auto-hide finishes.
        if cfg_snap.taskbar_mode == TaskbarMode::HideNative {
            SetTimer(hwnd, TIMER_APPBAR_SETTLE, 800, None);
        }

        if open_settings_on_start {
            state.open_settings();
        }

        let ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);

        tracing::info!(
            "MacDock ready (startup_launch={}, mode={:?}, monitors={})",
            is_startup_launch,
            cfg_snap.taskbar_mode,
            (*ptr).monitors.len()
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Always restore the native Windows taskbar on clean exit.
        recovery::restore_taskbar_safely();
        CoUninitialize();
        msg.wParam.0 as i32
    }
}

unsafe extern "system" fn dock_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockAppState;
    if ptr.is_null() {
        if msg == WM_CREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let _ = cs;
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    if msg == state.ipc_settings_msg && msg != 0 {
        state.open_settings();
        return LRESULT(0);
    }
    if msg == state.ipc_restore_msg && msg != 0 {
        state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
        recovery::restore_taskbar_safely();
        state.apply_config_change();
        return LRESULT(0);
    }
    if msg == state.ipc_quit_msg && msg != 0 {
        let _ = DestroyWindow(hwnd);
        return LRESULT(0);
    }
    if msg == state.taskbar_created_msg && msg != 0 {
        // Explorer restarted! Re-register tray icon & re-apply taskbar mode cleanly.
        tracing::info!("Explorer restart detected (TaskbarCreated); recovering tray & taskbar");
        state.tray = Some(TrayIcon::add(hwnd));
        let mode = state.config.lock().unwrap().taskbar_mode;
        taskbar::apply_taskbar_mode(mode);
        state.refresh_monitors();
        state.refresh_running_apps();
        return LRESULT(0);
    }

    match msg {
        WM_MACDOCK_WINDOWS_CHANGED => {
            // Debounce rapid bursts of window events into a single refresh.
            SetTimer(hwnd, TIMER_REFRESH_DEBOUNCE, 150, None);
            LRESULT(0)
        }
        WM_MACDOCK_CONFIG_UPDATED => {
            state.apply_config_change();
            LRESULT(0)
        }
        WM_MACDOCK_SETTINGS_CLOSED => {
            state.settings_hwnd = None;
            LRESULT(0)
        }
        WM_MACDOCK_RESTORE_TASKBAR => {
            state.apply_config_change();
            LRESULT(0)
        }
        WM_MACDOCK_STATUS_MENU => {
            let cfg = state.config.lock().unwrap().clone();
            let scale = state.active_monitor.scale_factor();
            let anchor_right =
                state.active_monitor.bounds.right - (cfg.screen_margin.max(8.0) * scale) as i32;
            let anchor_bottom_pill_top = state.active_monitor.bounds.bottom
                - ((44.0 + cfg.screen_margin.max(8.0) + 4.0) * scale) as i32;
            match wparam.0 {
                PILL_CMD_REPAINT => {
                    if let Some(pill) = &mut state.status_pill {
                        pill.render(&cfg, &state.active_monitor);
                    }
                }
                PILL_CMD_WIFI => {
                    if let Some(pop) = &state.popover {
                        pop.toggle(
                            PopoverKind::Wifi,
                            anchor_right,
                            anchor_bottom_pill_top,
                            &state.active_monitor,
                            &cfg,
                        );
                    }
                }
                PILL_CMD_BATTERY => {
                    if let Some(pop) = &state.popover {
                        pop.toggle(
                            PopoverKind::Battery,
                            anchor_right,
                            anchor_bottom_pill_top,
                            &state.active_monitor,
                            &cfg,
                        );
                    }
                }
                PILL_CMD_CLOCK => {
                    if let Some(pop) = &state.popover {
                        pop.toggle(
                            PopoverKind::Calendar,
                            anchor_right,
                            anchor_bottom_pill_top,
                            &state.active_monitor,
                            &cfg,
                        );
                    }
                }
                PILL_CMD_VOL_UP | PILL_CMD_VOL_DOWN => {
                    let delta = if wparam.0 == PILL_CMD_VOL_UP { 4 } else { -4 };
                    if let Some(pct) = system_status::nudge_audio_volume(delta) {
                        state.system_status.volume_percent = Some(pct);
                        state.system_status.volume_muted = false;
                    }
                }
                _ => {
                    let visible = cfg.visible;
                    let tb_hidden = cfg.taskbar_mode == TaskbarMode::HideNative;
                    match TrayIcon::show_context_menu(hwnd, visible, tb_hidden) {
                        TRAY_CMD_SETTINGS => state.open_settings(),
                        TRAY_CMD_TOGGLE_VISIBILITY => {
                            let mut c = state.config.lock().unwrap();
                            c.visible = !c.visible;
                            let snap = c.clone();
                            drop(c);
                            let _ = configuration::save_config(&snap);
                            state.apply_config_change();
                        }
                        TRAY_CMD_TOGGLE_TASKBAR_MODE => {
                            let mut c = state.config.lock().unwrap();
                            c.taskbar_mode = if c.taskbar_mode == TaskbarMode::HideNative {
                                TaskbarMode::Coexist
                            } else {
                                TaskbarMode::HideNative
                            };
                            let snap = c.clone();
                            drop(c);
                            let _ = configuration::save_config(&snap);
                            state.apply_config_change();
                        }
                        TRAY_CMD_RESTORE_TASKBAR => {
                            state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                            let snap = state.config.lock().unwrap().clone();
                            let _ = configuration::save_config(&snap);
                            recovery::restore_taskbar_safely();
                            state.apply_config_change();
                        }
                        TRAY_CMD_QUIT => {
                            let _ = DestroyWindow(hwnd);
                        }
                        _ => {}
                    }
                }
            }
            LRESULT(0)
        }
        WM_MACDOCK_WIDGET_CMD => {
            let cfg = state.config.lock().unwrap().clone();
            match wparam.0 {
                WDG_CMD_NOTES => {
                    if let Some(sp) = &state.scratchpad {
                        sp.toggle(&state.active_monitor, &cfg);
                    }
                }
                WDG_CMD_FOCUS => {
                    toggle_focus_timer_action(hwnd, state);
                    if let Some(w) = &mut state.widget {
                        let snap = state.config.lock().unwrap().clone();
                        w.sync(
                            &snap,
                            &state.active_monitor,
                            &state.system_status,
                            state.focus_remaining_secs,
                        );
                    }
                }
                WDG_CMD_AWAKE => {
                    toggle_keep_awake_action(state);
                    if let Some(w) = &mut state.widget {
                        let snap = state.config.lock().unwrap().clone();
                        w.sync(
                            &snap,
                            &state.active_monitor,
                            &state.system_status,
                            state.focus_remaining_secs,
                        );
                    }
                }
                WDG_CMD_SEARCH => {
                    if let Some(pop) = &state.popover {
                        pop.toggle(PopoverKind::Spotlight, 0, 0, &state.active_monitor, &cfg);
                    }
                }
                WDG_CMD_STYLE_NEXT => {
                    let snap = {
                        let mut c = state.config.lock().unwrap();
                        c.widget_style = c.widget_style.next();
                        c.clone()
                    };
                    let _ = configuration::save_config(&snap);
                    if let Some(w) = &mut state.widget {
                        w.sync(
                            &snap,
                            &state.active_monitor,
                            &state.system_status,
                            state.focus_remaining_secs,
                        );
                    }
                }
                WDG_CMD_TOGGLE_TOP => {
                    let snap = {
                        let mut c = state.config.lock().unwrap();
                        c.widget_always_on_top = !c.widget_always_on_top;
                        c.clone()
                    };
                    let _ = configuration::save_config(&snap);
                    if let Some(w) = &mut state.widget {
                        w.sync(
                            &snap,
                            &state.active_monitor,
                            &state.system_status,
                            state.focus_remaining_secs,
                        );
                    }
                }
                WDG_CMD_RESET_POS => {
                    let snap = {
                        let mut c = state.config.lock().unwrap();
                        c.widget_x = None;
                        c.widget_y = None;
                        c.clone()
                    };
                    let _ = configuration::save_config(&snap);
                    if let Some(w) = &mut state.widget {
                        w.sync(
                            &snap,
                            &state.active_monitor,
                            &state.system_status,
                            state.focus_remaining_secs,
                        );
                    }
                }
                WDG_CMD_HIDE => {
                    let snap = {
                        let mut c = state.config.lock().unwrap();
                        c.show_desktop_widget = false;
                        c.clone()
                    };
                    let _ = configuration::save_config(&snap);
                    if let Some(w) = &mut state.widget {
                        w.sync(
                            &snap,
                            &state.active_monitor,
                            &state.system_status,
                            state.focus_remaining_secs,
                        );
                    }
                }
                WDG_CMD_MOVED => {
                    let nx = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
                    let ny = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                    let snap = {
                        let mut c = state.config.lock().unwrap();
                        c.widget_x = Some(nx);
                        c.widget_y = Some(ny);
                        c.clone()
                    };
                    let _ = configuration::save_config(&snap);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MACDOCK_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            const WM_LBUTTONDBLCLK_VAL: u32 = 0x0203;
            const WM_RBUTTONUP_VAL: u32 = 0x0205;
            if event == WM_LBUTTONDBLCLK_VAL {
                state.open_settings();
            } else if event == WM_RBUTTONUP_VAL {
                let visible = state.config.lock().unwrap().visible;
                let tb_hidden =
                    state.config.lock().unwrap().taskbar_mode == TaskbarMode::HideNative;
                match TrayIcon::show_context_menu(hwnd, visible, tb_hidden) {
                    TRAY_CMD_SETTINGS => state.open_settings(),
                    TRAY_CMD_TOGGLE_VISIBILITY => {
                        let mut cfg = state.config.lock().unwrap();
                        cfg.visible = !cfg.visible;
                        let snap = cfg.clone();
                        drop(cfg);
                        let _ = configuration::save_config(&snap);
                        state.apply_config_change();
                    }
                    TRAY_CMD_TOGGLE_TASKBAR_MODE => {
                        let mut cfg = state.config.lock().unwrap();
                        cfg.taskbar_mode = if cfg.taskbar_mode == TaskbarMode::HideNative {
                            TaskbarMode::Coexist
                        } else {
                            TaskbarMode::HideNative
                        };
                        let snap = cfg.clone();
                        drop(cfg);
                        let _ = configuration::save_config(&snap);
                        state.apply_config_change();
                    }
                    TRAY_CMD_RESTORE_TASKBAR => {
                        state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                        let snap = state.config.lock().unwrap().clone();
                        let _ = configuration::save_config(&snap);
                        recovery::restore_taskbar_safely();
                        state.apply_config_change();
                    }
                    TRAY_CMD_QUIT => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_ANIMATION => {
                    let cfg = state.config.lock().unwrap().clone();
                    let mut still_moving = state.animator.step(cfg.animation_speed);
                    state.render_frame();
                    for idx in 0..state.extra_displays.len() {
                        if state.extra_displays[idx].animator.is_active() {
                            still_moving |=
                                state.extra_displays[idx].animator.step(cfg.animation_speed);
                            let ex_items = state.extra_items_for(&state.extra_displays[idx], &cfg);
                            state.extra_displays[idx].render(&cfg, &ex_items, &state.system_status);
                        }
                    }
                    if !still_moving {
                        state.stop_animation();
                    }
                }
                TIMER_REFRESH_DEBOUNCE => {
                    let _ = KillTimer(hwnd, TIMER_REFRESH_DEBOUNCE);
                    state.refresh_running_apps();
                }
                TIMER_RECYCLE_BIN_CHECK => {
                    let nonempty = shortcut_resolver::is_recycle_bin_nonempty();
                    if nonempty != state.last_recycle_nonempty {
                        state.last_recycle_nonempty = nonempty;
                        crate::dock::renderer::set_trash_nonempty(nonempty);
                        state.renderer.icons.invalidate("__macdock_trash__");
                        state.render_frame();
                    }
                }
                TIMER_APPBAR_SETTLE => {
                    let _ = KillTimer(hwnd, TIMER_APPBAR_SETTLE);
                    let cfg = state.config.lock().unwrap().clone();
                    if cfg.taskbar_mode == TaskbarMode::HideNative && cfg.visible {
                        state.refresh_monitors();
                        let scale_f = state.active_monitor.scale_factor();
                        let th = (state.layout.bar_height_dip * scale_f).ceil() as i32;
                        if state.active_monitor.work_area.bottom
                            != state.active_monitor.bounds.bottom - th
                        {
                            state
                                .appbar
                                .reserve(&state.active_monitor, cfg.position, th);
                        }
                        for idx in 0..state.extra_displays.len() {
                            let b = state.extra_displays[idx].monitor.bounds;
                            let wa = state.extra_displays[idx].monitor.work_area;
                            let sc = state.extra_displays[idx].monitor.scale_factor();
                            let ex_th = (state.extra_displays[idx].layout.bar_height_dip * sc)
                                .ceil() as i32;
                            if wa.bottom != b.bottom - ex_th {
                                let mon = state.extra_displays[idx].monitor.clone();
                                state.extra_displays[idx]
                                    .appbar
                                    .reserve(&mon, cfg.position, ex_th);
                            }
                        }
                        state.render_frame();
                    }
                }
                TIMER_STATUS_TICK => {
                    state.status_tick_count = state.status_tick_count.wrapping_add(1);
                    let cfg = state.config.lock().unwrap().clone();
                    state.sync_fullscreen_state(&cfg);
                    let cur_dark = is_dark_theme(cfg.theme);
                    let cur_min = system_status::local_hms().1;
                    let theme_or_clock_changed =
                        cur_dark != state.last_is_dark || cur_min != state.last_clock_minute;
                    if theme_or_clock_changed {
                        state.last_is_dark = cur_dark;
                        state.last_clock_minute = cur_min;
                        state.render_frame();
                        for idx in 0..state.extra_displays.len() {
                            let ex_items = state.extra_items_for(&state.extra_displays[idx], &cfg);
                            state.extra_displays[idx].render(&cfg, &ex_items, &state.system_status);
                        }
                    }
                    state.sys_info.refresh_if_due();
                    let next = state.sys_info.snapshot().status.clone();
                    // Poll local clipboard history via GetClipboardSequenceNumber (zero extra threads!).
                    state
                        .clipboard
                        .poll_if_changed(cfg.clipboard_history_enabled);
                    let mut unread_changed = false;
                    // Only scan Downloads directory every 3rd tick (~6s) and only when enabled,
                    // dramatically reducing idle disk I/O.
                    if cfg.auto_notifications_enabled {
                        let latest_dl =
                            if cfg.notify_downloads && (state.status_tick_count % 3 == 0) {
                                latest_download_marker()
                            } else {
                                state.last_sys_snap.latest_download.clone()
                            };
                        let cur_snap = SystemSnapshot {
                            wifi_connected: next.wifi_connected,
                            wifi_ssid: next.wifi_ssid.clone(),
                            battery_pct: next.battery_percent,
                            battery_charging: next.battery_charging,
                            volume_muted: next.volume_muted,
                            monitor_count: state.monitors.len(),
                            latest_download: latest_dl,
                        };
                        let events = diff_notifications(&state.last_sys_snap, &cur_snap);
                        state.last_sys_snap = cur_snap;
                        if let Some(notif) = &state.notifications {
                            for (title, body, kind, act) in events {
                                let allowed = match kind {
                                    NoticeKind::Wifi => cfg.notify_wifi,
                                    NoticeKind::Battery => cfg.notify_battery,
                                    NoticeKind::Audio => cfg.notify_audio,
                                    NoticeKind::Display => cfg.notify_displays,
                                    NoticeKind::Download => cfg.notify_downloads,
                                    NoticeKind::Info => true,
                                };
                                if allowed {
                                    notif.push(title, body, kind, act, &state.active_monitor, &cfg);
                                }
                            }
                            let unread = notif.unread_count();
                            if let Some(mb) = &mut state.menu_bar {
                                unread_changed = mb.set_unread_notifs(unread);
                            }
                        }
                    }
                    let force_sec_tick = cfg.show_clock_seconds || cfg.show_cpu_ram_in_menubar;
                    if next != state.system_status
                        || theme_or_clock_changed
                        || unread_changed
                        || force_sec_tick
                    {
                        state.system_status = next.clone();
                        if let Some(mb) = &mut state.menu_bar {
                            if mb.is_visible() {
                                mb.set_status(next.clone());
                                mb.set_focus_and_awake(
                                    state.focus_remaining_secs,
                                    cfg.keep_awake_enabled,
                                );
                                mb.render(&state.active_monitor, &cfg);
                            }
                        }
                        if let Some(pill) = &mut state.status_pill {
                            if pill.is_visible() {
                                pill.refresh_status_and_render(&cfg, &state.active_monitor);
                            }
                        }
                        if let Some(w) = &mut state.widget {
                            w.sync(
                                &cfg,
                                &state.active_monitor,
                                &next,
                                state.focus_remaining_secs,
                            );
                        }
                    }
                }
                TIMER_FOCUS_TICK => {
                    let cfg = state.config.lock().unwrap().clone();
                    if let Some(rem) = state.focus_remaining_secs {
                        if rem <= 1 {
                            state.focus_remaining_secs = None;
                            let _ = KillTimer(hwnd, TIMER_FOCUS_TICK);
                            if let Some(notif) = &state.notifications {
                                notif.push(
                                    "Focus Session Complete",
                                    format!(
                                        "Great work! {} min timer finished.",
                                        cfg.focus_timer_minutes
                                    ),
                                    NoticeKind::Info,
                                    None,
                                    &state.active_monitor,
                                    &cfg,
                                );
                            }
                        } else {
                            state.focus_remaining_secs = Some(rem - 1);
                        }
                        if let Some(pop) = &state.popover {
                            pop.set_focus_remaining(state.focus_remaining_secs);
                        }
                        if let Some(mb) = &mut state.menu_bar {
                            mb.set_focus_and_awake(
                                state.focus_remaining_secs,
                                cfg.keep_awake_enabled,
                            );
                            if mb.is_visible() {
                                mb.render(&state.active_monitor, &cfg);
                            }
                        }
                    } else {
                        let _ = KillTimer(hwnd, TIMER_FOCUS_TICK);
                    }
                }
                TIMER_RAM_TRIM => {
                    if state.config.lock().unwrap().auto_trim_ram {
                        let _ = system_status::trim_working_set();
                    }
                }
                TIMER_HOT_CORNERS => {
                    let cfg = state.config.lock().unwrap().clone();
                    if !cfg.hot_corners_enabled {
                        let _ = KillTimer(hwnd, TIMER_HOT_CORNERS);
                        state.last_hot_corner = None;
                        state.pending_hot_corner = None;
                    } else {
                        let mut pt = windows::Win32::Foundation::POINT::default();
                        if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() {
                            let b = state.active_monitor.bounds;
                            let hit = system_status::detect_hot_corner(
                                pt.x, pt.y, b.left, b.top, b.right, b.bottom, 6,
                            );
                            let delay =
                                std::time::Duration::from_millis(cfg.hot_corner_delay_ms as u64);
                            match hit {
                                None => {
                                    state.last_hot_corner = None;
                                    state.pending_hot_corner = None;
                                }
                                Some(c) if state.last_hot_corner == Some(c) => {}
                                Some(c) => {
                                    let ready = match state.pending_hot_corner {
                                        Some((pc, since)) if pc == c => since.elapsed() >= delay,
                                        _ => {
                                            state.pending_hot_corner =
                                                Some((c, std::time::Instant::now()));
                                            delay.is_zero()
                                        }
                                    };
                                    if ready {
                                        state.last_hot_corner = Some(c);
                                        state.pending_hot_corner = None;
                                        let action = match c {
                                            0 => cfg.hot_corner_tl,
                                            1 => cfg.hot_corner_tr,
                                            2 => cfg.hot_corner_bl,
                                            _ => cfg.hot_corner_br,
                                        };
                                        run_hot_corner(state, action, &cfg);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MACDOCK_EXTRA_MOVE => {
            let idx = wparam.0;
            let cfg = state.config.lock().unwrap().clone();
            let mut need_anim = false;
            let items_ref = &state.items;
            if let Some(extra) = state.extra_displays.get_mut(idx) {
                let scale = extra.monitor.scale_factor();
                let px = (lparam.0 as i16) as f32 / scale;
                let py = ((lparam.0 >> 16) as i16) as f32 / scale;
                let changed = extra
                    .interaction
                    .on_pointer_move(px, py, &extra.layout, &cfg);
                if cfg.auto_hide && extra.interaction.hovering {
                    extra.animator.target_hide = 0.0;
                    need_anim = true;
                }
                if changed {
                    let targets = extra
                        .interaction
                        .target_scales(items_ref, &extra.layout, &cfg);
                    extra.animator.set_target_scales(targets);
                    need_anim = true;
                }
            }
            if need_anim {
                state.start_animation();
            }
            LRESULT(0)
        }
        WM_MACDOCK_EXTRA_LEAVE => {
            let idx = wparam.0;
            let cfg = state.config.lock().unwrap().clone();
            let mut need_anim = false;
            if let Some(extra) = state.extra_displays.get_mut(idx) {
                extra.interaction.on_pointer_leave();
                extra.animator.reset_targets();
                if cfg.auto_hide {
                    extra.animator.target_hide = 1.0;
                }
                need_anim = true;
            }
            if need_anim {
                state.start_animation();
            }
            LRESULT(0)
        }
        WM_MACDOCK_EXTRA_CLICK => {
            let idx = wparam.0;
            let hit = state.extra_displays.get(idx).and_then(|extra| {
                let scale = extra.monitor.scale_factor();
                let px = (lparam.0 as i16) as f32 / scale;
                let py = ((lparam.0 >> 16) as i16) as f32 / scale;
                extra.hit_icon(px, py)
            });
            if let Some(item_idx) = hit {
                state.handle_item_click(item_idx);
            }
            LRESULT(0)
        }
        WM_MACDOCK_EXTRA_RCLICK => {
            let idx = wparam.0;
            let hit = state.extra_displays.get(idx).and_then(|extra| {
                let scale = extra.monitor.scale_factor();
                let px = (lparam.0 as i16) as f32 / scale;
                let py = ((lparam.0 >> 16) as i16) as f32 / scale;
                extra.hit_icon(px, py)
            });
            state.handle_context_menu(hit);
            LRESULT(0)
        }
        WM_MACDOCK_MENUBAR_APPBAR => {
            let cfg = state.config.lock().unwrap().clone();
            state.refresh_monitors();
            if let Some(mb) = &mut state.menu_bar {
                mb.render(&state.active_monitor, &cfg);
            }
            for extra in &mut state.extra_displays {
                if let Some(mb) = &mut extra.menu_bar {
                    mb.render(&extra.monitor, &cfg);
                }
            }
            LRESULT(0)
        }
        WM_MACDOCK_POPOVER_CMD => {
            match wparam.0 {
                POP_CMD_OPEN_SETTINGS => state.open_settings(),
                POP_CMD_OPEN_EXPOSE => {
                    let cfg = state.config.lock().unwrap().clone();
                    if let Some(ex) = &state.expose {
                        ex.toggle(&state.active_monitor, &cfg, None);
                    }
                }
                POP_CMD_OPEN_NOTIFS => {
                    let cfg = state.config.lock().unwrap().clone();
                    if let Some(notif) = &state.notifications {
                        notif.toggle_center(&state.active_monitor, &cfg);
                        if let Some(mb) = &mut state.menu_bar {
                            if mb.set_unread_notifs(notif.unread_count()) && mb.is_visible() {
                                mb.render(&state.active_monitor, &cfg);
                            }
                        }
                    }
                }
                POP_CMD_COPY_NOTIFY => {
                    let cfg = state.config.lock().unwrap().clone();
                    if let Some(notif) = &state.notifications {
                        notif.push(
                            "Copied to Clipboard",
                            "Calculator result copied",
                            NoticeKind::Info,
                            None,
                            &state.active_monitor,
                            &cfg,
                        );
                    }
                }
                POP_CMD_SYNC_DND => {
                    if let Some(notif) = &state.notifications {
                        notif.set_dnd(lparam.0 != 0);
                    }
                }
                POP_CMD_TOGGLE_AWAKE => {
                    toggle_keep_awake_action(state);
                }
                POP_CMD_TOGGLE_FOCUS => {
                    toggle_focus_timer_action(hwnd, state);
                }
                POP_CMD_OPEN_SCRATCHPAD => {
                    let cfg = state.config.lock().unwrap().clone();
                    if let Some(sp) = &state.scratchpad {
                        sp.toggle(&state.active_monitor, &cfg);
                    }
                }
                POP_CMD_QUICK_LOOK => {
                    if let Some(path) = quick_look::take_quick_look_request() {
                        let cfg = state.config.lock().unwrap().clone();
                        if let Some(ql) = &state.quick_look {
                            ql.preview(&path, &state.active_monitor, &cfg);
                        }
                    }
                }
                POP_CMD_TRIM_RAM => {
                    let (before, after) = system_status::trim_working_set();
                    let cfg = state.config.lock().unwrap().clone();
                    if let Some(notif) = &state.notifications {
                        notif.push(
                            "Memory Optimized",
                            format!("RAM: {:.1} MB → {:.1} MB", before, after),
                            NoticeKind::Info,
                            None,
                            &state.active_monitor,
                            &cfg,
                        );
                    }
                }
                POP_CMD_TOGGLE_THEME => {
                    let mut cfg = state.config.lock().unwrap();
                    cfg.theme = match cfg.theme {
                        crate::models::ThemeMode::Dark => crate::models::ThemeMode::Light,
                        _ => crate::models::ThemeMode::Dark,
                    };
                    let snap = cfg.clone();
                    drop(cfg);
                    let _ = configuration::save_config(&snap);
                    state.apply_config_change();
                }
                POP_CMD_RESTORE_TASKBAR => {
                    state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                    let snap = state.config.lock().unwrap().clone();
                    let _ = configuration::save_config(&snap);
                    set_suppress_native_taskbar(false);
                    state.appbar.release();
                    if let Some(mb) = &mut state.menu_bar {
                        mb.release_top_appbar();
                    }
                    recovery::restore_taskbar_safely();
                    state.apply_config_change();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MACDOCK_MENUBAR_CMD => {
            let cmd = wparam.0;
            let anchor_right = if (lparam.0 & 0xFFFF) == 0 {
                state.active_monitor.bounds.right - 12
            } else {
                (lparam.0 & 0xFFFF) as i16 as i32
            };
            let anchor_top = if ((lparam.0 >> 16) & 0xFFFF) == 0 {
                state.active_monitor.bounds.top
                    + (28.0 * state.active_monitor.scale_factor()) as i32
            } else {
                ((lparam.0 >> 16) & 0xFFFF) as i16 as i32
            };
            let cfg = state.config.lock().unwrap().clone();
            let target_mon = state
                .monitor_at_point(anchor_right.saturating_sub(1), anchor_top.saturating_add(1));
            if cmd == MB_CMD_REPAINT {
                if let Some(mb) = &mut state.menu_bar {
                    mb.render(&state.active_monitor, &cfg);
                }
                for extra in &mut state.extra_displays {
                    if let Some(mb) = &mut extra.menu_bar {
                        mb.render(&extra.monitor, &cfg);
                    }
                }
            } else if cmd == MB_CMD_OPEN_CC {
                if let Some(pop) = &state.popover {
                    pop.toggle(
                        PopoverKind::ControlCenter,
                        anchor_right,
                        anchor_top,
                        &target_mon,
                        &cfg,
                    );
                }
            } else if cmd == MB_CMD_OPEN_WIFI {
                if let Some(pop) = &state.popover {
                    pop.toggle(
                        PopoverKind::Wifi,
                        anchor_right,
                        anchor_top,
                        &target_mon,
                        &cfg,
                    );
                }
            } else if cmd == MB_CMD_OPEN_BATTERY {
                if let Some(pop) = &state.popover {
                    pop.toggle(
                        PopoverKind::Battery,
                        anchor_right,
                        anchor_top,
                        &target_mon,
                        &cfg,
                    );
                }
            } else if cmd == MB_CMD_OPEN_CALENDAR {
                if let Some(pop) = &state.popover {
                    pop.toggle(
                        PopoverKind::Calendar,
                        anchor_right,
                        anchor_top,
                        &target_mon,
                        &cfg,
                    );
                }
            } else if cmd == MB_CMD_OPEN_SPOTLIGHT {
                if let Some(pop) = &state.popover {
                    pop.toggle(PopoverKind::Spotlight, 0, 0, &target_mon, &cfg);
                }
            } else if cmd == MB_CMD_OPEN_NOTIFS {
                if let Some(notif) = &state.notifications {
                    notif.toggle_center(&state.active_monitor, &cfg);
                    if let Some(mb) = &mut state.menu_bar {
                        if mb.set_unread_notifs(notif.unread_count()) && mb.is_visible() {
                            mb.render(&state.active_monitor, &cfg);
                        }
                    }
                }
            } else if cmd == MB_CMD_OPEN_EXPOSE {
                if let Some(ex) = &state.expose {
                    ex.toggle(&state.active_monitor, &cfg, None);
                }
            } else if cmd == MB_CMD_TOGGLE_FOCUS {
                toggle_focus_timer_action(hwnd, state);
            } else if cmd == MB_CMD_OPEN_SCRATCHPAD {
                if let Some(sp) = &state.scratchpad {
                    sp.toggle(&state.active_monitor, &cfg);
                }
            } else if cmd == MB_CMD_VOL_UP || cmd == MB_CMD_VOL_DOWN {
                if cfg.scroll_wheel_volume {
                    let delta = if cmd == MB_CMD_VOL_UP { 4 } else { -4 };
                    if let Some(pct) = system_status::nudge_audio_volume(delta) {
                        state.system_status.volume_percent = Some(pct);
                        state.system_status.volume_muted = false;
                        if let Some(mb) = &mut state.menu_bar {
                            mb.set_status(state.system_status.clone());
                            mb.render(&state.active_monitor, &cfg);
                        }
                    }
                }
            } else if cmd == MB_CMD_SETTINGS {
                state.open_settings();
            } else if cmd == MB_CMD_TOGGLE_THEME {
                let mut c = state.config.lock().unwrap();
                c.theme = match c.theme {
                    crate::models::ThemeMode::Dark => crate::models::ThemeMode::Light,
                    _ => crate::models::ThemeMode::Dark,
                };
                let snap = c.clone();
                drop(c);
                let _ = configuration::save_config(&snap);
                state.apply_config_change();
            } else if cmd == MB_CMD_RESTORE_TASKBAR {
                state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                let snap = state.config.lock().unwrap().clone();
                let _ = configuration::save_config(&snap);
                set_suppress_native_taskbar(false);
                state.appbar.release();
                if let Some(mb) = &mut state.menu_bar {
                    mb.release_top_appbar();
                }
                recovery::restore_taskbar_safely();
                state.apply_config_change();
            } else if cmd == MB_CMD_QUIT {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_MACDOCK_APPBAR_CALLBACK => {
            // Re-verify AppBar flush positioning whenever Windows notifies of layout changes.
            let cfg = state.config.lock().unwrap().clone();
            state.refresh_monitors();
            if cfg.taskbar_mode == TaskbarMode::HideNative && cfg.visible {
                state.sync_appbar(&cfg);
                state.sync_extra_displays(&cfg);
            }
            state.render_frame();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    state.tracking_leave = true;
                }
            }

            let scale = state.active_monitor.scale_factor();
            let px = (lparam.0 as i16) as f32 / scale;
            let py = ((lparam.0 >> 16) as i16) as f32 / scale;

            let bar_hit = hit_test_bar_zone(&state.layout, px, py);
            if bar_hit != state.hovered_bar_action {
                state.hovered_bar_action = bar_hit;
                state.render_frame();
            }

            let cfg = state.config.lock().unwrap().clone();
            let changed = state
                .interaction
                .on_pointer_move(px, py, &state.layout, &cfg);

            if cfg.auto_hide && state.interaction.hovering {
                state.animator.target_hide = 0.0;
                state.start_animation();
            }

            if changed {
                let targets = state
                    .interaction
                    .target_scales(&state.items, &state.layout, &cfg);
                state.animator.set_target_scales(targets);
                state.start_animation();
            } else if state.interaction.drag_started {
                state.render_frame();
            }

            // Show live DWM window preview thumbnails when hovering an open Dock app icon.
            if cfg.show_window_previews && !state.interaction.drag_started {
                if let Some(hidx) = state.interaction.hovered_index {
                    if let Some(item) = state.items.get(hidx) {
                        if !item.windows.is_empty() && !item.is_trash && !item.is_downloads {
                            let (wx, wy) = state.compute_window_origin(&cfg, scale);
                            let slot_cx = state
                                .layout
                                .slots
                                .get(hidx)
                                .map(|s| s.x + s.size * 0.5)
                                .unwrap_or(px);
                            let anchor_cx = wx + (slot_cx * scale) as i32;
                            let anchor_top = wy + (state.layout.capsule_y * scale) as i32;
                            if let Some(prev) = &state.preview_strip {
                                prev.show_for_app(
                                    &item.id,
                                    &item.windows,
                                    anchor_cx,
                                    anchor_top,
                                    &state.active_monitor,
                                    &cfg,
                                );
                            }
                        } else if let Some(prev) = &state.preview_strip {
                            prev.hide();
                        }
                    }
                } else if let Some(prev) = &state.preview_strip {
                    if !prev.is_pointer_inside() {
                        prev.hide();
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            state.hovered_bar_action = None;
            state.interaction.on_pointer_leave();
            state.animator.reset_targets();
            if state.config.lock().unwrap().auto_hide {
                state.animator.target_hide = 1.0;
            }
            if let Some(prev) = &state.preview_strip {
                if !prev.is_pointer_inside() {
                    prev.hide();
                }
            }
            state.start_animation();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let scale = state.active_monitor.scale_factor();
            let px = (lparam.0 as i16) as f32 / scale;
            let py = ((lparam.0 >> 16) as i16) as f32 / scale;
            if let Some(idx) = hit_test_icon(&state.layout, px, py) {
                state.interaction.drag_source_index = Some(idx);
                state.interaction.drag_down_pos = (px, py);
                state.interaction.drag_started = false;
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let scale = state.active_monitor.scale_factor();
            let px = (lparam.0 as i16) as f32 / scale;
            let py = ((lparam.0 >> 16) as i16) as f32 / scale;
            let hit = hit_test_icon(&state.layout, px, py);

            if let Some(src) = state.interaction.drag_source_index.take() {
                if state.interaction.drag_started {
                    state.interaction.drag_started = false;
                    if let Some(dst) = hit {
                        let pinned_count = state.config.lock().unwrap().pinned_apps.len();
                        if src < pinned_count && dst < pinned_count && src != dst {
                            let changed = {
                                let mut cfg = state.config.lock().unwrap();
                                reorder_pinned(&mut cfg, src, dst)
                            };
                            if changed {
                                let snap = state.config.lock().unwrap().clone();
                                let _ = configuration::save_config(&snap);
                                state.refresh_running_apps();
                            }
                        }
                    }
                    return LRESULT(0);
                }
            }

            if let Some(bar_action) = hit_test_bar_zone(&state.layout, px, py) {
                match bar_action {
                    BarAction::Launchpad => system_status::open_start_menu(),
                    BarAction::Search => system_status::open_search(),
                    BarAction::QuickSettings => system_status::open_quick_settings(),
                    BarAction::Notifications => system_status::open_notifications(),
                    BarAction::TrayMenu => {
                        let visible = state.config.lock().unwrap().visible;
                        let tb_hidden =
                            state.config.lock().unwrap().taskbar_mode == TaskbarMode::HideNative;
                        match TrayIcon::show_context_menu(hwnd, visible, tb_hidden) {
                            TRAY_CMD_SETTINGS => state.open_settings(),
                            TRAY_CMD_TOGGLE_VISIBILITY => {
                                let mut cfg = state.config.lock().unwrap();
                                cfg.visible = !cfg.visible;
                                let snap = cfg.clone();
                                drop(cfg);
                                let _ = configuration::save_config(&snap);
                                state.apply_config_change();
                            }
                            TRAY_CMD_TOGGLE_TASKBAR_MODE => {
                                let mut cfg = state.config.lock().unwrap();
                                cfg.taskbar_mode = if cfg.taskbar_mode == TaskbarMode::HideNative {
                                    TaskbarMode::Coexist
                                } else {
                                    TaskbarMode::HideNative
                                };
                                let snap = cfg.clone();
                                drop(cfg);
                                let _ = configuration::save_config(&snap);
                                state.apply_config_change();
                            }
                            TRAY_CMD_RESTORE_TASKBAR => {
                                state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                                let snap = state.config.lock().unwrap().clone();
                                let _ = configuration::save_config(&snap);
                                recovery::restore_taskbar_safely();
                                state.apply_config_change();
                            }
                            TRAY_CMD_QUIT => {
                                let _ = DestroyWindow(hwnd);
                            }
                            _ => {}
                        }
                    }
                }
                return LRESULT(0);
            }

            if let Some(idx) = hit {
                state.handle_item_click(idx);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let scale = state.active_monitor.scale_factor();
            let px = (lparam.0 as i16) as f32 / scale;
            let py = ((lparam.0 >> 16) as i16) as f32 / scale;
            let hit = hit_test_icon(&state.layout, px, py);
            state.handle_context_menu(hit);
            LRESULT(0)
        }
        0x020A => {
            // WM_MOUSEWHEEL on Dock: cycle windows on multi-window icon, or adjust volume on empty shelf!
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let cfg = state.config.lock().unwrap().clone();
            if let Some(hidx) = state.interaction.hovered_index {
                if cfg.scroll_wheel_cycles_windows {
                    if let Some(item) = state.items.get(hidx) {
                        if item.windows.len() > 1 {
                            let cur_pos = item
                                .windows
                                .iter()
                                .position(|w| w.is_foreground)
                                .unwrap_or(0);
                            let next_pos = if delta > 0 {
                                (cur_pos + item.windows.len() - 1) % item.windows.len()
                            } else {
                                (cur_pos + 1) % item.windows.len()
                            };
                            window_manager::activate_window(item.windows[next_pos].hwnd);
                            return LRESULT(0);
                        }
                    }
                }
            }
            if cfg.scroll_wheel_volume {
                let step = if delta > 0 { 4 } else { -4 };
                if let Some(pct) = system_status::nudge_audio_volume(step) {
                    state.system_status.volume_percent = Some(pct);
                    state.system_status.volume_muted = false;
                }
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            state.handle_drop_files(HDROP(wparam.0 as *mut _));
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            tracing::info!("Display/DPI configuration changed; recalculating Dock layout");
            state.refresh_monitors();
            let cfg = state.config.lock().unwrap().clone();
            state.sync_appbar(&cfg);
            state.sync_menu_bar(&cfg);
            state.renderer.icons.drop_bitmaps();
            state.render_frame();
            state.sync_status_pill(&cfg);
            state.sync_extra_displays(&cfg);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Re-render immediately for Windows 11 system light/dark flips or taskbar work-area changes.
            state.refresh_monitors();
            let cfg = state.config.lock().unwrap().clone();
            state.last_is_dark = is_dark_theme(cfg.theme);
            state.sync_menu_bar(&cfg);
            state.render_frame();
            for idx in 0..state.extra_displays.len() {
                let ex_items = state.extra_items_for(&state.extra_displays[idx], &cfg);
                state.extra_displays[idx].render(&cfg, &ex_items, &state.system_status);
            }
            state.sync_status_pill(&cfg);
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            // Laptop resume from sleep: re-check monitors, windows, and taskbar state.
            tracing::info!("Power state event ({}); refreshing Dock", wparam.0);
            state.refresh_monitors();
            state.refresh_running_apps();
            LRESULT(1)
        }
        WM_QUERYENDSESSION => {
            set_suppress_native_taskbar(false);
            state.extra_displays.clear();
            if let Some(mb) = &mut state.menu_bar {
                mb.release_top_appbar();
            }
            state.appbar.release();
            recovery::restore_taskbar_safely();
            LRESULT(1)
        }
        WM_ENDSESSION => {
            set_suppress_native_taskbar(false);
            state.extra_displays.clear();
            if let Some(mb) = &mut state.menu_bar {
                mb.release_top_appbar();
            }
            state.appbar.release();
            recovery::restore_taskbar_safely();
            LRESULT(0)
        }
        WM_HOTKEY_MSG => {
            let id = wparam.0 as i32;
            let cfg = state.config.lock().unwrap().clone();
            if id == HOTKEY_SPOTLIGHT {
                if let Some(pop) = &state.popover {
                    pop.toggle(PopoverKind::Spotlight, 0, 0, &state.active_monitor, &cfg);
                }
            } else if id == HOTKEY_TOGGLE_MODE {
                let mut c = state.config.lock().unwrap();
                c.taskbar_mode = if c.taskbar_mode == TaskbarMode::HideNative {
                    TaskbarMode::Coexist
                } else {
                    TaskbarMode::HideNative
                };
                let snap = c.clone();
                drop(c);
                let _ = configuration::save_config(&snap);
                state.apply_config_change();
            } else if id == HOTKEY_EXPOSE {
                if let Some(ex) = &state.expose {
                    ex.toggle(&state.active_monitor, &cfg, None);
                }
            } else if id == HOTKEY_TILE_LEFT {
                window_manager::snap_foreground_window(window_manager::WindowSnap::LeftHalf);
            } else if id == HOTKEY_TILE_RIGHT {
                window_manager::snap_foreground_window(window_manager::WindowSnap::RightHalf);
            } else if id == HOTKEY_CENTER {
                window_manager::snap_foreground_window(window_manager::WindowSnap::CenterLarge);
            } else if id == HOTKEY_NEXT_MON {
                window_manager::snap_foreground_window(window_manager::WindowSnap::NextMonitor);
            } else if id == HOTKEY_SCRATCHPAD {
                if let Some(sp) = &state.scratchpad {
                    sp.toggle(&state.active_monitor, &cfg);
                }
            } else if id == HOTKEY_KEEP_AWAKE {
                toggle_keep_awake_action(state);
            } else if id == HOTKEY_FOCUS_TIMER {
                toggle_focus_timer_action(hwnd, state);
            } else if id == HOTKEY_PIN_TOP {
                if let Some((title, pinned)) = window_manager::toggle_foreground_always_on_top() {
                    if let Some(notif) = &state.notifications {
                        let short: String = title.chars().take(42).collect();
                        notif.push(
                            if pinned {
                                "Pinned Always on Top"
                            } else {
                                "Unpinned from Top"
                            },
                            short,
                            NoticeKind::Info,
                            None,
                            &state.active_monitor,
                            &cfg,
                        );
                    }
                }
            } else if id == HOTKEY_RESTORE_TASKBAR {
                state.config.lock().unwrap().taskbar_mode = TaskbarMode::Coexist;
                let snap = state.config.lock().unwrap().clone();
                let _ = configuration::save_config(&snap);
                set_suppress_native_taskbar(false);
                state.appbar.release();
                if let Some(mb) = &mut state.menu_bar {
                    mb.release_top_appbar();
                }
                recovery::restore_taskbar_safely();
                state.apply_config_change();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
            let _ = UnregisterHotKey(hwnd, HOTKEY_SPOTLIGHT);
            let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_MODE);
            let _ = UnregisterHotKey(hwnd, HOTKEY_RESTORE_TASKBAR);
            let _ = UnregisterHotKey(hwnd, HOTKEY_EXPOSE);
            let _ = UnregisterHotKey(hwnd, HOTKEY_TILE_LEFT);
            let _ = UnregisterHotKey(hwnd, HOTKEY_TILE_RIGHT);
            let _ = UnregisterHotKey(hwnd, HOTKEY_CENTER);
            let _ = UnregisterHotKey(hwnd, HOTKEY_NEXT_MON);
            let _ = UnregisterHotKey(hwnd, HOTKEY_SCRATCHPAD);
            let _ = UnregisterHotKey(hwnd, HOTKEY_KEEP_AWAKE);
            let _ = UnregisterHotKey(hwnd, HOTKEY_FOCUS_TIMER);
            let _ = UnregisterHotKey(hwnd, HOTKEY_PIN_TOP);
            if state.config.lock().unwrap().clipboard_clear_on_exit {
                state.clipboard.clear_all();
            }
            system_status::set_keep_awake(false);
            set_suppress_native_taskbar(false);
            state.extra_displays.clear();
            let _ = KillTimer(hwnd, TIMER_ANIMATION);
            let _ = KillTimer(hwnd, TIMER_REFRESH_DEBOUNCE);
            let _ = KillTimer(hwnd, TIMER_RECYCLE_BIN_CHECK);
            let _ = KillTimer(hwnd, TIMER_STATUS_TICK);
            let _ = KillTimer(hwnd, TIMER_APPBAR_SETTLE);
            let _ = KillTimer(hwnd, TIMER_FOCUS_TICK);
            let _ = KillTimer(hwnd, TIMER_RAM_TRIM);
            let _ = KillTimer(hwnd, TIMER_HOT_CORNERS);
            if let Some(mb) = &mut state.menu_bar {
                mb.release_top_appbar();
            }
            state.appbar.release();
            recovery::restore_taskbar_safely();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn toggle_keep_awake_action(state: &mut DockAppState) {
    let next = {
        let mut c = state.config.lock().unwrap();
        c.keep_awake_enabled = !c.keep_awake_enabled;
        c.keep_awake_enabled
    };
    let snap = state.config.lock().unwrap().clone();
    let _ = configuration::save_config(&snap);
    system_status::set_keep_awake(next);
    if let Some(mb) = &mut state.menu_bar {
        mb.set_focus_and_awake(state.focus_remaining_secs, next);
        if mb.is_visible() {
            mb.render(&state.active_monitor, &snap);
        }
    }
    if let Some(notif) = &state.notifications {
        let body = if next {
            "Screen will stay awake until turned off"
        } else {
            "Normal Windows sleep schedule restored"
        };
        notif.push(
            if next {
                "Caffeine Enabled"
            } else {
                "Caffeine Disabled"
            },
            body,
            NoticeKind::Info,
            None,
            &state.active_monitor,
            &snap,
        );
    }
}

fn toggle_focus_timer_action(hwnd: HWND, state: &mut DockAppState) {
    let cfg = state.config.lock().unwrap().clone();
    if state.focus_remaining_secs.is_some() {
        state.focus_remaining_secs = None;
        unsafe {
            let _ = KillTimer(hwnd, TIMER_FOCUS_TICK);
        }
        if let Some(notif) = &state.notifications {
            notif.push(
                "Focus Timer Stopped",
                "Session cancelled",
                NoticeKind::Info,
                None,
                &state.active_monitor,
                &cfg,
            );
        }
    } else {
        let secs = cfg.focus_timer_minutes.clamp(5, 90) * 60;
        state.focus_remaining_secs = Some(secs);
        unsafe {
            SetTimer(hwnd, TIMER_FOCUS_TICK, 1_000, None);
        }
        if let Some(notif) = &state.notifications {
            notif.push(
                "Focus Timer Started",
                format!("{} minutes — stay in the zone!", cfg.focus_timer_minutes),
                NoticeKind::Info,
                None,
                &state.active_monitor,
                &cfg,
            );
        }
    }
    if let Some(pop) = &state.popover {
        pop.set_focus_remaining(state.focus_remaining_secs);
    }
    crate::dock::renderer::set_focus_hide_badges(
        state.focus_remaining_secs.is_some() && cfg.focus_suppress_badges,
    );
    state.render_frame();
    if let Some(mb) = &mut state.menu_bar {
        mb.set_focus_and_awake(state.focus_remaining_secs, cfg.keep_awake_enabled);
        if mb.is_visible() {
            mb.render(&state.active_monitor, &cfg);
        }
    }
}

fn run_hot_corner(state: &mut DockAppState, action: HotCornerAction, cfg: &DockConfig) {
    match action {
        HotCornerAction::None => {}
        HotCornerAction::Launchpad => {
            if let Some(lp) = &state.launchpad {
                lp.toggle(&state.active_monitor, cfg);
            }
        }
        HotCornerAction::MissionControl => {
            if let Some(ex) = &state.expose {
                ex.toggle(&state.active_monitor, cfg, None);
            }
        }
        HotCornerAction::ShowDesktop => system_status::send_win_key(b'D'),
        HotCornerAction::Notifications => {
            if let Some(n) = &state.notifications {
                n.toggle_center(&state.active_monitor, cfg);
            }
        }
        HotCornerAction::Spotlight => {
            if let Some(pop) = &state.popover {
                pop.toggle(PopoverKind::Spotlight, 0, 0, &state.active_monitor, cfg);
            }
        }
        HotCornerAction::Scratchpad => {
            if let Some(sp) = &state.scratchpad {
                sp.toggle(&state.active_monitor, cfg);
            }
        }
        HotCornerAction::LockScreen => system_status::lock_workstation(),
    }
}

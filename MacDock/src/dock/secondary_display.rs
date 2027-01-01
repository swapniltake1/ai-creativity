use std::mem::size_of;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, PostMessageW,
    RegisterClassW, SetWindowLongPtrW, ShowWindow, GWLP_USERDATA, IDC_ARROW, SW_HIDE, SW_SHOWNA,
    WM_APP, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::animation::DockAnimator;
use crate::dock::interactions::DockInteractionState;
use crate::dock::magnification::{compute_layout, hit_test_icon, DockLayout};
use crate::dock::menu_bar::MacMenuBar;
use crate::dock::renderer::DockRenderer;
use crate::models::{DockConfig, DockItem, DockPosition, MonitorInfo, TaskbarMode};
use crate::windows::appbar::{DockAppBar, WM_MACDOCK_APPBAR_CALLBACK};
use crate::windows::system_status::SystemStatus;

pub const WM_MACDOCK_EXTRA_MOVE: u32 = WM_APP + 90;
pub const WM_MACDOCK_EXTRA_LEAVE: u32 = WM_APP + 91;
pub const WM_MACDOCK_EXTRA_CLICK: u32 = WM_APP + 92;
pub const WM_MACDOCK_EXTRA_RCLICK: u32 = WM_APP + 93;

const SEC_CLASS: PCWSTR = w!("MacDockSecondaryShelfWindow");

struct SecondaryMeta {
    primary_hwnd: HWND,
    index: usize,
    tracking_leave: bool,
}

/// Mirrored floating Dock attached to a secondary monitor
/// when `MonitorTarget::All` is enabled (Top Menu Bar stays on primary only).
pub struct ExtraDisplay {
    pub monitor: MonitorInfo,
    pub hwnd: HWND,
    pub renderer: DockRenderer,
    pub layout: DockLayout,
    pub animator: DockAnimator,
    pub interaction: DockInteractionState,
    pub appbar: DockAppBar,
    pub menu_bar: Option<MacMenuBar>,
    pub fullscreen_hidden: bool,
}

impl ExtraDisplay {
    pub fn new(
        primary_hwnd: HWND,
        index: usize,
        monitor: MonitorInfo,
        cfg: &DockConfig,
        items: &[DockItem],
    ) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(secondary_dock_wndproc),
                hInstance: hinst.into(),
                lpszClassName: SEC_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                SEC_CLASS,
                w!("MacDock Secondary"),
                WS_POPUP,
                monitor.bounds.left,
                monitor.bounds.bottom - 80,
                100,
                80,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            let meta = Box::new(SecondaryMeta {
                primary_hwnd,
                index,
                tracking_leave: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(meta) as isize);

            let renderer = DockRenderer::new().ok()?;
            let mut animator = DockAnimator::new();
            animator.ensure_count(items.len());
            animator.target_hide = if cfg.auto_hide { 1.0 } else { 0.0 };
            animator.hide_progress = animator.target_hide;

            let scale = monitor.scale_factor();
            let sw = monitor.bounds.width() as f32 / scale;
            let sh = monitor.bounds.height() as f32 / scale;
            let layout = compute_layout(
                items,
                cfg,
                animator.scales(),
                &vec![0.0; items.len()],
                sw,
                sh,
            );

            let appbar = DockAppBar::new(hwnd);

            let mut disp = Self {
                monitor,
                hwnd,
                renderer,
                layout,
                animator,
                interaction: DockInteractionState::new(),
                appbar,
                menu_bar: None,
                fullscreen_hidden: false,
            };
            disp.sync_bars_and_visibility(cfg, items, &SystemStatus::capture(), "Finder");
            Some(disp)
        }
    }

    pub fn set_index(&self, index: usize) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut SecondaryMeta;
            if !ptr.is_null() {
                (*ptr).index = index;
            }
        }
    }

    pub fn sync_bars_and_visibility(
        &mut self,
        cfg: &DockConfig,
        items: &[DockItem],
        status: &SystemStatus,
        active_app_name: &str,
    ) {
        let show_dock = cfg.visible && !self.fullscreen_hidden;
        unsafe {
            let _ = ShowWindow(self.hwnd, if show_dock { SW_SHOWNA } else { SW_HIDE });
        }

        // Keep the Top Menu Bar on the primary monitor only; mirror the floating Dock on secondary monitors.
        if let Some(mb) = &mut self.menu_bar {
            mb.sync_visibility(false, &self.monitor, cfg);
        }
        let _ = active_app_name;

        let wants_bottom_bar = show_dock
            && !cfg.auto_hide
            && cfg.taskbar_mode == TaskbarMode::HideNative
            && cfg.position == DockPosition::Bottom;

        let scale = self.monitor.scale_factor();
        let sw = self.monitor.bounds.width() as f32 / scale;
        let sh = self.monitor.bounds.height() as f32 / scale;
        self.animator.ensure_count(items.len());
        self.layout = compute_layout(
            items,
            cfg,
            self.animator.scales(),
            &vec![0.0; items.len()],
            sw,
            sh,
        );

        if wants_bottom_bar {
            let thickness_px = (self.layout.bar_height_dip * scale).ceil() as i32;
            if !self
                .appbar
                .is_flush_with(&self.monitor, cfg.position, thickness_px)
            {
                self.appbar
                    .reserve(&self.monitor, cfg.position, thickness_px);
            }
        } else {
            self.appbar.release();
        }

        self.render(cfg, items, status);
    }

    pub fn render(&mut self, cfg: &DockConfig, items: &[DockItem], status: &SystemStatus) {
        if !cfg.visible || self.fullscreen_hidden {
            return;
        }
        let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        let bounces = self.animator.bounces_for(&ids);
        let scale = self.monitor.scale_factor();
        let sw = self.monitor.bounds.width() as f32 / scale;
        let sh = self.monitor.bounds.height() as f32 / scale;
        self.animator.ensure_count(items.len());
        self.layout = compute_layout(items, cfg, self.animator.scales(), &bounces, sw, sh);

        let area = match cfg.taskbar_mode {
            TaskbarMode::Coexist => self.monitor.work_area,
            TaskbarMode::HideNative => self.monitor.bounds,
        };
        let surf_w = (self.layout.surface_width * scale).ceil() as i32;
        let surf_h = (self.layout.surface_height * scale).ceil() as i32;
        let margin_px = (cfg.screen_margin * scale) as i32;
        let shadow_inset_px = (22.0 * scale) as i32;
        let slide = ((self.layout.capsule_h + cfg.screen_margin + 4.0) * scale)
            * self.animator.hide_progress;

        let (win_x, win_y) = match cfg.position {
            DockPosition::Bottom => (
                area.left + (area.width() - surf_w) / 2,
                area.bottom - surf_h + shadow_inset_px - margin_px + slide as i32,
            ),
            DockPosition::Left => (
                area.left - (10.0 * scale) as i32 + margin_px - slide as i32,
                area.top + (area.height() - surf_h) / 2,
            ),
            DockPosition::Right => (
                area.right - surf_w + (10.0 * scale) as i32 - margin_px + slide as i32,
                area.top + (area.height() - surf_h) / 2,
            ),
        };

        self.renderer.render(
            self.hwnd,
            win_x,
            win_y,
            self.monitor.dpi_x,
            cfg,
            items,
            &self.layout,
            self.interaction.hovered_index,
            None,
            status,
        );
    }

    pub fn hit_icon(&self, px_dip: f32, py_dip: f32) -> Option<usize> {
        hit_test_icon(&self.layout, px_dip, py_dip)
    }

    pub fn release_appbars(&mut self) {
        self.appbar.release();
        if let Some(mb) = &mut self.menu_bar {
            mb.release_top_appbar();
        }
    }
}

impl Drop for ExtraDisplay {
    fn drop(&mut self) {
        self.release_appbars();
        self.menu_bar = None;
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut SecondaryMeta;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn secondary_dock_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SecondaryMeta;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let meta = &mut *ptr;

    match msg {
        WM_MOUSEMOVE => {
            if !meta.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    meta.tracking_leave = true;
                }
            }
            let _ = PostMessageW(
                meta.primary_hwnd,
                WM_MACDOCK_EXTRA_MOVE,
                WPARAM(meta.index),
                lparam,
            );
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            meta.tracking_leave = false;
            let _ = PostMessageW(
                meta.primary_hwnd,
                WM_MACDOCK_EXTRA_LEAVE,
                WPARAM(meta.index),
                LPARAM(0),
            );
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = PostMessageW(
                meta.primary_hwnd,
                WM_MACDOCK_EXTRA_CLICK,
                WPARAM(meta.index),
                lparam,
            );
            LRESULT(0)
        }
        WM_MACDOCK_APPBAR_CALLBACK => {
            let _ = PostMessageW(
                meta.primary_hwnd,
                WM_MACDOCK_APPBAR_CALLBACK,
                wparam,
                lparam,
            );
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let _ = PostMessageW(
                meta.primary_hwnd,
                WM_MACDOCK_EXTRA_RCLICK,
                WPARAM(meta.index),
                lparam,
            );
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

use std::mem::size_of;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use crate::models::{DockPosition, MonitorInfo};

pub const WM_MACDOCK_APPBAR_CALLBACK: u32 = WM_APP + 60;

/// Manages a real Win32 AppBar reservation so Windows 11 automatically positions
/// maximized windows cleanly outside the MacDock bar (zero overlap, zero blank gap).
pub struct DockAppBar {
    hwnd: HWND,
    registered: bool,
    last_edge: DockPosition,
    last_thickness_px: i32,
    last_rect: RECT,
}

impl DockAppBar {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            registered: false,
            last_edge: DockPosition::Bottom,
            last_thickness_px: 0,
            last_rect: RECT::default(),
        }
    }

    pub fn is_registered(&self) -> bool {
        self.registered
    }

    /// Registers the AppBar and reserves `thickness_px` along the configured screen edge.
    /// Returns the reserved physical strip rectangle on success.
    pub fn reserve(
        &mut self,
        monitor: &MonitorInfo,
        position: DockPosition,
        thickness_px: i32,
    ) -> Option<RECT> {
        let thickness = thickness_px.max(36);
        let u_edge = match position {
            DockPosition::Bottom => ABE_BOTTOM,
            DockPosition::Left => ABE_LEFT,
            DockPosition::Right => ABE_RIGHT,
        };

        unsafe {
            if !self.registered {
                let mut abd = APPBARDATA {
                    cbSize: size_of::<APPBARDATA>() as u32,
                    hWnd: self.hwnd,
                    uCallbackMessage: WM_MACDOCK_APPBAR_CALLBACK,
                    ..Default::default()
                };
                if SHAppBarMessage(ABM_NEW, &mut abd) == 0 {
                    tracing::warn!("SHAppBarMessage(ABM_NEW) returned 0");
                    return None;
                }
                self.registered = true;
            }

            let mut rc = RECT {
                left: monitor.bounds.left,
                top: monitor.bounds.top,
                right: monitor.bounds.right,
                bottom: monitor.bounds.bottom,
            };
            match position {
                DockPosition::Bottom => rc.top = rc.bottom - thickness,
                DockPosition::Left => rc.right = rc.left + thickness,
                DockPosition::Right => rc.left = rc.right - thickness,
            }

            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                uEdge: u_edge,
                rc,
                ..Default::default()
            };
            let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);

            // Always snap flush to the monitor's physical edge so an exiting/auto-hiding
            // Shell_TrayWnd or Shell_SecondaryTrayWnd can never push our AppBar inward
            // and create a blank gap above the Dock on external monitors.
            match position {
                DockPosition::Bottom => {
                    abd.rc.left = monitor.bounds.left;
                    abd.rc.right = monitor.bounds.right;
                    abd.rc.bottom = monitor.bounds.bottom;
                    abd.rc.top = abd.rc.bottom - thickness;
                }
                DockPosition::Left => {
                    abd.rc.top = monitor.bounds.top;
                    abd.rc.bottom = monitor.bounds.bottom;
                    abd.rc.left = monitor.bounds.left;
                    abd.rc.right = abd.rc.left + thickness;
                }
                DockPosition::Right => {
                    abd.rc.top = monitor.bounds.top;
                    abd.rc.bottom = monitor.bounds.bottom;
                    abd.rc.right = monitor.bounds.right;
                    abd.rc.left = abd.rc.right - thickness;
                }
            }
            let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);

            // Verify Windows kept our AppBar flush against the edge; if an exiting
            // Shell_SecondaryTrayWnd still stole the bottom 48px, retry once immediately.
            if position == DockPosition::Bottom && abd.rc.bottom != monitor.bounds.bottom {
                abd.rc.bottom = monitor.bounds.bottom;
                abd.rc.top = abd.rc.bottom - thickness;
                let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
            }

            self.last_edge = position;
            self.last_thickness_px = thickness;
            self.last_rect = abd.rc;
            tracing::info!(
                "AppBar reserved edge={:?} rect=({}, {})->({}, {})",
                position,
                abd.rc.left,
                abd.rc.top,
                abd.rc.right,
                abd.rc.bottom
            );
            Some(abd.rc)
        }
    }

    pub fn last_thickness_px(&self) -> i32 {
        self.last_thickness_px
    }

    pub fn last_rect(&self) -> RECT {
        self.last_rect
    }

    /// Re-snaps the AppBar if Windows or an exiting taskbar shifted it off the edge.
    pub fn is_flush_with(
        &self,
        monitor: &MonitorInfo,
        position: DockPosition,
        thickness_px: i32,
    ) -> bool {
        if !self.registered || self.last_thickness_px != thickness_px {
            return false;
        }
        match position {
            DockPosition::Bottom => {
                self.last_rect.bottom == monitor.bounds.bottom
                    && self.last_rect.top == monitor.bounds.bottom - thickness_px
            }
            DockPosition::Left => {
                self.last_rect.left == monitor.bounds.left
                    && self.last_rect.right == monitor.bounds.left + thickness_px
            }
            DockPosition::Right => {
                self.last_rect.right == monitor.bounds.right
                    && self.last_rect.left == monitor.bounds.right - thickness_px
            }
        }
    }

    /// Removes the AppBar reservation so Windows immediately reclaims the full screen.
    pub fn release(&mut self) {
        if !self.registered {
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
        self.registered = false;
        self.last_thickness_px = 0;
        self.last_rect = RECT::default();
        tracing::info!("AppBar reservation released");
    }
}

impl Drop for DockAppBar {
    fn drop(&mut self) {
        self.release();
    }
}

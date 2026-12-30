pub mod application;
pub mod dock_config;
pub mod window_info;

pub use application::{AppSource, DockItem, PinnedApp, RunningApp};
pub use dock_config::{
    AnimationSpeed, DockConfig, DockPosition, MonitorTarget, TaskbarMode, ThemeMode,
};
pub use window_info::{MonitorInfo, Rect, WindowInfo, WindowState};

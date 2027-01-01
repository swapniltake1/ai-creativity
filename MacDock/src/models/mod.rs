pub mod application;
pub mod dock_config;
pub mod window_info;

pub use application::{AppSource, DockItem, PinnedApp, RunningApp};
pub use dock_config::{
    AccentColor, AnimationSpeed, AppearanceProfile, CornerStyle, DockConfig, DockPosition,
    DotStyle, HotCornerAction, IconStyle, MonitorTarget, TaskbarMode, ThemeMode, WidgetStyle,
};
pub use window_info::{MonitorInfo, Rect, WindowInfo, WindowState};

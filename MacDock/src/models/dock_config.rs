use serde::{Deserialize, Serialize};

use super::application::PinnedApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DockPosition {
    #[default]
    Bottom,
    Left,
    Right,
}

impl DockPosition {
    pub fn label(self) -> &'static str {
        match self {
            DockPosition::Bottom => "Bottom",
            DockPosition::Left => "Left",
            DockPosition::Right => "Right",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Auto,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Auto => "Auto (System)",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarMode {
    /// Mode A: Keep native Windows taskbar visible alongside MacDock (safe default).
    #[default]
    Coexist,
    /// Mode B: Temporarily hide native Windows taskbar while MacDock runs.
    HideNative,
}

impl TaskbarMode {
    pub fn label(self) -> &'static str {
        match self {
            TaskbarMode::Coexist => "Mode A — Keep Windows Taskbar Visible",
            TaskbarMode::HideNative => "Mode B — Hide Windows Taskbar",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MonitorTarget {
    #[default]
    Primary,
    All,
    Index { index: usize },
    Device { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnimationSpeed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl AnimationSpeed {
    /// Returns spring stiffness multiplier.
    pub fn stiffness(self) -> f32 {
        match self {
            AnimationSpeed::Slow => 14.0,
            AnimationSpeed::Normal => 22.0,
            AnimationSpeed::Fast => 34.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AnimationSpeed::Slow => "Smooth",
            AnimationSpeed::Normal => "Balanced",
            AnimationSpeed::Fast => "Snappy",
        }
    }
}

/// Complete persisted MacDock configuration stored in `%APPDATA%\MacDock\config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    /// Schema version for future migrations.
    pub schema_version: u32,
    /// Edge where the Dock sits.
    pub position: DockPosition,
    /// Base (unmagnified) icon size in logical pixels (DIPs), range 32..=96.
    pub icon_size: f32,
    /// Whether hover magnification is enabled.
    pub magnification_enabled: bool,
    /// Magnification factor at the cursor peak (1.0 = off, 2.0 = 200%).
    pub magnification_intensity: f32,
    /// Animation speed preset.
    pub animation_speed: AnimationSpeed,
    /// Glass background opacity (0.15..=0.98).
    pub transparency: f32,
    /// Light / Dark / Auto system theme.
    pub theme: ThemeMode,
    /// Automatically hide the Dock when not hovered.
    pub auto_hide: bool,
    /// Whether the Dock is currently visible (toggleable via tray menu).
    pub visible: bool,
    /// Margin from screen edge in DIPs.
    pub screen_margin: f32,
    /// Click on the currently active app minimizes it (macOS/Windows toggle style).
    pub click_active_to_minimize: bool,
    /// Bounce icon gently on launch.
    pub bounce_on_launch: bool,
    /// Show running dot indicators under open applications.
    pub show_running_indicators: bool,
    /// Show unpinned running apps after the separator.
    pub show_running_apps: bool,
    /// Show Recycle Bin at the end of the Dock.
    pub show_recycle_bin: bool,
    /// Show recent Downloads Stack next to Recycle Bin.
    pub show_downloads_stack: bool,
    /// Automatically hide Dock and Menu Bar when a foreground app is full-screen.
    pub smart_fullscreen_hide: bool,
    /// Show live DWM window preview thumbnails when hovering open Dock apps.
    pub show_window_previews: bool,
    /// On secondary monitors, show only apps that have a window on that monitor.
    pub secondary_monitor_filter: bool,
    /// Show hover tooltips above icons.
    pub show_tooltips: bool,
    /// Taskbar integration mode (default: Mode A coexist).
    pub taskbar_mode: TaskbarMode,
    /// Show the macOS-style floating Status Pill (Wi-Fi, Volume, Battery, Clock) when in Mode B.
    pub show_status_tray: bool,
    /// Launch MacDock automatically when Windows starts (enabled by default).
    pub launch_at_startup: bool,
    /// Monitor placement target.
    pub monitor: MonitorTarget,
    /// User's pinned applications.
    pub pinned_apps: Vec<PinnedApp>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            position: DockPosition::Bottom,
            icon_size: 52.0,
            magnification_enabled: true,
            magnification_intensity: 1.55,
            animation_speed: AnimationSpeed::Normal,
            transparency: 0.62,
            theme: ThemeMode::Auto,
            auto_hide: false,
            visible: true,
            screen_margin: 8.0,
            click_active_to_minimize: true,
            bounce_on_launch: true,
            show_running_indicators: true,
            show_running_apps: true,
            show_recycle_bin: true,
            show_downloads_stack: true,
            smart_fullscreen_hide: true,
            show_window_previews: true,
            secondary_monitor_filter: false,
            show_tooltips: true,
            taskbar_mode: TaskbarMode::Coexist,
            show_status_tray: true,
            launch_at_startup: true,
            monitor: MonitorTarget::Primary,
            pinned_apps: Vec::new(),
        }
    }
}

impl DockConfig {
    /// Clamps numeric parameters into safe, visually clean bounds.
    pub fn sanitize(&mut self) {
        self.icon_size = self.icon_size.clamp(32.0, 96.0);
        self.magnification_intensity = self.magnification_intensity.clamp(1.0, 2.2);
        self.transparency = self.transparency.clamp(0.15, 0.98);
        self.screen_margin = self.screen_margin.clamp(0.0, 48.0);
    }
}

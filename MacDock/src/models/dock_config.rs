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
pub enum AccentColor {
    #[default]
    Blue,
    Purple,
    Pink,
    Orange,
    Green,
    Graphite,
}

impl AccentColor {
    pub fn all() -> &'static [AccentColor] {
        &[
            AccentColor::Blue,
            AccentColor::Purple,
            AccentColor::Pink,
            AccentColor::Orange,
            AccentColor::Green,
            AccentColor::Graphite,
        ]
    }

    pub fn rgb(self) -> (f32, f32, f32) {
        match self {
            AccentColor::Blue => (0.04, 0.52, 1.0),
            AccentColor::Purple => (0.62, 0.34, 0.96),
            AccentColor::Pink => (0.96, 0.32, 0.56),
            AccentColor::Orange => (0.98, 0.56, 0.14),
            AccentColor::Green => (0.18, 0.78, 0.42),
            AccentColor::Graphite => (0.48, 0.51, 0.58),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AccentColor::Blue => "Blue",
            AccentColor::Purple => "Purple",
            AccentColor::Pink => "Pink",
            AccentColor::Orange => "Orange",
            AccentColor::Green => "Green",
            AccentColor::Graphite => "Graphite",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DotStyle {
    #[default]
    Dot,
    Pill,
    Line,
    Glow,
}

impl DotStyle {
    pub fn label(self) -> &'static str {
        match self {
            DotStyle::Dot => "Dot",
            DotStyle::Pill => "Pill",
            DotStyle::Line => "Line",
            DotStyle::Glow => "Glow",
        }
    }

    pub fn next(self) -> Self {
        match self {
            DotStyle::Dot => DotStyle::Pill,
            DotStyle::Pill => DotStyle::Line,
            DotStyle::Line => DotStyle::Glow,
            DotStyle::Glow => DotStyle::Dot,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CornerStyle {
    #[default]
    Rounded,
    Sharp,
    Pill,
}

impl CornerStyle {
    pub fn label(self) -> &'static str {
        match self {
            CornerStyle::Rounded => "Rounded",
            CornerStyle::Sharp => "Sharp",
            CornerStyle::Pill => "Pill",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IconStyle {
    #[default]
    SquircleAll,
    SquircleBuiltIn,
    NativeOnly,
}

impl IconStyle {
    pub fn label(self) -> &'static str {
        match self {
            IconStyle::SquircleAll => "All macOS",
            IconStyle::SquircleBuiltIn => "Mixed",
            IconStyle::NativeOnly => "Native",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HotCornerAction {
    #[default]
    None,
    Launchpad,
    MissionControl,
    ShowDesktop,
    Notifications,
    Spotlight,
    Scratchpad,
    LockScreen,
}

impl HotCornerAction {
    pub fn label(self) -> &'static str {
        match self {
            HotCornerAction::None => "Off",
            HotCornerAction::Launchpad => "Launchpad",
            HotCornerAction::MissionControl => "Mission Control",
            HotCornerAction::ShowDesktop => "Show Desktop",
            HotCornerAction::Notifications => "Notifications",
            HotCornerAction::Spotlight => "Spotlight",
            HotCornerAction::Scratchpad => "Quick Notes",
            HotCornerAction::LockScreen => "Lock Screen",
        }
    }

    pub fn next(self) -> Self {
        match self {
            HotCornerAction::None => HotCornerAction::Launchpad,
            HotCornerAction::Launchpad => HotCornerAction::MissionControl,
            HotCornerAction::MissionControl => HotCornerAction::ShowDesktop,
            HotCornerAction::ShowDesktop => HotCornerAction::Notifications,
            HotCornerAction::Notifications => HotCornerAction::Spotlight,
            HotCornerAction::Spotlight => HotCornerAction::Scratchpad,
            HotCornerAction::Scratchpad => HotCornerAction::LockScreen,
            HotCornerAction::LockScreen => HotCornerAction::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceProfile {
    #[default]
    Custom,
    Minimal,
    Dark,
    Light,
    Professional,
    Transparent,
    Compact,
}

impl AppearanceProfile {
    pub fn presets() -> &'static [AppearanceProfile] {
        &[
            AppearanceProfile::Minimal,
            AppearanceProfile::Dark,
            AppearanceProfile::Light,
            AppearanceProfile::Professional,
            AppearanceProfile::Transparent,
            AppearanceProfile::Compact,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            AppearanceProfile::Custom => "Custom",
            AppearanceProfile::Minimal => "Minimal",
            AppearanceProfile::Dark => "Dark",
            AppearanceProfile::Light => "Light",
            AppearanceProfile::Professional => "Pro",
            AppearanceProfile::Transparent => "Glass",
            AppearanceProfile::Compact => "Compact",
        }
    }

    /// Applies this preset directly to canonical `DockConfig` fields (zero duplication).
    pub fn apply(self, cfg: &mut DockConfig) {
        match self {
            AppearanceProfile::Custom => {}
            AppearanceProfile::Minimal => {
                cfg.theme = ThemeMode::Auto;
                cfg.accent_color = AccentColor::Graphite;
                cfg.icon_size = 44.0;
                cfg.icon_spacing_scale = 0.9;
                cfg.transparency = 0.55;
                cfg.corner_style = CornerStyle::Rounded;
                cfg.dot_style = DotStyle::Dot;
                cfg.show_separators = false;
                cfg.show_desktop_widget = false;
                cfg.magnification_enabled = false;
            }
            AppearanceProfile::Dark => {
                cfg.theme = ThemeMode::Dark;
                cfg.accent_color = AccentColor::Blue;
                cfg.icon_size = 52.0;
                cfg.transparency = 0.72;
                cfg.menubar_opacity = 0.90;
                cfg.corner_style = CornerStyle::Rounded;
                cfg.dot_style = DotStyle::Glow;
                cfg.widget_opacity = 0.88;
            }
            AppearanceProfile::Light => {
                cfg.theme = ThemeMode::Light;
                cfg.accent_color = AccentColor::Blue;
                cfg.icon_size = 52.0;
                cfg.transparency = 0.78;
                cfg.menubar_opacity = 0.88;
                cfg.corner_style = CornerStyle::Rounded;
                cfg.dot_style = DotStyle::Dot;
                cfg.widget_opacity = 0.88;
            }
            AppearanceProfile::Professional => {
                cfg.theme = ThemeMode::Dark;
                cfg.accent_color = AccentColor::Graphite;
                cfg.icon_size = 48.0;
                cfg.icon_spacing_scale = 1.05;
                cfg.transparency = 0.86;
                cfg.corner_style = CornerStyle::Sharp;
                cfg.dot_style = DotStyle::Line;
                cfg.animation_speed = AnimationSpeed::Fast;
                cfg.show_separators = true;
                cfg.show_desktop_widget = true;
                cfg.widget_style = WidgetStyle::Compact;
            }
            AppearanceProfile::Transparent => {
                cfg.theme = ThemeMode::Auto;
                cfg.accent_color = AccentColor::Purple;
                cfg.transparency = 0.34;
                cfg.menubar_opacity = 0.52;
                cfg.widget_opacity = 0.56;
                cfg.corner_style = CornerStyle::Pill;
                cfg.dot_style = DotStyle::Glow;
                cfg.magnification_enabled = true;
                cfg.magnification_intensity = 1.65;
            }
            AppearanceProfile::Compact => {
                cfg.icon_size = 38.0;
                cfg.icon_spacing_scale = 0.75;
                cfg.screen_margin = 4.0;
                cfg.corner_style = CornerStyle::Rounded;
                cfg.dot_style = DotStyle::Pill;
                cfg.magnification_enabled = true;
                cfg.magnification_intensity = 1.45;
                cfg.widget_style = WidgetStyle::Minimal;
            }
        }
        cfg.appearance_profile = self;
        cfg.sanitize();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WidgetStyle {
    #[default]
    Full,
    Compact,
    Minimal,
}

impl WidgetStyle {
    pub fn label(self) -> &'static str {
        match self {
            WidgetStyle::Full => "Full",
            WidgetStyle::Compact => "Compact",
            WidgetStyle::Minimal => "Minimal",
        }
    }
    pub fn next(self) -> Self {
        match self {
            WidgetStyle::Full => WidgetStyle::Compact,
            WidgetStyle::Compact => WidgetStyle::Minimal,
            WidgetStyle::Minimal => WidgetStyle::Full,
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
    Index {
        index: usize,
    },
    Device {
        name: String,
    },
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
    /// Spacing scale multiplier between Dock icons (0.6..=1.8).
    pub icon_spacing_scale: f32,
    /// Whether hover magnification is enabled.
    pub magnification_enabled: bool,
    /// Magnification factor at the cursor peak (1.0 = off, 2.2 = 220%).
    pub magnification_intensity: f32,
    /// Animation speed preset.
    pub animation_speed: AnimationSpeed,
    /// Glass background opacity (0.15..=0.98).
    pub transparency: f32,
    /// Light / Dark / Auto system theme.
    pub theme: ThemeMode,
    /// Global UI accent color across Dock, Menu Bar, Control Center, Alerts, and Settings.
    pub accent_color: AccentColor,
    /// Capsule corner geometry style.
    pub corner_style: CornerStyle,
    /// Running indicator style under open Dock apps.
    pub dot_style: DotStyle,
    /// Icon appearance style (all macOS squircles, built-ins only, or raw native Windows).
    pub icon_style: IconStyle,
    /// Show hairline dividers between pinned apps, running apps, and stacks/trash.
    pub show_separators: bool,
    /// Show red multi-window count badges on Dock icons with >1 window.
    pub show_window_count_badge: bool,
    /// Automatically hide the Dock when not hovered.
    pub auto_hide: bool,
    /// Whether the Dock is currently visible (toggleable via tray menu).
    pub visible: bool,
    /// Margin from screen edge in DIPs.
    pub screen_margin: f32,
    /// Click on the currently active app minimizes it (macOS/Windows toggle style).
    pub click_active_to_minimize: bool,
    /// Mouse-wheel scrolling over a multi-window Dock icon cycles through its windows.
    pub scroll_wheel_cycles_windows: bool,
    /// Mouse-wheel scrolling over the Top Menu Bar or empty Dock space adjusts system volume.
    pub scroll_wheel_volume: bool,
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
    /// Show the Top Menu Bar (Status Bar) on the primary monitor.
    /// When hidden (`false`), a compact Wi-Fi + Battery + Time pill appears on the bottom-right next to the Dock.
    pub show_menu_bar: bool,
    /// Top Menu Bar customization options (primary display only).
    pub show_menubar_menus: bool,
    pub show_cpu_ram_in_menubar: bool,
    pub show_menubar_wifi: bool,
    pub show_menubar_battery: bool,
    pub show_menubar_spotlight: bool,
    pub show_menubar_bell: bool,
    pub clock_format_24h: bool,
    pub show_clock_seconds: bool,
    pub show_clock_date: bool,
    pub menubar_opacity: f32,
    /// Automatic Notification banners & per-source filters.
    pub auto_notifications_enabled: bool,
    pub notify_wifi: bool,
    pub notify_battery: bool,
    pub notify_audio: bool,
    pub notify_displays: bool,
    pub notify_downloads: bool,
    pub notification_duration_secs: u32,
    /// Power & productivity tools.
    pub keep_awake_enabled: bool,
    pub focus_timer_minutes: u32,
    pub auto_trim_ram: bool,
    /// Screen Hot Corners (opt-in).
    pub hot_corners_enabled: bool,
    pub hot_corner_tl: HotCornerAction,
    pub hot_corner_tr: HotCornerAction,
    pub hot_corner_bl: HotCornerAction,
    pub hot_corner_br: HotCornerAction,
    /// Draggable macOS-style Desktop Widget settings.
    pub show_desktop_widget: bool,
    pub widget_style: WidgetStyle,
    pub widget_always_on_top: bool,
    pub widget_opacity: f32,
    pub widget_x: Option<i32>,
    pub widget_y: Option<i32>,
    /// Active appearance profile preset (reuses canonical fields above).
    pub appearance_profile: AppearanceProfile,
    /// Focus Mode: hide Dock multi-window red badges while Focus Timer is active.
    pub focus_suppress_badges: bool,
    /// Hot Corner dwell delay (ms) to prevent accidental corner triggers.
    pub hot_corner_delay_ms: u32,
    /// Local-only Clipboard Manager settings (zero network, disabled when off).
    pub clipboard_history_enabled: bool,
    pub clipboard_max_entries: usize,
    pub clipboard_skip_sensitive: bool,
    pub clipboard_clear_on_exit: bool,
    /// User's pinned applications.
    pub pinned_apps: Vec<PinnedApp>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            schema_version: 4,
            position: DockPosition::Bottom,
            icon_size: 52.0,
            icon_spacing_scale: 1.0,
            magnification_enabled: true,
            magnification_intensity: 1.55,
            animation_speed: AnimationSpeed::Normal,
            transparency: 0.62,
            theme: ThemeMode::Auto,
            accent_color: AccentColor::Blue,
            corner_style: CornerStyle::Rounded,
            dot_style: DotStyle::Dot,
            icon_style: IconStyle::SquircleAll,
            show_separators: true,
            show_window_count_badge: true,
            auto_hide: false,
            visible: true,
            screen_margin: 8.0,
            click_active_to_minimize: true,
            scroll_wheel_cycles_windows: true,
            scroll_wheel_volume: true,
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
            show_menu_bar: true,
            show_menubar_menus: true,
            show_cpu_ram_in_menubar: false,
            show_menubar_wifi: true,
            show_menubar_battery: true,
            show_menubar_spotlight: true,
            show_menubar_bell: true,
            clock_format_24h: false,
            show_clock_seconds: false,
            show_clock_date: true,
            menubar_opacity: 0.86,
            auto_notifications_enabled: true,
            notify_wifi: true,
            notify_battery: true,
            notify_audio: true,
            notify_displays: true,
            notify_downloads: true,
            notification_duration_secs: 4,
            keep_awake_enabled: false,
            focus_timer_minutes: 25,
            auto_trim_ram: true,
            hot_corners_enabled: false,
            hot_corner_tl: HotCornerAction::MissionControl,
            hot_corner_tr: HotCornerAction::Notifications,
            hot_corner_bl: HotCornerAction::Launchpad,
            hot_corner_br: HotCornerAction::ShowDesktop,
            show_desktop_widget: true,
            widget_style: WidgetStyle::Full,
            widget_always_on_top: false,
            widget_opacity: 0.82,
            widget_x: None,
            widget_y: None,
            appearance_profile: AppearanceProfile::Custom,
            focus_suppress_badges: true,
            hot_corner_delay_ms: 250,
            clipboard_history_enabled: true,
            clipboard_max_entries: 30,
            clipboard_skip_sensitive: true,
            clipboard_clear_on_exit: false,
            pinned_apps: Vec::new(),
        }
    }
}

impl DockConfig {
    /// Clamps numeric parameters into safe, visually clean bounds.
    pub fn sanitize(&mut self) {
        self.icon_size = self.icon_size.clamp(32.0, 96.0);
        self.icon_spacing_scale = self.icon_spacing_scale.clamp(0.6, 1.8);
        self.magnification_intensity = self.magnification_intensity.clamp(1.0, 2.2);
        self.transparency = self.transparency.clamp(0.15, 0.98);
        self.screen_margin = self.screen_margin.clamp(0.0, 48.0);
        self.menubar_opacity = self.menubar_opacity.clamp(0.35, 0.98);
        self.widget_opacity = self.widget_opacity.clamp(0.35, 0.96);
        self.notification_duration_secs = self.notification_duration_secs.clamp(2, 10);
        self.focus_timer_minutes = self.focus_timer_minutes.clamp(5, 90);
        self.hot_corner_delay_ms = self.hot_corner_delay_ms.clamp(0, 1500);
        self.clipboard_max_entries = self.clipboard_max_entries.clamp(5, 100);
    }
}

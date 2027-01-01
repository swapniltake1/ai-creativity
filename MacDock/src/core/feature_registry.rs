//! Centralized Feature Registry — single source of truth for MacDock 4.0
//! feature ownership, responsibility boundaries, and shortcuts.
//!
//! Design rule: Every user-facing capability has exactly ONE canonical owner
//! module and ONE canonical Settings section (no duplicate implementations).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureId {
    Dock,
    TopMenuBar,
    StatusPill,
    ControlCenter,
    SystemMonitor,
    Spotlight,
    Launchpad,
    MissionControl,
    DownloadsStack,
    NotificationCenter,
    DesktopWidget,
    QuickNotes,
    ClipboardManager,
    QuickLook,
    VolumeMixer,
    FocusMode,
    HotCorners,
    AppearanceProfiles,
    WindowTiling,
    TaskbarRecovery,
    Settings,
}

#[derive(Debug, Clone, Copy)]
pub struct FeatureDescriptor {
    pub id: FeatureId,
    pub name: &'static str,
    pub owner_module: &'static str,
    pub responsibility: &'static str,
    pub settings_tab: &'static str,
    pub shortcut: Option<&'static str>,
}

/// Canonical registry of all MacDock 4.0 features and their single owning module.
pub const FEATURE_REGISTRY: &[FeatureDescriptor] = &[
    FeatureDescriptor {
        id: FeatureId::Dock,
        name: "Dock",
        owner_module: "dock::renderer",
        responsibility: "Pinned apps, running apps, magnification, drag-reorder, launch & cycle",
        settings_tab: "Appearance",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::TopMenuBar,
        name: "Top Menu Bar",
        owner_module: "dock::menu_bar",
        responsibility: "App menus, status icons, clock, and hideable primary-display bar",
        settings_tab: "Menu Bar",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::StatusPill,
        name: "Bottom-Right Status Pill",
        owner_module: "dock::status_tray",
        responsibility: "Compact Wi-Fi, Battery, and Time fallback when Top Menu Bar is hidden",
        settings_tab: "Menu Bar",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::ControlCenter,
        name: "Control Center",
        owner_module: "dock::control_center",
        responsibility: "Quick controls (Wi-Fi, brightness, volume, media, DND, awake, theme)",
        settings_tab: "Menu Bar",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::SystemMonitor,
        name: "System Info Service",
        owner_module: "services::system_info",
        responsibility: "Single shared snapshot for CPU, RAM, Battery, Wi-Fi, Disk, Uptime",
        settings_tab: "About & Reset",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::Spotlight,
        name: "Spotlight",
        owner_module: "dock::control_center",
        responsibility: "Universal search: apps, windows, files, math, notes, clipboard, web",
        settings_tab: "General",
        shortcut: Some("Alt+Space"),
    },
    FeatureDescriptor {
        id: FeatureId::Launchpad,
        name: "Launchpad",
        owner_module: "dock::launchpad",
        responsibility: "All-apps paginated icon grid with real extracted icons and filtering",
        settings_tab: "General",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::MissionControl,
        name: "Mission Control / Exposé",
        owner_module: "dock::expose",
        responsibility: "Live DWM thumbnail overview of all open windows and per-app switcher",
        settings_tab: "General",
        shortcut: Some("Ctrl+Alt+W"),
    },
    FeatureDescriptor {
        id: FeatureId::DownloadsStack,
        name: "Downloads Stack",
        owner_module: "dock::downloads_stack",
        responsibility: "Recent downloads popover next to Recycle Bin",
        settings_tab: "General",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::NotificationCenter,
        name: "Notification Center",
        owner_module: "dock::notifications",
        responsibility: "Automatic MacDock toast banners, history drawer, and DND sync",
        settings_tab: "Alerts & Corners",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::DesktopWidget,
        name: "Desktop Widget",
        owner_module: "dock::desktop_widget",
        responsibility:
            "Draggable desktop clock, mini calendar, battery/network bar, quick actions",
        settings_tab: "Desktop Widget",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::QuickNotes,
        name: "Quick Notes",
        owner_module: "dock::scratchpad",
        responsibility: "Floating autosaved plain-text notes with rolling .bak backup",
        settings_tab: "General",
        shortcut: Some("Ctrl+Alt+S"),
    },
    FeatureDescriptor {
        id: FeatureId::ClipboardManager,
        name: "Clipboard Manager",
        owner_module: "services::clipboard_manager",
        responsibility:
            "Local-only text clipboard history with pin, search, pause, sensitive filter",
        settings_tab: "Alerts & Corners",
        shortcut: Some("Alt+Space (type clip:)"),
    },
    FeatureDescriptor {
        id: FeatureId::QuickLook,
        name: "Quick Look Preview",
        owner_module: "dock::quick_look",
        responsibility: "Native WIC image & text/code file preview from Spotlight (F3 / Ctrl+P)",
        settings_tab: "General",
        shortcut: Some("F3 / Ctrl+P (in Spotlight)"),
    },
    FeatureDescriptor {
        id: FeatureId::VolumeMixer,
        name: "Per-App Volume Mixer",
        owner_module: "windows::audio_mixer",
        responsibility: "Live Core Audio per-application volume sliders & mute toggles",
        settings_tab: "Menu Bar",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::FocusMode,
        name: "Focus Mode",
        owner_module: "core::application",
        responsibility: "Pomodoro timer, MacDock DND banner silencing, optional badge hiding",
        settings_tab: "Menu Bar",
        shortcut: Some("Ctrl+Alt+F"),
    },
    FeatureDescriptor {
        id: FeatureId::HotCorners,
        name: "Hot Corners",
        owner_module: "core::application",
        responsibility: "4 customizable screen corners with configurable dwell activation delay",
        settings_tab: "Alerts & Corners",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::AppearanceProfiles,
        name: "Appearance Profiles",
        owner_module: "models::dock_config",
        responsibility: "One-click appearance presets reusing canonical DockConfig fields",
        settings_tab: "Appearance",
        shortcut: None,
    },
    FeatureDescriptor {
        id: FeatureId::WindowTiling,
        name: "Window Tiling & Pin-on-Top",
        owner_module: "windows::window_manager",
        responsibility: "Snap left/right/center/next monitor and toggle Always-on-Top window pin",
        settings_tab: "Displays",
        shortcut: Some("Ctrl+Alt+Arrows/C/N/P"),
    },
    FeatureDescriptor {
        id: FeatureId::TaskbarRecovery,
        name: "Taskbar Protection & Recovery",
        owner_module: "services::recovery",
        responsibility: "Atomic recovery markers, panic hook, verified IsWindowVisible restore",
        settings_tab: "Taskbar & Hide",
        shortcut: Some("Ctrl+Alt+R"),
    },
    FeatureDescriptor {
        id: FeatureId::Settings,
        name: "Settings",
        owner_module: "ui::settings_window",
        responsibility: "Single canonical configuration UI with live apply & JSON backup/import",
        settings_tab: "All Tabs",
        shortcut: None,
    },
];

/// Looks up the canonical descriptor for a feature.
pub fn lookup(id: FeatureId) -> Option<&'static FeatureDescriptor> {
    FEATURE_REGISTRY.iter().find(|f| f.id == id)
}

/// Validates that no two registered features share the same `FeatureId`.
pub fn has_unique_ids() -> bool {
    let mut seen = std::collections::HashSet::new();
    FEATURE_REGISTRY.iter().all(|f| seen.insert(f.id as u8))
}

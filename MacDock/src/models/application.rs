use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::window_info::WindowInfo;

/// Describes whether an item is pinned by the user, dynamically shown because
/// it is running, or a built-in utility item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppSource {
    Pinned,
    Running,
    Special,
}

/// Persisted pinned application entry in `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedApp {
    /// Stable identifier (normalized executable path, URI, or special id).
    pub id: String,
    /// Human-readable display name shown in tooltips and context menus.
    pub name: String,
    /// Executable path, `.lnk` path, or shell URI (`ms-settings:`, etc.).
    pub target: String,
    /// Optional command-line arguments.
    #[serde(default)]
    pub arguments: String,
    /// Optional custom icon path (`.exe`, `.ico`, `.dll`, or `.png`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
    /// Optional index inside an icon container.
    #[serde(default)]
    pub icon_index: i32,
}

impl PinnedApp {
    pub fn new(name: impl Into<String>, target: impl Into<String>) -> Self {
        let target_str = target.into();
        let id = normalize_app_id(&target_str);
        Self {
            id,
            name: name.into(),
            target: target_str,
            arguments: String::new(),
            icon_path: None,
            icon_index: 0,
        }
    }

    pub fn with_args(mut self, args: impl Into<String>) -> Self {
        self.arguments = args.into();
        self
    }

    pub fn with_icon(mut self, icon_path: impl Into<String>, icon_index: i32) -> Self {
        self.icon_path = Some(icon_path.into());
        self.icon_index = icon_index;
        self
    }
}

/// Runtime representation of a running desktop application grouped by executable/identity.
#[derive(Debug, Clone)]
pub struct RunningApp {
    /// Normalized grouping key (usually lowercase exe path).
    pub id: String,
    /// Display name derived from version info, exe stem, or active window title.
    pub name: String,
    /// Full executable path when available.
    pub exe_path: PathBuf,
    /// All top-level task windows belonging to this application (Z-order preserved).
    pub windows: Vec<WindowInfo>,
    /// Whether any window owned by this app is currently the foreground window.
    pub is_active: bool,
    /// Primary process id (from the most recently active window).
    pub primary_pid: u32,
}

impl RunningApp {
    pub fn primary_window(&self) -> Option<&WindowInfo> {
        self.windows
            .iter()
            .find(|w| w.is_foreground)
            .or_else(|| self.windows.first())
    }
}

/// Unified item displayed inside the MacDock shelf.
#[derive(Debug, Clone)]
pub struct DockItem {
    /// Normalized unique key used for icon caching, animations, and deduplication.
    pub id: String,
    /// Tooltip / accessible name.
    pub name: String,
    /// Target executable path or shell URI for launching.
    pub target: String,
    /// Optional arguments when launching.
    pub arguments: String,
    /// Optional custom icon override.
    pub icon_path: Option<String>,
    /// Icon index if icon_path is an exe/dll/ico container.
    pub icon_index: i32,
    /// Item origin.
    pub source: AppSource,
    /// Open windows associated with this item (empty if pinned & not running).
    pub windows: Vec<WindowInfo>,
    /// Whether this item currently owns the foreground window.
    pub is_active: bool,
    /// Whether the app is currently running (has >= 1 window).
    pub is_running: bool,
    /// Whether the app is pinned.
    pub is_pinned: bool,
    /// If true, this is the Recycle Bin special item (placed after the second divider).
    pub is_trash: bool,
    /// If true, this is the Downloads Stack special item (next to Recycle Bin).
    pub is_downloads: bool,
}

impl DockItem {
    pub fn primary_hwnd(&self) -> Option<isize> {
        self.windows
            .iter()
            .find(|w| w.is_foreground)
            .or_else(|| self.windows.first())
            .map(|w| w.hwnd)
    }

    pub fn from_pinned(p: &PinnedApp) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            target: p.target.clone(),
            arguments: p.arguments.clone(),
            icon_path: p.icon_path.clone(),
            icon_index: p.icon_index,
            source: AppSource::Pinned,
            windows: Vec::new(),
            is_active: false,
            is_running: false,
            is_pinned: true,
            is_trash: false,
            is_downloads: false,
        }
    }

    pub fn from_running(r: &RunningApp) -> Self {
        let target = r.exe_path.to_string_lossy().to_string();
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            target,
            arguments: String::new(),
            icon_path: None,
            icon_index: 0,
            source: AppSource::Running,
            windows: r.windows.clone(),
            is_active: r.is_active,
            is_running: !r.windows.is_empty(),
            is_pinned: false,
            is_trash: false,
            is_downloads: false,
        }
    }

    pub fn trash() -> Self {
        Self {
            id: "__macdock_trash__".to_string(),
            name: "Recycle Bin".to_string(),
            target: "shell:RecycleBinFolder".to_string(),
            arguments: String::new(),
            icon_path: None,
            icon_index: 0,
            source: AppSource::Special,
            windows: Vec::new(),
            is_active: false,
            is_running: false,
            is_pinned: false,
            is_trash: true,
            is_downloads: false,
        }
    }

    pub fn downloads() -> Self {
        Self {
            id: "__macdock_downloads__".to_string(),
            name: "Downloads".to_string(),
            target: "macdock:downloads".to_string(),
            arguments: String::new(),
            icon_path: None,
            icon_index: 0,
            source: AppSource::Special,
            windows: Vec::new(),
            is_active: false,
            is_running: false,
            is_pinned: false,
            is_trash: false,
            is_downloads: true,
        }
    }

    pub fn launchpad() -> Self {
        Self {
            id: "__macdock_launchpad__".to_string(),
            name: "Launchpad".to_string(),
            target: "macdock:launchpad".to_string(),
            arguments: String::new(),
            icon_path: None,
            icon_index: 0,
            source: AppSource::Pinned,
            windows: Vec::new(),
            is_active: false,
            is_running: false,
            is_pinned: true,
            is_trash: false,
            is_downloads: false,
        }
    }
}

/// Normalizes an executable path or shell URI into a stable case-insensitive identifier.
pub fn normalize_app_id(target: &str) -> String {
    let trimmed = target.trim().trim_matches('"');
    let replaced = trimmed.replace('/', "\\").to_ascii_lowercase();
    // Canonicalize explorer aliases so pinned File Explorer matches running explorer.exe.
    if replaced == "explorer" || replaced == "c:\\windows\\explorer.exe" {
        return "c:\\windows\\explorer.exe".to_string();
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths_consistently() {
        assert_eq!(
            normalize_app_id("\"C:/Windows/Explorer.EXE\""),
            "c:\\windows\\explorer.exe"
        );
        assert_eq!(normalize_app_id("explorer"), "c:\\windows\\explorer.exe");
    }
}

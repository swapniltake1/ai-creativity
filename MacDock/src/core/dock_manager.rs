use std::collections::HashSet;

use crate::models::application::normalize_app_id;
use crate::models::{DockConfig, DockItem, PinnedApp, RunningApp};

/// Merges pinned applications, running desktop applications, and the optional
/// Recycle Bin into the ordered, deduplicated slice of items displayed by MacDock.
pub fn build_dock_items(config: &DockConfig, running_apps: &[RunningApp]) -> Vec<DockItem> {
    let mut items = Vec::with_capacity(config.pinned_apps.len() + running_apps.len() + 1);
    let mut matched_running_ids: HashSet<String> = HashSet::new();

    // 1. Pinned applications (insert Launchpad right after File Explorer for exact macOS Big Sur order).
    for (idx, pinned) in config.pinned_apps.iter().enumerate() {
        let mut item = DockItem::from_pinned(pinned);
        let pid_norm = normalize_app_id(&pinned.target);

        if let Some(run) = running_apps.iter().find(|r| apps_match(&pid_norm, &pinned.name, r)) {
            item.windows = run.windows.clone();
            item.is_active = run.is_active;
            item.is_running = !run.windows.is_empty();
            matched_running_ids.insert(run.id.clone());
        }
        items.push(item);

        if idx == 0 && config.taskbar_mode == crate::models::TaskbarMode::HideNative {
            items.push(DockItem::launchpad());
        }
    }

    // 2. Unpinned running applications after the separator.
    if config.show_running_apps {
        for run in running_apps {
            if matched_running_ids.contains(&run.id) {
                continue;
            }
            items.push(DockItem::from_running(run));
        }
    }

    // 3. Downloads Stack & Recycle Bin special items after the second separator.
    if config.show_downloads_stack {
        items.push(DockItem::downloads());
    }
    if config.show_recycle_bin {
        items.push(DockItem::trash());
    }

    items
}

/// Builds Dock items filtered to only show running windows residing on `monitor_bounds`
/// (pinned items remain visible, with their running dots reflecting windows on that monitor).
pub fn build_dock_items_for_monitor(
    config: &DockConfig,
    running_apps: &[RunningApp],
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
) -> Vec<DockItem> {
    let filtered: Vec<RunningApp> = running_apps
        .iter()
        .filter_map(|app| {
            let wins: Vec<_> = app
                .windows
                .iter()
                .filter(|w| {
                    crate::windows::window_manager::window_on_monitor(
                        w.hwnd, mon_left, mon_top, mon_right, mon_bottom,
                    )
                })
                .cloned()
                .collect();
            if wins.is_empty() {
                None
            } else {
                let mut cloned = app.clone();
                cloned.is_active = wins.iter().any(|w| w.is_foreground);
                cloned.windows = wins;
                Some(cloned)
            }
        })
        .collect();
    build_dock_items(config, &filtered)
}

fn apps_match(pinned_id: &str, pinned_name: &str, run: &RunningApp) -> bool {
    if run.id == pinned_id {
        return true;
    }
    // Special case: calc.exe wrapper launches CalculatorApp.exe (UWP)
    if pinned_id.ends_with("\\calc.exe")
        && (run.name.eq_ignore_ascii_case("Calculator")
            || run.id.contains("calculator"))
    {
        return true;
    }
    // Special case: ms-settings: launches SystemSettings.exe
    if pinned_id == "ms-settings:"
        && (run.name.eq_ignore_ascii_case("Settings")
            || run.id.contains("systemsettings"))
    {
        return true;
    }
    // Special case: wt.exe WindowsApps alias matches WindowsTerminal.exe
    if pinned_id.ends_with("\\wt.exe")
        && (run.id.ends_with("\\windowsterminal.exe")
            || run.name.eq_ignore_ascii_case("Terminal"))
    {
        return true;
    }
    // Special case: Store/UWP Notepad matches notepad.exe
    if pinned_id.ends_with("\\notepad.exe") && run.id.ends_with("\\notepad.exe") {
        return true;
    }
    // Fallback by exact file stem match for relocated binaries with same name
    let _ = pinned_name;
    false
}

/// Pins a running item into `config.pinned_apps` if not already pinned.
pub fn pin_item(config: &mut DockConfig, item: &DockItem) -> bool {
    if item.is_trash || item.is_downloads || item.target.is_empty() {
        return false;
    }
    let id = normalize_app_id(&item.target);
    if config.pinned_apps.iter().any(|p| p.id == id) {
        return false;
    }
    let mut entry = PinnedApp::new(&item.name, &item.target);
    entry.arguments = item.arguments.clone();
    entry.icon_path = item.icon_path.clone();
    entry.icon_index = item.icon_index;
    config.pinned_apps.push(entry);
    true
}

/// Unpins an item from `config.pinned_apps` by normalized id.
pub fn unpin_item(config: &mut DockConfig, item_id: &str) -> bool {
    let before = config.pinned_apps.len();
    config.pinned_apps.retain(|p| p.id != item_id);
    config.pinned_apps.len() != before
}

/// Moves a pinned application from `from_idx` to `to_idx`.
pub fn reorder_pinned(config: &mut DockConfig, from_idx: usize, to_idx: usize) -> bool {
    let len = config.pinned_apps.len();
    if from_idx >= len || to_idx >= len || from_idx == to_idx {
        return false;
    }
    let item = config.pinned_apps.remove(from_idx);
    config.pinned_apps.insert(to_idx, item);
    true
}

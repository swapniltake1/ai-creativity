use macdock::core::application::SingleInstanceGuard;
use macdock::core::startup::discover_default_pinned_apps;
use macdock::windows::icon_extractor::IconExtractor;
use macdock::windows::{display_manager, taskbar, window_manager};

#[test]
fn detects_at_least_one_monitor_with_valid_dpi() {
    let monitors = display_manager::enumerate_monitors();
    assert!(
        !monitors.is_empty(),
        "Windows must report at least 1 monitor"
    );
    let primary = monitors.iter().find(|m| m.is_primary);
    assert!(primary.is_some(), "Primary monitor must be flagged");
    let p = primary.unwrap();
    assert!(p.bounds.width() >= 640 && p.bounds.height() >= 480);
    assert!(p.dpi_x >= 96 && p.dpi_x <= 480);
}

#[test]
fn enumerates_running_windows_and_groups_cleanly() {
    let apps = window_manager::enumerate_running_apps();
    // Ensure no duplicate normalized ids exist after grouping.
    let mut ids = std::collections::HashSet::new();
    for app in &apps {
        assert!(
            ids.insert(app.id.clone()),
            "Duplicate app id found: {}",
            app.id
        );
    }
}

#[test]
fn extracts_explorer_icon_pixels() {
    let mut extractor = IconExtractor::new();
    let icon = extractor.get_icon(
        "c:\\windows\\explorer.exe",
        r"C:\Windows\explorer.exe",
        None,
        0,
        None,
    );
    assert!(icon.is_some(), "Should extract File Explorer icon");
    let img = icon.unwrap();
    assert!(img.width >= 32 && img.height >= 32);
    assert_eq!(
        img.bgra_premultiplied.len(),
        (img.width * img.height * 4) as usize
    );
}

#[test]
fn discovers_installed_default_apps() {
    let apps = discover_default_pinned_apps();
    assert!(!apps.is_empty(), "Should discover at least File Explorer");
    assert!(apps.iter().any(|a| a.name == "File Explorer"));
}

#[test]
fn locates_native_windows_taskbar() {
    let bars = taskbar::find_all_taskbars();
    // On an interactive desktop session, Shell_TrayWnd exists; verify we can inspect visibility without changing it.
    let _visible = taskbar::is_native_taskbar_visible();
    let _count = bars.len();
}

#[test]
fn single_instance_mutex_blocks_duplicate() {
    let g1 = SingleInstanceGuard::acquire();
    assert!(g1.is_ok(), "First instance guard should acquire mutex");
    let g2 = SingleInstanceGuard::acquire();
    assert!(g2.is_err(), "Second instance guard must be rejected");
    drop(g1);
    let g3 = SingleInstanceGuard::acquire();
    assert!(g3.is_ok(), "After drop, mutex must be acquirable again");
}

#[test]
fn captures_live_system_status_safely() {
    let status = macdock::windows::system_status::SystemStatus::capture();
    assert!(!status.time_text.is_empty(), "Clock time must be populated");
    assert!(!status.date_text.is_empty(), "Clock date must be populated");
    assert!(status.wifi_signal <= 100);
    if let Some(pct) = status.battery_percent {
        assert!(pct <= 100);
    }
    if let Some(vol) = status.volume_percent {
        assert!(vol <= 100);
    }
}

#[test]
fn calendar_math_matches_known_dates() {
    assert_eq!(macdock::windows::system_status::days_in_month(2024, 2), 29);
    assert_eq!(macdock::windows::system_status::days_in_month(2026, 2), 28);
    // 2026-12-30 is Wednesday (3)
    assert_eq!(
        macdock::windows::system_status::day_of_week(2026, 12, 30),
        3
    );
}

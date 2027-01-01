use macdock::core::dock_manager::{build_dock_items, pin_item, reorder_pinned, unpin_item};
use macdock::dock::animation::DockAnimator;
use macdock::dock::magnification::{compute_layout, compute_target_scales, hit_test_icon};
use macdock::models::{
    AnimationSpeed, AppSource, DockConfig, DockItem, DockPosition, PinnedApp, RunningApp,
    WindowInfo, WindowState,
};
use macdock::services::configuration::{load_config_from, save_config_to};
use std::path::PathBuf;

fn sample_window(hwnd: isize, exe: &str, title: &str, fg: bool) -> WindowInfo {
    WindowInfo {
        hwnd,
        pid: 1000 + hwnd as u32,
        title: title.to_string(),
        class_name: "TestClass".to_string(),
        exe_path: exe.to_string(),
        state: WindowState::Normal,
        is_foreground: fg,
    }
}

#[test]
fn magnification_bell_curve_peaks_under_cursor_and_decays() {
    let centers = vec![-120.0, -60.0, 0.0, 60.0, 120.0];
    let scales = compute_target_scales(&centers, Some(0.0), 52.0, 8.0, true, 1.6, true);
    assert_eq!(scales.len(), 5);
    assert!(
        (scales[2] - 1.6).abs() < 0.01,
        "center icon should reach max scale"
    );
    assert!(
        scales[1] > 1.1 && scales[1] < scales[2],
        "neighbor should partially magnify"
    );
    assert!(
        (scales[1] - scales[3]).abs() < 0.001,
        "wave must be symmetric"
    );
    assert!(
        scales[0] < scales[1],
        "outer icon must magnify less than neighbor"
    );
}

#[test]
fn magnification_disabled_returns_identity_scales() {
    let centers = vec![-60.0, 0.0, 60.0];
    let scales = compute_target_scales(&centers, Some(0.0), 52.0, 8.0, false, 1.8, true);
    assert_eq!(scales, vec![1.0, 1.0, 1.0]);
}

#[test]
fn animator_settles_to_idle() {
    let mut anim = DockAnimator::new();
    anim.ensure_count(3);
    anim.set_target_scales(vec![1.0, 1.5, 1.0]);
    assert!(anim.is_active());
    let mut moved = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        moved = anim.step(AnimationSpeed::Fast);
        if !moved {
            break;
        }
    }
    assert!(!moved, "animator must settle cleanly so idle timer stops");
    assert!((anim.scales()[1] - 1.5).abs() < 0.01);
}

#[test]
fn layout_and_hit_testing_bottom_left_right() {
    let cfg_base = DockConfig {
        pinned_apps: vec![
            PinnedApp::new("Explorer", r"C:\Windows\explorer.exe"),
            PinnedApp::new("Notepad", r"C:\Windows\System32\notepad.exe"),
        ],
        show_downloads_stack: false,
        show_recycle_bin: true,
        ..Default::default()
    };
    let items = build_dock_items(&cfg_base, &[]);
    assert_eq!(items.len(), 3);

    for pos in [
        DockPosition::Bottom,
        DockPosition::Left,
        DockPosition::Right,
    ] {
        let mut cfg = cfg_base.clone();
        cfg.position = pos;
        let layout = compute_layout(
            &items,
            &cfg,
            &[1.0, 1.0, 1.0],
            &[0.0, 0.0, 0.0],
            1920.0,
            1080.0,
        );
        assert_eq!(layout.slots.len(), 3);
        assert!(
            !layout.separators.is_empty(),
            "should place separator before Recycle Bin"
        );

        // Hit-test the center of every icon slot.
        for slot in &layout.slots {
            let cx = slot.x + slot.size * 0.5;
            let cy = slot.y + slot.size * 0.5;
            assert_eq!(hit_test_icon(&layout, cx, cy), Some(slot.item_index));
        }
    }
}

#[test]
fn deduplicates_pinned_and_running_apps_and_multi_window() {
    let cfg = DockConfig {
        pinned_apps: vec![PinnedApp::new(
            "Notepad",
            r"C:\Windows\System32\notepad.exe",
        )],
        show_running_apps: true,
        show_downloads_stack: false,
        show_recycle_bin: false,
        ..Default::default()
    };
    let running = vec![
        RunningApp {
            id: r"c:\windows\system32\notepad.exe".to_string(),
            name: "Notepad".to_string(),
            exe_path: PathBuf::from(r"C:\Windows\System32\notepad.exe"),
            windows: vec![
                sample_window(
                    1,
                    r"C:\Windows\System32\notepad.exe",
                    "a.txt - Notepad",
                    true,
                ),
                sample_window(
                    2,
                    r"C:\Windows\System32\notepad.exe",
                    "b.txt - Notepad",
                    false,
                ),
            ],
            is_active: true,
            primary_pid: 1001,
        },
        RunningApp {
            id: r"c:\windows\system32\cmd.exe".to_string(),
            name: "Command Prompt".to_string(),
            exe_path: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            windows: vec![sample_window(
                3,
                r"C:\Windows\System32\cmd.exe",
                "cmd",
                false,
            )],
            is_active: false,
            primary_pid: 1003,
        },
    ];

    let items = build_dock_items(&cfg, &running);
    assert_eq!(items.len(), 2, "must not duplicate Notepad");
    assert_eq!(items[0].source, AppSource::Pinned);
    assert!(items[0].is_running);
    assert!(items[0].is_active);
    assert_eq!(items[0].windows.len(), 2);
    assert_eq!(items[1].source, AppSource::Running);
}

#[test]
fn pin_unpin_and_reorder_pinned() {
    let mut cfg = DockConfig::default();
    let item_a = DockItem::from_running(&RunningApp {
        id: r"c:\a.exe".to_string(),
        name: "Alpha".to_string(),
        exe_path: PathBuf::from(r"C:\a.exe"),
        windows: vec![],
        is_active: false,
        primary_pid: 1,
    });
    let item_b = DockItem::from_running(&RunningApp {
        id: r"c:\b.exe".to_string(),
        name: "Beta".to_string(),
        exe_path: PathBuf::from(r"C:\b.exe"),
        windows: vec![],
        is_active: false,
        primary_pid: 2,
    });

    assert!(pin_item(&mut cfg, &item_a));
    assert!(
        !pin_item(&mut cfg, &item_a),
        "duplicate pin should be ignored"
    );
    assert!(pin_item(&mut cfg, &item_b));
    assert!(reorder_pinned(&mut cfg, 0, 1));
    assert_eq!(cfg.pinned_apps[0].name, "Beta");
    assert!(unpin_item(&mut cfg, &item_b.id));
    assert_eq!(cfg.pinned_apps.len(), 1);
}

#[test]
fn config_atomic_persistence_and_sanitization() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");

    let mut cfg = DockConfig {
        icon_size: 999.0,   // out of bounds -> should clamp to 96
        transparency: -1.0, // should clamp to 0.15
        position: DockPosition::Left,
        launch_at_startup: true,
        ..Default::default()
    };
    cfg.pinned_apps
        .push(PinnedApp::new("Explorer", r"C:\Windows\explorer.exe"));

    save_config_to(&path, &cfg).expect("save should succeed");
    let (loaded, existed) = load_config_from(&path);
    assert!(existed);
    assert_eq!(loaded.icon_size, 96.0);
    assert_eq!(loaded.transparency, 0.15);
    assert_eq!(loaded.position, DockPosition::Left);
    assert!(loaded.launch_at_startup);
    assert_eq!(loaded.pinned_apps.len(), 1);
}

#[test]
fn downloads_stack_shares_right_group_with_single_separator() {
    let cfg = DockConfig {
        pinned_apps: vec![PinnedApp::new("Explorer", r"C:\Windows\explorer.exe")],
        show_downloads_stack: true,
        show_recycle_bin: true,
        ..Default::default()
    };
    let items = build_dock_items(&cfg, &[]);
    assert_eq!(items.len(), 3);
    assert!(items[1].is_downloads);
    assert!(items[2].is_trash);

    let layout = compute_layout(
        &items,
        &cfg,
        &[1.0, 1.0, 1.0],
        &[0.0, 0.0, 0.0],
        1920.0,
        1080.0,
    );
    assert_eq!(
        layout.separators.len(),
        1,
        "Downloads and Recycle Bin must share the right group with ONE separator"
    );
}

#[test]
fn continuous_launch_bounce_stops_when_app_opens() {
    let mut anim = DockAnimator::new();
    let ids = vec!["app_a".to_string()];
    anim.trigger_launch_bounce("app_a", 5.0);
    assert!(anim.is_active());
    assert!(anim.stop_bounce("app_a"));
    assert!(!anim.is_active());
    assert_eq!(anim.bounces_for(&ids), vec![0.0]);
}

#[test]
fn drag_preview_shifts_neighboring_icons() {
    use macdock::dock::magnification::apply_drag_preview;
    let cfg = DockConfig {
        pinned_apps: vec![
            PinnedApp::new("A", r"C:\a.exe"),
            PinnedApp::new("B", r"C:\b.exe"),
            PinnedApp::new("C", r"C:\c.exe"),
        ],
        show_downloads_stack: false,
        show_recycle_bin: false,
        ..Default::default()
    };
    let items = build_dock_items(&cfg, &[]);
    let mut layout = compute_layout(
        &items,
        &cfg,
        &[1.0, 1.0, 1.0],
        &[0.0, 0.0, 0.0],
        1920.0,
        1080.0,
    );
    let b_before = layout.slots[1].x;
    apply_drag_preview(
        &mut layout,
        0,
        2,
        DockPosition::Bottom,
        cfg.icon_size,
        120.0,
    );
    assert!(
        layout.slots[1].x < b_before,
        "middle icon should slide left when dragging index 0 right"
    );
    assert!(
        layout.slots[0].x > b_before,
        "dragged icon should follow pointer delta"
    );
}

#[test]
fn spotlight_math_evaluator_handles_precedence_and_parens() {
    use macdock::dock::control_center::eval_math_expr;
    assert_eq!(eval_math_expr("25*14+10"), Some(360.0));
    assert_eq!(eval_math_expr("(100 + 20) / 4"), Some(30.0));
    assert_eq!(eval_math_expr("12 / 0"), None);
    assert_eq!(eval_math_expr("chrome"), None);
}

#[test]
fn notification_diff_detects_wifi_battery_audio_and_monitor_changes() {
    use macdock::dock::notifications::{diff_notifications, SystemSnapshot};
    let prev = SystemSnapshot {
        wifi_connected: false,
        wifi_ssid: String::new(),
        battery_pct: Some(25),
        battery_charging: false,
        volume_muted: false,
        monitor_count: 1,
        latest_download: None,
    };
    let cur = SystemSnapshot {
        wifi_connected: true,
        wifi_ssid: "Home_5G".to_string(),
        battery_pct: Some(18),
        battery_charging: false,
        volume_muted: true,
        monitor_count: 2,
        latest_download: None,
    };
    let events = diff_notifications(&prev, &cur);
    assert_eq!(
        events.len(),
        4,
        "should detect Wi-Fi, Low Battery, Mute, and Monitor connect"
    );
}

#[test]
fn v24_clock_uptime_and_hot_corner_helpers() {
    use macdock::windows::system_status::{
        detect_hot_corner, format_menubar_clock, format_uptime_minutes,
    };
    assert_eq!(
        format_menubar_clock(3, 30, 12, 14, 5, 9, false, false, true),
        "Wed 30 Dec  2:05 PM"
    );
    assert_eq!(
        format_menubar_clock(3, 30, 12, 14, 5, 9, true, true, false),
        "14:05:09"
    );
    assert_eq!(format_uptime_minutes(45), "45m");
    assert_eq!(format_uptime_minutes(125), "2h 5m");
    assert_eq!(format_uptime_minutes(60 * 24 * 3 + 120), "3d 2h");

    assert_eq!(detect_hot_corner(1, 1, 0, 0, 1920, 1080, 6), Some(0));
    assert_eq!(detect_hot_corner(1919, 2, 0, 0, 1920, 1080, 6), Some(1));
    assert_eq!(detect_hot_corner(2, 1078, 0, 0, 1920, 1080, 6), Some(2));
    assert_eq!(detect_hot_corner(1918, 1079, 0, 0, 1920, 1080, 6), Some(3));
    assert_eq!(detect_hot_corner(500, 500, 0, 0, 1920, 1080, 6), None);
}

#[test]
fn v24_config_backwards_compat_and_sanitize() {
    use macdock::models::{AccentColor, CornerStyle, DotStyle, HotCornerAction, IconStyle};
    // Old v2.2 JSON without any v2.4 fields must deserialize cleanly with defaults!
    let old_json = r#"{"icon_size": 48, "theme": "dark"}"#;
    let mut cfg: DockConfig = serde_json::from_str(old_json).expect("backwards compat deserialize");
    assert_eq!(cfg.accent_color, AccentColor::Blue);
    assert_eq!(cfg.dot_style, DotStyle::Dot);
    assert_eq!(cfg.corner_style, CornerStyle::Rounded);
    assert_eq!(cfg.icon_style, IconStyle::SquircleAll);
    assert_eq!(cfg.hot_corner_tl, HotCornerAction::MissionControl);
    assert!(!cfg.show_cpu_ram_in_menubar);
    assert!(cfg.auto_trim_ram);

    cfg.icon_spacing_scale = 9.0;
    cfg.menubar_opacity = 0.01;
    cfg.notification_duration_secs = 99;
    cfg.focus_timer_minutes = 1;
    cfg.sanitize();
    assert_eq!(cfg.icon_spacing_scale, 1.8);
    assert_eq!(cfg.menubar_opacity, 0.35);
    assert_eq!(cfg.notification_duration_secs, 10);
    assert_eq!(cfg.focus_timer_minutes, 5);
}

#[test]
fn v24_layout_honors_corner_style_and_separators_toggle() {
    use macdock::models::CornerStyle;
    let mut cfg = DockConfig {
        pinned_apps: vec![PinnedApp::new("Explorer", r"C:\Windows\explorer.exe")],
        show_downloads_stack: true,
        show_recycle_bin: true,
        show_separators: false,
        corner_style: CornerStyle::Sharp,
        ..Default::default()
    };
    let items = build_dock_items(&cfg, &[]);
    let sharp = compute_layout(
        &items,
        &cfg,
        &[1.0, 1.0, 1.0],
        &[0.0, 0.0, 0.0],
        1920.0,
        1080.0,
    );
    assert_eq!(sharp.corner_radius, 8.0);
    assert!(
        sharp.separators.is_empty(),
        "separators should hide when disabled"
    );

    cfg.corner_style = CornerStyle::Pill;
    cfg.show_separators = true;
    let pill = compute_layout(
        &items,
        &cfg,
        &[1.0, 1.0, 1.0],
        &[0.0, 0.0, 0.0],
        1920.0,
        1080.0,
    );
    assert!(pill.corner_radius > sharp.corner_radius);
    assert_eq!(pill.separators.len(), 1);
}

#[test]
fn v301_status_bar_hide_and_widget_config_defaults() {
    use macdock::models::WidgetStyle;
    let old_json = r#"{"icon_size": 50}"#;
    let mut cfg: DockConfig = serde_json::from_str(old_json).expect("v3 backwards compat");
    assert!(cfg.show_menu_bar, "top menu bar visible by default");
    assert!(cfg.show_desktop_widget, "desktop widget enabled by default");
    assert_eq!(cfg.widget_style, WidgetStyle::Full);
    assert_eq!(cfg.widget_style.next(), WidgetStyle::Compact);
    assert_eq!(WidgetStyle::Compact.next(), WidgetStyle::Minimal);
    assert_eq!(WidgetStyle::Minimal.next(), WidgetStyle::Full);
    assert!(!cfg.widget_always_on_top);
    cfg.widget_opacity = 5.0;
    cfg.sanitize();
    assert_eq!(cfg.widget_opacity, 0.96);
    cfg.widget_opacity = 0.01;
    cfg.sanitize();
    assert_eq!(cfg.widget_opacity, 0.35);
}

#[test]
fn recovery_marker_atomic_write_and_clear() {
    use macdock::services::recovery::{clear_recovery_marker_at, write_recovery_marker_at};
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("taskbar_hidden.lock");
    assert!(!marker.exists());
    write_recovery_marker_at(&marker, 4242).expect("atomic marker write");
    assert!(marker.exists());
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "4242");
    clear_recovery_marker_at(&marker).expect("clear marker");
    assert!(!marker.exists());
    // Clearing again must remain idempotent and safe.
    clear_recovery_marker_at(&marker).expect("idempotent clear");
}

#[test]
fn config_migration_and_corrupt_backup_preserve_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    // Corrupt JSON must back up to .json.bak and safely return defaults.
    std::fs::write(&path, "{broken json!!!").unwrap();
    let (cfg, existed) = load_config_from(&path);
    assert!(!existed);
    assert_eq!(cfg.schema_version, 4);
    assert!(path.with_extension("json.bak").exists());

    // Saving over existing config uses crash-safe .tmp + .prev swap.
    save_config_to(&path, &cfg).expect("atomic overwrite save");
    assert!(!path.with_extension("json.tmp").exists());
    assert!(!path.with_extension("json.prev").exists());
    let (reloaded, ok) = load_config_from(&path);
    assert!(ok);
    assert_eq!(reloaded.schema_version, 4);
}

#[test]
fn monitor_selection_falls_back_when_device_disconnected() {
    use macdock::models::{MonitorInfo, MonitorTarget, Rect};
    use macdock::windows::display_manager::select_target_monitor;
    let mons = vec![
        MonitorInfo {
            index: 0,
            device_name: r"\\.\DISPLAY1".to_string(),
            bounds: Rect::new(0, 0, 1920, 1080),
            work_area: Rect::new(0, 0, 1920, 1032),
            dpi_x: 120,
            dpi_y: 120,
            is_primary: true,
        },
        MonitorInfo {
            index: 1,
            device_name: r"\\.\DISPLAY2".to_string(),
            bounds: Rect::new(0, -1080, 1920, 0),
            work_area: Rect::new(0, -1080, 1920, -48),
            dpi_x: 96,
            dpi_y: 96,
            is_primary: false,
        },
    ];
    let missing = MonitorTarget::Device {
        name: r"\\.\DISPLAY9".to_string(),
    };
    let chosen = select_target_monitor(&missing, &mons);
    assert!(
        chosen.is_primary,
        "must safely fall back to primary when saved monitor disconnects"
    );
    assert_eq!(chosen.scale_factor(), 1.25);
}

#[test]
fn v40_feature_registry_is_unique_and_complete() {
    use macdock::core::feature_registry::{has_unique_ids, lookup, FeatureId, FEATURE_REGISTRY};
    assert!(has_unique_ids(), "every FeatureId must appear exactly once");
    assert!(FEATURE_REGISTRY.len() >= 18);
    assert!(lookup(FeatureId::ClipboardManager).is_some());
    assert!(lookup(FeatureId::SystemMonitor).is_some());
    assert!(lookup(FeatureId::AppearanceProfiles).is_some());
    assert!(lookup(FeatureId::QuickLook).is_some());
    assert!(lookup(FeatureId::VolumeMixer).is_some());
}

#[test]
fn quick_look_file_filter_and_request_queue() {
    use macdock::dock::quick_look::{
        is_previewable_file, request_quick_look, take_quick_look_request,
    };
    assert!(is_previewable_file(std::path::Path::new("photo.PNG")));
    assert!(is_previewable_file(std::path::Path::new("notes.md")));
    assert!(is_previewable_file(std::path::Path::new("main.rs")));
    assert!(!is_previewable_file(std::path::Path::new("setup.exe")));
    assert!(!is_previewable_file(std::path::Path::new("archive.zip")));

    let sample = PathBuf::from(r"C:\Temp\demo.png");
    request_quick_look(sample.clone());
    assert_eq!(take_quick_look_request(), Some(sample));
    assert_eq!(take_quick_look_request(), None);
}

#[test]
fn cpu_ram_hidden_by_default_in_menubar() {
    let cfg = DockConfig::default();
    assert!(!cfg.show_cpu_ram_in_menubar);
}

#[test]
fn v40_clipboard_manager_filters_secrets_and_persists() {
    use macdock::services::clipboard_manager::{
        load_from_path, looks_sensitive, save_to_path, ClipboardEntry,
    };
    // Build synthetic dummy prefixes dynamically so secret scanners never emit false positives.
    let fake_openai = ["sk", "-1234567890", "abcdefghijklmnopqrstuvwxyz"].concat();
    let fake_gh = ["ghp", "_1234567890", "abcdefghijklmnopqrstuvwxyz"].concat();
    let fake_pw = ["pass", "word=super", "secret123"].concat();
    let fake_pem = ["-----BEGIN ", "RSA PRIVATE KEY-----", "\nabc"].concat();
    assert!(looks_sensitive(&fake_openai));
    assert!(looks_sensitive(&fake_gh));
    assert!(looks_sensitive(&fake_pw));
    assert!(looks_sensitive(&fake_pem));
    assert!(!looks_sensitive("Meeting notes for Monday standup"));

    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("clipboard.json");
    let entries = vec![ClipboardEntry {
        text: "Hello MacDock 4.0".to_string(),
        pinned: true,
        timestamp_secs: 100,
    }];
    save_to_path(&p, &entries).expect("save clipboard");
    let loaded = load_from_path(&p);
    assert_eq!(loaded, entries);
}

#[test]
fn v40_appearance_profiles_and_disk_summary() {
    use macdock::models::{AppearanceProfile, CornerStyle, DotStyle, ThemeMode};
    use macdock::services::system_info::{format_disk_summary, DiskSnapshot};
    let mut cfg = DockConfig::default();
    AppearanceProfile::Professional.apply(&mut cfg);
    assert_eq!(cfg.theme, ThemeMode::Dark);
    assert_eq!(cfg.corner_style, CornerStyle::Sharp);
    assert_eq!(cfg.dot_style, DotStyle::Line);
    assert_eq!(cfg.appearance_profile, AppearanceProfile::Professional);

    AppearanceProfile::Transparent.apply(&mut cfg);
    assert_eq!(cfg.corner_style, CornerStyle::Pill);
    assert!((cfg.transparency - 0.34).abs() < 0.01);

    let ds = DiskSnapshot {
        free_gb: 120.5,
        total_gb: 512.0,
        used_percent: 76,
    };
    assert!(format_disk_summary(ds).contains("120.5 GB free"));
}

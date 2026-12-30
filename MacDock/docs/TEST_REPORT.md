# MacDock v2.2.0 — Test & Performance Report

**Date:** 2026-12-30  
**OS:** Microsoft Windows 11 Pro (`10.0.26300`, x64 — Dual Monitor: `\\.\DISPLAY1` 1920×1080 @ 125% DPI, `\\.\DISPLAY2` 1920×1080 @ 100% DPI)  
**Toolchain:** `rustc 1.101.0` (`stable-x86_64-pc-windows-gnu`), WinLibs GCC `16.2.0` (UCRT), Inno Setup `6.7.3`

## 1. Automated Unit & Integration Tests (`cargo test`)

All **19/19** tests passed (0 failed, 0 ignored, 0 compiler warnings):

| Suite | Test | Result |
|-------|------|--------|
| Unit (`src/lib.rs`) | `models::application::tests::normalizes_paths_consistently` | PASS |
| Unit (`dock_math_tests.rs`) | `magnification_bell_curve_peaks_under_cursor_and_decays` | PASS |
| Unit (`dock_math_tests.rs`) | `magnification_disabled_returns_identity_scales` | PASS |
| Unit (`dock_math_tests.rs`) | `animator_settles_to_idle` | PASS |
| Unit (`dock_math_tests.rs`) | `layout_and_hit_testing_bottom_left_right` | PASS |
| Unit (`dock_math_tests.rs`) | `deduplicates_pinned_and_running_apps_and_multi_window` | PASS |
| Unit (`dock_math_tests.rs`) | `pin_unpin_and_reorder_pinned` | PASS |
| Unit (`dock_math_tests.rs`) | `config_atomic_persistence_and_sanitization` | PASS |
| Unit (`dock_math_tests.rs`) | `downloads_stack_shares_right_group_with_single_separator` | PASS |
| Unit (`dock_math_tests.rs`) | `continuous_launch_bounce_stops_when_app_opens` | PASS |
| Unit (`dock_math_tests.rs`) | `drag_preview_shifts_neighboring_icons` | PASS |
| Integration (`integration_tests.rs`) | `detects_at_least_one_monitor_with_valid_dpi` | PASS |
| Integration (`integration_tests.rs`) | `enumerates_running_windows_and_groups_cleanly` | PASS |
| Integration (`integration_tests.rs`) | `extracts_explorer_icon_pixels` | PASS |
| Integration (`integration_tests.rs`) | `discovers_installed_default_apps` | PASS |
| Integration (`integration_tests.rs`) | `locates_native_windows_taskbar` | PASS |
| Integration (`integration_tests.rs`) | `single_instance_mutex_blocks_duplicate` | PASS |
| Integration (`integration_tests.rs`) | `captures_live_system_status_safely` | PASS |
| Integration (`integration_tests.rs`) | `calendar_math_matches_known_dates` | PASS |

## 2. Live Windows 11 Dual-Monitor Verification (v2.2.0)

- **Silent installer (`MacDock-Setup.exe /VERYSILENT`):** PASS — installed `MacDock.exe` (`2.2.0.0`) to `%LOCALAPPDATA%\Programs\MacDock\MacDock.exe` with no admin prompts.
- **Window enumeration (`PID 7612`):**
  - `VISIBLE: MacDockShelfWindow` — Primary Dock (`\\.\DISPLAY1`)
  - `VISIBLE: MacDockSecondaryShelfWindow` — Secondary Dock (`\\.\DISPLAY2`)
  - `VISIBLE: MacDockMenuBarWindow` — Top Menu Bar on **primary monitor only**
  - `HIDDEN: MacDockPreviewWindow` — Live DWM window preview strip ready on hover
  - `HIDDEN: MacDockDownloadsWindow` — Frosted Downloads Stack popover ready on click
  - `HIDDEN: MacDockLaunchpadWindow` — Launchpad grid overlay ready on click
  - `HIDDEN: MacDockMacPopoverWindow` — Control Center / Wi-Fi / Battery / Calendar / Spotlight ready
- **Clean compilation:** `cargo check --all-targets` and `cargo build --release --bin MacDock` completed with **0 errors, 0 warnings**.
- **External monitor AppBar alignment:** Verified `\\.\DISPLAY2` work area `(0,-1080)->(1920,-64)` (48px gap eliminated) and `AppBar reserved edge=Bottom rect=(0, -64)->(1920, 0)`.
- **Unified macOS squircle icons:** Verified visually across all 18 Dock items (`docs/screenshots/v22-dock-mac-icons.png`, `docs/screenshots/v22-dual-monitor.jpg`).

## 3. Measured Build & Memory Profile

| Metric | v2.2.0 Measured |
|--------|-----------------|
| Executable Size (`MacDock.exe`) | **1.36 MB** (`target/release/MacDock.exe`) |
| Installer Size (`MacDock-Setup.exe`) | **2.54 MB** (`dist/MacDock-Setup.exe`) |
| Live Dual-Monitor RAM (Working Set) | **61.91 MB** |
| Live Dual-Monitor RAM (Private Bytes) | **42.52 MB** |
| `MacDock.exe` SHA-256 | `DFC285E55A57B6E6FB423B7716774DC23CBAD181FE61B91085B98B1BB15E65E5` |
| `MacDock-Setup.exe` SHA-256 | `838DAE82B0DD20E02E1DC14F1AA0BD9DBFE47451ADB9EF974EB552EFBF5D67EC` |

## 4. Not Executed / Known Limitations

- Full physical Windows reboot/sign-in cycle (startup registry keys verified).
- Interactive full-screen game/video test, physical monitor hot-plugging, sleep/resume, and forced `explorer.exe` restart were not interactively triggered during this automated verification pass.
- Code signing: local unsigned builds may trigger SmartScreen on other machines.

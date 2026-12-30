# MacDock v1.0.0 — Test & Performance Report

**Date:** 2026-12-30  
**OS:** Microsoft Windows 11 Pro (`10.0.26300`, x64, 1920×1080 @ 125% DPI)  
**Toolchain:** `rustc 1.101.0` (`stable-x86_64-pc-windows-gnu`), WinLibs GCC `16.2.0` (UCRT), Inno Setup `6.7.3`

## 1. Automated Unit & Integration Tests (`cargo test`)

All **14/14** tests passed (0 failed, 0 ignored):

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
| Integration (`integration_tests.rs`) | `detects_at_least_one_monitor_with_valid_dpi` | PASS |
| Integration (`integration_tests.rs`) | `enumerates_running_windows_and_groups_cleanly` | PASS |
| Integration (`integration_tests.rs`) | `extracts_explorer_icon_pixels` | PASS |
| Integration (`integration_tests.rs`) | `discovers_installed_default_apps` | PASS |
| Integration (`integration_tests.rs`) | `locates_native_windows_taskbar` | PASS |
| Integration (`integration_tests.rs`) | `single_instance_mutex_blocks_duplicate` | PASS |

## 2. Live Windows 11 Verification (Executed)

- **Fresh silent installation (`MacDock-Setup.exe /VERYSILENT`):** PASS — installed to `%LOCALAPPDATA%\Programs\MacDock\MacDock.exe` with `unins000.exe` and zero admin prompts.
- **Automatic startup registration:** PASS — verified `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MacDock` = `"C:\Users\Swapn\AppData\Local\Programs\MacDock\MacDock.exe" --startup` and `StartupApproved\Run\MacDock` enabled (`02 00 00...`).
- **Single-instance enforcement:** PASS — launching a second `MacDock.exe` exited immediately; process count remained `1`.
- **Settings IPC (`--settings`):** PASS — opened the native Direct2D MacDock Settings window cleanly and brought it to the foreground.
- **Clean shutdown IPC (`--quit`):** PASS — remaining process count `0`, native `Shell_TrayWnd` remained visible.
- **Taskbar crash-recovery lock (`taskbar_hidden.lock` + `--restore-taskbar`):** PASS — lock cleared, `Shell_TrayWnd` verified visible.
- **Visual rendering (1920×1080 @ 125% DPI):** PASS — visually inspected via full-resolution DPI-aware screenshots and zoomed Dock crops. Fixed vertical glass sheen, running indicator dots/pill contrast, Settings window title-bar icon, `Settings` vector gear icon, and `Terminal` vector `>_` icon.

## 3. Measured Performance Profile

| Metric | Initial Build | Final Optimized Build | Target |
|--------|---------------|----------------------|--------|
| Executable Size (`MacDock.exe`) | 1.18 MB | **1.19 MB** (`1,242,624` bytes) | Minimal |
| Installer Size (`MacDock-Setup.exe`) | — | **2.48 MB** (`2,601,013` bytes) | Minimal |
| Idle RAM (Working Set) | 62.33 MB | **42.45 MB** | 25–50 MB |
| Idle RAM (Private Bytes) | 42.77 MB | **19.22 MB** | Minimal |
| RAM w/ Settings Window Open | 104.30 MB | **57.28 MB WS / 34.62 MB Private** | Low |
| Steady-State Idle CPU (4s sample) | ~8.33% | **~0.00% (`0.0000s` / 4s)** | Low |

Key optimizations that achieved this: root-window filtering in `SetWinEventHook`, change-signature deduplication before re-rendering, dropping duplicate CPU icon pixel buffers after Direct2D upload, and using `D2D1_RENDER_TARGET_TYPE_SOFTWARE` for the layered DIB surface to avoid redundant D3D/GPU staging memory.

## 4. Not Executed / Known Limitations

The following scenarios are implemented in code and documented, but were **not** interactively exercised during this automated run:

- Full physical Windows reboot/sign-in cycle (startup registry and `StartupApproved` keys were verified directly, and `--startup` flag launches cleanly).
- Physical secondary monitor attach/detach and mixed-DPI hot-plugging (only one 1920×1080 @ 125% DPI display was connected).
- Live laptop sleep/resume (`WM_POWERBROADCAST`) and forced `explorer.exe` restart (`TaskbarCreated` handler is wired).
- Interactive Mode B live toggle (left in safe Mode A default so your native taskbar stayed untouched; `--restore-taskbar` and lock recovery were verified).
- Uninstalling via `unins000.exe` (kept installed so MacDock is ready to use immediately).
- Code signing certificate: binaries are unsigned local builds, so Windows SmartScreen may prompt if copied to another PC.
- **Note on UWP `Calculator` & `Notepad`:** Icons are crisp and launching works; the `Settings` and `Terminal` pinned items use built-in native Direct2D vector icons to avoid Windows' mask-only/generic exe icons.

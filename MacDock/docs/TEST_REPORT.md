# MacDock v3.0.1 — Production Audit, Test & Performance Report

**Date:** 2027-01-01  
**OS:** Microsoft Windows 11 Pro (`10.0.26300`, x64 — Dual Monitor: `\\.\DISPLAY1` 1920×1080 @ 125% DPI, `\\.\DISPLAY2` 1920×1080 @ 100% DPI)  
**Toolchain:** `rustc 1.101.0` (`stable-x86_64-pc-windows-gnu`), WinLibs GCC `16.2.0` (UCRT)

## 1. Automated Verification Summary

| Check | Command | Result |
|-------|---------|--------|
| Clippy (zero warnings enforced) | `cargo clippy --all-targets --all-features -- -D warnings` | **PASS** (0 errors, 0 warnings — down from 51) |
| Unit & Integration Tests | `cargo test --all-targets` | **PASS** (**28/28 passed**, 0 failed, 0 ignored) |
| Optimized Release Build | `cargo build --release --bin MacDock` | **PASS** (`1.53 MB`, `22.07s`) |
| Test Suites Breakdown | `src/lib.rs` (1), `tests/dock_math_tests.rs` (19), `tests/integration_tests.rs` (8) | **ALL PASS** |

### New Hardening Tests Added
- `recovery_marker_atomic_write_and_clear` — atomic `.tmp` + `sync_all` + `rename` marker write and idempotent clear
- `config_migration_and_corrupt_backup_preserve_data` — corrupt JSON `.bak` preservation, schema v3 migration, and crash-safe `.tmp`/`.prev` atomic overwrite
- `monitor_selection_falls_back_when_device_disconnected` — graceful primary fallback + DPI scale verification
- `v301_status_bar_hide_and_widget_config_defaults` — backwards-compatible defaults, widget style cycling, opacity clamping

## 2. Measured Before vs. After Production Audit (Dual-Monitor Live)

| Metric | Before Audit (PID 23872) | After Hardening (PID 24112) | Change |
|--------|--------------------------|-----------------------------|--------|
| Release Binary Size | `1.57 MB` | **`1.53 MB`** | **−0.04 MB** |
| Clippy Warnings | `51` | **`0`** | **−51 (100%)** |
| Process Threads | `20` | **`18–19`** | **−1 to −2** |
| OS Handle Count | `637` | **`607`** (stable across 10s idle) | **−30 handles** |
| Private Memory | `68.45 MB` | **`58.12–59.91 MB`** | **−8.54 MB** |
| Working Set (at startup) | `70.50 MB` (`34.25 MB` post-trim) | `71.58 MB` (before 60s auto-trim) | Stable |
| 10-second Idle CPU Delta | Not measured pre-audit | **`0.47%`** | Near-zero idle |

> Note: No synthetic or fabricated metrics are included. Pre-audit `WS=34.25MB` was captured after the 60s idle working-set trim had fired; post-audit `WS=71.58MB` was captured 5 seconds after fresh launch.

## 3. Manual / Hardware-Dependent Tests Not Executed Automatically

- Full physical Windows reboot / sign-in cycle
- Physical monitor hot-plugging & mixed 150%/175%/200% hardware displays
- Interactive full-screen game exclusivity & sleep/resume power transitions
- Forced `explorer.exe` crash/restart simulation while in Mode B
- Re-packaging & code-signing updated `dist/` EXE/MSIX installers (held back per explicit instruction to keep existing `v2.2.0` packages untouched during Store review)

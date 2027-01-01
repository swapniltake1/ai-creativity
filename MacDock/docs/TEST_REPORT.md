# MacDock v4.0.0 — Verification & Performance Report

**Date:** 2027-01-01  
**OS:** Microsoft Windows 11 Pro (`10.0.26300`, x64 — Dual Monitor: `\\.\DISPLAY1` 1920×1080 @ 125% DPI, `\\.\DISPLAY2` 1920×1080 @ 100% DPI)  
**Toolchain:** `rustc 1.101.0` (`stable-x86_64-pc-windows-gnu`), WinLibs GCC `16.2.0` (UCRT)

## 1. Automated Verification

| Check | Command | Result |
|-------|---------|--------|
| Formatting | `cargo fmt --all -- --check` | **PASS** (exit 0) |
| Clippy (strict) | `cargo clippy --all-targets --all-features -- -D warnings` | **PASS** (0 errors, 0 warnings) |
| Unit & Integration Tests | `cargo test --all-targets` | **PASS** (**31/31 passed**: `1` lib, `22` unit, `8` integration) |
| Release Build | `cargo build --release --bin MacDock` | **PASS** (`1.55 MB`, `21.03s`) |

## 2. Live Dual-Monitor Resource Check (`PID 10512`, `v4.0.0`)

| Metric | v3.0.1 Post-Audit | v4.0.0 Live | Delta |
|--------|-------------------|-------------|-------|
| Release Binary Size | `1.53 MB` | **`1.55 MB`** | +0.02 MB |
| Working Set (startup, pre-60s trim) | `71.58 MB` | **`71.14 MB`** | −0.44 MB |
| Private Memory | `59.91 MB` | **`59.82 MB`** | −0.09 MB |
| Process Threads | `18` | **`18`** | **0 extra threads** |
| OS Handle Count | `607` | **`607`** | **0 extra handles** |

## 3. Scope Notes & Manual Tests Pending

- **Implemented in `v4.0.0`:** Centralized `FeatureRegistry`, shared `SystemInfoService` (incl. `C:\` disk space), local privacy-first `ClipboardManager`, `AppearanceProfile` presets (`Minimal / Dark / Light / Pro / Glass / Compact`), Hot Corner dwell delay (`0–1500 ms`), Focus Mode badge suppression, and Spotlight search over Quick Notes + Clipboard History + Disk Info + file size metadata.
- **Scoped / Roadmap (not claimed implemented):** Full drag-between-groups Stage Manager sidebar, graphical PDF/image File Preview viewer, interactive key-recorder Custom Shortcut rebinding UI.
- **Manual checks pending:** Physical reboot/sign-in cycle, physical monitor hot-plugging, exclusive fullscreen game testing, sleep/resume, and forced `explorer.exe` restart in Mode B.
- **Release status:** No GitHub release published; `dist/` and `releases/v2.2.0/` kept untouched.

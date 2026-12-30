# MacDock — macOS-Style Dock for Windows 11

**MacDock** is an ultra-lightweight, native Rust macOS Sonoma/Sequoia-inspired Dock for Windows 11 x64. Only the taskbar/dock experience changes—every other part of Windows 11 remains untouched.

## Highlights

- **100% Native Rust + Win32 + Direct2D/DirectWrite** — no Electron, no Python, no Node.js, and no WebView2 RAM overhead for the Dock or Settings window.
- **macOS-Inspired Frosted Glass Shelf** — rounded translucent capsule, multi-ring soft drop shadow, subtle upper sheen, hairline outer border & specular inner rim, crisp icons, glowing active indicators, floating hover tooltips, and smooth Light/Dark/Auto theme matching.
- **Smooth Cosine Bell-Curve Magnification** — critically damped spring physics with automatic idle timer shutdown (**~0% idle CPU**).
- **Native Windows App Management** — event-driven `SetWinEventHook` monitoring (zero polling loops!), multi-window grouping, minimize/restore/switch, Close Window, Quit Application, Properties, Open File Location, drag-and-drop `.exe`/`.lnk` pinning, and drag-to-reorder pinned apps.
- **Reversible Taskbar Modes** —
  - **Mode A (Default):** Keep the native Windows taskbar visible alongside MacDock.
  - **Mode B (Optional):** Temporarily hide the native Windows taskbar while MacDock runs. Never kills `explorer.exe`, never modifies system files, and restores automatically on exit, shutdown, crash recovery, or `--restore-taskbar`.
- **Automatic Startup (Enabled by Default)** — per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` + `StartupApproved\Run` integration (no administrator privileges required), with a single-instance mutex guard.
- **Multi-Monitor & Per-Monitor DPI v2** — adapts dynamically to display attach/detach, resolution changes, and mixed DPI scaling.
- **Self-Contained Release Installer** — `MacDock.exe` and `MacDock-Setup.exe` (Inno Setup 6).

## CLI Flags

| Flag | Purpose |
|------|---------|
| *(none)* | Start MacDock (or ignore if already running) |
| `--startup` | Startup launch mode (used by Windows Run registration) |
| `--settings` | Start MacDock and open Settings (or bring existing Settings window forward) |
| `--restore-taskbar` | Immediately restore the native Windows taskbar and clear recovery lock |
| `--quit` | Ask a running MacDock instance to exit cleanly |

## Configuration & Logs

- Config: `%APPDATA%\MacDock\config.json` (atomic temp-file write + rename)
- Logs: `%LOCALAPPDATA%\MacDock\logs\macdock.log.*`
- Crash recovery marker (only while Mode B hides taskbar): `%LOCALAPPDATA%\MacDock\taskbar_hidden.lock`

## Documentation

- [Installation Guide](docs/INSTALLATION.md)
- [Uninstallation Guide](docs/UNINSTALLATION.md)
- [Windows Taskbar Recovery Guide](docs/TASKBAR_RECOVERY.md)
- [Test Report](docs/TEST_REPORT.md)

## Building from Source

```powershell
cargo build --release --target x86_64-pc-windows-gnu
cargo test --target x86_64-pc-windows-gnu
ISCC.exe installer\MacDock.iss
```

## License

MIT

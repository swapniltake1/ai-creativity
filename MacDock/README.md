<div align="center">

# MacDock

**A lightweight, native Rust macOS Big Sur / Sequoia-style Dock, Top Menu Bar, and Control Center for Windows 11.**

[![Platform](https://img.shields.io/badge/Platform-Windows%2011%20x64-0078D4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/swapniltake1/ai-creativity/releases/tag/v1.0.0)
[![Language](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Direct2D-DEA584?style=flat-square&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Release](https://img.shields.io/badge/Release-v2.1.0-2EA043?style=flat-square)](https://github.com/swapniltake1/ai-creativity/releases/tag/v2.1.0)
[![License](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](#license)

[Download Installer (`MacDock-Setup.exe`)](https://github.com/swapniltake1/ai-creativity/releases/download/v2.1.0/MacDock-Setup.exe) · [Download Portable (`MacDock.exe`)](https://github.com/swapniltake1/ai-creativity/releases/download/v2.1.0/MacDock.exe) · [Installation Guide](docs/INSTALLATION.md) · [Taskbar Recovery](docs/TASKBAR_RECOVERY.md)

</div>

---

## Screenshots

### Full Desktop — macOS Top Menu Bar & Floating Dock
![MacDock Desktop Overview](docs/screenshots/macdock-desktop.jpg)

### Native Control Center — Live Display Brightness, Volume, Wi-Fi & Theme Toggle
![MacDock Control Center](docs/screenshots/macdock-control-center.jpg)

### Dock Close-Up & Wi-Fi Popover
<table>
  <tr>
    <td width="68%" align="center">
      <img src="docs/screenshots/macdock-dock-closeup.png" alt="MacDock Icon Lineup Close-Up" />
      <br /><sub>Floating frosted-glass Dock with Launchpad, Copilot, Outlook, Photos, Snipping Tool, Calculator, Store, Clock, Settings & Recycle Bin</sub>
    </td>
    <td width="32%" align="center">
      <img src="docs/screenshots/macdock-wifi-popover.png" alt="MacDock Wi-Fi Popover" />
      <br /><sub>Live Wi-Fi scanner popover (Native Wifi API)</sub>
    </td>
  </tr>
</table>

---

## Why MacDock?

Most Windows Dock apps either rely on Electron/WebView2 (150–300 MB RAM) or break Windows Explorer. **MacDock** is written in **100% native Rust** with `windows-rs` and **Direct2D / DirectWrite**:

- **Zero browser engine overhead** — no Electron, Node.js, Python, or WebView2.
- **Only changes the taskbar/dock experience** — everything else in Windows 11 works identically.
- **Completely safe and reversible** — never terminates `explorer.exe`, never modifies system files, and restores the native Windows taskbar cleanly on exit, sign-out, crash recovery, or `--restore-taskbar`.

---

## Features

### Floating macOS Big Sur / Sequoia Dock
- Centered translucent frosted-glass capsule with soft ambient drop shadow and inner specular rim.
- Smooth cosine bell-curve hover magnification with critically damped spring physics (timer stops when idle).
- Launch bounce feedback, floating hover tooltips, frosted separators, and classic **4 px circular running indicator dots**.
- Single-click launch, activate, or minimize-if-active (configurable).
- Right-click context menu: Open, New Window, multi-window switcher, Pin/Unpin, Open File Location, Properties, Close Window, Quit Application, Dock Settings, and Restore Windows Taskbar.
- Drag-and-drop `.exe`/`.lnk` pinning and drag-to-reorder pinned icons.
- Custom crisp Direct2D macOS squircle icons for **Launchpad**, **Copilot**, **Outlook**, **Terminal**, **Photos**, **Snipping Tool**, **Calculator**, **Microsoft Store**, **Clock**, and **Settings**.

### macOS Top Menu Bar (`ABE_TOP` AppBar)
- Reserves 28 DIPs cleanly at the top edge so maximized windows never overlap it.
- Displays the active foreground app name dynamically in bold alongside interactive **`File` · `Edit` · `View` · `Window` · `Help`** menus.
- Right-side live indicators: **Battery** (green while charging), **Wi-Fi** signal arcs, **Spotlight Search**, **Control Center**, and single-line clock (**`Wed 30 Dec  11:41 AM`**).

### Native macOS Popovers (No Default Windows Flyouts)
- **Control Center:** Live **Display Brightness** slider (`\\.\LCD` IOCTL), live **Sound** volume slider & mute (`IAudioEndpointVolume`), **Wi-Fi** & **Bluetooth** quick cards, **Do Not Disturb**, **Mirror**, instant **Light/Dark** toggle, **MacDock Settings**, and **Restore Taskbar**.
- **Wi-Fi Popover:** Real nearby network scan via Native Wifi API (`WlanGetAvailableNetworkList`) with signal strength and quick link to Wi-Fi Settings.
- **Battery Popover:** Charge percentage, power source readout, and visual charge bar.
- **Calendar Popover:** Interactive month calendar with `<` `>` month arrows and highlighted current date.
- **Spotlight Search:** Floating rounded search bar with live keyboard filtering across pinned apps, Start Menu shortcuts, and system actions.

### Taskbar Modes & Recovery
- **Mode A (Default / Coexist):** Runs MacDock alongside the native Windows taskbar.
- **Mode B (macOS Experience):** Hides the native Windows taskbar cleanly (suppresses Explorer's auto-hide bottom-edge popups via event hooks), reserves screen space via real Win32 AppBars (`ABE_TOP` & `ABE_BOTTOM`) so maximized apps never sit behind the Dock or Menu Bar, and enables the Top Menu Bar + Control Center.
- **Instant Recovery:** Use **Help → Restore Windows Taskbar**, the **Control Center** button, the tray menu, or run `MacDock.exe --restore-taskbar`.

### Performance & System Integration
- **Automatic Startup:** Enabled by default via per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` + `StartupApproved\Run` (no administrator privileges required).
- **Single-Instance Guard:** Named mutex + IPC messaging (`--settings`, `--restore-taskbar`, `--quit`).
- **Event-Driven Architecture:** Uses `SetWinEventHook` filtered to root top-level windows with change-signature deduplication — no polling loops.
- **Per-Monitor DPI v2 & Multi-Monitor:** Handles display attach/detach, resolution changes, mixed DPI scaling, Explorer restarts (`TaskbarCreated`), and sleep/resume (`WM_POWERBROADCAST`).
- **Native Settings Window:** Direct2D + DirectWrite macOS-styled settings window with instant live apply and atomic JSON persistence (`%APPDATA%\MacDock\config.json`).

---

## Measured Performance

Measured on Windows 11 Pro (`10.0.26300`, x64, 1920×1080 @ 125% DPI):

| Metric | Measured Result |
|--------|-----------------|
| `MacDock.exe` (portable binary) | **1.29 MB** |
| `MacDock-Setup.exe` (installer) | **2.52 MB** |
| Idle RAM (Dock only, Working Set / Private) | **42.5 MB / 16.0 MB** |
| Idle RAM (Dock + Menu Bar + Popovers, WS / Private) | **52–53 MB / 28–31 MB** |
| Steady-State Idle CPU | **~0.00%** |
| Automated Tests (`cargo test`) | **16 / 16 passing** |

---

## Quick Start

### What's New in v2.1.0
- **All Monitors Support:** Mirror the **floating Dock** across every connected display with independent **Per-Monitor DPI** scaling and AppBar reservation, while keeping the **Top Menu Bar** cleanly on your primary monitor (**Settings → Displays → All Monitors**).
- **Clean Menu Bar & Control Center:** Live Display Brightness, Sound Volume, Now Playing Media controls, Wi-Fi scanner, Battery, Calendar, Spotlight (`Alt+Space`), Launchpad grid, and scrollable Pinned Apps.
- **Full-Screen macOS Launchpad Grid:** Clicking the **Launchpad** icon opens a translucent 7-column app grid overlay with instant keyboard search (`Esc` or click outside to close).
- **Now Playing Media Controls:** Added `⏮` · `⏯` · `⏭` media control card in **Control Center** (controls Spotify, YouTube in Chrome/Edge, VLC, and Media Player).
- **Global Keyboard Shortcuts:** `Alt+Space` for **Spotlight Search**, `Ctrl+Alt+M` to toggle **Mode A ↔ Mode B**, and `Ctrl+Alt+R` for instant **Taskbar Recovery**.
- **Scrollable Pinned Apps Tab:** Mouse-wheel scrolling + Prev/Next pagination in **Settings → Pinned Apps**.
- **GitHub Actions CI/CD:** Automated Windows build, test, and release packaging workflow.

### Option 1 — Installer (Recommended)
1. Download **[MacDock-Setup.exe](https://github.com/swapniltake1/ai-creativity/releases/download/v2.1.0/MacDock-Setup.exe)** from the `v2.1.0` release.
2. Run the installer (per-user install to `%LOCALAPPDATA%\Programs\MacDock`, **no admin required**).
3. Launch MacDock — automatic startup on Windows sign-in is enabled by default and can be toggled in **Settings → General**.

### Option 2 — Portable
Download **[MacDock.exe](https://github.com/swapniltake1/ai-creativity/releases/download/v2.1.0/MacDock.exe)** and run it from any folder.

### CLI Flags

| Flag | Description |
|------|-------------|
| *(none)* | Launch MacDock (single-instance protected) |
| `--startup` | Startup mode used by Windows `Run` registration |
| `--settings` | Launch MacDock or bring the existing Settings window forward |
| `--restore-taskbar` | Immediately restore the native Windows taskbar and clear recovery lock |
| `--quit` | Gracefully exit the running MacDock instance |

---

## Project Architecture

```text
MacDock/
├── src/
│   ├── main.rs                  # Entry point, CLI flags, single-instance guard
│   ├── lib.rs                   # Library exports for unit & integration tests
│   ├── core/                    # Orchestration, defaults discovery, live config
│   ├── dock/                    # Renderer, magnification, animation, menu bar, control center, icons
│   ├── models/                  # DockConfig, DockItem, PinnedApp, RunningApp, MonitorInfo
│   ├── services/                # Atomic JSON config, rolling file logs, crash recovery
│   ├── ui/                      # Native Direct2D Settings window & context menus
│   └── windows/                 # Win32 AppBar, taskbar, WinEventHook, Wi-Fi/audio/brightness, icons, startup
├── tests/                       # Unit & live Windows 11 integration tests
├── installer/MacDock.iss        # Inno Setup 6 installer script
├── resources/                   # Multi-size icon & resource metadata
└── docs/                        # Installation, uninstallation, recovery, test report & screenshots
```

---

## Build from Source

Prerequisites: Rust stable (`x86_64-pc-windows-gnu` or `msvc`), MinGW-w64 (for GNU target), and [Inno Setup 6](https://jrsoftware.org/isinfo.php) (optional, for packaging the installer).

```powershell
# Run unit & integration tests
cargo test

# Build optimized release executable
cargo build --release --bin MacDock

# Package MacDock-Setup.exe (optional)
ISCC.exe installer\MacDock.iss
```

---

## Documentation

- [Installation Guide](docs/INSTALLATION.md)
- [Uninstallation Guide](docs/UNINSTALLATION.md)
- [Windows Taskbar Recovery Guide](docs/TASKBAR_RECOVERY.md)
- [Test & Performance Report](docs/TEST_REPORT.md)

## Security & Privacy

- Zero telemetry, zero background network calls, and zero personal data collection.
- Runs strictly as the current user (`asInvoker`) — never requests administrator privileges.
- All taskbar changes are reversible and automatically undone on exit or crash recovery.
- Binaries are currently unsigned local builds, so Windows SmartScreen may show a warning on first run on a new PC.

## License

MIT License — see [LICENSE](../LICENSE) for details.

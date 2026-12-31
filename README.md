<div align="center">

# MacDock

**A lightweight, native Rust macOS Big Sur / Sequoia-style Dock, Top Menu Bar, and Control Center for Windows 11.**

[![Platform](https://img.shields.io/badge/Platform-Windows%2011%20x64-0078D4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/swapniltake1/ai-creativity/releases/tag/v2.2.0)
[![Language](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Direct2D-DEA584?style=flat-square&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Release](https://img.shields.io/badge/Release-v2.2.0-2EA043?style=flat-square)](https://github.com/swapniltake1/ai-creativity/releases/tag/v2.2.0)
[![License](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](#license)

[Download Installer (`MacDock-Setup.exe`)](https://github.com/swapniltake1/ai-creativity/releases/download/v2.2.0/MacDock-Setup.exe) · [MSIX Package (`MacDock-2.2.0.0-x64.msix`)](https://github.com/swapniltake1/ai-creativity/releases/download/v2.2.0/MacDock-2.2.0.0-x64.msix) · [Portable (`MacDock.exe`)](https://github.com/swapniltake1/ai-creativity/releases/download/v2.2.0/MacDock.exe) · [Installation](MacDock/docs/INSTALLATION.md) · [Recovery](MacDock/docs/TASKBAR_RECOVERY.md) · [Privacy](MacDock/docs/PRIVACY.md)

</div>

---

## Screenshots (`v2.2.0`)

### Dual-Monitor Setup — Top Menu Bar on Primary Only, Dock Mirrored Flush on Both Displays
![MacDock Dual-Monitor Setup](MacDock/docs/screenshots/v22-dual-monitor.jpg)

### Unified macOS Big Sur / Sequoia Squircle Icon Lineup
![MacDock Unified macOS Icons](MacDock/docs/screenshots/v22-dock-mac-icons.png)
<sub>Finder (File Explorer), Launchpad, Edge, Chrome, Copilot, Outlook, VS Code, Terminal, Notes (Notepad), Photos, Snipping Tool, Calculator, Microsoft Store, live-hands Clock, Settings, squircle-wrapped Antigravity, Downloads Stack & frosted-silver Trash Can</sub>

### Primary & Secondary Displays
<table>
  <tr>
    <td width="50%" align="center">
      <img src="MacDock/docs/screenshots/v22-primary-desktop.jpg" alt="MacDock Primary Monitor" />
      <br /><sub>Primary monitor with Top Menu Bar & floating Dock</sub>
    </td>
    <td width="50%" align="center">
      <img src="MacDock/docs/screenshots/v22-secondary-monitor.jpg" alt="MacDock Secondary Monitor" />
      <br /><sub>Secondary monitor — clean floating Dock only (no Menu Bar, zero gap)</sub>
    </td>
  </tr>
</table>

### Native Control Center & Wi-Fi Scanner
<table>
  <tr>
    <td width="64%" align="center">
      <img src="MacDock/docs/screenshots/v2-control-center-media.png" alt="MacDock Control Center with Media Controls" />
      <br /><sub>Live Display Brightness, Sound slider & global Now Playing controls</sub>
    </td>
    <td width="36%" align="center">
      <img src="MacDock/docs/screenshots/macdock-wifi-popover.png" alt="MacDock Wi-Fi Popover" />
      <br /><sub>Live Wi-Fi scanner popover (Native Wifi API)</sub>
    </td>
  </tr>
</table>

### Microsoft Store Assets (`1920×1080` PNG)
![MacDock Super Hero Banner](MacDock/docs/store-assets/store-super-hero-no-title-1920x1080.png)

<table>
  <tr>
    <td width="50%" align="center">
      <img src="MacDock/docs/store-assets/screenshot-v22-dual-monitor-1920x1080.png" alt="MacDock Store Dual Monitor 1920x1080" />
      <br /><sub>Store screenshot — Dual-Monitor Setup (`1920×1080` PNG)</sub>
    </td>
    <td width="50%" align="center">
      <img src="MacDock/docs/store-assets/screenshot-v22-secondary-1920x1080.png" alt="MacDock Store Secondary Monitor 1920x1080" />
      <br /><sub>Store screenshot — Secondary Monitor (`1920×1080` PNG)</sub>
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
- Custom crisp Direct2D macOS Big Sur / Sequoia squircle icons across **every** Dock item — **Finder** (File Explorer), **Launchpad**, **Edge**, **Chrome**, **Copilot**, **Outlook**, **VS Code**, **Terminal**, **Notes** (Notepad), **Photos**, **Snipping Tool**, **Calculator**, **Microsoft Store**, live-hands **Clock**, **Settings**, **Downloads Stack**, and frosted-silver **Trash Can** (with automatic glossy squircle wrapping for all third-party running apps).
- **Live DWM window preview thumbnails (`DwmRegisterThumbnail`)** on hover with click-to-activate and quick-close (`×`).
- **Downloads Stack** popover next to Trash showing the 8 most recent downloads with file badges and one-click open.
- **Smart full-screen auto-hide** for videos, F11 browsers, and games (per monitor).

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

Measured on Windows 11 Pro (`10.0.26300`, x64 — Dual Monitor: `\\.\DISPLAY1` 1920×1080 @ 125% DPI, `\\.\DISPLAY2` 1920×1080 @ 100% DPI):

| Metric | Measured Result |
|--------|-----------------|
| `MacDock.exe` (portable binary) | **1.36 MB** |
| `MacDock-Setup.exe` (installer) | **2.54 MB** |
| Idle RAM (single monitor, Working Set / Private) | **42.5 MB / 16.0 MB** |
| Live Dual-Monitor RAM (Dock + Menu Bar + Popovers, WS / Private) | **~61.9 MB / ~42.5 MB** |
| Steady-State Idle CPU | **~0.00%** |
| Automated Tests (`cargo test`) | **19 / 19 passing** |

---

## Quick Start

### What's New in v2.2.0
- **Unified macOS Squircle Icons:** Every Dock item now shares the exact same Big Sur / Sequoia squircle style (Finder, Launchpad, Edge, Chrome, Copilot, Outlook, VS Code, Terminal, Notes, Photos, Snipping Tool, Calculator, Store, live-hands Clock, Settings, Downloads Stack, Trash Can, and glossy squircle-wrapped third-party apps).
- **External Monitor AppBar Fix:** Dock AppBars always snap flush to each monitor's bottom edge with a settle re-check so no gap appears above the Dock on external monitors.
- **Smart Full-Screen Auto-Hide:** Automatically hides the Dock and Top Menu Bar on any monitor running a full-screen video, F11 browser, or game.
- **Live Window Preview Thumbnails:** GPU-composited `DwmRegisterThumbnail` hover strip with click-to-activate and quick-close (`×`).
- **Downloads Stack:** Frosted recent-downloads popover next to Recycle Bin (top 8 files with extension badges, relative timestamps, and one-click open).
- **Continuous Launch Bounce & Drag-to-Reorder Displacement:** Repeats gentle launch hops until the app opens; neighboring pinned icons visually slide aside while dragging.
- **Expanded Top Menu Bar Actions:** `File`, `Edit`, `View`, and `Window` wired to real active-window shortcuts (`Ctrl+N/O/S/W/Y/F`, Zoom, `F11`, Minimize, Maximize/Restore, Tile Left/Right, `Alt+Tab`).
- **Per-Monitor Secondary Dock Filter:** Optional toggle in **Settings → Displays** to filter secondary Docks to apps open on that display (Top Menu Bar stays on primary only).
- **Live Auto Dark/Light Theme Sync:** Updates immediately when Windows 11 switches light/dark mode.

### Option 1 — Installer (Recommended)
1. Download **[MacDock-Setup.exe](https://github.com/swapniltake1/ai-creativity/releases/download/v2.2.0/MacDock-Setup.exe)** (or [direct redirect-free link](https://raw.githubusercontent.com/swapniltake1/ai-creativity/main/releases/v2.2.0/MacDock-Setup.exe)) from the `v2.2.0` release.
2. Run the installer (per-user install to `%LOCALAPPDATA%\Programs\MacDock`, **no admin required**).
3. Launch MacDock — automatic startup on Windows sign-in is enabled by default and can be toggled in **Settings → General**.

### Option 2 — Portable
Download **[MacDock.exe](https://github.com/swapniltake1/ai-creativity/releases/download/v2.2.0/MacDock.exe)** and run it from any folder.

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
Set-Location MacDock

# Run unit & integration tests
cargo test

# Build optimized release executable
cargo build --release --bin MacDock

# Package MacDock-Setup.exe (optional)
ISCC.exe installer\MacDock.iss
```

---

## Documentation

- [Installation Guide](MacDock/docs/INSTALLATION.md)
- [Uninstallation Guide](MacDock/docs/UNINSTALLATION.md)
- [Windows Taskbar Recovery Guide](MacDock/docs/TASKBAR_RECOVERY.md)
- [Test & Performance Report](MacDock/docs/TEST_REPORT.md)
- [Privacy Policy](MacDock/docs/PRIVACY.md)
- [Microsoft Store Assets (`store-assets/`)](MacDock/docs/store-assets/)

## Security & Privacy

- Zero telemetry, zero background network calls, and zero personal data collection.
- Runs strictly as the current user (`asInvoker`) — never requests administrator privileges.
- All taskbar changes are reversible and automatically undone on exit or crash recovery.
- Binaries are currently unsigned local builds, so Windows SmartScreen may show a warning on first run on a new PC.

## License

MIT License — see [LICENSE](LICENSE) for details.

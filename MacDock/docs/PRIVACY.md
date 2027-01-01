# MacDock Privacy Policy

**Effective Date:** January 1, 2027  
**Applies to:** MacDock `v4.0.0` for Windows 11

MacDock respects your privacy. The application operates locally on your Windows 11 device.

## 1. Data Collection
MacDock does **not** collect, store, transmit, sell, or share personal information, usage analytics, telemetry, crash reports, or browsing history.

## 2. Network Access
- MacDock itself makes **no** background HTTP requests, analytics pings, or connections to remote servers.
- The **only** optional external action occurs if you explicitly press **Enter** or click the *"Search Google for..."* fallback inside Spotlight Search — which opens a standard URL in your default web browser.

## 3. Local System Information
To display live desktop status indicators and controls inside the Top Menu Bar, bottom-right Status Pill, Control Center, and Desktop Widget, MacDock reads local Windows APIs in real time:
- Wi-Fi connection status, SSID, and signal strength (`WlanQueryInterface`)
- Master audio volume and mute state (Core Audio)
- Laptop display brightness (`\\.\LCD` IOCTL, when supported)
- Battery charge/charging status (`GetSystemPowerStatus`)
- CPU utilization, physical RAM usage, and system uptime (`GetSystemTimes`, `GlobalMemoryStatusEx`, `GetTickCount64`)
- Local date/time, open window titles/icons, and recent `Downloads` filenames

All values are processed strictly in memory on your device and are never transmitted externally.

## 4. Local Configuration, Clipboard, Notes & Logs
- Preferences & pinned apps: `%APPDATA%\MacDock\config.json` (plus optional `config-backup.json` when you click **Export Config**)
- Local Clipboard History (when enabled; pauses when off, skips likely passwords/API keys/JWTs/private keys, optional auto-clear on exit): `%APPDATA%\MacDock\clipboard.json` — **never transmitted**
- Quick Notes Scratchpad: `%APPDATA%\MacDock\notes.txt`
- Taskbar recovery marker & backup: `%LOCALAPPDATA%\MacDock\taskbar_hidden.lock` & `workarea_backup.json` (removed automatically when taskbar is restored)
- Diagnostic logs: `%LOCALAPPDATA%\MacDock\logs\`

You can inspect or delete any of these files at any time.

## 5. Uninstallation
Uninstalling MacDock removes MacDock-owned files, clears `HKCU\...\Run` startup registration, and restores the native Windows taskbar if hidden. User settings in `%APPDATA%\MacDock\` are preserved unless deleted manually.

## 6. Contact
For privacy questions or support, please open an issue at:
https://github.com/swapniltake1/ai-creativity/issues

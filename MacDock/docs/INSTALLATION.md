# MacDock Installation Guide

## Option 1: Using the Installer (Recommended)

1. Run **`MacDock-Setup.exe`**. No administrator privileges are required.
2. Keep **"Launch MacDock automatically when Windows starts"** checked (enabled by default).
3. Optionally check **"Create a desktop shortcut"**.
4. Click **Install**.
5. Launch MacDock immediately at the end of setup.

MacDock installs to:
`%LOCALAPPDATA%\Programs\MacDock\MacDock.exe`

## Option 2: Portable Executable

1. Copy **`MacDock.exe`** to any folder you prefer.
2. Run `MacDock.exe`.
3. By default, MacDock runs in **Mode A** (native Windows taskbar remains visible) and registers automatic startup for the current user. You can disable startup anytime in **Settings → General**.

## First Launch Behavior

- Discovers installed Windows 11 apps (File Explorer, Edge/Chrome/Firefox, VS Code, Windows Terminal, Notepad, Calculator, Settings) and pins only those present on your system.
- Saves defaults to `%APPDATA%\MacDock\config.json`.
- Places a tray icon in the notification area for quick access to Settings and taskbar recovery.

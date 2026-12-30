# MacDock Uninstallation Guide

## Via Windows Settings

1. Open **Settings → Apps → Installed apps**.
2. Find **MacDock**.
3. Click **⋯ → Uninstall**.

The uninstaller automatically:
1. Executes `MacDock.exe --restore-taskbar` to ensure the native Windows taskbar is visible.
2. Signals any running instance via `--quit`.
3. Removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MacDock` and its `StartupApproved\Run` entry.
4. Removes Start Menu and Desktop shortcuts and deletes `%LOCALAPPDATA%\Programs\MacDock`.

## Optional Cleanup of User Preferences & Logs

To also delete saved settings and logs:

```powershell
Remove-Item -Recurse -Force "$env:APPDATA\MacDock" -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\MacDock" -ErrorAction SilentlyContinue
```

## Portable Removal

1. Right-click the MacDock tray icon → **Restore Windows Taskbar (Emergency)**.
2. Open **Settings → General** and turn off **Launch MacDock when Windows starts**.
3. Right-click tray icon → **Quit MacDock**.
4. Delete `MacDock.exe`.

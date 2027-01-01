# Windows Taskbar Recovery Guide

MacDock **never** terminates `explorer.exe`, **never** replaces the Windows shell, and **never** alters permanent system registry settings or Windows system files.

When **Mode B (Hide Windows Taskbar)** is active, MacDock:
1. Atomically saves the original taskbar AppBar state and primary work area to `%LOCALAPPDATA%\MacDock\workarea_backup.json` (`.tmp` + `sync_all` + `rename`).
2. Atomically writes a crash-recovery marker at `%LOCALAPPDATA%\MacDock\taskbar_hidden.lock`.
3. Sets Explorer's AppBar auto-hide bit and calls the reversible Win32 `ShowWindow(Shell_TrayWnd, SW_HIDE)` (plus any secondary monitor `Shell_SecondaryTrayWnd` handles).

Whenever MacDock restores the taskbar, it verifies actual visibility with `IsWindowVisible(Shell_TrayWnd)`, retries once if needed, logs the outcome, and removes the lock marker only after verification succeeds.

## Four Instant Ways to Restore the Windows Taskbar

1. **Global Emergency Hotkey:** Press **`Ctrl+Alt+R`** anytime.
2. **System Tray Icon / Menu Bar:** Right-click the MacDock tray icon → **Restore Windows Taskbar (Emergency)**, or open **Settings → Taskbar & Hide** → **Restore Windows Taskbar Now**.
3. **Command Line (works even if MacDock is frozen):**
   ```powershell
   MacDock.exe --restore-taskbar
   ```
   Or via Start Menu → **MacDock → Restore Windows Taskbar**.
4. **Automatic Recovery:**
   - Clean exit (`Quit MacDock`), Windows Sign-out (`WM_ENDSESSION`), Shutdown (`WM_QUERYENDSESSION`), or panic restores the taskbar automatically.
   - If MacDock was force-killed via Task Manager, launching `MacDock.exe` detects `taskbar_hidden.lock` and immediately restores and verifies the native taskbar.

## Manual Fallback (Without MacDock)

If you uninstalled MacDock manually while the taskbar was hidden, restarting Windows Explorer from Task Manager (**Ctrl+Shift+Esc → Processes → Windows Explorer → Restart**) immediately restores it.

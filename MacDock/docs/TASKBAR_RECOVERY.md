# Windows Taskbar Recovery Guide

MacDock **never** terminates `explorer.exe`, **never** replaces the Windows shell, and **never** alters permanent system registry settings or Windows system files.

When **Mode B (Hide Windows Taskbar)** is active, MacDock only calls the reversible Win32 `ShowWindow(Shell_TrayWnd, SW_HIDE)` (plus any secondary monitor `Shell_SecondaryTrayWnd` handles) and creates a lock file at `%LOCALAPPDATA%\MacDock\taskbar_hidden.lock`.

## Four Instant Ways to Restore the Windows Taskbar

1. **System Tray Icon:** Right-click the MacDock tray icon → **Restore Windows Taskbar (Emergency)**.
2. **MacDock Settings:** Open **Settings → Taskbar & Hide** → click **Restore Windows Taskbar Now**.
3. **Command Line (works even if MacDock is frozen):**
   ```powershell
   MacDock.exe --restore-taskbar
   ```
   Or via Start Menu → **MacDock → Restore Windows Taskbar**.
4. **Automatic Recovery:**
   - Clean exit (`Quit MacDock`), Windows Sign-out (`WM_ENDSESSION`), or panic restores the taskbar automatically.
   - If MacDock was force-killed via Task Manager, simply launching `MacDock.exe` detects `taskbar_hidden.lock` and restores the native taskbar immediately.

## Manual Fallback (Without MacDock)

If you uninstalled MacDock manually while the taskbar was hidden, restarting Windows Explorer from Task Manager (**Ctrl+Shift+Esc → Processes → Windows Explorer → Restart**) immediately restores it.

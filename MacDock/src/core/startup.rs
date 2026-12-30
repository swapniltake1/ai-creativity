use std::path::Path;

use crate::models::PinnedApp;

/// Discovers commonly installed Windows 11 applications to pre-populate the Dock
/// on first launch (only including executables that actually exist on this machine).
pub fn discover_default_pinned_apps() -> Vec<PinnedApp> {
    let mut apps = Vec::new();

    let candidates: &[(&str, &str, &str, Option<(&str, i32)>)] = &[
        (
            "File Explorer",
            r"C:\Windows\explorer.exe",
            "",
            None,
        ),
        (
            "Microsoft Edge",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            "",
            None,
        ),
        (
            "Google Chrome",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "",
            None,
        ),
        (
            "Firefox",
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
            "",
            None,
        ),
        (
            "VS Code",
            "%LOCALAPPDATA%\\Programs\\Microsoft VS Code\\Code.exe",
            "",
            None,
        ),
        (
            "Terminal",
            "%LOCALAPPDATA%\\Microsoft\\WindowsApps\\wt.exe",
            "",
            Some((r"C:\Windows\System32\imageres.dll", 282)),
        ),
        (
            "Notepad",
            r"C:\Windows\System32\notepad.exe",
            "",
            None,
        ),
        (
            "Calculator",
            r"C:\Windows\System32\calc.exe",
            "",
            None,
        ),
        (
            "Settings",
            "ms-settings:",
            "",
            None,
        ),
    ];

    for &(name, raw_target, args, icon_opt) in candidates {
        let target = crate::windows::shortcut_resolver::expand_env_vars(raw_target);
        let exists = target.eq_ignore_ascii_case("ms-settings:") || Path::new(&target).exists();
        if exists {
            let mut app = PinnedApp::new(name, &target).with_args(args);
            if let Some((ic_path, ic_idx)) = icon_opt {
                if Path::new(ic_path).exists() && !target.to_ascii_lowercase().ends_with("wt.exe") {
                    app = app.with_icon(ic_path, ic_idx);
                } else if target.eq_ignore_ascii_case("ms-settings:") && Path::new(ic_path).exists() {
                    app = app.with_icon(ic_path, ic_idx);
                }
            }
            apps.push(app);
        }
    }

    apps
}

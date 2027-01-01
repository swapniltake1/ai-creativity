use std::path::Path;

use crate::models::PinnedApp;

/// Discovers commonly installed Windows 11 applications to pre-populate the Dock
/// on first launch (only including executables that actually exist on this machine).
type DefaultAppCandidate = (&'static str, &'static str, &'static str, Option<(&'static str, i32)>);

pub fn discover_default_pinned_apps() -> Vec<PinnedApp> {
    let mut apps = Vec::new();

    let candidates: &[DefaultAppCandidate] = &[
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
            "Copilot",
            r"shell:AppsFolder\Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe!Microsoft.MicrosoftOfficeHub",
            "",
            None,
        ),
        (
            "Outlook",
            r"shell:AppsFolder\Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows",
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
            None,
        ),
        (
            "Notepad",
            r"C:\Windows\System32\notepad.exe",
            "",
            None,
        ),
        (
            "Photos",
            r"shell:AppsFolder\Microsoft.OneDrive.Photos_8wekyb3d8bbwe!OneDrive.App",
            "",
            None,
        ),
        (
            "Snipping Tool",
            r"shell:AppsFolder\Microsoft.ScreenSketch_8wekyb3d8bbwe!App",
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
            "Microsoft Store",
            r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App",
            "",
            None,
        ),
        (
            "Clock",
            r"shell:AppsFolder\Microsoft.WindowsAlarms_8wekyb3d8bbwe!App",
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
        let lower = target.to_ascii_lowercase();
        let exists = lower.eq_ignore_ascii_case("ms-settings:")
            || lower.starts_with("shell:appsfolder\\")
            || Path::new(&target).exists();
        if exists {
            let mut app = PinnedApp::new(name, &target).with_args(args);
            if let Some((ic_path, ic_idx)) = icon_opt {
                if Path::new(ic_path).exists()
                    && (!target.to_ascii_lowercase().ends_with("wt.exe")
                        || target.eq_ignore_ascii_case("ms-settings:"))
                {
                    app = app.with_icon(ic_path, ic_idx);
                }
            }
            apps.push(app);
        }
    }

    apps
}

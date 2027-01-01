use std::path::Path;
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHObjectProperties, SHQueryRecycleBinW, ShellExecuteW, ShellLink, SHOP_FILEPATH,
    SHQUERYRBINFO, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Metadata resolved from a Windows `.lnk` shortcut file.
#[derive(Debug, Clone)]
pub struct ResolvedShortcut {
    pub target: String,
    pub arguments: String,
    pub icon_path: Option<String>,
    pub icon_index: i32,
}

/// Resolves a `.lnk` file using `IShellLinkW` + `IPersistFile`.
/// Assumes COM is initialized on the calling thread (`COINIT_APARTMENTTHREADED`).
pub fn resolve_lnk(lnk_path: &Path) -> Option<ResolvedShortcut> {
    if !lnk_path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
    {
        return None;
    }

    // SAFETY: Standard Shell COM interface calls on an initialized STA thread.
    unsafe {
        let shell_link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = shell_link.cast().ok()?;
        let path_w = HSTRING::from(lnk_path.as_os_str());
        persist.Load(PCWSTR(path_w.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        let _ = shell_link.GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32);
        let target = utf16_to_string(&target_buf);
        if target.is_empty() {
            return None;
        }

        let mut args_buf = [0u16; 1024];
        let _ = shell_link.GetArguments(&mut args_buf);
        let arguments = utf16_to_string(&args_buf);

        let mut icon_buf = [0u16; 1024];
        let mut icon_index: i32 = 0;
        let _ = shell_link.GetIconLocation(&mut icon_buf, &mut icon_index);
        let icon_str = utf16_to_string(&icon_buf);
        let icon_path = if icon_str.is_empty() {
            None
        } else {
            Some(expand_env_vars(&icon_str))
        };

        Some(ResolvedShortcut {
            target: expand_env_vars(&target),
            arguments,
            icon_path,
            icon_index,
        })
    }
}

/// Launches an executable, shortcut, or shell URI (`ms-settings:`, `shell:RecycleBinFolder`).
pub fn launch_target(target: &str, arguments: &str) -> Result<(), String> {
    if target.trim().is_empty() {
        return Err("Empty launch target".to_string());
    }

    let expanded_target = expand_env_vars(target);
    let expanded_args = expand_env_vars(arguments);

    let target_w = HSTRING::from(expanded_target.as_str());
    let args_w = HSTRING::from(expanded_args.as_str());
    let params = if expanded_args.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(args_w.as_ptr())
    };

    let working_dir = Path::new(&expanded_target).parent().and_then(|p| {
        if p.as_os_str().is_empty()
            || expanded_target.contains(':') && !expanded_target.contains('\\')
        {
            None
        } else {
            Some(HSTRING::from(p.as_os_str()))
        }
    });
    let dir_ptr = working_dir
        .as_ref()
        .map(|s| PCWSTR(s.as_ptr()))
        .unwrap_or(PCWSTR::null());

    // SAFETY: `ShellExecuteW` with valid null-terminated wide strings.
    let result = unsafe {
        ShellExecuteW(
            HWND(std::ptr::null_mut()),
            w!("open"),
            PCWSTR(target_w.as_ptr()),
            params,
            dir_ptr,
            SW_SHOWNORMAL,
        )
    };

    if (result.0 as isize) <= 32 {
        tracing::warn!(
            "ShellExecuteW failed for '{}' (code {})",
            expanded_target,
            result.0 as isize
        );
        Err(format!(
            "Failed to launch '{}' (error {})",
            target, result.0 as isize
        ))
    } else {
        tracing::info!("Launched '{}'", expanded_target);
        Ok(())
    }
}

/// Opens Windows Explorer with the specified executable highlighted.
pub fn open_file_location(target: &str) {
    let expanded = expand_env_vars(target);
    let path = Path::new(&expanded);
    if path.exists() {
        let arg = format!("/select,\"{}\"", expanded);
        let _ = launch_target("explorer.exe", &arg);
    }
}

/// Opens the native Windows Properties dialog for a file.
pub fn show_properties(hwnd: HWND, target: &str) {
    let expanded = expand_env_vars(target);
    let target_w = HSTRING::from(expanded.as_str());
    unsafe {
        let _ = SHObjectProperties(
            hwnd,
            SHOP_FILEPATH,
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
        );
    }
}

/// Returns `(item_count, total_bytes)` inside the Windows Recycle Bin.
pub fn query_recycle_bin_stats() -> (u64, u64) {
    unsafe {
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        if SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() {
            (info.i64NumItems.max(0) as u64, info.i64Size.max(0) as u64)
        } else {
            (0, 0)
        }
    }
}

/// Returns `true` if the Windows Recycle Bin currently contains at least one item.
pub fn is_recycle_bin_nonempty() -> bool {
    query_recycle_bin_stats().0 > 0
}

/// Opens Windows' native confirmation prompt to empty the Recycle Bin cleanly.
pub fn empty_recycle_bin(hwnd: HWND) -> bool {
    extern "system" {
        fn SHEmptyRecycleBinW(hwnd: HWND, root_path: PCWSTR, flags: u32) -> i32;
    }
    unsafe {
        // Flags = 0 keeps Windows' standard confirmation + progress + sound.
        SHEmptyRecycleBinW(hwnd, PCWSTR::null(), 0) == 0
    }
}

/// Expands `%ENV_VAR%` tokens inside Windows paths.
pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            let mut var = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '%' {
                    closed = true;
                    break;
                }
                var.push(next);
            }
            if closed && !var.is_empty() {
                if let Ok(val) = std::env::var(&var) {
                    out.push_str(&val);
                } else {
                    out.push('%');
                    out.push_str(&var);
                    out.push('%');
                }
            } else {
                out.push('%');
                out.push_str(&var);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn utf16_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

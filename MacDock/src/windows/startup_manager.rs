use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE,
    REG_SZ,
};

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const STARTUP_APPROVED_PATH: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const VALUE_NAME: PCWSTR = w!("MacDock");

/// Checks whether MacDock is registered in `HKCU\...\Run` and not disabled in
/// `StartupApproved\Run`. Does not require administrator privileges.
pub fn is_startup_enabled() -> bool {
    let has_run_entry = unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY_PATH,
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let mut size: u32 = 0;
            let res = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, Some(&mut size));
            let _ = RegCloseKey(hkey);
            res.is_ok() && size > 0
        } else {
            false
        }
    };

    if !has_run_entry {
        return false;
    }

    // Check Windows 11 StartupApproved flag: byte 0 == 0x02 or 0x06 means enabled; 0x03 means disabled by user.
    let disabled_by_user = unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_PATH,
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let mut data = [0u8; 16];
            let mut size = data.len() as u32;
            let res = RegQueryValueExW(
                hkey,
                VALUE_NAME,
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            res.is_ok() && size >= 1 && (data[0] == 0x03 || data[0] == 0x01)
        } else {
            false
        }
    };

    !disabled_by_user
}

/// Registers MacDock to launch automatically at Windows sign-in (`--startup` flag)
/// using the current user's Run key and marks it enabled in StartupApproved.
pub fn enable_startup(exe_path: &Path) -> Result<(), String> {
    let cmd = format!("\"{}\" --startup", exe_path.display());
    let wide_cmd: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_slice =
        unsafe { std::slice::from_raw_parts(wide_cmd.as_ptr() as *const u8, wide_cmd.len() * 2) };

    // SAFETY: Standard HKCU per-user registry write; no admin rights required.
    unsafe {
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY_PATH,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if status.is_err() {
            return Err(format!("Failed to open HKCU\\Run: {:?}", status));
        }
        let set_res = RegSetValueExW(hkey, VALUE_NAME, 0, REG_SZ, Some(byte_slice));
        let _ = RegCloseKey(hkey);
        if set_res.is_err() {
            return Err(format!("Failed to write startup value: {:?}", set_res));
        }

        // Also ensure StartupApproved\Run marks MacDock enabled (0x02 followed by zeros).
        let mut approved_key = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_PATH,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut approved_key,
            None,
        )
        .is_ok()
        {
            let enabled_bytes: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            let _ = RegSetValueExW(
                approved_key,
                VALUE_NAME,
                0,
                REG_BINARY,
                Some(&enabled_bytes),
            );
            let _ = RegCloseKey(approved_key);
        }
    }

    tracing::info!("Enabled automatic startup: {}", cmd);
    Ok(())
}

/// Removes MacDock's automatic startup entry cleanly.
pub fn disable_startup() -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_SET_VALUE, &mut hkey).is_ok() {
            let _ = RegDeleteValueW(hkey, VALUE_NAME);
            let _ = RegCloseKey(hkey);
        }
        let mut approved_key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_PATH,
            0,
            KEY_SET_VALUE,
            &mut approved_key,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(approved_key, VALUE_NAME);
            let _ = RegCloseKey(approved_key);
        }
    }

    tracing::info!("Disabled automatic startup");
    Ok(())
}

/// Synchronizes startup registration to match `enabled`.
/// Skips registration when running from a temporary cargo test executable.
pub fn sync_startup(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().to_ascii_lowercase();
    if exe_str.contains("\\deps\\") {
        // Don't register test harness binaries into user's Startup key.
        return Ok(());
    }
    if enabled {
        enable_startup(&exe)
    } else {
        disable_startup()
    }
}

/// Returns the raw registered command string in `HKCU\...\Run`, if present.
pub fn current_startup_command() -> Option<String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY_PATH,
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut size: u32 = 0;
        let query = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, Some(&mut size));
        if query.is_err() || size < 2 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let res = RegQueryValueExW(
            hkey,
            VALUE_NAME,
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(hkey);
        if res.is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let _ = HSTRING::new();
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

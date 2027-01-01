//! Per-app Windows Core Audio session enumerator & volume controller.
//! Uses `IAudioSessionManager2` + `IAudioSessionEnumerator` + `ISimpleAudioVolume`
//! directly (zero external crates, zero polling threads).

use windows::core::Interface;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone)]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub volume_pct: u32,
    pub muted: bool,
}

/// Lists active per-application audio output sessions (e.g., Chrome, Spotify, VLC).
pub fn list_audio_sessions() -> Vec<AppAudioSession> {
    let mut out = Vec::new();
    let mut seen_pids = std::collections::HashSet::new();
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
        else {
            return out;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return out;
        };
        let Ok(mgr): windows::core::Result<IAudioSessionManager2> =
            device.Activate(CLSCTX_INPROC_SERVER, None)
        else {
            return out;
        };
        let Ok(sess_enum) = mgr.GetSessionEnumerator() else {
            return out;
        };
        let count = sess_enum.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl) = sess_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2): windows::core::Result<IAudioSessionControl2> = ctrl.cast() else {
                continue;
            };
            let pid = ctrl2.GetProcessId().unwrap_or(0);
            if pid == 0 || !seen_pids.insert(pid) {
                continue;
            }
            let Ok(simple_vol): windows::core::Result<ISimpleAudioVolume> = ctrl.cast() else {
                continue;
            };
            let level = simple_vol
                .GetMasterVolume()
                .ok()
                .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u32)
                .unwrap_or(100);
            let muted = simple_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let name = friendly_process_name(pid).unwrap_or_else(|| format!("App {}", pid));
            out.push(AppAudioSession {
                pid,
                name,
                volume_pct: level,
                muted,
            });
        }
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    out.truncate(6);
    out
}

/// Adjusts the volume (`0.0..=1.0`) for all audio sessions owned by `target_pid`.
pub fn set_app_volume(target_pid: u32, fraction: f32) -> bool {
    let clamped = fraction.clamp(0.0, 1.0);
    let mut updated = false;
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return false;
        };
        let Ok(mgr): windows::core::Result<IAudioSessionManager2> =
            device.Activate(CLSCTX_INPROC_SERVER, None)
        else {
            return false;
        };
        let Ok(sess_enum) = mgr.GetSessionEnumerator() else {
            return false;
        };
        let count = sess_enum.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl) = sess_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2): windows::core::Result<IAudioSessionControl2> = ctrl.cast() else {
                continue;
            };
            if ctrl2.GetProcessId().unwrap_or(0) == target_pid {
                if let Ok(sv) = ctrl.cast::<ISimpleAudioVolume>() {
                    if sv.SetMasterVolume(clamped, std::ptr::null()).is_ok() {
                        if clamped > 0.01 {
                            let _ = sv.SetMute(false, std::ptr::null());
                        }
                        updated = true;
                    }
                }
            }
        }
    }
    updated
}

/// Toggles mute on all audio sessions owned by `target_pid`.
pub fn toggle_app_mute(target_pid: u32) -> Option<bool> {
    let mut result = None;
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
        let sess_enum = mgr.GetSessionEnumerator().ok()?;
        let count = sess_enum.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl) = sess_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2): windows::core::Result<IAudioSessionControl2> = ctrl.cast() else {
                continue;
            };
            if ctrl2.GetProcessId().unwrap_or(0) == target_pid {
                if let Ok(sv) = ctrl.cast::<ISimpleAudioVolume>() {
                    let cur = sv.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let next = !cur;
                    if sv.SetMute(next, std::ptr::null()).is_ok() {
                        result = Some(next);
                    }
                }
            }
        }
    }
    result
}

fn friendly_process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = std::path::Path::new(&full)
            .file_stem()
            .and_then(|s| s.to_str())?
            .to_string();
        let clean = match stem.to_ascii_lowercase().as_str() {
            "msedge" => "Microsoft Edge".to_string(),
            "chrome" => "Google Chrome".to_string(),
            "code" => "VS Code".to_string(),
            "spotify" => "Spotify".to_string(),
            "vlc" => "VLC".to_string(),
            "discord" => "Discord".to_string(),
            "firefox" => "Firefox".to_string(),
            _ => stem,
        };
        Some(clean)
    }
}

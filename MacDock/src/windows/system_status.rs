use std::mem::size_of;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_current_connection, wlan_interface_state_connected, WlanCloseHandle,
    WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_LWIN,
};

/// Live snapshot of system indicators shown in the MacDock Status Pill.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemStatus {
    pub wifi_connected: bool,
    /// Signal quality `0..=100` when Wi-Fi is connected.
    pub wifi_signal: u32,
    pub wifi_ssid: String,
    /// Master output volume `0..=100` when available.
    pub volume_percent: Option<u32>,
    pub volume_muted: bool,
    /// Battery charge `0..=100` (`None` on desktop PCs without a battery).
    pub battery_percent: Option<u32>,
    pub battery_charging: bool,
    /// Formatted time string (e.g. `10:42 AM`).
    pub time_text: String,
    /// Formatted short date string (e.g. `30 Dec`).
    pub date_text: String,
    /// Single-line Apple macOS Menu Bar clock (e.g. `Wed 30 Dec  11:03 AM`).
    pub macos_clock_text: String,
}

impl SystemStatus {
    pub fn capture() -> Self {
        let (wifi_connected, wifi_signal, wifi_ssid) = query_wifi_status();
        let (volume_percent, volume_muted) = query_audio_volume();
        let (battery_percent, battery_charging) = query_battery_status();
        let (time_text, date_text, macos_clock_text) = query_clock_text();

        Self {
            wifi_connected,
            wifi_signal,
            wifi_ssid,
            volume_percent,
            volume_muted,
            battery_percent,
            battery_charging,
            time_text,
            date_text,
            macos_clock_text,
        }
    }
}

/// Queries live Wi-Fi connection state, signal strength (0-100), and SSID via Native Wifi API.
fn query_wifi_status() -> (bool, u32, String) {
    unsafe {
        let mut negotiated_version: u32 = 0;
        let mut client_handle = HANDLE(std::ptr::null_mut());
        if WlanOpenHandle(2, None, &mut negotiated_version, &mut client_handle) != 0 {
            return (false, 0, String::new());
        }

        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut result = (false, 0u32, String::new());

        if WlanEnumInterfaces(client_handle, None, &mut list_ptr) == 0 && !list_ptr.is_null() {
            let list = &*list_ptr;
            let count = list.dwNumberOfItems as usize;
            let base = list.InterfaceInfo.as_ptr();
            for i in 0..count {
                let info = &*base.add(i);
                if info.isState == wlan_interface_state_connected {
                    let mut data_size: u32 = 0;
                    let mut data_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                    let qres = WlanQueryInterface(
                        client_handle,
                        &info.InterfaceGuid,
                        wlan_intf_opcode_current_connection,
                        None,
                        &mut data_size,
                        &mut data_ptr,
                        None,
                    );
                    if qres == 0 && !data_ptr.is_null() {
                        let attrs = &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
                        let signal = attrs.wlanAssociationAttributes.wlanSignalQuality.min(100);
                        let ssid_len = (attrs.wlanAssociationAttributes.dot11Ssid.uSSIDLength as usize)
                            .min(attrs.wlanAssociationAttributes.dot11Ssid.ucSSID.len());
                        let ssid = String::from_utf8_lossy(
                            &attrs.wlanAssociationAttributes.dot11Ssid.ucSSID[..ssid_len],
                        )
                        .trim()
                        .to_string();
                        WlanFreeMemory(data_ptr);
                        result = (true, signal, ssid);
                        break;
                    } else {
                        result = (true, 75, "Wi-Fi".to_string());
                        break;
                    }
                }
            }
            WlanFreeMemory(list_ptr as *mut _);
        }

        let _ = WlanCloseHandle(client_handle, None);
        result
    }
}

/// Queries live system master audio volume (0..=100) and mute state via Windows Core Audio.
fn query_audio_volume() -> (Option<u32>, bool) {
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
        else {
            return (None, false);
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return (None, false);
        };
        let Ok(vol): windows::core::Result<IAudioEndpointVolume> =
            device.Activate(CLSCTX_INPROC_SERVER, None)
        else {
            return (None, false);
        };
        let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        let level = vol
            .GetMasterVolumeLevelScalar()
            .ok()
            .map(|f| (f.clamp(0.0, 1.0) * 100.0).round() as u32);
        (level, muted)
    }
}

/// Queries battery percentage and AC charging status via `GetSystemPowerStatus`.
fn query_battery_status() -> (Option<u32>, bool) {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_err() {
            return (None, false);
        }
        // 128 = no system battery, 255 = unknown.
        if (status.BatteryFlag & 128) != 0 || status.BatteryLifePercent == 255 {
            return (None, false);
        }
        let pct = (status.BatteryLifePercent as u32).min(100);
        let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
        (Some(pct), charging)
    }
}

/// Formats local time & short date matching macOS menu bar style.
fn query_clock_text() -> (String, String, String) {
    let st = unsafe { GetLocalTime() };
    let (hour12, ampm) = match st.wHour {
        0 => (12, "AM"),
        1..=11 => (st.wHour, "AM"),
        12 => (12, "PM"),
        h => (h - 12, "PM"),
    };
    let weekday = match st.wDayOfWeek {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        _ => "",
    };
    let month = match st.wMonth {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    };
    let time_text = format!("{}:{:02} {}", hour12, st.wMinute, ampm);
    let date_text = format!("{} {}", st.wDay, month);
    let macos_clock = format!("{} {}  {}", weekday, date_text, time_text);
    (time_text, date_text, macos_clock)
}

/// Triggers `Win+A` to open the native Windows 11 Quick Settings flyout (Wi-Fi, Bluetooth, Volume, Brightness).
pub fn open_quick_settings() {
    send_win_chord(VIRTUAL_KEY(b'A' as u16));
}

/// Triggers `Win+N` to open the native Windows 11 Notification Center & Calendar flyout.
pub fn open_notifications() {
    send_win_chord(VIRTUAL_KEY(b'N' as u16));
}

/// Triggers `Win+S` to open Windows 11 Search (Spotlight equivalent).
pub fn open_search() {
    send_win_chord(VIRTUAL_KEY(b'S' as u16));
}

pub fn send_win_key(key: u8) {
    send_win_chord(VIRTUAL_KEY(key as u16));
}

pub fn open_task_view() {
    send_win_chord(VIRTUAL_KEY(0x09));
}

pub fn send_ctrl_key(key: u8) {
    let ctrl = VIRTUAL_KEY(0x11);
    let vk = VIRTUAL_KEY(key as u16);
    let make = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [make(ctrl, false), make(vk, false), make(vk, true), make(ctrl, true)];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn send_alt_f4() {
    let alt = VIRTUAL_KEY(0x12);
    let f4 = VIRTUAL_KEY(0x73);
    let make = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [make(alt, false), make(f4, false), make(f4, true), make(alt, true)];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Taps the Windows key to open the native Start Menu (Launchpad equivalent).
pub fn open_start_menu() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn send_win_chord(key: VIRTUAL_KEY) {
    let make = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make(VK_LWIN, false),
        make(key, false),
        make(key, true),
        make(VK_LWIN, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

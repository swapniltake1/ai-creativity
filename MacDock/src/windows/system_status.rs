use std::mem::size_of;
use std::sync::Mutex;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_interface_state_connected, wlan_intf_opcode_current_connection, WlanCloseHandle,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle,
    WlanQueryInterface, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN,
};

static PREV_CPU_TIMES: Mutex<(u64, u64, u64)> = Mutex::new((0, 0, 0));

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
    /// Laptop display brightness `0..=100` when supported.
    pub brightness_percent: Option<u32>,
    /// Battery charge `0..=100` (`None` on desktop PCs without a battery).
    pub battery_percent: Option<u32>,
    pub battery_charging: bool,
    /// Formatted time string (e.g. `10:42 AM`).
    pub time_text: String,
    /// Formatted short date string (e.g. `30 Dec`).
    pub date_text: String,
    /// Single-line Apple macOS Menu Bar clock (e.g. `Wed 30 Dec  11:03 AM`).
    pub macos_clock_text: String,
    /// Live total CPU utilization (`0..=100`).
    pub cpu_percent: u32,
    /// Used physical RAM in GB (rounded to 0.1).
    pub ram_used_gb: f32,
    /// Total physical RAM in GB.
    pub ram_total_gb: f32,
    /// Memory utilization percentage (`0..=100`).
    pub ram_percent: u32,
    /// Human-readable system uptime (`4h 12m`, `2d 5h`).
    pub uptime_text: String,
}

impl SystemStatus {
    pub fn capture() -> Self {
        let (wifi_connected, wifi_signal, wifi_ssid) = query_wifi_status();
        let (volume_percent, volume_muted) = query_audio_volume();
        let brightness_percent = query_display_brightness();
        let (battery_percent, battery_charging) = query_battery_status();
        let (time_text, date_text, macos_clock_text) = query_clock_text();
        let cpu_percent = query_cpu_percent();
        let (ram_used_gb, ram_total_gb, ram_percent) = query_ram_usage();
        let uptime_text = query_uptime_text();

        Self {
            wifi_connected,
            wifi_signal,
            wifi_ssid,
            volume_percent,
            volume_muted,
            brightness_percent,
            battery_percent,
            battery_charging,
            time_text,
            date_text,
            macos_clock_text,
            cpu_percent,
            ram_used_gb,
            ram_total_gb,
            ram_percent,
            uptime_text,
        }
    }

    /// Formats the Menu Bar clock honoring 24h / seconds / date preferences.
    pub fn formatted_clock(&self, use_24h: bool, show_seconds: bool, show_date: bool) -> String {
        let st = unsafe { GetLocalTime() };
        format_menubar_clock(
            st.wDayOfWeek,
            st.wDay,
            st.wMonth,
            st.wHour,
            st.wMinute,
            st.wSecond,
            use_24h,
            show_seconds,
            show_date,
        )
    }

    /// Compact single-chip telemetry label for the Menu Bar (`CPU 7% · 6.4G`).
    pub fn compact_sys_label(&self) -> String {
        format!("CPU {}% · {:.1}G", self.cpu_percent, self.ram_used_gb)
    }
}

/// Pure helper to format macOS-style Menu Bar clock strings.
#[allow(clippy::too_many_arguments)]
pub fn format_menubar_clock(
    day_of_week_idx: u16,
    day: u16,
    month_idx: u16,
    hour24: u16,
    minute: u16,
    second: u16,
    use_24h: bool,
    show_seconds: bool,
    show_date: bool,
) -> String {
    let time_part = if use_24h {
        if show_seconds {
            format!("{:02}:{:02}:{:02}", hour24, minute, second)
        } else {
            format!("{:02}:{:02}", hour24, minute)
        }
    } else {
        let (h12, ampm) = match hour24 {
            0 => (12, "AM"),
            1..=11 => (hour24, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        if show_seconds {
            format!("{}:{:02}:{:02} {}", h12, minute, second, ampm)
        } else {
            format!("{}:{:02} {}", h12, minute, ampm)
        }
    };
    if !show_date {
        return time_part;
    }
    let weekday = match day_of_week_idx {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        _ => "",
    };
    let month = match month_idx {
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
    format!("{} {} {}  {}", weekday, day, month, time_part)
}

/// Computes live system CPU usage (`0..=100`) from `GetSystemTimes` deltas (zero threads, zero crates).
fn query_cpu_percent() -> u32 {
    unsafe {
        let mut idle = windows::Win32::Foundation::FILETIME::default();
        let mut kernel = windows::Win32::Foundation::FILETIME::default();
        let mut user = windows::Win32::Foundation::FILETIME::default();
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
            return 0;
        }
        let to_u64 = |ft: windows::Win32::Foundation::FILETIME| {
            ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
        };
        let i = to_u64(idle);
        let k = to_u64(kernel);
        let u = to_u64(user);
        let Ok(mut prev) = PREV_CPU_TIMES.lock() else {
            return 0;
        };
        let (pi, pk, pu) = *prev;
        *prev = (i, k, u);
        if pk == 0 && pu == 0 {
            return 0;
        }
        let di = i.saturating_sub(pi);
        let dk = k.saturating_sub(pk);
        let du = u.saturating_sub(pu);
        let total = dk.saturating_add(du);
        if total == 0 {
            return 0;
        }
        let busy = total.saturating_sub(di);
        ((busy as f64 / total as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u32
    }
}

/// Reads physical RAM usage via `GlobalMemoryStatusEx` (`<1 µs`, zero allocations).
fn query_ram_usage() -> (f32, f32, u32) {
    unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_err() || ms.ullTotalPhys == 0 {
            return (0.0, 0.0, 0);
        }
        let gb = 1024.0 * 1024.0 * 1024.0;
        let total = ms.ullTotalPhys as f64 / gb;
        let used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys) as f64 / gb;
        (used as f32, total as f32, ms.dwMemoryLoad.min(100))
    }
}

/// Reads formatted Windows uptime since last boot (`3d 4h`, `5h 18m`, `12m`).
fn query_uptime_text() -> String {
    let total_mins = unsafe { GetTickCount64() } / 60_000;
    format_uptime_minutes(total_mins)
}

pub fn format_uptime_minutes(total_mins: u64) -> String {
    let days = total_mins / (60 * 24);
    let hours = (total_mins / 60) % 24;
    let mins = total_mins % 60;
    if days > 0 {
        format!("{}d {}h", days, hours)
    } else if hours > 0 {
        format!("{}h {}m", hours, mins)
    } else {
        format!("{}m", mins.max(1))
    }
}

/// Enables or disables Caffeine / Keep Awake mode via `SetThreadExecutionState` (zero CPU/RAM).
pub fn set_keep_awake(enabled: bool) {
    unsafe {
        let flags = if enabled {
            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        let _ = SetThreadExecutionState(flags);
    }
}

/// Gently trims unused working-set pages from MacDock's own process memory.
/// Returns `(before_mb, after_mb)` so users can see real memory savings.
pub fn trim_working_set() -> (f64, f64) {
    let before = current_process_working_set_mb();
    extern "system" {
        fn SetProcessWorkingSetSize(
            hprocess: *mut core::ffi::c_void,
            min_size: usize,
            max_size: usize,
        ) -> i32;
    }
    unsafe {
        let hproc = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(hproc.0, usize::MAX, usize::MAX);
    }
    let after = current_process_working_set_mb();
    (before, after)
}

/// Returns current process working-set RAM in megabytes.
pub fn current_process_working_set_mb() -> f64 {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct PROCESS_MEMORY_COUNTERS {
        cb: u32,
        PageFaultCount: u32,
        PeakWorkingSetSize: usize,
        WorkingSetSize: usize,
        QuotaPeakPagedPoolUsage: usize,
        QuotaPagedPoolUsage: usize,
        QuotaPeakNonPagedPoolUsage: usize,
        QuotaNonPagedPoolUsage: usize,
        PagefileUsage: usize,
        PeakPagefileUsage: usize,
    }
    extern "system" {
        fn K32GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            ppsmemcounters: *mut PROCESS_MEMORY_COUNTERS,
            cb: u32,
        ) -> i32;
    }
    unsafe {
        let mut pmc = std::mem::zeroed::<PROCESS_MEMORY_COUNTERS>();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let hproc = GetCurrentProcess();
        if K32GetProcessMemoryInfo(hproc.0, &mut pmc, pmc.cb) != 0 {
            pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    }
}

/// Adjusts system master volume by `delta_pct` (e.g. `+4` or `-4`) for mouse-wheel gestures.
pub fn nudge_audio_volume(delta_pct: i32) -> Option<u32> {
    let (cur, _) = query_audio_volume();
    let cur_pct = cur.unwrap_or(50) as i32;
    let next_pct = (cur_pct + delta_pct).clamp(0, 100) as u32;
    if set_audio_volume(next_pct as f32 / 100.0) {
        Some(next_pct)
    } else {
        None
    }
}

/// Pure helper mapping cursor position to one of 4 screen hot corners.
pub fn detect_hot_corner(
    px: i32,
    py: i32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    threshold_px: i32,
) -> Option<u8> {
    let t = threshold_px.max(2);
    let near_l = px <= left + t && px >= left - 2;
    let near_r = px >= right - t && px <= right + 2;
    let near_t = py <= top + t && py >= top - 2;
    let near_b = py >= bottom - t && py <= bottom + 2;
    match (near_l, near_r, near_t, near_b) {
        (true, _, true, _) => Some(0), // Top-Left
        (_, true, true, _) => Some(1), // Top-Right
        (true, _, _, true) => Some(2), // Bottom-Left
        (_, true, _, true) => Some(3), // Bottom-Right
        _ => None,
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
                        let ssid_len = (attrs.wlanAssociationAttributes.dot11Ssid.uSSIDLength
                            as usize)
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

/// Real nearby Wi-Fi network entry returned by Native Wifi API.
#[derive(Debug, Clone)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u32,
    pub connected: bool,
    pub secured: bool,
}

/// Enumerates nearby Wi-Fi networks using `WlanGetAvailableNetworkList`.
pub fn list_wifi_networks() -> Vec<WifiNetwork> {
    let mut nets: Vec<WifiNetwork> = Vec::new();
    unsafe {
        let mut negotiated: u32 = 0;
        let mut handle = HANDLE(std::ptr::null_mut());
        if WlanOpenHandle(2, None, &mut negotiated, &mut handle) != 0 {
            return nets;
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list_ptr) == 0 && !list_ptr.is_null() {
            let list = &*list_ptr;
            if list.dwNumberOfItems > 0 {
                let info = &*list.InterfaceInfo.as_ptr();
                let mut avail_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
                if WlanGetAvailableNetworkList(handle, &info.InterfaceGuid, 0, None, &mut avail_ptr)
                    == 0
                    && !avail_ptr.is_null()
                {
                    let avail = &*avail_ptr;
                    let base = avail.Network.as_ptr();
                    for i in 0..avail.dwNumberOfItems as usize {
                        let n = &*base.add(i);
                        let len = (n.dot11Ssid.uSSIDLength as usize).min(n.dot11Ssid.ucSSID.len());
                        let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len])
                            .trim()
                            .to_string();
                        if ssid.is_empty() {
                            continue;
                        }
                        let connected = (n.dwFlags & 0x00000001) != 0; // WLAN_AVAILABLE_NETWORK_CONNECTED
                        let secured = n.bSecurityEnabled.as_bool();
                        let signal = n.wlanSignalQuality.min(100);
                        if let Some(existing) = nets.iter_mut().find(|x| x.ssid == ssid) {
                            existing.connected |= connected;
                            if signal > existing.signal {
                                existing.signal = signal;
                            }
                        } else {
                            nets.push(WifiNetwork {
                                ssid,
                                signal,
                                connected,
                                secured,
                            });
                        }
                    }
                    WlanFreeMemory(avail_ptr as *mut _);
                }
            }
            WlanFreeMemory(list_ptr as *mut _);
        }
        let _ = WlanCloseHandle(handle, None);
    }
    nets.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal.cmp(&a.signal))
    });
    nets.truncate(7);
    nets
}

/// Sets the real Windows master output volume (`0.0..=1.0`).
pub fn set_audio_volume(fraction: f32) -> bool {
    let clamped = fraction.clamp(0.0, 1.0);
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return false;
        };
        let Ok(vol): windows::core::Result<IAudioEndpointVolume> =
            device.Activate(CLSCTX_INPROC_SERVER, None)
        else {
            return false;
        };
        let ok = vol
            .SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .is_ok();
        if ok && clamped > 0.01 {
            let _ = vol.SetMute(false, std::ptr::null());
        }
        ok
    }
}

/// Toggles master audio mute state and returns the new muted flag.
pub fn toggle_audio_mute() -> Option<bool> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let vol: IAudioEndpointVolume = device.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
        let current = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        let next = !current;
        vol.SetMute(next, std::ptr::null()).ok()?;
        Some(next)
    }
}

/// Queries laptop display brightness (`0..=100`) natively via `\\.\LCD` IOCTL (<0.1 ms, no admin).
pub fn query_display_brightness() -> Option<u32> {
    use windows::core::w;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;

    #[repr(C)]
    #[derive(Default)]
    struct DisplayBrightness {
        policy: u8,
        ac_brightness: u8,
        dc_brightness: u8,
    }

    extern "system" {
        fn DeviceIoControl(
            hdevice: HANDLE,
            code: u32,
            in_buf: *const core::ffi::c_void,
            in_size: u32,
            out_buf: *mut core::ffi::c_void,
            out_size: u32,
            bytes_returned: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }

    unsafe {
        let handle = CreateFileW(
            w!("\\\\.\\LCD"),
            GENERIC_READ_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let mut info = DisplayBrightness::default();
        let mut ret: u32 = 0;
        let ok = DeviceIoControl(
            handle,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            std::ptr::null(),
            0,
            &mut info as *mut _ as *mut _,
            size_of::<DisplayBrightness>() as u32,
            &mut ret,
            std::ptr::null_mut(),
        );
        let _ = CloseHandle(handle);
        if ok != 0 && ret >= 3 {
            let level = if info.policy == 1 {
                info.ac_brightness
            } else {
                info.dc_brightness
            };
            Some((level as u32).min(100))
        } else {
            None
        }
    }
}

/// Sets laptop display brightness (`0..=100`) natively via `\\.\LCD` IOCTL (<0.1 ms, no admin).
pub fn set_display_brightness(percent: u32) -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

    #[repr(C)]
    struct DisplayBrightness {
        policy: u8,
        ac_brightness: u8,
        dc_brightness: u8,
    }

    extern "system" {
        fn DeviceIoControl(
            hdevice: HANDLE,
            code: u32,
            in_buf: *const core::ffi::c_void,
            in_size: u32,
            out_buf: *mut core::ffi::c_void,
            out_size: u32,
            bytes_returned: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
    }

    let level = percent.clamp(0, 100) as u8;
    unsafe {
        let Ok(handle) = CreateFileW(
            w!("\\\\.\\LCD"),
            GENERIC_READ_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        ) else {
            return false;
        };
        let info = DisplayBrightness {
            policy: 3, // DISPLAYPOLICY_BOTH (updates active AC & DC cleanly)
            ac_brightness: level,
            dc_brightness: level,
        };
        let mut ret: u32 = 0;
        let ok = DeviceIoControl(
            handle,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            &info as *const _ as *const _,
            size_of::<DisplayBrightness>() as u32,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        );
        let _ = CloseHandle(handle);
        ok != 0
    }
}

/// Returns current local date components `(year, month 1..=12, day 1..=31)`.
pub fn local_ymd() -> (i32, u32, u32) {
    let st = unsafe { GetLocalTime() };
    (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
}

/// Returns local `(hour_24, minute, second)` for live analog clock hands.
pub fn local_hms() -> (u32, u32, u32) {
    let st = unsafe { GetLocalTime() };
    (st.wHour as u32, st.wMinute as u32, st.wSecond as u32)
}

/// Returns days in a given month (Gregorian calendar, leap-year aware).
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Computes day-of-week (`0 = Sun .. 6 = Sat`) using Sakamoto's algorithm.
pub fn day_of_week(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    ((y + y / 4 - y / 100 + y / 400 + T[(month as usize - 1) % 12] + day as i32) % 7) as u32
}

pub fn send_win_key(key: u8) {
    send_win_chord(VIRTUAL_KEY(key as u16));
}

pub fn open_clipboard_history() {
    send_win_chord(VIRTUAL_KEY(b'V' as u16));
}

pub fn open_emoji_picker() {
    send_win_chord(VIRTUAL_KEY(0xBE)); // VK_OEM_PERIOD (Win+.)
}

pub fn lock_workstation() {
    extern "system" {
        fn LockWorkStation() -> i32;
    }
    unsafe {
        if LockWorkStation() == 0 {
            tracing::warn!("Win32 LockWorkStation returned 0");
        }
    }
}

pub fn open_task_view() {
    send_win_chord(VIRTUAL_KEY(0x09));
}

/// Copies a plain UTF-8 string to the Windows clipboard using native Win32 APIs
/// (`OpenClipboard` / `GlobalAlloc` / `SetClipboardData(CF_UNICODETEXT)`).
/// Zero shell spawning, zero injection risk, instant execution.
pub fn copy_text_to_clipboard(text: &str) {
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    extern "system" {
        fn OpenClipboard(hwnd: *mut core::ffi::c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn CloseClipboard() -> i32;
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut core::ffi::c_void;
        fn GlobalLock(hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn GlobalUnlock(hmem: *mut core::ffi::c_void) -> i32;
        fn GlobalFree(hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * size_of::<u16>();
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            tracing::warn!("OpenClipboard failed");
            return;
        }
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if !hmem.is_null() {
            let dst = GlobalLock(hmem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                let _ = GlobalUnlock(hmem);
                if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                    let _ = GlobalFree(hmem);
                    tracing::warn!("SetClipboardData failed");
                }
            } else {
                let _ = GlobalFree(hmem);
            }
        }
        let _ = CloseClipboard();
    }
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
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make(ctrl, false),
        make(vk, false),
        make(vk, true),
        make(ctrl, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn send_vk(vk_code: u16) {
    let vk = VIRTUAL_KEY(vk_code);
    let make = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [make(vk, false), make(vk, true)];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn send_alt_tab() {
    let alt = VIRTUAL_KEY(0x12);
    let tab = VIRTUAL_KEY(0x09);
    let make = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make(alt, false),
        make(tab, false),
        make(tab, true),
        make(alt, true),
    ];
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
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make(alt, false),
        make(f4, false),
        make(f4, true),
        make(alt, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Sends a global Windows media key (`VK_MEDIA_PREV_TRACK`, `VK_MEDIA_PLAY_PAUSE`, `VK_MEDIA_NEXT_TRACK`).
pub fn send_media_key(vk_code: u16) {
    let vk = VIRTUAL_KEY(vk_code);
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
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
                    wVk: vk,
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

pub fn media_prev() {
    send_media_key(0xB1); // VK_MEDIA_PREV_TRACK
}

pub fn media_play_pause() {
    send_media_key(0xB3); // VK_MEDIA_PLAY_PAUSE
}

pub fn media_next() {
    send_media_key(0xB0); // VK_MEDIA_NEXT_TRACK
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
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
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

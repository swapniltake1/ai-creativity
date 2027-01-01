//! Centralized System Information Service — single source of truth for
//! CPU, RAM, Battery, Network/Wi-Fi, Display Brightness, Volume, Storage (`C:\`),
//! and Uptime. All UI panels consume this shared snapshot instead of calling
//! Windows APIs independently.

use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

use crate::windows::system_status::SystemStatus;

/// Cached system disk usage for the primary OS drive (`C:\`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DiskSnapshot {
    pub free_gb: f32,
    pub total_gb: f32,
    pub used_percent: u32,
}

/// Unified system snapshot shared across Menu Bar, Status Pill, Control Center,
/// Desktop Widget, Spotlight, and Notifications.
#[derive(Debug, Clone)]
pub struct UnifiedSnapshot {
    pub status: SystemStatus,
    pub disk: DiskSnapshot,
}

pub struct SystemInfoService {
    cached: UnifiedSnapshot,
    last_refresh: Instant,
    last_disk_refresh: Instant,
    min_interval: Duration,
}

impl SystemInfoService {
    pub fn new(min_interval: Duration) -> Self {
        let now = Instant::now();
        Self {
            cached: UnifiedSnapshot {
                status: SystemStatus::capture(),
                disk: query_primary_disk(),
            },
            last_refresh: now,
            last_disk_refresh: now,
            min_interval,
        }
    }

    /// Returns the latest shared snapshot without re-polling Windows APIs.
    pub fn snapshot(&self) -> &UnifiedSnapshot {
        &self.cached
    }

    /// Refreshes cached telemetry only when `min_interval` has elapsed.
    /// Disk usage refreshes lazily once every 60 seconds.
    pub fn refresh_if_due(&mut self) -> bool {
        if self.last_refresh.elapsed() < self.min_interval {
            return false;
        }
        self.cached.status = SystemStatus::capture();
        self.last_refresh = Instant::now();
        if self.last_disk_refresh.elapsed() >= Duration::from_secs(60) {
            self.cached.disk = query_primary_disk();
            self.last_disk_refresh = Instant::now();
        }
        true
    }

    /// Forces an immediate fresh sample (e.g., when user opens Control Center).
    pub fn force_refresh(&mut self) -> &UnifiedSnapshot {
        self.cached.status = SystemStatus::capture();
        self.last_refresh = Instant::now();
        if self.last_disk_refresh.elapsed() >= Duration::from_secs(15) {
            self.cached.disk = query_primary_disk();
            self.last_disk_refresh = Instant::now();
        }
        &self.cached
    }
}

/// Queries free/total space on `C:\` via `GetDiskFreeSpaceExW` (`< 0.1 ms`, zero crates).
pub fn query_primary_disk() -> DiskSnapshot {
    unsafe {
        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        if GetDiskFreeSpaceExW(
            w!("C:\\"),
            Some(&mut free_avail),
            Some(&mut total_bytes),
            Some(&mut total_free),
        )
        .is_ok()
            && total_bytes > 0
        {
            let gb = 1024.0 * 1024.0 * 1024.0;
            let free_gb = (free_avail as f64 / gb) as f32;
            let total_gb = (total_bytes as f64 / gb) as f32;
            let used = total_bytes.saturating_sub(free_avail);
            let used_percent = ((used as f64 / total_bytes as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u32;
            DiskSnapshot {
                free_gb,
                total_gb,
                used_percent,
            }
        } else {
            DiskSnapshot::default()
        }
    }
}

/// Formats a concise one-line summary for Spotlight (`"disk"` / `"cpu"` / `"ram"`).
pub fn format_disk_summary(d: DiskSnapshot) -> String {
    if d.total_gb <= 0.0 {
        return "Storage unavailable".to_string();
    }
    format!(
        "C:\\ {:.1} GB free of {:.0} GB ({}% used)",
        d.free_gb, d.total_gb, d.used_percent
    )
}

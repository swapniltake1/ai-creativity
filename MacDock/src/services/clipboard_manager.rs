//! Lightweight, privacy-first local Clipboard Manager.
//!
//! - Uses `GetClipboardSequenceNumber()` on the existing UI timer (zero background threads).
//! - Local-only storage (`%APPDATA%\MacDock\clipboard.json` when enabled).
//! - Never collects when paused or disabled.
//! - Heuristic filter skips likely passwords/tokens/secrets when enabled.
//! - Zero network access; integrated directly into Spotlight (`clip:` or typing).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub text: String,
    pub pinned: bool,
    pub timestamp_secs: u64,
}

pub struct ClipboardManager {
    entries: Vec<ClipboardEntry>,
    last_seq: u32,
    max_entries: usize,
    paused: bool,
    skip_sensitive: bool,
}

impl ClipboardManager {
    pub fn new(max_entries: usize, skip_sensitive: bool) -> Self {
        let entries = load_from_path(&clipboard_path());
        Self {
            entries,
            last_seq: current_clipboard_seq(),
            max_entries: max_entries.clamp(5, 100),
            paused: false,
            skip_sensitive,
        }
    }

    pub fn set_options(&mut self, max_entries: usize, paused: bool, skip_sensitive: bool) {
        self.max_entries = max_entries.clamp(5, 100);
        self.paused = paused;
        self.skip_sensitive = skip_sensitive;
        self.trim();
    }

    /// Cheap poll (`< 0.01 ms`) checking only `GetClipboardSequenceNumber()`.
    /// Reads clipboard text **only** when the OS sequence number actually changed.
    pub fn poll_if_changed(&mut self, enabled: bool) -> bool {
        if !enabled || self.paused {
            self.last_seq = current_clipboard_seq();
            return false;
        }
        let seq = current_clipboard_seq();
        if seq == self.last_seq {
            return false;
        }
        self.last_seq = seq;
        if let Some(text) = read_clipboard_unicode_text() {
            return self.push_text(text, now_unix_secs());
        }
        false
    }

    /// Inserts a text snippet into history (deduplicated, respects sensitive filter).
    pub fn push_text(&mut self, raw: String, timestamp_secs: u64) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 8192 {
            return false;
        }
        if self.skip_sensitive && looks_sensitive(trimmed) {
            return false;
        }
        let normalized = raw.replace("\r\n", "\n");
        if let Some(pos) = self.entries.iter().position(|e| e.text == normalized) {
            let existing_pin = self.entries[pos].pinned;
            self.entries.remove(pos);
            self.entries.insert(
                0,
                ClipboardEntry {
                    text: normalized,
                    pinned: existing_pin,
                    timestamp_secs,
                },
            );
        } else {
            self.entries.insert(
                0,
                ClipboardEntry {
                    text: normalized,
                    pinned: false,
                    timestamp_secs,
                },
            );
        }
        self.trim();
        self.persist();
        true
    }

    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }

    pub fn search(&self, query: &str) -> Vec<&ClipboardEntry> {
        let q = query.trim().to_ascii_lowercase();
        let mut out: Vec<&ClipboardEntry> = self
            .entries
            .iter()
            .filter(|e| q.is_empty() || e.text.to_ascii_lowercase().contains(&q))
            .collect();
        out.sort_by_key(|e| (!e.pinned, std::cmp::Reverse(e.timestamp_secs)));
        out
    }

    pub fn clear_unpinned(&mut self) {
        self.entries.retain(|e| e.pinned);
        self.persist();
    }

    pub fn clear_all(&mut self) {
        self.entries.clear();
        self.persist();
    }

    fn trim(&mut self) {
        while self.entries.len() > self.max_entries {
            if let Some(idx) = self.entries.iter().rposition(|e| !e.pinned) {
                self.entries.remove(idx);
            } else {
                break;
            }
        }
    }

    fn persist(&self) {
        let _ = save_to_path(&clipboard_path(), &self.entries);
    }
}

/// Heuristic filter to avoid storing obvious API keys, JWTs, private keys, or password assignments.
pub fn looks_sensitive(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }
    if text.starts_with("sk-") && text.len() > 24 && !text.contains(' ') {
        return true;
    }
    if text.starts_with("ghp_") && text.len() > 24 && !text.contains(' ') {
        return true;
    }
    if text.starts_with("AKIA") && text.len() >= 20 && !text.contains(' ') {
        return true;
    }
    if text.starts_with("eyJ") && text.matches('.').count() == 2 && !text.contains(' ') {
        return true;
    }
    if (lower.starts_with("password=")
        || lower.starts_with("secret=")
        || lower.starts_with("token="))
        && text.len() > 10
    {
        return true;
    }
    false
}

pub fn clipboard_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MacDock")
        .join("clipboard.json")
}

pub fn load_from_path(path: &Path) -> Vec<ClipboardEntry> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_to_path(path: &Path, entries: &[ClipboardEntry]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(entries)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes())?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn current_clipboard_seq() -> u32 {
    extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    unsafe { GetClipboardSequenceNumber() }
}

fn read_clipboard_unicode_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    extern "system" {
        fn OpenClipboard(hwnd: *mut core::ffi::c_void) -> i32;
        fn GetClipboardData(format: u32) -> *mut core::ffi::c_void;
        fn CloseClipboard() -> i32;
        fn GlobalLock(hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn GlobalUnlock(hmem: *mut core::ffi::c_void) -> i32;
    }
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 8192 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = Some(String::from_utf16_lossy(slice));
                let _ = GlobalUnlock(handle);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

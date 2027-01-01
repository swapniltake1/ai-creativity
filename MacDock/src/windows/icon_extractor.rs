use std::collections::HashMap;
use std::mem::size_of;
use std::path::Path;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, SelectObject, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Controls::IImageList;
use windows::Win32::UI::Shell::{
    ExtractIconExW, SHGetFileInfoW, SHGetImageList, SHGetStockIconInfo, SHFILEINFOW, SHGFI_ICON,
    SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHGSI_ICON, SHGSI_LARGEICON, SHIL_EXTRALARGE, SHIL_JUMBO,
    SHSTOCKICONID, SHSTOCKICONINFO, SIID_RECYCLER, SIID_RECYCLERFULL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, GCLP_HICON, HICON, ICONINFO,
    ICON_BIG, SMTO_ABORTIFHUNG, WM_GETICON,
};

use super::shortcut_resolver::expand_env_vars;

/// Raw premultiplied 32-bit BGRA pixel buffer suitable for instant Direct2D bitmap upload.
#[derive(Debug, Clone)]
pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA bytes (`width * height * 4`).
    pub bgra_premultiplied: Vec<u8>,
}

/// High-resolution icon extractor with in-memory caching.
pub struct IconExtractor {
    cache: HashMap<String, Option<RgbaIcon>>,
}

impl Default for IconExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl IconExtractor {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// Retrieves or extracts a cached high-resolution icon for an item.
    pub fn get_icon(
        &mut self,
        cache_key: &str,
        target: &str,
        icon_path: Option<&str>,
        icon_index: i32,
        hwnd_hint: Option<isize>,
    ) -> Option<&RgbaIcon> {
        if !self.cache.contains_key(cache_key) {
            let icon = extract_best_icon(target, icon_path, icon_index, hwnd_hint);
            self.cache.insert(cache_key.to_string(), icon);
        }
        self.cache.get(cache_key).and_then(|o| o.as_ref())
    }

    /// Invalidates a single key (e.g., Recycle Bin full/empty toggle).
    pub fn invalidate(&mut self, cache_key: &str) {
        self.cache.remove(cache_key);
    }
}

/// Public single-shot icon extractor used by bitmap caches that discard CPU pixels after upload.
pub fn extract_icon_once(
    target: &str,
    icon_path: Option<&str>,
    icon_index: i32,
    hwnd_hint: Option<isize>,
) -> Option<RgbaIcon> {
    extract_best_icon(target, icon_path, icon_index, hwnd_hint)
}

fn extract_stock_icon(siid: SHSTOCKICONID) -> Option<RgbaIcon> {
    unsafe {
        let mut idx_info = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        if SHGetStockIconInfo(
            siid,
            windows::Win32::UI::Shell::SHGSI_SYSICONINDEX,
            &mut idx_info,
        )
        .is_ok()
        {
            for list_id in [SHIL_JUMBO, SHIL_EXTRALARGE] {
                if let Ok(image_list) = SHGetImageList::<IImageList>(list_id as i32) {
                    if let Ok(hicon) = image_list.GetIcon(idx_info.iSysImageIndex, 0x0001) {
                        if !hicon.0.is_null() {
                            let converted = hicon_to_bgra_premultiplied(hicon);
                            let _ = DestroyIcon(hicon);
                            if let Some(img) = converted {
                                if !is_mostly_transparent(&img) {
                                    return Some(img);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut info = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        if SHGetStockIconInfo(siid, SHGSI_ICON | SHGSI_LARGEICON, &mut info).is_ok()
            && !info.hIcon.0.is_null()
        {
            let converted = hicon_to_bgra_premultiplied(info.hIcon);
            let _ = DestroyIcon(info.hIcon);
            return converted;
        }
    }
    None
}

fn extract_best_icon(
    target: &str,
    icon_path: Option<&str>,
    icon_index: i32,
    hwnd_hint: Option<isize>,
) -> Option<RgbaIcon> {
    let expanded_target = expand_env_vars(target);

    // 0. Authentic Windows shell stock icons for Recycle Bin & Settings (immune to dll index drift).
    if expanded_target.eq_ignore_ascii_case("shell:RecycleBinFolder") {
        let siid = if super::shortcut_resolver::is_recycle_bin_nonempty() {
            SIID_RECYCLERFULL
        } else {
            SIID_RECYCLER
        };
        if let Some(icon) = extract_stock_icon(siid) {
            return Some(icon);
        }
    }
    if expanded_target.eq_ignore_ascii_case("ms-settings:") {
        // Rendered by a crisp vector macOS-style Settings gear squircle in renderer.rs.
        return None;
    }

    // 1. Custom explicit icon path (PNG/ICO/EXE/DLL)
    if let Some(ip) = icon_path {
        let expanded = expand_env_vars(ip);
        let p = Path::new(&expanded);
        if p.exists() {
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("png")
                    || ext.eq_ignore_ascii_case("jpg")
                    || ext.eq_ignore_ascii_case("bmp")
                {
                    if let Some(img) = load_image_with_wic(&expanded) {
                        return Some(img);
                    }
                }
            }
            if let Some(icon) = extract_from_indexed_file(&expanded, icon_index) {
                return Some(icon);
            }
        }
    }

    let target_path = Path::new(&expanded_target);

    // 2. Shell Jumbo (256x256) / ExtraLarge (48x48) icon from executable/file path
    if target_path.exists() {
        if let Some(icon) = extract_shell_jumbo_icon(&expanded_target) {
            return Some(icon);
        }
        if let Some(icon) = extract_from_indexed_file(&expanded_target, 0) {
            return Some(icon);
        }
    }

    // 3. Running window HICON via WM_GETICON / class icon (great for UWP / dynamic icons)
    if let Some(h) = hwnd_hint {
        if let Some(icon) = extract_from_hwnd(HWND(h as *mut _)) {
            return Some(icon);
        }
    }

    None
}

fn extract_shell_jumbo_icon(path: &str) -> Option<RgbaIcon> {
    let path_w = HSTRING::from(path);
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if res == 0 {
            return None;
        }

        for list_id in [SHIL_JUMBO, SHIL_EXTRALARGE] {
            if let Ok(image_list) = SHGetImageList::<IImageList>(list_id as i32) {
                if let Ok(hicon) = image_list.GetIcon(shfi.iIcon, 0x0001) {
                    if !hicon.0.is_null() {
                        let converted = hicon_to_bgra_premultiplied(hicon);
                        let _ = DestroyIcon(hicon);
                        if let Some(img) = converted {
                            if !is_mostly_transparent(&img) {
                                return Some(img);
                            }
                        }
                    }
                }
            }
        }

        // Fallback: classic SHGFI_ICON | SHGFI_LARGEICON
        let mut shfi_icon = SHFILEINFOW::default();
        let res2 = SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi_icon),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res2 != 0 && !shfi_icon.hIcon.0.is_null() {
            let converted = hicon_to_bgra_premultiplied(shfi_icon.hIcon);
            let _ = DestroyIcon(shfi_icon.hIcon);
            return converted;
        }
    }
    None
}

fn extract_from_indexed_file(path: &str, index: i32) -> Option<RgbaIcon> {
    let path_w = HSTRING::from(path);
    unsafe {
        let mut large = HICON::default();
        let extracted = ExtractIconExW(PCWSTR(path_w.as_ptr()), index, Some(&mut large), None, 1);
        if extracted > 0 && !large.0.is_null() {
            let converted = hicon_to_bgra_premultiplied(large);
            let _ = DestroyIcon(large);
            return converted;
        }
    }
    None
}

fn extract_from_hwnd(hwnd: HWND) -> Option<RgbaIcon> {
    unsafe {
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            80,
            Some(&mut result),
        );
        if result != 0 {
            if let Some(img) = hicon_to_bgra_premultiplied(HICON(result as *mut _)) {
                return Some(img);
            }
        }
        let class_icon = GetClassLongPtrW(hwnd, GCLP_HICON);
        if class_icon != 0 {
            if let Some(img) = hicon_to_bgra_premultiplied(HICON(class_icon as *mut _)) {
                return Some(img);
            }
        }
    }
    None
}

fn load_image_with_wic(path: &str) -> Option<RgbaIcon> {
    let path_w = HSTRING::from(path);
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(path_w.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let mut w = 0u32;
        let mut h = 0u32;
        converter.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 1024 || h > 1024 {
            return None;
        }
        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .ok()?;
        Some(RgbaIcon {
            width: w,
            height: h,
            bgra_premultiplied: buf,
        })
    }
}

/// Converts an `HICON` into a top-down premultiplied BGRA byte buffer.
fn hicon_to_bgra_premultiplied(hicon: HICON) -> Option<RgbaIcon> {
    unsafe {
        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            return None;
        }

        let hbm_color = icon_info.hbmColor;
        let hbm_mask = icon_info.hbmMask;

        let result = (|| {
            if hbm_color.0.is_null() {
                return None;
            }
            let mut bm = BITMAP::default();
            if GetObjectW(
                hbm_color,
                size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut _ as *mut _),
            ) == 0
            {
                return None;
            }
            let width = bm.bmWidth.max(0) as u32;
            let height = bm.bmHeight.max(0) as u32;
            if width == 0 || height == 0 || width > 512 || height > 512 {
                return None;
            }

            let hdc = CreateCompatibleDC(None);
            if hdc.0.is_null() {
                return None;
            }

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let old = SelectObject(hdc, hbm_color);
            let lines = GetDIBits(
                hdc,
                hbm_color,
                0,
                height,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            SelectObject(hdc, old);
            let _ = DeleteDC(hdc);

            if lines == 0 {
                return None;
            }

            // Detect icons without an explicit alpha channel (all A == 0).
            let has_alpha = pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
            if !has_alpha {
                for p in pixels.as_chunks_mut::<4>().0 {
                    p[3] = 255;
                }
            } else {
                // Premultiply RGB by alpha for Direct2D `D2D1_ALPHA_MODE_PREMULTIPLIED`.
                for p in pixels.as_chunks_mut::<4>().0 {
                    let a = p[3] as u32;
                    p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
                    p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
                    p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
                }
            }

            Some(RgbaIcon {
                width,
                height,
                bgra_premultiplied: pixels,
            })
        })();

        if !hbm_color.0.is_null() {
            let _ = DeleteObject(hbm_color);
        }
        if !hbm_mask.0.is_null() {
            let _ = DeleteObject(hbm_mask);
        }

        result
    }
}

/// Filters out jumbo icons where only the top-left 32x32 or 48x48 corner contains pixels
/// or everything is transparent.
fn is_mostly_transparent(icon: &RgbaIcon) -> bool {
    let total = (icon.width * icon.height) as usize;
    if total == 0 {
        return true;
    }
    let opaque = icon
        .bgra_premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 20)
        .count();
    opaque * 100 < total * 3
}

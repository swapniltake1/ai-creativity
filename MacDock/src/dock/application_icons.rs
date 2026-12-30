use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DCRenderTarget, D2D1_BITMAP_PROPERTIES,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::windows::icon_extractor::{extract_icon_once, RgbaIcon};

/// Manages Direct2D bitmap uploads for extracted icons without retaining
/// duplicate raw CPU pixel buffers in memory.
pub struct ApplicationIconCache {
    bitmaps: HashMap<String, Option<ID2D1Bitmap>>,
}

impl Default for ApplicationIconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ApplicationIconCache {
    pub fn new() -> Self {
        Self {
            bitmaps: HashMap::new(),
        }
    }

    /// Drops cached Direct2D bitmaps (e.g., when recreating render target after DPI change).
    pub fn drop_bitmaps(&mut self) {
        self.bitmaps.clear();
    }

    pub fn invalidate(&mut self, key: &str) {
        self.bitmaps.remove(key);
    }

    pub fn clear_all(&mut self) {
        self.bitmaps.clear();
    }

    /// Returns a ready-to-draw `ID2D1Bitmap` for an item, extracting and uploading lazily.
    pub fn get_or_load(
        &mut self,
        rt: &ID2D1DCRenderTarget,
        key: &str,
        target: &str,
        icon_path: Option<&str>,
        icon_index: i32,
        hwnd_hint: Option<isize>,
    ) -> Option<&ID2D1Bitmap> {
        if !self.bitmaps.contains_key(key) {
            let bmp = extract_icon_once(target, icon_path, icon_index, hwnd_hint)
                .and_then(|rgba| upload_bitmap(rt, &rgba));
            self.bitmaps.insert(key.to_string(), bmp);
        }
        self.bitmaps.get(key).and_then(|o| o.as_ref())
    }
}

fn upload_bitmap(rt: &ID2D1DCRenderTarget, icon: &RgbaIcon) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };

    let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
        width: icon.width,
        height: icon.height,
    };

    // SAFETY: `bgra_premultiplied` has exact length `width * height * 4` and lives through `CreateBitmap`.
    unsafe {
        rt.CreateBitmap(
            size,
            Some(icon.bgra_premultiplied.as_ptr() as *const _),
            icon.width * 4,
            &props,
        )
        .ok()
    }
}

/// Deterministic pleasant squircle palette for fallback app badges when no exe icon exists.
pub fn fallback_badge_color(name: &str) -> (f32, f32, f32) {
    let hash: u32 = name
        .bytes()
        .fold(5381u32, |acc, b| acc.wrapping_mul(33).wrapping_add(b as u32));
    const PALETTE: &[(f32, f32, f32)] = &[
        (0.22, 0.56, 0.96), // macOS Blue
        (0.36, 0.78, 0.52), // Mint Green
        (0.95, 0.42, 0.34), // Coral Red
        (0.62, 0.42, 0.94), // Iris Purple
        (0.98, 0.64, 0.18), // Amber
        (0.18, 0.74, 0.84), // Cyan
        (0.92, 0.38, 0.66), // Pink
    ];
    PALETTE[(hash as usize) % PALETTE.len()]
}

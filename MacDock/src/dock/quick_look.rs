//! macOS-style Graphical Quick Look Preview (`MacDockQuickLookWindow`).
//!
//! - Renders real **images** (`.png`, `.jpg`, `.jpeg`, `.bmp`, `.gif`, `.webp`) via native Windows Imaging Component (WIC).
//! - Renders crisp **text / code previews** (`.txt`, `.md`, `.rs`, `.json`, `.toml`, `.log`, `.py`, `.js`, `.css`, `.html`, `.xml`, `.csv`).
//! - Displays **metadata summary** (size, modified time, type) for any other file or folder.
//! - Zero external crates, zero idle RAM (DIB and bitmap freed immediately when closed).

use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow, GWLP_USERDATA,
    IDC_ARROW, SW_HIDE, SW_SHOW, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONUP,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::shortcut_resolver;

const QL_CLASS: PCWSTR = w!("MacDockQuickLookWindow");
const SHADOW_PAD: f32 = 16.0;
const CARD_W: f32 = 640.0;
const CARD_H: f32 = 460.0;

static PENDING_QUICK_LOOK: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Stores a path to be opened by the main-thread Quick Look window (avoids unsafe pointers across messages).
pub fn request_quick_look(path: PathBuf) {
    if let Ok(mut slot) = PENDING_QUICK_LOOK.lock() {
        *slot = Some(path);
    }
}

/// Takes and clears any pending Quick Look preview request.
pub fn take_quick_look_request() -> Option<PathBuf> {
    PENDING_QUICK_LOOK.lock().ok()?.take()
}

enum PreviewContent {
    Image(ID2D1Bitmap, u32, u32),
    Text(String),
    Meta(String),
}

struct QuickLookState {
    visible: bool,
    is_dark: bool,
    scale: f32,
    accent_rgb: (f32, f32, f32),
    path: PathBuf,
    title: String,
    subtitle: String,
    content: Option<PreviewContent>,
    open_btn: D2D_RECT_F,
    close_btn: D2D_RECT_F,
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_code: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    win_x: i32,
    win_y: i32,
}

pub struct QuickLook {
    hwnd: HWND,
}

/// Returns true if a path can be previewed cleanly in Quick Look (image or small text file).
pub fn is_previewable_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let e = ext.to_ascii_lowercase();
    is_image_ext(&e) || is_text_ext(&e)
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "ico" | "tif" | "tiff"
    )
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "rs"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "log"
            | "py"
            | "js"
            | "ts"
            | "css"
            | "html"
            | "xml"
            | "csv"
            | "ini"
            | "cfg"
            | "ps1"
            | "bat"
            | "sql"
    )
}

impl QuickLook {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(ql_wndproc),
                hInstance: hinst.into(),
                lpszClassName: QL_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                QL_CLASS,
                w!("Quick Look"),
                WS_POPUP,
                0,
                0,
                100,
                100,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                ..Default::default()
            };
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let mem_dc = CreateCompatibleDC(None);

            let fmt_title = make_fmt(
                &dw,
                14.5,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            let fmt_sub = make_fmt(
                &dw,
                11.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            let fmt_code = dw
                .CreateTextFormat(
                    w!("Consolas"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    12.0,
                    w!("en-us"),
                )
                .ok()?;
            let _ = fmt_code.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = fmt_code.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);

            let fmt_btn = make_fmt(
                &dw,
                11.8,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;

            let st = Box::new(QuickLookState {
                visible: false,
                is_dark: true,
                scale: 1.0,
                accent_rgb: (0.04, 0.52, 1.0),
                path: PathBuf::new(),
                title: String::new(),
                subtitle: String::new(),
                content: None,
                open_btn: D2D_RECT_F::default(),
                close_btn: D2D_RECT_F::default(),
                _d2d: d2d,
                _dw: dw,
                rt,
                fmt_title,
                fmt_sub,
                fmt_code,
                fmt_btn,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
                win_x: 0,
                win_y: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            Some(Self { hwnd })
        }
    }

    pub fn preview(&self, path: &Path, monitor: &MonitorInfo, cfg: &DockConfig) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut QuickLookState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;
            st.is_dark = is_dark_theme(cfg.theme);
            st.scale = monitor.scale_factor();
            st.accent_rgb = cfg.accent_color.rgb();
            st.path = path.to_path_buf();
            st.title = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Preview")
                .to_string();

            let meta = std::fs::metadata(path).ok();
            let size_label = match &meta {
                Some(m) if m.is_dir() => "Folder".to_string(),
                Some(m) => {
                    let b = m.len();
                    if b >= 1024 * 1024 {
                        format!("{:.2} MB", b as f64 / (1024.0 * 1024.0))
                    } else {
                        format!("{} KB", (b / 1024).max(1))
                    }
                }
                None => "Unknown size".to_string(),
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            st.subtitle = format!("{}  ·  {}", size_label, path.display());

            st.content = if is_image_ext(&ext) {
                load_wic_bitmap(&st.rt, path)
                    .map(|(bmp, iw, ih)| PreviewContent::Image(bmp, iw, ih))
                    .or_else(|| {
                        Some(PreviewContent::Meta(
                            "Could not decode image preview.".to_string(),
                        ))
                    })
            } else if is_text_ext(&ext) {
                match std::fs::read(path) {
                    Ok(bytes) => {
                        let cap = bytes.len().min(12_000);
                        let txt = String::from_utf8_lossy(&bytes[..cap]).to_string();
                        Some(PreviewContent::Text(txt))
                    }
                    Err(e) => Some(PreviewContent::Meta(format!("Could not read file: {}", e))),
                }
            } else {
                Some(PreviewContent::Meta(format!(
                    "File: {}\nSize: {}\nPath: {}\n\nClick 'Open' to view in default app.",
                    st.title,
                    size_label,
                    path.display()
                )))
            };

            let phys_w = ((CARD_W + SHADOW_PAD * 2.0) * st.scale).ceil() as i32;
            let phys_h = ((CARD_H + SHADOW_PAD * 2.0) * st.scale).ceil() as i32;
            st.win_x = monitor.bounds.left + (monitor.bounds.width() - phys_w) / 2;
            st.win_y = monitor.bounds.top + (monitor.bounds.height() - phys_h) / 2;
            st.visible = true;

            paint_ql(self.hwnd, st);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }
}

impl Drop for QuickLook {
    fn drop(&mut self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut QuickLookState;
            if !ptr.is_null() {
                let mut st = Box::from_raw(ptr);
                st.content = None;
                if !st.dib.0.is_null() {
                    let _ = DeleteObject(st.dib);
                }
                if !st.mem_dc.0.is_null() {
                    let _ = DeleteDC(st.mem_dc);
                }
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn hide_and_free(hwnd: HWND, st: &mut QuickLookState) {
    st.visible = false;
    st.content = None;
    let _ = ShowWindow(hwnd, SW_HIDE);
    if !st.dib.0.is_null() {
        let _ = DeleteObject(st.dib);
        st.dib = HBITMAP(std::ptr::null_mut());
        st.dib_w = 0;
        st.dib_h = 0;
    }
}

unsafe fn load_wic_bitmap(
    rt: &ID2D1DCRenderTarget,
    path: &Path,
) -> Option<(ID2D1Bitmap, u32, u32)> {
    const CLSID_WIC_IMAGING_FACTORY: windows::core::GUID =
        windows::core::GUID::from_u128(0xcacaf262_9370_4615_a13b_9f5539da4c0a);
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WIC_IMAGING_FACTORY, None, CLSCTX_INPROC_SERVER).ok()?;
    let path_w = HSTRING::from(path.as_os_str());
    let decoder = factory
        .CreateDecoderFromFilename(
            PCWSTR(path_w.as_ptr()),
            None,
            windows::Win32::Foundation::GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )
        .ok()?;
    let frame = decoder.GetFrame(0).ok()?;
    let mut w = 0u32;
    let mut h = 0u32;
    frame.GetSize(&mut w, &mut h).ok()?;
    let conv = factory.CreateFormatConverter().ok()?;
    conv.Initialize(
        &frame,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.0,
        WICBitmapPaletteTypeCustom,
    )
    .ok()?;
    let bmp = rt.CreateBitmapFromWicBitmap(&conv, None).ok()?;
    Some((bmp, w, h))
}

unsafe fn paint_ql(hwnd: HWND, st: &mut QuickLookState) {
    let surf_w = CARD_W + SHADOW_PAD * 2.0;
    let surf_h = CARD_H + SHADOW_PAD * 2.0;
    let phys_w = (surf_w * st.scale).ceil() as i32;
    let phys_h = (surf_h * st.scale).ceil() as i32;
    if st.dib_w != phys_w || st.dib_h != phys_h || st.dib.0.is_null() {
        if !st.dib.0.is_null() {
            let _ = DeleteObject(st.dib);
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: phys_w,
                biHeight: -phys_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(hbm) = CreateDIBSection(st.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return;
        };
        SelectObject(st.mem_dc, hbm);
        st.dib = hbm;
        st.dib_w = phys_w;
        st.dib_h = phys_h;
    }

    st.rt.SetDpi(st.scale * 96.0, st.scale * 96.0);
    let rc = RECT {
        left: 0,
        top: 0,
        right: phys_w,
        bottom: phys_h,
    };
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    let x0 = SHADOW_PAD;
    let y0 = SHADOW_PAD;
    let (ar, ag, ab) = st.accent_rgb;
    let accent = color(ar, ag, ab, 1.0);
    let bg = if st.is_dark {
        color(0.11, 0.12, 0.15, 0.96)
    } else {
        color(0.97, 0.98, 0.99, 0.97)
    };
    let panel_bg = if st.is_dark {
        color(0.07, 0.08, 0.10, 0.94)
    } else {
        color(0.92, 0.93, 0.96, 0.94)
    };
    let border = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.18)
    } else {
        color(0.0, 0.0, 0.0, 0.12)
    };
    let fg = if st.is_dark {
        color(0.96, 0.97, 0.99, 0.98)
    } else {
        color(0.09, 0.10, 0.13, 0.96)
    };
    let muted = if st.is_dark {
        color(0.70, 0.73, 0.80, 0.86)
    } else {
        color(0.40, 0.42, 0.48, 0.88)
    };

    st.rt.BeginDraw();
    st.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    let card = r(x0, y0, x0 + CARD_W, y0 + CARD_H);
    if let Ok(b) = st.rt.CreateSolidColorBrush(&bg, None) {
        st.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: card,
                radiusX: 16.0,
                radiusY: 16.0,
            },
            &b,
        );
    }
    if let Ok(bd) = st.rt.CreateSolidColorBrush(&border, None) {
        st.rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: card,
                radiusX: 16.0,
                radiusY: 16.0,
            },
            &bd,
            1.0,
            None,
        );
    }

    // Header bar
    draw_txt(
        &st.rt,
        &st.title,
        r(x0 + 18.0, y0 + 10.0, x0 + CARD_W - 180.0, y0 + 32.0),
        &st.fmt_title,
        fg,
    );
    draw_txt(
        &st.rt,
        &st.subtitle,
        r(x0 + 18.0, y0 + 30.0, x0 + CARD_W - 180.0, y0 + 48.0),
        &st.fmt_sub,
        muted,
    );

    st.open_btn = r(
        x0 + CARD_W - 166.0,
        y0 + 14.0,
        x0 + CARD_W - 56.0,
        y0 + 42.0,
    );
    st.close_btn = r(x0 + CARD_W - 46.0, y0 + 14.0, x0 + CARD_W - 16.0, y0 + 42.0);
    if let Ok(ab) = st.rt.CreateSolidColorBrush(&accent, None) {
        st.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: st.open_btn,
                radiusX: 8.0,
                radiusY: 8.0,
            },
            &ab,
        );
    }
    draw_txt(
        &st.rt,
        "Open App",
        st.open_btn,
        &st.fmt_btn,
        color(1.0, 1.0, 1.0, 1.0),
    );
    draw_txt(&st.rt, "×", st.close_btn, &st.fmt_btn, muted);

    // Content area
    let body = r(x0 + 14.0, y0 + 56.0, x0 + CARD_W - 14.0, y0 + CARD_H - 14.0);
    if let Ok(pb) = st.rt.CreateSolidColorBrush(&panel_bg, None) {
        st.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: body,
                radiusX: 12.0,
                radiusY: 12.0,
            },
            &pb,
        );
    }

    match &st.content {
        Some(PreviewContent::Image(bmp, iw, ih)) => {
            let bw = body.right - body.left - 20.0;
            let bh = body.bottom - body.top - 20.0;
            let scale = (bw / (*iw).max(1) as f32)
                .min(bh / (*ih).max(1) as f32)
                .min(1.5);
            let dw = *iw as f32 * scale;
            let dh = *ih as f32 * scale;
            let ox = body.left + (body.right - body.left - dw) * 0.5;
            let oy = body.top + (body.bottom - body.top - dh) * 0.5;
            st.rt.DrawBitmap(
                bmp,
                Some(&r(ox, oy, ox + dw, oy + dh)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        Some(PreviewContent::Text(txt)) => {
            draw_txt(
                &st.rt,
                txt,
                r(
                    body.left + 12.0,
                    body.top + 10.0,
                    body.right - 12.0,
                    body.bottom - 10.0,
                ),
                &st.fmt_code,
                fg,
            );
        }
        Some(PreviewContent::Meta(txt)) => {
            draw_txt(
                &st.rt,
                txt,
                r(
                    body.left + 18.0,
                    body.top + 18.0,
                    body.right - 18.0,
                    body.bottom - 18.0,
                ),
                &st.fmt_code,
                muted,
            );
        }
        None => {}
    }

    let _ = st.rt.EndDraw(None, None);
    let dst = POINT {
        x: st.win_x,
        y: st.win_y,
    };
    let src = POINT { x: 0, y: 0 };
    let sz = SIZE {
        cx: phys_w,
        cy: phys_h,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = UpdateLayeredWindow(
        hwnd,
        None,
        Some(&dst),
        Some(&sz),
        st.mem_dc,
        Some(&src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
}

unsafe extern "system" fn ql_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut QuickLookState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize && st.visible {
                hide_and_free(hwnd, st);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == 0x1B || wparam.0 == 0x20 => {
            hide_and_free(hwnd, st);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            if x >= st.close_btn.left
                && x <= st.close_btn.right
                && y >= st.close_btn.top
                && y <= st.close_btn.bottom
            {
                hide_and_free(hwnd, st);
            } else if x >= st.open_btn.left
                && x <= st.open_btn.right
                && y >= st.open_btn.top
                && y <= st.open_btn.bottom
            {
                let p = st.path.to_string_lossy().to_string();
                hide_and_free(hwnd, st);
                let _ = shortcut_resolver::launch_target(&p, "");
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn make_fmt(
    dw: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    valign: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
) -> Option<IDWriteTextFormat> {
    let f = dw
        .CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )
        .or_else(|_| {
            dw.CreateTextFormat(
                w!("Segoe UI"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        })
        .ok()?;
    let _ = f.SetTextAlignment(align);
    let _ = f.SetParagraphAlignment(valign);
    Some(f)
}

unsafe fn draw_txt(
    rt: &ID2D1DCRenderTarget,
    text: &str,
    r: D2D_RECT_F,
    fmt: &IDWriteTextFormat,
    c: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawText(
            &wide,
            fmt,
            &r,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn r(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

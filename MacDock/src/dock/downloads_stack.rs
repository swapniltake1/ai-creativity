use std::mem::size_of;
use std::path::PathBuf;
use std::time::SystemTime;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow, GWLP_USERDATA,
    IDC_ARROW, SW_HIDE, SW_SHOW, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock::renderer::{color, is_dark_theme};
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::shortcut_resolver;

const DL_CLASS: PCWSTR = w!("MacDockDownloadsWindow");
const SHADOW_PAD: f32 = 16.0;
const MAX_ITEMS: usize = 8;

#[derive(Clone)]
struct DownloadEntry {
    name: String,
    path: PathBuf,
    ext_label: String,
    badge_color: D2D1_COLOR_F,
    age_text: String,
}

struct HitRow {
    r: D2D_RECT_F,
    path: Option<PathBuf>, // None = open Downloads folder
}

struct DlState {
    is_dark: bool,
    scale: f32,
    width_dip: f32,
    height_dip: f32,
    hover_idx: Option<usize>,
    tracking_leave: bool,
    entries: Vec<DownloadEntry>,
    hits: Vec<HitRow>,
    downloads_dir: PathBuf,
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_title: IDWriteTextFormat,
    fmt_item: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
}

/// Frosted macOS-style Downloads Stack popover showing the 8 most recent downloads.
pub struct DownloadsStack {
    hwnd: HWND,
}

impl DownloadsStack {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(downloads_wndproc),
                hInstance: hinst.into(),
                lpszClassName: DL_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                DL_CLASS,
                w!("MacDock Downloads"),
                WS_POPUP,
                0,
                0,
                320,
                360,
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
                13.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_item = make_fmt(
                &dw,
                12.2,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_sub = make_fmt(
                &dw,
                10.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;
            let fmt_badge = make_fmt(
                &dw,
                8.6,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let fmt_btn = make_fmt(
                &dw,
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;

            let state = Box::new(DlState {
                is_dark: true,
                scale: 1.0,
                width_dip: 312.0,
                height_dip: 360.0,
                hover_idx: None,
                tracking_leave: false,
                entries: Vec::new(),
                hits: Vec::new(),
                downloads_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from("C:\\")),
                _d2d: d2d,
                _dw: dw,
                rt,
                fmt_title,
                fmt_item,
                fmt_sub,
                fmt_badge,
                fmt_btn,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            Some(Self { hwnd })
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd).as_bool() }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn toggle(&self, anchor_cx: i32, anchor_top: i32, monitor: &MonitorInfo, cfg: &DockConfig) {
        if self.is_visible() {
            self.hide();
            return;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut DlState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;
            st.is_dark = is_dark_theme(cfg.theme);
            st.scale = monitor.scale_factor();
            st.hover_idx = None;
            st.downloads_dir = dirs::download_dir()
                .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
                .unwrap_or_else(|| PathBuf::from("C:\\"));
            st.entries = read_recent_downloads(&st.downloads_dir);

            let row_count = st.entries.len().max(1);
            let card_w = 304.0;
            let header_h = 38.0;
            let row_h = 38.0;
            let footer_h = 44.0;
            let card_h = header_h + row_count as f32 * row_h + footer_h;

            st.width_dip = card_w + SHADOW_PAD * 2.0;
            st.height_dip = card_h + SHADOW_PAD * 2.0;

            let phys_w = (st.width_dip * st.scale).ceil() as i32;
            let phys_h = (st.height_dip * st.scale).ceil() as i32;

            let mut win_x = anchor_cx - phys_w / 2;
            let mut win_y =
                anchor_top - phys_h + (SHADOW_PAD * st.scale) as i32 - (6.0 * st.scale) as i32;

            // Clamp inside monitor bounds.
            if win_x + phys_w > monitor.bounds.right - 4 {
                win_x = monitor.bounds.right - phys_w - 4;
            }
            if win_x < monitor.bounds.left + 4 {
                win_x = monitor.bounds.left + 4;
            }
            if win_y < monitor.bounds.top + 32 {
                win_y = monitor.bounds.top + 32;
            }

            paint_downloads(self.hwnd, st, win_x, win_y, phys_w, phys_h);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }
}

impl Drop for DownloadsStack {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn read_recent_downloads(dir: &PathBuf) -> Vec<DownloadEntry> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list: Vec<(SystemTime, DownloadEntry)> = Vec::new();
    let now = SystemTime::now();

    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let is_dir = meta.is_dir();
        let (ext_label, badge_color) = file_badge(&path, is_dir);
        let age_text = format_age(now, modified);

        list.push((
            modified,
            DownloadEntry {
                name,
                path,
                ext_label,
                badge_color,
                age_text,
            },
        ));
    }

    list.sort_by_key(|b| std::cmp::Reverse(b.0));
    list.truncate(MAX_ITEMS);
    list.into_iter().map(|(_, e)| e).collect()
}

fn file_badge(path: &std::path::Path, is_dir: bool) -> (String, D2D1_COLOR_F) {
    if is_dir {
        return ("DIR".to_string(), color(0.18, 0.56, 0.96, 1.0));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => ("PDF".to_string(), color(0.88, 0.24, 0.22, 1.0)),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => {
            ("IMG".to_string(), color(0.18, 0.68, 0.44, 1.0))
        }
        "zip" | "rar" | "7z" | "tar" | "gz" => ("ZIP".to_string(), color(0.56, 0.36, 0.86, 1.0)),
        "mp4" | "mov" | "mkv" | "webm" | "avi" => ("VID".to_string(), color(0.92, 0.42, 0.20, 1.0)),
        "mp3" | "wav" | "flac" | "m4a" => ("AUD".to_string(), color(0.92, 0.26, 0.54, 1.0)),
        "exe" | "msi" | "msix" => ("APP".to_string(), color(0.12, 0.48, 0.92, 1.0)),
        "doc" | "docx" | "txt" | "md" => ("DOC".to_string(), color(0.22, 0.46, 0.84, 1.0)),
        "xls" | "xlsx" | "csv" => ("XLS".to_string(), color(0.14, 0.58, 0.34, 1.0)),
        "ppt" | "pptx" => ("PPT".to_string(), color(0.90, 0.40, 0.16, 1.0)),
        "" => ("FILE".to_string(), color(0.46, 0.48, 0.54, 1.0)),
        other => (
            other
                .chars()
                .take(3)
                .collect::<String>()
                .to_ascii_uppercase(),
            color(0.40, 0.46, 0.56, 1.0),
        ),
    }
}

fn format_age(now: SystemTime, then: SystemTime) -> String {
    let secs = now.duration_since(then).map(|d| d.as_secs()).unwrap_or(0);
    if secs < 60 {
        "now".to_string()
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86400)
    }
}

unsafe fn ensure_dib(st: &mut DlState, phys_w: i32, phys_h: i32) -> bool {
    if st.dib_w == phys_w && st.dib_h == phys_h && !st.dib.0.is_null() {
        return true;
    }
    if !st.dib.0.is_null() {
        let _ = DeleteObject(st.dib);
        st.dib = HBITMAP(std::ptr::null_mut());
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
    let Ok(dib) = CreateDIBSection(st.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        return false;
    };
    SelectObject(st.mem_dc, dib);
    st.dib = dib;
    st.dib_w = phys_w;
    st.dib_h = phys_h;
    true
}

unsafe fn paint_downloads(
    hwnd: HWND,
    st: &mut DlState,
    win_x: i32,
    win_y: i32,
    phys_w: i32,
    phys_h: i32,
) {
    if !ensure_dib(st, phys_w, phys_h) {
        return;
    }
    let rc = RECT {
        left: 0,
        top: 0,
        right: phys_w,
        bottom: phys_h,
    };
    let dpi = st.scale * 96.0;
    st.rt.SetDpi(dpi, dpi);
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    st.hits.clear();
    let card_x = SHADOW_PAD;
    let card_y = SHADOW_PAD;
    let card_w = st.width_dip - SHADOW_PAD * 2.0;
    let card_h = st.height_dip - SHADOW_PAD * 2.0;

    let bg = if st.is_dark {
        color(0.14, 0.15, 0.18, 0.94)
    } else {
        color(0.96, 0.97, 0.99, 0.95)
    };
    let border = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.16)
    } else {
        color(0.0, 0.0, 0.0, 0.12)
    };
    let fg = if st.is_dark {
        color(0.96, 0.97, 0.99, 1.0)
    } else {
        color(0.10, 0.11, 0.14, 1.0)
    };
    let muted = if st.is_dark {
        color(0.70, 0.73, 0.78, 0.90)
    } else {
        color(0.42, 0.44, 0.50, 0.90)
    };
    let hover_bg = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.10)
    } else {
        color(0.0, 0.0, 0.0, 0.06)
    };
    let hairline = if st.is_dark {
        color(1.0, 1.0, 1.0, 0.08)
    } else {
        color(0.0, 0.0, 0.0, 0.07)
    };

    st.rt.BeginDraw();
    st.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));

    // Soft outer drop shadow
    for i in 1..=3 {
        let off = i as f32 * 3.0;
        if let Ok(sb) = st
            .rt
            .CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 0.09), None)
        {
            st.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: card_x - off * 0.5,
                        top: card_y + off * 0.5,
                        right: card_x + card_w + off * 0.5,
                        bottom: card_y + card_h + off,
                    },
                    radiusX: 16.0 + off * 0.4,
                    radiusY: 16.0 + off * 0.4,
                },
                &sb,
            );
        }
    }

    // Main frosted glass card
    let card_rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: card_x,
            top: card_y,
            right: card_x + card_w,
            bottom: card_y + card_h,
        },
        radiusX: 14.0,
        radiusY: 14.0,
    };
    if let Ok(b) = st.rt.CreateSolidColorBrush(&bg, None) {
        st.rt.FillRoundedRectangle(&card_rr, &b);
    }
    if let Ok(bb) = st.rt.CreateSolidColorBrush(&border, None) {
        st.rt.DrawRoundedRectangle(&card_rr, &bb, 1.0, None);
    }

    // Header
    draw_text(
        &st.rt,
        "Downloads",
        D2D_RECT_F {
            left: card_x + 14.0,
            top: card_y + 4.0,
            right: card_x + card_w - 84.0,
            bottom: card_y + 34.0,
        },
        &st.fmt_title,
        fg,
    );
    draw_text(
        &st.rt,
        &format!("{} recent", st.entries.len()),
        D2D_RECT_F {
            left: card_x + card_w - 94.0,
            top: card_y + 4.0,
            right: card_x + card_w - 14.0,
            bottom: card_y + 34.0,
        },
        &st.fmt_sub,
        muted,
    );
    if let Ok(lb) = st.rt.CreateSolidColorBrush(&hairline, None) {
        st.rt.DrawLine(
            D2D_POINT_2F {
                x: card_x + 12.0,
                y: card_y + 36.0,
            },
            D2D_POINT_2F {
                x: card_x + card_w - 12.0,
                y: card_y + 36.0,
            },
            &lb,
            1.0,
            None,
        );
    }

    let mut y = card_y + 39.0;
    if st.entries.is_empty() {
        draw_text(
            &st.rt,
            "Downloads folder is empty",
            D2D_RECT_F {
                left: card_x + 14.0,
                top: y,
                right: card_x + card_w - 14.0,
                bottom: y + 36.0,
            },
            &st.fmt_item,
            muted,
        );
        y += 38.0;
    } else {
        for (i, entry) in st.entries.iter().enumerate() {
            let row_r = D2D_RECT_F {
                left: card_x + 6.0,
                top: y,
                right: card_x + card_w - 6.0,
                bottom: y + 35.0,
            };
            if st.hover_idx == Some(i) {
                if let Ok(hb) = st.rt.CreateSolidColorBrush(&hover_bg, None) {
                    st.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row_r,
                            radiusX: 8.0,
                            radiusY: 8.0,
                        },
                        &hb,
                    );
                }
            }

            // Extension badge pill
            let badge_r = D2D_RECT_F {
                left: row_r.left + 8.0,
                top: row_r.top + 7.0,
                right: row_r.left + 38.0,
                bottom: row_r.bottom - 7.0,
            };
            if let Ok(bb) = st.rt.CreateSolidColorBrush(&entry.badge_color, None) {
                st.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: badge_r,
                        radiusX: 5.0,
                        radiusY: 5.0,
                    },
                    &bb,
                );
            }
            draw_text(
                &st.rt,
                &entry.ext_label,
                badge_r,
                &st.fmt_badge,
                color(1.0, 1.0, 1.0, 1.0),
            );

            let display_name = truncate_middle(&entry.name, 28);
            draw_text(
                &st.rt,
                &display_name,
                D2D_RECT_F {
                    left: badge_r.right + 10.0,
                    top: row_r.top,
                    right: row_r.right - 42.0,
                    bottom: row_r.bottom,
                },
                &st.fmt_item,
                fg,
            );
            draw_text(
                &st.rt,
                &entry.age_text,
                D2D_RECT_F {
                    left: row_r.right - 42.0,
                    top: row_r.top,
                    right: row_r.right - 8.0,
                    bottom: row_r.bottom,
                },
                &st.fmt_sub,
                muted,
            );

            st.hits.push(HitRow {
                r: row_r,
                path: Some(entry.path.clone()),
            });
            y += 38.0;
        }
    }

    // Footer button: "Open in File Explorer"
    if let Ok(lb) = st.rt.CreateSolidColorBrush(&hairline, None) {
        st.rt.DrawLine(
            D2D_POINT_2F {
                x: card_x + 12.0,
                y: y + 2.0,
            },
            D2D_POINT_2F {
                x: card_x + card_w - 12.0,
                y: y + 2.0,
            },
            &lb,
            1.0,
            None,
        );
    }
    let btn_r = D2D_RECT_F {
        left: card_x + 10.0,
        top: y + 8.0,
        right: card_x + card_w - 10.0,
        bottom: y + 36.0,
    };
    let footer_idx = st.hits.len();
    let btn_bg = if st.hover_idx == Some(footer_idx) {
        color(0.16, 0.52, 0.98, 0.96)
    } else if st.is_dark {
        color(1.0, 1.0, 1.0, 0.10)
    } else {
        color(0.0, 0.0, 0.0, 0.06)
    };
    let btn_fg = if st.hover_idx == Some(footer_idx) {
        color(1.0, 1.0, 1.0, 1.0)
    } else {
        fg
    };
    if let Ok(bb) = st.rt.CreateSolidColorBrush(&btn_bg, None) {
        st.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: btn_r,
                radiusX: 8.0,
                radiusY: 8.0,
            },
            &bb,
        );
    }
    draw_text(&st.rt, "Open Downloads Folder", btn_r, &st.fmt_btn, btn_fg);
    st.hits.push(HitRow {
        r: btn_r,
        path: None,
    });

    let _ = st.rt.EndDraw(None, None);

    let dst_pt = POINT { x: win_x, y: win_y };
    let src_pt = POINT { x: 0, y: 0 };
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
        Some(&dst_pt),
        Some(&sz),
        st.mem_dc,
        Some(&src_pt),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s.to_string();
    }
    let keep_head = max_chars.saturating_sub(10);
    let keep_tail = 7;
    let head: String = chars[..keep_head].iter().collect();
    let tail: String = chars[chars.len() - keep_tail..].iter().collect();
    format!("{}…{}", head, tail)
}

unsafe fn repaint_in_place(hwnd: HWND, st: &mut DlState) {
    let mut r = RECT::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r);
    let phys_w = (st.width_dip * st.scale).ceil() as i32;
    let phys_h = (st.height_dip * st.scale).ceil() as i32;
    paint_downloads(hwnd, st, r.left, r.top, phys_w, phys_h);
}

unsafe extern "system" fn downloads_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DlState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                // Escape closes stack
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !st.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    st.tracking_leave = true;
                }
            }
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            let next = st
                .hits
                .iter()
                .position(|h| x >= h.r.left && x <= h.r.right && y >= h.r.top && y <= h.r.bottom);
            if next != st.hover_idx {
                st.hover_idx = next;
                repaint_in_place(hwnd, st);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            st.tracking_leave = false;
            if st.hover_idx.is_some() {
                st.hover_idx = None;
                repaint_in_place(hwnd, st);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            if let Some(hit) = st
                .hits
                .iter()
                .find(|h| x >= h.r.left && x <= h.r.right && y >= h.r.top && y <= h.r.bottom)
            {
                let target = match &hit.path {
                    Some(p) => p.to_string_lossy().to_string(),
                    None => st.downloads_dir.to_string_lossy().to_string(),
                };
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = shortcut_resolver::launch_target(&target, "");
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if !st.dib.0.is_null() {
                let _ = DeleteObject(st.dib);
            }
            if !st.mem_dc.0.is_null() {
                let _ = DeleteDC(st.mem_dc);
            }
            drop(Box::from_raw(ptr));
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
    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    Some(f)
}

unsafe fn draw_text(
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

use std::mem::size_of;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow, GWLP_USERDATA,
    IDC_ARROW, SW_HIDE, SW_SHOW, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_KEYDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::dock::application_icons::{fallback_badge_color, ApplicationIconCache};
use crate::dock::renderer::color;
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::shortcut_resolver;

const LP_CLASS: PCWSTR = w!("MacDockLaunchpadWindow");
const COLS: usize = 7;
const ROWS: usize = 5;
const PER_PAGE: usize = COLS * ROWS; // 35 apps per page, paginated across ALL apps!
const MAX_APPS: usize = 400;

#[derive(Clone)]
struct LaunchpadApp {
    id: String,
    name: String,
    target: String,
    args: String,
    icon_path: Option<String>,
    icon_index: i32,
}

#[derive(Clone)]
struct AppTile {
    target: String,
    args: String,
    rect: D2D_RECT_F,
}

#[derive(Clone)]
struct PageDot {
    page: usize,
    cx: f32,
    cy: f32,
}

struct LaunchpadState {
    visible: bool,
    scale: f32,
    w_dip: f32,
    h_dip: f32,
    accent_rgb: (f32, f32, f32),
    query: String,
    page: usize,
    total_pages: usize,
    hover_tile: Option<usize>,
    all_apps: Vec<LaunchpadApp>,
    tiles: Vec<AppTile>,
    page_dots: Vec<PageDot>,
    icons: ApplicationIconCache,
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_search: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_meta: IDWriteTextFormat,
    fmt_glyph: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    origin_x: i32,
    origin_y: i32,
}

/// Full-screen macOS Launchpad displaying ALL installed apps with real icons,
/// live instant search, pagination dots, and smooth mouse-wheel / arrow-key paging.
/// Releases DIB and bitmap caches immediately on hide to keep idle RAM ultra-low.
pub struct MacLaunchpad {
    hwnd: HWND,
}

impl MacLaunchpad {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(launchpad_wndproc),
                hInstance: hinst.into(),
                lpszClassName: LP_CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                LP_CLASS,
                w!("MacDock Launchpad"),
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
                minLevel: Default::default(),
            };
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let fmt_search = make_fmt(&dw, 15.5, DWRITE_FONT_WEIGHT_MEDIUM)?;
            let fmt_label = make_fmt(&dw, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_meta = make_fmt(&dw, 11.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            let fmt_glyph = make_fmt(&dw, 24.0, DWRITE_FONT_WEIGHT_BOLD)?;
            let mem_dc = CreateCompatibleDC(None);

            let st = Box::new(LaunchpadState {
                visible: false,
                scale: 1.0,
                w_dip: 1536.0,
                h_dip: 864.0,
                accent_rgb: (0.04, 0.52, 1.0),
                query: String::new(),
                page: 0,
                total_pages: 1,
                hover_tile: None,
                all_apps: Vec::new(),
                tiles: Vec::new(),
                page_dots: Vec::new(),
                icons: ApplicationIconCache::new(),
                _d2d: d2d,
                _dw: dw,
                rt,
                fmt_search,
                fmt_label,
                fmt_meta,
                fmt_glyph,
                mem_dc,
                dib: HBITMAP(std::ptr::null_mut()),
                dib_w: 0,
                dib_h: 0,
                origin_x: 0,
                origin_y: 0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            Some(Self { hwnd })
        }
    }

    pub fn toggle(&self, monitor: &MonitorInfo, cfg: &DockConfig) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut LaunchpadState;
            if ptr.is_null() {
                return;
            }
            let st = &mut *ptr;
            if st.visible {
                hide_and_release(self.hwnd, st);
                return;
            }
            st.scale = monitor.scale_factor();
            st.w_dip = monitor.bounds.width() as f32 / st.scale;
            st.h_dip = monitor.bounds.height() as f32 / st.scale;
            st.origin_x = monitor.bounds.left;
            st.origin_y = monitor.bounds.top;
            st.accent_rgb = cfg.accent_color.rgb();
            st.query.clear();
            st.page = 0;
            st.hover_tile = None;
            st.all_apps = collect_launchpad_apps(cfg);
            st.visible = true;
            paint_launchpad(self.hwnd, st);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            force_focus_lp(self.hwnd);
        }
    }
}

unsafe fn hide_and_release(hwnd: HWND, st: &mut LaunchpadState) {
    st.visible = false;
    st.icons.drop_bitmaps();
    st.tiles.clear();
    st.page_dots.clear();
    let _ = ShowWindow(hwnd, SW_HIDE);
    if !st.dib.0.is_null() {
        let _ = DeleteObject(st.dib);
        st.dib = HBITMAP(std::ptr::null_mut());
        st.dib_w = 0;
        st.dib_h = 0;
    }
}

unsafe fn force_focus_lp(hwnd: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId,
    };
    let fg = GetForegroundWindow();
    let cur_tid = GetCurrentThreadId();
    let fg_tid = if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    if fg_tid != 0 && fg_tid != cur_tid {
        let _ = AttachThreadInput(cur_tid, fg_tid, true);
    }
    let _ = BringWindowToTop(hwnd);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);
    if fg_tid != 0 && fg_tid != cur_tid {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
    }
}

impl Drop for MacLaunchpad {
    fn drop(&mut self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut LaunchpadState;
            if !ptr.is_null() {
                let mut st = Box::from_raw(ptr);
                st.icons.drop_bitmaps();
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

/// Discovers ALL installed applications across Pinned Apps, User + System Start Menu (depth 5),
/// and Desktop `.lnk` shortcuts. Sorted with pinned apps first, then alphabetically A-Z.
fn collect_launchpad_apps(cfg: &DockConfig) -> Vec<LaunchpadApp> {
    let mut pinned = Vec::new();
    let mut discovered = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for p in &cfg.pinned_apps {
        if p.target.eq_ignore_ascii_case("macdock:launchpad") {
            continue;
        }
        let key = p.name.to_ascii_lowercase();
        if seen.insert(key) {
            pinned.push(LaunchpadApp {
                id: format!("lp:{}", p.id),
                name: p.name.clone(),
                target: p.target.clone(),
                args: p.arguments.clone(),
                icon_path: p.icon_path.clone(),
                icon_index: p.icon_index,
            });
        }
    }

    let roots: [Option<PathBuf>; 4] = [
        dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs")),
        Some(PathBuf::from(
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
        )),
        dirs::desktop_dir(),
        Some(PathBuf::from(r"C:\Users\Public\Desktop")),
    ];
    for r in roots.into_iter().flatten() {
        scan_dir(&r, 0, &mut seen, &mut discovered);
    }

    discovered.sort_by_key(|a| a.name.to_ascii_lowercase());
    pinned.extend(discovered);
    pinned.truncate(MAX_APPS);
    pinned
}

fn scan_dir(
    dir: &Path,
    depth: usize,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<LaunchpadApp>,
) {
    if depth > 5 || out.len() >= MAX_APPS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if out.len() >= MAX_APPS {
            return;
        }
        let p = e.path();
        if p.is_dir() {
            scan_dir(&p, depth + 1, seen, out);
        } else if p
            .extension()
            .map(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url"))
            .unwrap_or(false)
        {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let low = stem.to_ascii_lowercase();
                if low.contains("uninstall")
                    || low.contains("readme")
                    || low.contains("release notes")
                    || low.contains("license")
                    || low.contains("documentation")
                    || low.contains("website")
                    || low.ends_with(" help")
                    || low == "help"
                {
                    continue;
                }
                if seen.insert(low.clone()) {
                    let path_str = p.to_string_lossy().to_string();
                    out.push(LaunchpadApp {
                        id: format!("lp:{}", low),
                        name: stem.to_string(),
                        target: path_str,
                        args: String::new(),
                        icon_path: None,
                        icon_index: 0,
                    });
                }
            }
        }
    }
}

fn filtered_indices(st: &LaunchpadState) -> Vec<usize> {
    let q = st.query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return (0..st.all_apps.len()).collect();
    }
    let mut scored: Vec<(i32, usize)> = st
        .all_apps
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let nl = a.name.to_ascii_lowercase();
            let score = if nl == q {
                400
            } else if nl.starts_with(&q) {
                300
            } else if nl.split_whitespace().any(|w| w.starts_with(&q)) {
                200
            } else if nl.contains(&q) {
                100
            } else {
                0
            };
            if score > 0 {
                Some((score, i))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0).then_with(|| {
            st.all_apps[a.1]
                .name
                .len()
                .cmp(&st.all_apps[b.1].name.len())
        })
    });
    scored.into_iter().map(|(_, i)| i).collect()
}

unsafe fn paint_launchpad(hwnd: HWND, st: &mut LaunchpadState) {
    let phys_w = (st.w_dip * st.scale).ceil() as i32;
    let phys_h = (st.h_dip * st.scale).ceil() as i32;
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
        if let Ok(hbm) = CreateDIBSection(st.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            SelectObject(st.mem_dc, hbm);
            st.dib = hbm;
            st.dib_w = phys_w;
            st.dib_h = phys_h;
        } else {
            return;
        }
    }

    st.rt.SetDpi(st.scale * 96.0, st.scale * 96.0);
    st.tiles.clear();
    st.page_dots.clear();

    let (ar, ag, ab) = st.accent_rgb;
    let accent = color(ar, ag, ab, 1.0);

    let matches = filtered_indices(st);
    let total_matches = matches.len();
    st.total_pages = total_matches.max(1).div_ceil(PER_PAGE);
    if st.page >= st.total_pages {
        st.page = st.total_pages.saturating_sub(1);
    }
    let page_start = st.page * PER_PAGE;
    let page_items: Vec<LaunchpadApp> = matches
        .into_iter()
        .skip(page_start)
        .take(PER_PAGE)
        .map(|i| st.all_apps[i].clone())
        .collect();

    let rc = RECT {
        left: 0,
        top: 0,
        right: phys_w,
        bottom: phys_h,
    };
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    st.rt.BeginDraw();
    // Frosted dark translucent macOS Launchpad backdrop.
    st.rt.Clear(Some(&color(0.05, 0.06, 0.10, 0.87)));

    // Search bar pill near top center with crisp vector magnifying glass.
    let sw = 340.0_f32;
    let sh = 40.0_f32;
    let sx = (st.w_dip - sw) * 0.5;
    let sy = 44.0_f32;
    if let Ok(b) = st
        .rt
        .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.15), None)
    {
        st.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r(sx, sy, sx + sw, sy + sh),
                radiusX: 14.0,
                radiusY: 14.0,
            },
            &b,
        );
    }
    if let Ok(bd) = st
        .rt
        .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.30), None)
    {
        st.rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r(sx, sy, sx + sw, sy + sh),
                radiusX: 14.0,
                radiusY: 14.0,
            },
            &bd,
            1.0,
            None,
        );
    }
    if let Ok(sb) = st
        .rt
        .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.72), None)
    {
        st.rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: sx + 22.0,
                    y: sy + 18.5,
                },
                radiusX: 5.8,
                radiusY: 5.8,
            },
            &sb,
            1.6,
            None,
        );
        st.rt.DrawLine(
            D2D_POINT_2F {
                x: sx + 26.2,
                y: sy + 22.7,
            },
            D2D_POINT_2F {
                x: sx + 30.6,
                y: sy + 27.1,
            },
            &sb,
            1.7,
            None,
        );
    }
    let search_txt = if st.query.is_empty() {
        "Search all apps".to_string()
    } else {
        format!("{}|", st.query)
    };
    draw_text(
        &st.rt,
        &search_txt,
        r(sx + 38.0, sy, sx + sw - 16.0, sy + sh),
        &st.fmt_search,
        if st.query.is_empty() {
            color(1.0, 1.0, 1.0, 0.62)
        } else {
            color(1.0, 1.0, 1.0, 0.98)
        },
    );

    // Subtle counter subtitle showing total discovered apps + controls.
    let meta_txt = if total_matches == 0 {
        format!("No apps match \"{}\"", st.query)
    } else {
        format!(
            "Showing {}–{} of {} apps  ·  Scroll or ← / → for pages",
            page_start + 1,
            page_start + page_items.len(),
            total_matches
        )
    };
    draw_text(
        &st.rt,
        &meta_txt,
        r(0.0, sy + sh + 8.0, st.w_dip, sy + sh + 28.0),
        &st.fmt_meta,
        color(1.0, 1.0, 1.0, 0.56),
    );

    // Responsive 7×5 macOS Launchpad grid sized cleanly for any monitor resolution.
    let avail_w = (st.w_dip - 120.0).max(520.0);
    let avail_h = (st.h_dip - 200.0).max(380.0);
    let cell_w = (avail_w / COLS as f32).clamp(108.0, 162.0);
    let cell_h = (avail_h / ROWS as f32).clamp(96.0, 134.0);
    let grid_w = COLS as f32 * cell_w;
    let start_x = (st.w_dip - grid_w) * 0.5;
    let start_y = 122.0_f32;
    let icon_sz = (cell_h * 0.56).clamp(52.0, 72.0);

    for (idx, app) in page_items.into_iter().enumerate() {
        let col_i = idx % COLS;
        let row_i = idx / COLS;
        let cx = start_x + col_i as f32 * cell_w + cell_w * 0.5;
        let iy = start_y + row_i as f32 * cell_h + 6.0;
        let ir = r(cx - icon_sz * 0.5, iy, cx + icon_sz * 0.5, iy + icon_sz);

        // Hover pill or top-search-match accent ring.
        let is_hover = st.hover_tile == Some(idx);
        let is_top_match = !st.query.trim().is_empty() && idx == 0;
        if is_hover || is_top_match {
            let hl_r = r(
                cx - cell_w * 0.44,
                iy - 6.0,
                cx + cell_w * 0.44,
                iy + icon_sz + 32.0,
            );
            let hc = if is_top_match {
                color(ar, ag, ab, 0.28)
            } else {
                color(1.0, 1.0, 1.0, 0.12)
            };
            if let Ok(hb) = st.rt.CreateSolidColorBrush(&hc, None) {
                st.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: hl_r,
                        radiusX: 16.0,
                        radiusY: 16.0,
                    },
                    &hb,
                );
            }
            if is_top_match {
                if let Ok(rb) = st.rt.CreateSolidColorBrush(&accent, None) {
                    st.rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: hl_r,
                            radiusX: 16.0,
                            radiusY: 16.0,
                        },
                        &rb,
                        1.3,
                        None,
                    );
                }
            }
        }

        // Load real extracted Windows app icon inside a glossy macOS Big Sur squircle tile!
        let bmp = st
            .icons
            .get_or_load(
                &st.rt,
                &app.id,
                &app.target,
                app.icon_path.as_deref(),
                app.icon_index,
                None,
            )
            .cloned();

        if let Some(bitmap) = bmp {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color(0.98, 0.99, 1.0, 0.96),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color(0.86, 0.89, 0.94, 0.96),
                },
            ];
            let sq_rr = D2D1_ROUNDED_RECT {
                rect: ir,
                radiusX: icon_sz * 0.22,
                radiusY: icon_sz * 0.22,
            };
            if let Ok(sc) =
                st.rt
                    .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            {
                let lg = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: ir.left,
                        y: ir.top,
                    },
                    endPoint: D2D_POINT_2F {
                        x: ir.left,
                        y: ir.bottom,
                    },
                };
                if let Ok(gb) = st.rt.CreateLinearGradientBrush(&lg, None, &sc) {
                    st.rt.FillRoundedRectangle(&sq_rr, &gb);
                }
            }
            if let Ok(rim) = st
                .rt
                .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.36), None)
            {
                st.rt.DrawRoundedRectangle(&sq_rr, &rim, 0.9, None);
            }
            let inset = icon_sz * 0.12;
            let inner = r(
                ir.left + inset,
                ir.top + inset,
                ir.right - inset,
                ir.bottom - inset,
            );
            st.rt.DrawBitmap(
                &bitmap,
                Some(&inner),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        } else {
            let (cr, cg, cb) = fallback_badge_color(&app.name);
            if let Ok(fb) = st.rt.CreateSolidColorBrush(&color(cr, cg, cb, 0.96), None) {
                st.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: ir,
                        radiusX: icon_sz * 0.22,
                        radiusY: icon_sz * 0.22,
                    },
                    &fb,
                );
            }
            if let Ok(rim) = st
                .rt
                .CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.25), None)
            {
                st.rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: ir,
                        radiusX: icon_sz * 0.22,
                        radiusY: icon_sz * 0.22,
                    },
                    &rim,
                    1.0,
                    None,
                );
            }
            let glyph: String = app.name.chars().take(2).collect::<String>().to_uppercase();
            draw_text(
                &st.rt,
                &glyph,
                ir,
                &st.fmt_glyph,
                color(1.0, 1.0, 1.0, 0.98),
            );
        }

        let short_name: String = app.name.chars().take(18).collect();
        draw_text(
            &st.rt,
            &short_name,
            r(
                cx - cell_w * 0.45,
                iy + icon_sz + 7.0,
                cx + cell_w * 0.45,
                iy + icon_sz + 29.0,
            ),
            &st.fmt_label,
            color(1.0, 1.0, 1.0, 0.94),
        );

        st.tiles.push(AppTile {
            target: app.target,
            args: app.args,
            rect: r(
                cx - cell_w * 0.44,
                iy - 6.0,
                cx + cell_w * 0.44,
                iy + icon_sz + 32.0,
            ),
        });
    }

    // Classic macOS clickable pagination dots at bottom center!
    if st.total_pages > 1 {
        let dot_gap = 18.0_f32;
        let total_w = (st.total_pages - 1) as f32 * dot_gap;
        let dx0 = (st.w_dip - total_w) * 0.5;
        let dy = st.h_dip - 48.0;
        for p in 0..st.total_pages {
            let cx = dx0 + p as f32 * dot_gap;
            let active = p == st.page;
            let dc = if active {
                color(1.0, 1.0, 1.0, 0.98)
            } else {
                color(1.0, 1.0, 1.0, 0.34)
            };
            let rad = if active { 4.8 } else { 3.6 };
            if let Ok(db) = st.rt.CreateSolidColorBrush(&dc, None) {
                st.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: dy },
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &db,
                );
            }
            st.page_dots.push(PageDot {
                page: p,
                cx,
                cy: dy,
            });
        }
    }

    let _ = st.rt.EndDraw(None, None);
    let dst_pt = POINT {
        x: st.origin_x,
        y: st.origin_y,
    };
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

unsafe extern "system" fn launchpad_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LaunchpadState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize && st.visible {
                hide_and_release(hwnd, st);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            let next = st.tiles.iter().position(|t| {
                x >= t.rect.left && x <= t.rect.right && y >= t.rect.top && y <= t.rect.bottom
            });
            if next != st.hover_tile {
                st.hover_tile = next;
                paint_launchpad(hwnd, st);
            }
            LRESULT(0)
        }
        0x020A => {
            // WM_MOUSEWHEEL: flip Launchpad pages smoothly.
            let delta = ((wparam.0 >> 16) as u16) as i16;
            if delta < 0 && st.page + 1 < st.total_pages {
                st.page += 1;
                st.hover_tile = None;
                paint_launchpad(hwnd, st);
            } else if delta > 0 && st.page > 0 {
                st.page -= 1;
                st.hover_tile = None;
                paint_launchpad(hwnd, st);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            // Check page dot clicks first!
            if let Some(dot) = st
                .page_dots
                .iter()
                .find(|d| (x - d.cx).abs() <= 9.0 && (y - d.cy).abs() <= 10.0)
                .cloned()
            {
                st.page = dot.page;
                st.hover_tile = None;
                paint_launchpad(hwnd, st);
                return LRESULT(0);
            }
            let hit = st
                .tiles
                .iter()
                .find(|t| {
                    x >= t.rect.left && x <= t.rect.right && y >= t.rect.top && y <= t.rect.bottom
                })
                .cloned();
            hide_and_release(hwnd, st);
            if let Some(tile) = hit {
                let _ = shortcut_resolver::launch_target(&tile.target, &tile.args);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match wparam.0 as u32 {
                0x1B => hide_and_release(hwnd, st), // Escape
                0x25 => {
                    // Left arrow
                    if st.page > 0 {
                        st.page -= 1;
                        st.hover_tile = None;
                        paint_launchpad(hwnd, st);
                    }
                }
                0x27 => {
                    // Right arrow
                    if st.page + 1 < st.total_pages {
                        st.page += 1;
                        st.hover_tile = None;
                        paint_launchpad(hwnd, st);
                    }
                }
                0x0D => {
                    if let Some(first) = st.tiles.first().cloned() {
                        hide_and_release(hwnd, st);
                        let _ = shortcut_resolver::launch_target(&first.target, &first.args);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32).unwrap_or('\0');
            if ch == '\x7F' {
                st.query.clear();
                st.page = 0;
                st.hover_tile = None;
                paint_launchpad(hwnd, st);
            } else if ch == '\x08' {
                st.query.pop();
                st.page = 0;
                st.hover_tile = None;
                paint_launchpad(hwnd, st);
            } else if !ch.is_control() {
                st.query.push(ch);
                st.page = 0;
                st.hover_tile = None;
                paint_launchpad(hwnd, st);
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
    let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    Some(f)
}

unsafe fn draw_text(
    rt: &ID2D1DCRenderTarget,
    text: &str,
    rect: D2D_RECT_F,
    fmt: &IDWriteTextFormat,
    c: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawText(
            &wide,
            fmt,
            &rect,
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

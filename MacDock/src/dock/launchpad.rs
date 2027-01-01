use std::mem::size_of;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW,
    RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, UpdateLayeredWindow,
    GWLP_USERDATA, IDC_ARROW, SW_HIDE, SW_SHOW, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE, WM_CHAR,
    WM_KEYDOWN, WM_LBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::dock::application_icons::fallback_badge_color;
use crate::dock::renderer::color;
use crate::models::{DockConfig, MonitorInfo};
use crate::windows::shortcut_resolver;

const LP_CLASS: PCWSTR = w!("MacDockLaunchpadWindow");

#[derive(Clone)]
struct AppTile {
    target: String,
    args: String,
    rect: D2D_RECT_F,
}

struct LaunchpadState {
    visible: bool,
    scale: f32,
    w_dip: f32,
    h_dip: f32,
    query: String,
    all_apps: Vec<(String, String, String)>,
    tiles: Vec<AppTile>,
    _d2d: ID2D1Factory,
    _dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    fmt_search: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_glyph: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    dib_w: i32,
    dib_h: i32,
    origin_x: i32,
    origin_y: i32,
}

/// Full-screen translucent macOS Launchpad app-grid overlay with live search filtering.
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
            let fmt_search = make_fmt(&dw, 16.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
            let fmt_label = make_fmt(&dw, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_glyph = make_fmt(&dw, 26.0, DWRITE_FONT_WEIGHT_BOLD)?;
            let mem_dc = CreateCompatibleDC(None);

            let st = Box::new(LaunchpadState {
                visible: false,
                scale: 1.0,
                w_dip: 1536.0,
                h_dip: 864.0,
                query: String::new(),
                all_apps: Vec::new(),
                tiles: Vec::new(),
                _d2d: d2d,
                _dw: dw,
                rt,
                fmt_search,
                fmt_label,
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
                st.visible = false;
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                release_dib(st);
                return;
            }
            st.scale = monitor.scale_factor();
            st.w_dip = monitor.bounds.width() as f32 / st.scale;
            st.h_dip = monitor.bounds.height() as f32 / st.scale;
            st.origin_x = monitor.bounds.left;
            st.origin_y = monitor.bounds.top;
            st.query.clear();
            st.all_apps = collect_launchpad_apps(cfg);
            st.visible = true;
            paint_launchpad(self.hwnd, st);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            force_focus_lp(self.hwnd);
        }
    }
}

unsafe fn release_dib(st: &mut LaunchpadState) {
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
    let fg_tid = if !fg.0.is_null() { GetWindowThreadProcessId(fg, None) } else { 0 };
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
                let st = Box::from_raw(ptr);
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

fn collect_launchpad_apps(cfg: &DockConfig) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in &cfg.pinned_apps {
        if seen.insert(p.name.to_ascii_lowercase()) {
            out.push((p.name.clone(), p.target.clone(), p.arguments.clone()));
        }
    }
    let roots = [
        dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs")),
        Some(std::path::PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs")),
    ];
    for r in roots.into_iter().flatten() {
        scan_dir(&r, 0, &mut seen, &mut out);
        if out.len() >= 28 {
            break;
        }
    }
    out
}

fn scan_dir(
    dir: &std::path::Path,
    depth: usize,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<(String, String, String)>,
) {
    if depth > 2 || out.len() >= 28 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            scan_dir(&p, depth + 1, seen, out);
        } else if p.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let low = stem.to_ascii_lowercase();
                if low.contains("uninstall") || low.contains("readme") || low.contains("reset") || low.contains("help") {
                    continue;
                }
                if seen.insert(low) {
                    out.push((stem.to_string(), p.to_string_lossy().to_string(), String::new()));
                }
            }
        }
    }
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

    let rc = RECT { left: 0, top: 0, right: phys_w, bottom: phys_h };
    if st.rt.BindDC(st.mem_dc, &rc).is_err() {
        return;
    }

    st.rt.BeginDraw();
    // Frosted dark translucent macOS Launchpad backdrop.
    st.rt.Clear(Some(&color(0.06, 0.07, 0.11, 0.84)));

    // Search bar pill near top center.
    let sw = 310.0_f32;
    let sh = 38.0_f32;
    let sx = (st.w_dip - sw) * 0.5;
    let sy = 64.0_f32;
    if let Ok(b) = st.rt.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.16), None) {
        st.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(sx, sy, sx + sw, sy + sh), radiusX: 12.0, radiusY: 12.0 }, &b);
    }
    if let Ok(bd) = st.rt.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.28), None) {
        st.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(sx, sy, sx + sw, sy + sh), radiusX: 12.0, radiusY: 12.0 }, &bd, 1.0, None);
    }
    let search_txt = if st.query.is_empty() {
        "Search Applications".to_string()
    } else {
        format!("{}|", st.query)
    };
    draw_text(
        &st.rt,
        &search_txt,
        r(sx + 10.0, sy, sx + sw - 10.0, sy + sh),
        &st.fmt_search,
        if st.query.is_empty() { color(1.0, 1.0, 1.0, 0.65) } else { color(1.0, 1.0, 1.0, 0.98) },
    );

    // Responsive 7-column macOS Launchpad grid.
    let q = st.query.trim().to_ascii_lowercase();
    let filtered: Vec<(String, String, String)> = st
        .all_apps
        .iter()
        .filter(|(n, _, _)| q.is_empty() || n.to_ascii_lowercase().contains(&q))
        .take(28)
        .cloned()
        .collect();

    let cols = 7usize;
    let cell_w = 136.0_f32;
    let cell_h = 128.0_f32;
    let grid_w = cols as f32 * cell_w;
    let start_x = (st.w_dip - grid_w) * 0.5;
    let start_y = 148.0_f32;
    let icon_sz = 68.0_f32;

    for (idx, (name, target, args)) in filtered.into_iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = start_x + col as f32 * cell_w + cell_w * 0.5;
        let iy = start_y + row as f32 * cell_h;
        let ir = r(cx - icon_sz * 0.5, iy, cx + icon_sz * 0.5, iy + icon_sz);

        let (cr, cg, cb) = fallback_badge_color(&name);
        if let Ok(fb) = st.rt.CreateSolidColorBrush(&color(cr, cg, cb, 0.96), None) {
            st.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ir, radiusX: 16.0, radiusY: 16.0 }, &fb);
        }
        if let Ok(rim) = st.rt.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.25), None) {
            st.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ir, radiusX: 16.0, radiusY: 16.0 }, &rim, 1.0, None);
        }
        let glyph: String = name.chars().take(2).collect::<String>().to_uppercase();
        draw_text(&st.rt, &glyph, ir, &st.fmt_glyph, color(1.0, 1.0, 1.0, 0.98));

        let short_name: String = name.chars().take(16).collect();
        draw_text(
            &st.rt,
            &short_name,
            r(cx - cell_w * 0.46, iy + icon_sz + 8.0, cx + cell_w * 0.46, iy + icon_sz + 32.0),
            &st.fmt_label,
            color(1.0, 1.0, 1.0, 0.94),
        );

        st.tiles.push(AppTile {
            target,
            args,
            rect: r(cx - cell_w * 0.42, iy - 6.0, cx + cell_w * 0.42, iy + icon_sz + 32.0),
        });
    }

    let _ = st.rt.EndDraw(None, None);
    let dst_pt = POINT { x: st.origin_x, y: st.origin_y };
    let src_pt = POINT { x: 0, y: 0 };
    let sz = SIZE { cx: phys_w, cy: phys_h };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let _ = UpdateLayeredWindow(hwnd, None, Some(&dst_pt), Some(&sz), st.mem_dc, Some(&src_pt), COLORREF(0), Some(&blend), ULW_ALPHA);
}

unsafe extern "system" fn launchpad_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LaunchpadState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == WA_INACTIVE as usize && st.visible {
                st.visible = false;
                let _ = ShowWindow(hwnd, SW_HIDE);
                release_dib(st);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 as i16) as f32 / st.scale.max(1.0);
            let y = ((lparam.0 >> 16) as i16) as f32 / st.scale.max(1.0);
            let hit = st.tiles.iter().find(|t| x >= t.rect.left && x <= t.rect.right && y >= t.rect.top && y <= t.rect.bottom).cloned();
            st.visible = false;
            let _ = ShowWindow(hwnd, SW_HIDE);
            release_dib(st);
            if let Some(tile) = hit {
                let _ = shortcut_resolver::launch_target(&tile.target, &tile.args);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u32 == 0x1B {
                st.visible = false;
                let _ = ShowWindow(hwnd, SW_HIDE);
                release_dib(st);
            } else if wparam.0 as u32 == 0x0D {
                if let Some(first) = st.tiles.first().cloned() {
                    st.visible = false;
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    release_dib(st);
                    let _ = shortcut_resolver::launch_target(&first.target, &first.args);
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32).unwrap_or('\0');
            if ch == '\x08' {
                st.query.pop();
                paint_launchpad(hwnd, st);
            } else if !ch.is_control() {
                st.query.push(ch);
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
        .CreateTextFormat(w!("Segoe UI Variable Text"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))
        .or_else(|_| dw.CreateTextFormat(w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us")))
        .ok()?;
    let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    Some(f)
}

unsafe fn draw_text(rt: &ID2D1DCRenderTarget, text: &str, rect: D2D_RECT_F, fmt: &IDWriteTextFormat, c: D2D1_COLOR_F) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
        rt.DrawText(&wide, fmt, &rect, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
}

fn r(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

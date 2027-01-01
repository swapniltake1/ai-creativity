use crate::models::{CornerStyle, DockConfig, DockItem, DockPosition, TaskbarMode};

/// Clickable auxiliary button rendered on the full-width macOS Dock bar (Mode B).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAction {
    Launchpad,
    Search,
    QuickSettings, // Wi-Fi, Volume, Battery -> Win+A
    Notifications, // Clock & Date -> Win+N
    TrayMenu,      // Chevron -> MacDock menu / Taskbar recovery
}

#[derive(Debug, Clone, Copy)]
pub struct BarHitZone {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: BarAction,
}

/// Position and size of a single rendered icon inside the Dock surface (in DIPs).
#[derive(Debug, Clone, Copy)]
pub struct IconSlot {
    /// Index inside the `DockItem` slice.
    pub item_index: usize,
    /// Center coordinate along the main Dock axis (X for Bottom, Y for Left/Right).
    pub center_main: f32,
    /// Rendered icon square size in DIPs (including magnification).
    pub size: f32,
    /// Top-left X coordinate inside the surface in DIPs.
    pub x: f32,
    /// Top-left Y coordinate inside the surface in DIPs.
    pub y: f32,
    /// Current magnification factor (>= 1.0).
    pub scale: f32,
    /// Vertical/horizontal launch bounce offset in DIPs (>= 0, pushes away from screen edge).
    pub bounce_offset: f32,
}

/// Complete layout computed for the Dock shelf and all its items (in DIPs).
#[derive(Debug, Clone)]
pub struct DockLayout {
    /// Total layered surface width in DIPs (includes shadow + magnification headroom).
    pub surface_width: f32,
    /// Total layered surface height in DIPs.
    pub surface_height: f32,
    /// Frosted glass capsule rectangle `(x, y, w, h)` in DIPs.
    pub capsule_x: f32,
    pub capsule_y: f32,
    pub capsule_w: f32,
    pub capsule_h: f32,
    /// Corner radius of the capsule in DIPs.
    pub corner_radius: f32,
    /// Laid-out icon slots in display order.
    pub slots: Vec<IconSlot>,
    /// Main-axis coordinates for separator lines.
    pub separators: Vec<f32>,
    /// True when rendering the full-width edge-to-edge macOS Liquid Glass bar (Mode B Bottom).
    pub full_width_bar: bool,
    /// Height in DIPs reserved by the Win32 AppBar when `full_width_bar` is true.
    pub bar_height_dip: f32,
    /// Top Y coordinate of the full-width bar inside the surface in DIPs.
    pub bar_top_y: f32,
    /// Clickable zones for Launchpad, Search, Wi-Fi, Volume, Battery, Clock, and Menu.
    pub bar_zones: Vec<BarHitZone>,
}

/// Computes target per-icon magnification scales using a smooth cosine-squared
/// bell curve centered on `cursor_main` (matching macOS Dock's signature wave).
pub fn compute_target_scales(
    item_centers_resting: &[f32],
    cursor_main: Option<f32>,
    icon_size: f32,
    spacing: f32,
    magnification_enabled: bool,
    max_scale: f32,
    hover_active: bool,
) -> Vec<f32> {
    let count = item_centers_resting.len();
    if !magnification_enabled || !hover_active || max_scale <= 1.01 {
        return vec![1.0; count];
    }
    let Some(cursor) = cursor_main else {
        return vec![1.0; count];
    };

    // Wave radius spans ~2.6 icon pitches on either side of the pointer.
    let pitch = (icon_size + spacing).max(1.0);
    let radius = pitch * 2.6;

    item_centers_resting
        .iter()
        .map(|&center| {
            let dist = (cursor - center).abs();
            if dist >= radius {
                1.0
            } else {
                let norm = dist / radius; // 0..1
                let wave = 0.5 * (1.0 + (std::f32::consts::PI * norm).cos());
                // Slight sharpening produces the crisp macOS peak.
                1.0 + (max_scale - 1.0) * wave.powf(1.25)
            }
        })
        .collect()
}

/// Computes resting icon pitch spacing proportional to icon size.
pub fn icon_spacing(icon_size: f32) -> f32 {
    (icon_size * 0.16).clamp(6.0, 14.0)
}

/// Computes scaled spacing honoring user customization (`0.6..=1.8`).
pub fn icon_spacing_scaled(icon_size: f32, scale: f32) -> f32 {
    (icon_spacing(icon_size) * scale.clamp(0.6, 1.8)).clamp(3.0, 26.0)
}

/// Padding inside the glass shelf around the icons.
pub fn shelf_padding(icon_size: f32) -> (f32, f32) {
    let pad_main = (icon_size * 0.22).clamp(9.0, 16.0);
    let pad_cross = (icon_size * 0.14).clamp(5.0, 9.0);
    (pad_main, pad_cross)
}

/// Computes resting center coordinates along the main axis for a given item slice.
pub fn resting_centers(items: &[DockItem], icon_size: f32) -> (Vec<f32>, Vec<usize>) {
    let spacing = icon_spacing(icon_size);
    let sep_space = 15.0_f32;
    let mut sep_after_indices = Vec::new();
    let mut centers = Vec::with_capacity(items.len());
    let mut pos = 0.0_f32;

    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            let prev = &items[i - 1];
            let prev_special = prev.is_trash || prev.is_downloads;
            let cur_special = item.is_trash || item.is_downloads;
            let needs_sep = (prev.is_pinned && !item.is_pinned && !cur_special)
                || (!prev_special && cur_special);
            if needs_sep {
                sep_after_indices.push(i - 1);
                pos += sep_space;
            }
        }
        centers.push(pos + icon_size * 0.5);
        pos += icon_size + spacing;
    }

    let total_span = if items.is_empty() { 0.0 } else { pos - spacing };
    let half = total_span * 0.5;
    for c in &mut centers {
        *c -= half;
    }

    (centers, sep_after_indices)
}

/// Computes full Dock surface and icon geometry for Bottom, Left, or Right edges.
/// Surface size stays fixed for the current item count + max magnification so
/// `UpdateLayeredWindow` never churns window sizes mid-animation!
pub fn compute_layout(
    items: &[DockItem],
    config: &DockConfig,
    scales: &[f32],
    bounces: &[f32],
    screen_w_dip: f32,
    screen_h_dip: f32,
) -> DockLayout {
    let base = config.icon_size;
    let spacing = icon_spacing_scaled(base, config.icon_spacing_scale);
    let (pad_main, pad_cross) = shelf_padding(base);
    let sep_space = if config.show_separators {
        15.0_f32
    } else {
        4.0_f32
    };
    let indicator_band = if config.show_running_indicators {
        2.5
    } else {
        0.0
    };
    let shadow_margin = 22.0_f32;
    let tooltip_headroom = if config.show_tooltips { 34.0 } else { 10.0 };
    let max_scale = if config.magnification_enabled {
        config.magnification_intensity
    } else {
        1.0
    };
    let max_icon_rise = base * (max_scale - 1.0) + 18.0; // lift + launch bounce room
    let extra_cross = max_icon_rise.max(tooltip_headroom + base * (max_scale - 1.0));

    // Calculate resting span and current dynamic magnified span.
    let mut resting_span = 0.0_f32;
    let mut current_span = 0.0_f32;
    let mut sep_before = vec![false; items.len()];

    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            let prev = &items[i - 1];
            let prev_special = prev.is_trash || prev.is_downloads;
            let cur_special = item.is_trash || item.is_downloads;
            let needs_sep = config.show_separators
                && ((prev.is_pinned && !item.is_pinned && !cur_special)
                    || (!prev_special && cur_special));
            if needs_sep {
                sep_before[i] = true;
                resting_span += sep_space;
                current_span += sep_space;
            }
            resting_span += spacing;
            current_span += spacing;
        }
        let s = scales.get(i).copied().unwrap_or(1.0);
        resting_span += base;
        current_span += base * s;
    }

    // Reserve generous main-axis room so magnified icons don't clip at ends.
    let mag_extra_main = (base * (max_scale - 1.0) * 3.0).max(40.0);
    let max_main = match config.position {
        DockPosition::Bottom => (screen_w_dip - 16.0).max(240.0),
        DockPosition::Left | DockPosition::Right => (screen_h_dip - 16.0).max(240.0),
    };

    // Always render the authentic centered floating macOS Big Sur / Sequoia pill!
    let full_width_bar = false;

    let capsule_thickness = base + pad_cross * 2.0 + indicator_band;
    // Reserve the pill height + small bottom margin via ABE_BOTTOM AppBar in Mode B so NO app overlaps it.
    let bar_height_dip = if config.taskbar_mode == TaskbarMode::HideNative
        && config.position == DockPosition::Bottom
    {
        capsule_thickness + config.screen_margin.clamp(4.0, 14.0) + 4.0
    } else {
        0.0
    };
    let effective_shadow_margin = shadow_margin;
    let capsule_len = (current_span + pad_main * 2.0).clamp(80.0, max_main - 24.0);
    let surface_main = (resting_span + pad_main * 2.0 + mag_extra_main + shadow_margin * 2.0)
        .min(max_main)
        .max(capsule_len + shadow_margin * 2.0);
    let surface_cross = capsule_thickness + extra_cross + shadow_margin;
    let corner_radius = match config.corner_style {
        CornerStyle::Rounded => (capsule_thickness * 0.30).clamp(16.0, 24.0),
        CornerStyle::Sharp => 8.0,
        CornerStyle::Pill => (capsule_thickness * 0.50).clamp(22.0, 48.0),
    };

    let (surface_w, surface_h, cap_x, cap_y, cap_w, cap_h, bar_top_y) = match config.position {
        DockPosition::Bottom => {
            let cx = (surface_main - capsule_len) * 0.5;
            let cy = surface_cross - effective_shadow_margin - capsule_thickness;
            (
                surface_main,
                surface_cross,
                cx,
                cy,
                capsule_len,
                capsule_thickness,
                cy,
            )
        }
        DockPosition::Left => {
            let cx = effective_shadow_margin * 0.45;
            let cy = (surface_main - capsule_len) * 0.5;
            (
                surface_cross,
                surface_main,
                cx,
                cy,
                capsule_thickness,
                capsule_len,
                cy,
            )
        }
        DockPosition::Right => {
            let cx = surface_cross - effective_shadow_margin * 0.45 - capsule_thickness;
            let cy = (surface_main - capsule_len) * 0.5;
            (
                surface_cross,
                surface_main,
                cx,
                cy,
                capsule_thickness,
                capsule_len,
                cy,
            )
        }
    };

    // Place icons centered inside the capsule.
    let mut slots = Vec::with_capacity(items.len());
    let mut separators = Vec::new();
    let start_main = match config.position {
        DockPosition::Bottom => cap_x + (cap_w - current_span) * 0.5,
        DockPosition::Left | DockPosition::Right => cap_y + (cap_h - current_span) * 0.5,
    };

    let mut cursor = start_main;
    for (i, _item) in items.iter().enumerate() {
        if i > 0 {
            if sep_before[i] {
                separators.push(cursor + (spacing + sep_space) * 0.5 - spacing * 0.5);
                cursor += sep_space;
            }
            cursor += spacing;
        }
        let scale = scales.get(i).copied().unwrap_or(1.0);
        let bounce = bounces.get(i).copied().unwrap_or(0.0);
        let sz = base * scale;
        let center_main = cursor + sz * 0.5;

        let (x, y) = match config.position {
            DockPosition::Bottom => {
                let bottom_anchor = cap_y + cap_h - pad_cross - indicator_band;
                (cursor, bottom_anchor - sz - bounce)
            }
            DockPosition::Left => {
                let left_anchor = cap_x + pad_cross + indicator_band;
                (left_anchor + bounce, cursor)
            }
            DockPosition::Right => {
                let right_anchor = cap_x + cap_w - pad_cross - indicator_band;
                (right_anchor - sz - bounce, cursor)
            }
        };

        slots.push(IconSlot {
            item_index: i,
            center_main,
            size: sz,
            x,
            y,
            scale,
            bounce_offset: bounce,
        });
        cursor += sz;
    }

    let mut bar_zones = Vec::new();
    if full_width_bar {
        let btn_h = (bar_height_dip - 12.0).clamp(30.0, 44.0);
        let btn_y = bar_top_y + (bar_height_dip - btn_h) * 0.5;

        // Left side: Launchpad (Start) + Spotlight Search.
        bar_zones.push(BarHitZone {
            x: 12.0,
            y: btn_y,
            w: 38.0,
            h: btn_h,
            action: BarAction::Launchpad,
        });
        bar_zones.push(BarHitZone {
            x: 54.0,
            y: btn_y,
            w: 38.0,
            h: btn_h,
            action: BarAction::Search,
        });

        // Right side: Menu chevron, Clock & Date, Quick Settings (Wi-Fi/Volume/Battery).
        let menu_w = 26.0;
        let menu_x = surface_w - 10.0 - menu_w;
        bar_zones.push(BarHitZone {
            x: menu_x,
            y: btn_y,
            w: menu_w,
            h: btn_h,
            action: BarAction::TrayMenu,
        });

        let clk_w = 72.0;
        let clk_x = menu_x - 4.0 - clk_w;
        bar_zones.push(BarHitZone {
            x: clk_x,
            y: btn_y,
            w: clk_w,
            h: btn_h,
            action: BarAction::Notifications,
        });

        let qs_w = 122.0;
        let qs_x = clk_x - 10.0 - qs_w;
        bar_zones.push(BarHitZone {
            x: qs_x,
            y: btn_y,
            w: qs_w,
            h: btn_h,
            action: BarAction::QuickSettings,
        });
    }

    DockLayout {
        surface_width: surface_w,
        surface_height: surface_h,
        capsule_x: cap_x,
        capsule_y: cap_y,
        capsule_w: cap_w,
        capsule_h: cap_h,
        corner_radius,
        slots,
        separators,
        full_width_bar,
        bar_height_dip,
        bar_top_y,
        bar_zones,
    }
}

/// Hit-tests auxiliary left/right bar buttons (Launchpad, Search, Status Strip).
pub fn hit_test_bar_zone(layout: &DockLayout, px: f32, py: f32) -> Option<BarAction> {
    for z in &layout.bar_zones {
        if px >= z.x && px <= z.x + z.w && py >= z.y && py <= z.y + z.h {
            return Some(z.action);
        }
    }
    None
}

/// Hit-tests a pointer coordinate (in surface DIPs) against rendered icon slots.
pub fn hit_test_icon(layout: &DockLayout, px: f32, py: f32) -> Option<usize> {
    let slop = 4.0;
    for slot in &layout.slots {
        if px >= slot.x - slop
            && px <= slot.x + slot.size + slop
            && py >= slot.y - slop
            && py <= slot.y + slot.size + 10.0
        {
            return Some(slot.item_index);
        }
    }
    None
}

/// Checks whether a point is inside the hover activation zone of the Dock capsule
/// (including a small vertical buffer for magnified icon heads).
pub fn is_inside_hover_zone(layout: &DockLayout, position: DockPosition, px: f32, py: f32) -> bool {
    let pad = 6.0;
    match position {
        DockPosition::Bottom => {
            px >= layout.capsule_x - pad
                && px <= layout.capsule_x + layout.capsule_w + pad
                && py >= layout.capsule_y - 24.0
                && py <= layout.capsule_y + layout.capsule_h + 12.0
        }
        DockPosition::Left => {
            px >= layout.capsule_x - 12.0
                && px <= layout.capsule_x + layout.capsule_w + 24.0
                && py >= layout.capsule_y - pad
                && py <= layout.capsule_y + layout.capsule_h + pad
        }
        DockPosition::Right => {
            px >= layout.capsule_x - 24.0
                && px <= layout.capsule_x + layout.capsule_w + 12.0
                && py >= layout.capsule_y - pad
                && py <= layout.capsule_y + layout.capsule_h + pad
        }
    }
}

/// Applies smooth drag-to-reorder displacement so neighboring pinned icons part
/// visually while the user drags a pinned icon toward `dst_idx`.
pub fn apply_drag_preview(
    layout: &mut DockLayout,
    src_idx: usize,
    dst_idx: usize,
    position: DockPosition,
    icon_size: f32,
    drag_delta_main: f32,
) {
    let shift = icon_size + icon_spacing(icon_size);
    for slot in &mut layout.slots {
        let offset = if slot.item_index == src_idx {
            drag_delta_main.clamp(-shift * 8.0, shift * 8.0)
        } else if src_idx < dst_idx && slot.item_index > src_idx && slot.item_index <= dst_idx {
            -shift
        } else if src_idx > dst_idx && slot.item_index >= dst_idx && slot.item_index < src_idx {
            shift
        } else {
            0.0
        };
        if offset != 0.0 {
            match position {
                DockPosition::Bottom => slot.x += offset,
                DockPosition::Left | DockPosition::Right => slot.y += offset,
            }
            slot.center_main += offset;
        }
    }
}

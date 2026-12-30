use crate::dock::magnification::{
    compute_target_scales, hit_test_icon, is_inside_hover_zone, resting_centers, DockLayout,
};
use crate::models::{DockConfig, DockItem, DockPosition};

/// Tracks pointer hover, drag-reordering state, and hit-test queries.
pub struct DockInteractionState {
    pub hovering: bool,
    pub hovered_index: Option<usize>,
    pub pointer_x: f32,
    pub pointer_y: f32,
    pub drag_source_index: Option<usize>,
    pub drag_started: bool,
    pub drag_down_pos: (f32, f32),
}

impl Default for DockInteractionState {
    fn default() -> Self {
        Self::new()
    }
}

impl DockInteractionState {
    pub fn new() -> Self {
        Self {
            hovering: false,
            hovered_index: None,
            pointer_x: -1.0,
            pointer_y: -1.0,
            drag_source_index: None,
            drag_started: false,
            drag_down_pos: (0.0, 0.0),
        }
    }

    pub fn on_pointer_move(
        &mut self,
        px: f32,
        py: f32,
        layout: &DockLayout,
        config: &DockConfig,
    ) -> bool {
        let prev_hover = self.hovered_index;
        let prev_inside = self.hovering;
        self.pointer_x = px;
        self.pointer_y = py;

        let inside = is_inside_hover_zone(layout, config.position, px, py);
        self.hovering = inside;
        self.hovered_index = if inside {
            hit_test_icon(layout, px, py)
        } else {
            None
        };

        if let Some(_src) = self.drag_source_index {
            let dx = px - self.drag_down_pos.0;
            let dy = py - self.drag_down_pos.1;
            if (dx * dx + dy * dy).sqrt() > 10.0 {
                self.drag_started = true;
            }
        }

        prev_hover != self.hovered_index || prev_inside != self.hovering || inside
    }

    pub fn on_pointer_leave(&mut self) {
        self.hovering = false;
        self.hovered_index = None;
        self.drag_source_index = None;
        self.drag_started = false;
    }

    /// Computes desired magnification scales from current pointer position.
    pub fn target_scales(
        &self,
        items: &[DockItem],
        layout: &DockLayout,
        config: &DockConfig,
    ) -> Vec<f32> {
        let (rel_centers, _) = resting_centers(items, config.icon_size);
        let spacing = crate::dock::magnification::icon_spacing(config.icon_size);

        let (capsule_center_main, cursor_main) = match config.position {
            DockPosition::Bottom => (
                layout.capsule_x + layout.capsule_w * 0.5,
                Some(self.pointer_x),
            ),
            DockPosition::Left | DockPosition::Right => (
                layout.capsule_y + layout.capsule_h * 0.5,
                Some(self.pointer_y),
            ),
        };
        let abs_centers: Vec<f32> = rel_centers
            .iter()
            .map(|c| c + capsule_center_main)
            .collect();

        compute_target_scales(
            &abs_centers,
            cursor_main,
            config.icon_size,
            spacing,
            config.magnification_enabled,
            config.magnification_intensity,
            self.hovering,
        )
    }
}

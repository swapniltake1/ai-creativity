use std::collections::HashMap;
use std::time::Instant;

use crate::models::AnimationSpeed;

/// Tracks smooth spring-interpolated magnification scales, launch bounces,
/// auto-hide slide progress, and idle settlement.
/// When settled (`needs_tick() == false`), the Win32 animation timer stops so
/// idle CPU stays at ~0.0%.
pub struct DockAnimator {
    scales: Vec<f32>,
    target_scales: Vec<f32>,
    bounces: HashMap<String, LaunchBounce>,
    pub hide_progress: f32, // 0.0 = visible, 1.0 = tucked away
    pub target_hide: f32,
    last_frame: Instant,
}

struct LaunchBounce {
    started_at: Instant,
    duration_secs: f32,
    continuous: bool,
}

impl Default for DockAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl DockAnimator {
    pub fn new() -> Self {
        Self {
            scales: Vec::new(),
            target_scales: Vec::new(),
            bounces: HashMap::new(),
            hide_progress: 0.0,
            target_hide: 0.0,
            last_frame: Instant::now(),
        }
    }

    pub fn ensure_count(&mut self, count: usize) {
        if self.scales.len() != count {
            self.scales.resize(count, 1.0);
            self.target_scales.resize(count, 1.0);
        }
    }

    pub fn set_target_scales(&mut self, targets: Vec<f32>) {
        if self.scales.len() != targets.len() {
            self.scales.resize(targets.len(), 1.0);
        }
        self.target_scales = targets;
    }

    pub fn reset_targets(&mut self) {
        for t in &mut self.target_scales {
            *t = 1.0;
        }
    }

    pub fn trigger_bounce(&mut self, item_id: &str) {
        self.bounces.insert(
            item_id.to_string(),
            LaunchBounce {
                started_at: Instant::now(),
                duration_secs: 0.72,
                continuous: false,
            },
        );
    }

    /// Starts a macOS-style repeating launch bounce until `stop_bounce(item_id)` is called
    /// or `max_secs` elapses (safe fallback for fast shell launchers).
    pub fn trigger_launch_bounce(&mut self, item_id: &str, max_secs: f32) {
        self.bounces.insert(
            item_id.to_string(),
            LaunchBounce {
                started_at: Instant::now(),
                duration_secs: max_secs.clamp(0.72, 6.0),
                continuous: true,
            },
        );
    }

    pub fn stop_bounce(&mut self, item_id: &str) -> bool {
        self.bounces.remove(item_id).is_some()
    }

    pub fn scales(&self) -> &[f32] {
        &self.scales
    }

    pub fn bounces_for(&self, item_ids: &[String]) -> Vec<f32> {
        let now = Instant::now();
        item_ids
            .iter()
            .map(|id| {
                if let Some(b) = self.bounces.get(id) {
                    let elapsed = now.duration_since(b.started_at).as_secs_f32();
                    let t = elapsed / b.duration_secs;
                    if t >= 1.0 {
                        0.0
                    } else if b.continuous {
                        // Gentle repeating macOS hops (0.75s cycle) until window opens.
                        let cycle = (elapsed % 0.75) / 0.75;
                        let hop = (cycle * std::f32::consts::PI).sin().abs();
                        let taper = if t > 0.78 { (1.0 - t) / 0.22 } else { 1.0 };
                        hop * taper * 16.0
                    } else {
                        // Two soft damped hops matching macOS Dock feedback.
                        let hops = (t * std::f32::consts::PI * 2.0).sin().abs();
                        let decay = (1.0 - t).powf(1.3);
                        hops * decay * 18.0
                    }
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// Advances all active animations by elapsed wall-clock delta (clamped for sleep/resume safety).
    /// Returns `true` if any property is still moving and another frame should be scheduled.
    pub fn step(&mut self, speed: AnimationSpeed) -> bool {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_frame)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.last_frame = now;

        let alpha = 1.0 - (-speed.stiffness() * dt).exp();
        let mut moving = false;

        for (s, &t) in self.scales.iter_mut().zip(self.target_scales.iter()) {
            let diff = t - *s;
            if diff.abs() > 0.0025 {
                *s += diff * alpha;
                moving = true;
            } else {
                *s = t;
            }
        }

        let hide_diff = self.target_hide - self.hide_progress;
        if hide_diff.abs() > 0.004 {
            let hide_alpha = 1.0 - (-12.0 * dt).exp();
            self.hide_progress += hide_diff * hide_alpha;
            moving = true;
        } else {
            self.hide_progress = self.target_hide;
        }

        self.bounces
            .retain(|_, b| now.duration_since(b.started_at).as_secs_f32() < b.duration_secs);
        if !self.bounces.is_empty() {
            moving = true;
        }

        moving
    }

    /// Resets frame clock right before starting a new animation burst so the first
    /// step doesn't jump due to a long idle pause.
    pub fn wake(&mut self) {
        self.last_frame = Instant::now();
    }

    pub fn is_active(&self) -> bool {
        let scale_moving = self
            .scales
            .iter()
            .zip(self.target_scales.iter())
            .any(|(s, t)| (t - s).abs() > 0.0025);
        let hide_moving = (self.target_hide - self.hide_progress).abs() > 0.004;
        scale_moving || hide_moving || !self.bounces.is_empty()
    }
}

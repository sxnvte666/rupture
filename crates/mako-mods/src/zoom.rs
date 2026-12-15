use crate::{ModConfig, SettingValue, ZOOM};

pub(crate) const DEFAULT_FOV_PERCENT: f32 = 35.0;
const DEFAULT_FOV_SCALE: f32 = DEFAULT_FOV_PERCENT / 100.0;
const MIN_FOV_SCALE: f32 = 0.08;
const MAX_FOV_SCALE: f32 = 0.75;
const SCROLL_STEP: f32 = 0.05;
const SMOOTHING: f32 = 22.0;
const SNAP_DISTANCE: f32 = 0.001;

#[derive(Debug)]
pub struct Zoom {
    held: bool,
    initial_scale: f32,
    scroll_enabled: bool,
    smooth: bool,
    zoom_scale: f32,
    current_scale: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            held: false,
            initial_scale: DEFAULT_FOV_SCALE,
            scroll_enabled: true,
            smooth: true,
            zoom_scale: DEFAULT_FOV_SCALE,
            current_scale: 1.0,
        }
    }
}

impl Zoom {
    pub fn configure(&mut self, config: &ModConfig) {
        let initial_scale = match config.value(ZOOM, "fov_percent") {
            Some(SettingValue::Number(percent)) => percent / 100.0,
            _ => DEFAULT_FOV_SCALE,
        };
        let scroll_enabled = config.flag(ZOOM, "scroll");
        if self.initial_scale != initial_scale || self.scroll_enabled != scroll_enabled {
            self.initial_scale = initial_scale;
            self.zoom_scale = initial_scale;
        }
        self.scroll_enabled = scroll_enabled;
        self.smooth = config.flag(ZOOM, "smooth");
    }

    pub fn set_held(&mut self, held: bool) {
        self.held = held;
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn scroll(&mut self, lines: f32) -> bool {
        if !self.held || !self.scroll_enabled {
            return false;
        }
        if lines.is_finite() {
            self.zoom_scale =
                (self.zoom_scale - lines * SCROLL_STEP).clamp(MIN_FOV_SCALE, MAX_FOV_SCALE);
        }
        true
    }

    pub fn cancel(&mut self) {
        self.held = false;
        self.current_scale = 1.0;
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.zoom_scale = self.initial_scale;
    }

    pub fn apply_fov(&mut self, fov: f32, dt: f32) -> f32 {
        let target = if self.held { self.zoom_scale } else { 1.0 };
        if !self.smooth {
            self.current_scale = target;
        } else if self.current_scale != target {
            let remaining = self.current_scale - target;
            let next = remaining * (-dt * SMOOTHING).exp();
            self.current_scale = if next.abs() < SNAP_DISTANCE {
                target
            } else {
                target + next
            };
        }
        fov * self.current_scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_and_release_ease_toward_the_target() {
        let mut zoom = Zoom::default();
        assert_eq!(zoom.apply_fov(1.0, 0.1), 1.0);
        zoom.set_held(true);
        let narrowing = zoom.apply_fov(1.0, 0.05);
        assert!((DEFAULT_FOV_SCALE..1.0).contains(&narrowing));
        assert_eq!(zoom.apply_fov(2.0, 0.5), 2.0 * DEFAULT_FOV_SCALE);
        zoom.set_held(false);
        let widening = zoom.apply_fov(1.0, 0.05);
        assert!((DEFAULT_FOV_SCALE..1.0).contains(&widening));
        assert_eq!(zoom.apply_fov(1.0, 0.5), 1.0);
    }

    #[test]
    fn wheel_adjustment_is_bounded_and_consumed_only_while_held() {
        let mut zoom = Zoom::default();
        assert!(!zoom.scroll(1.0));
        zoom.set_held(true);
        assert!(zoom.scroll(0.5));
        assert_eq!(
            zoom.apply_fov(1.0, 0.5),
            DEFAULT_FOV_SCALE - SCROLL_STEP / 2.0
        );
        assert!(zoom.scroll(100.0));
        assert_eq!(zoom.apply_fov(1.0, 0.5), MIN_FOV_SCALE);
        assert!(zoom.scroll(-100.0));
        assert_eq!(zoom.apply_fov(1.0, 0.5), MAX_FOV_SCALE);
        zoom.set_held(false);
        assert!(!zoom.scroll(1.0));
        zoom.reset();
        assert_eq!(zoom.apply_fov(1.0, 0.0), 1.0);
        zoom.set_held(true);
        assert_eq!(zoom.apply_fov(1.0, 0.5), DEFAULT_FOV_SCALE);
    }
}

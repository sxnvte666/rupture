//! Eased UI values, so hover, press and on/off changes glide instead of snapping. Immediate-mode widgets have no
//! state of their own, so each value is keyed by the widget's rectangle and dropped once the widget stops drawing.

use std::time::Instant;

use mako_render::Color;

use crate::widgets::Rect;

/// Time for a hover or state change to settle. Short enough to feel instant, long enough to read as motion.
const SETTLE_SECONDS: f32 = 0.14;
/// Longest frame step taken into account, so a stall does not skip an animation.
const MAX_STEP: f32 = 0.05;

#[derive(Default)]
pub struct Motion {
    values: Vec<(Key, f32, bool)>,
    last: Option<Instant>,
    dt: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Key([u32; 4], u8);

fn key(rect: Rect, tag: u8) -> Key {
    Key([rect.x, rect.y, rect.w, rect.h].map(f32::to_bits), tag)
}

impl Motion {
    /// Call once per drawn frame, before the widgets. `settled` jumps every value to its target (screenshots,
    /// tests, or the first frame after a pause).
    pub fn frame(&mut self, now: Instant, settled: bool) {
        self.dt = match self.last {
            _ if settled => SETTLE_SECONDS,
            Some(last) => now.duration_since(last).as_secs_f32().min(MAX_STEP),
            None => 0.0,
        };
        self.last = Some(now);
        self.values.retain(|(_, _, seen)| *seen);
        for entry in &mut self.values {
            entry.2 = false;
        }
    }

    /// Eases towards `target` (0..1). A widget seen for the first time starts at `start`.
    fn step(&mut self, rect: Rect, tag: u8, target: f32, start: f32) -> f32 {
        let key = key(rect, tag);
        let step = self.dt / SETTLE_SECONDS;
        let index = match self.values.iter().position(|(k, _, _)| *k == key) {
            Some(index) => index,
            None => {
                self.values.push((key, start, true));
                self.values.len() - 1
            }
        };
        let (_, value, seen) = &mut self.values[index];
        *seen = true;
        *value = if *value < target {
            (*value + step).min(target)
        } else {
            (*value - step).max(target)
        };
        smooth(*value)
    }

    /// Hover amount for a widget: fades in from 0 the first time it is hovered.
    pub fn hover(&mut self, rect: Rect, hovered: bool) -> f32 {
        self.step(rect, 0, f32::from(u8::from(hovered)), 0.0)
    }

    /// An on/off state that slides when it flips but starts settled, so a newly drawn switch does not animate.
    pub fn state(&mut self, rect: Rect, on: bool) -> f32 {
        let target = f32::from(u8::from(on));
        self.step(rect, 1, target, target)
    }
}

/// Smoothstep: starts and ends gently.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn hover_fades_in_and_out_and_states_start_settled() {
        let rect = Rect::new(10.0, 20.0, 30.0, 8.0);
        let mut motion = Motion::default();
        let start = Instant::now();
        motion.frame(start, false);
        assert_eq!(motion.hover(rect, true), 0.0);
        assert_eq!(motion.state(rect, true), 1.0);
        motion.frame(start + Duration::from_millis(30), false);
        let half = motion.hover(rect, true);
        assert!(half > 0.0 && half < 1.0, "{half}");
        for frame in 2..10 {
            motion.frame(start + Duration::from_millis(30 * frame), false);
            motion.hover(rect, true);
            motion.state(rect, false);
        }
        motion.frame(start + Duration::from_millis(330), false);
        assert_eq!(motion.hover(rect, true), 1.0);
        assert_eq!(motion.state(rect, false), 0.0);
        // A widget that was not drawn for a frame is forgotten and fades in again from the start.
        motion.frame(start + Duration::from_millis(360), false);
        motion.frame(start + Duration::from_millis(390), false);
        let again = motion.hover(rect, true);
        assert!(again < 0.5, "{again}");
    }

    #[test]
    fn settled_frames_jump_to_the_target() {
        let rect = Rect::new(0.0, 0.0, 4.0, 4.0);
        let mut motion = Motion::default();
        motion.frame(Instant::now(), true);
        assert_eq!(motion.hover(rect, true), 1.0);
    }

    #[test]
    fn mix_blends_each_channel() {
        assert_eq!(
            mix([0.0; 4], [1.0, 0.5, 0.0, 1.0], 0.5),
            [0.5, 0.25, 0.0, 0.5]
        );
    }
}

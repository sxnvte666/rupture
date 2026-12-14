use crate::{MOTION_BLUR, ModConfig, SettingValue};

pub(crate) const MIN_STRENGTH: f32 = 1.0;
pub(crate) const MAX_STRENGTH: f32 = 10.0;
pub(crate) const DEFAULT_STRENGTH: f32 = 5.0;
const WEAKEST_KEEP: f32 = 0.2;
const STRONGEST_KEEP: f32 = 0.9;
const REFERENCE_FPS: f32 = 60.0;
const MIN_FRAME_SECONDS: f32 = 0.0005;
const MAX_FRAME_SECONDS: f32 = 0.1;
/// Shutter time per strength step: strength 5 is 1/80 s, a 270 degree shutter at 60 FPS.
const SHUTTER_PER_STRENGTH: f32 = 1.0 / 400.0;

/// The order of the "method" choice in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Velocity,
    Classic,
}

pub fn settings(config: &ModConfig, active: bool) -> Option<(Method, f32)> {
    if !active {
        return None;
    }
    let value = match config.value(MOTION_BLUR, "strength") {
        Some(SettingValue::Number(value)) if value.is_finite() => value,
        _ => DEFAULT_STRENGTH,
    };
    let method = match config.choice(MOTION_BLUR, "method") {
        1 => Method::Classic,
        _ => Method::Velocity,
    };
    Some((method, value.clamp(MIN_STRENGTH, MAX_STRENGTH)))
}

/// How far to stretch one frame's camera motion: shutter time over frame time, so a streak
/// covers the same time, and looks the same length, at any FPS.
pub fn velocity_scale(strength: f32, frame_seconds: f32) -> f32 {
    let strength = if strength.is_finite() {
        strength.clamp(MIN_STRENGTH, MAX_STRENGTH)
    } else {
        DEFAULT_STRENGTH
    };
    let seconds = if frame_seconds.is_finite() {
        frame_seconds.clamp(MIN_FRAME_SECONDS, MAX_FRAME_SECONDS)
    } else {
        1.0 / REFERENCE_FPS
    };
    strength * SHUTTER_PER_STRENGTH / seconds
}

pub fn blend_weight(strength: f32, frame_seconds: f32) -> f32 {
    let strength = if strength.is_finite() {
        strength.clamp(MIN_STRENGTH, MAX_STRENGTH)
    } else {
        DEFAULT_STRENGTH
    };
    let seconds = if frame_seconds.is_finite() {
        frame_seconds.clamp(MIN_FRAME_SECONDS, MAX_FRAME_SECONDS)
    } else {
        1.0 / REFERENCE_FPS
    };
    let t = (strength - MIN_STRENGTH) / (MAX_STRENGTH - MIN_STRENGTH);
    let keep = WEAKEST_KEEP + t * (STRONGEST_KEEP - WEAKEST_KEEP);
    keep.powf(seconds * REFERENCE_FPS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stronger_blur_keeps_more_of_the_previous_frame() {
        let mut last = 0.0;
        for s in 1..=10 {
            let w = blend_weight(s as f32, 1.0 / 60.0);
            assert!(w > last, "{s}");
            last = w;
        }
        assert!((blend_weight(1.0, 1.0 / 60.0) - 0.2).abs() < 1e-5);
        assert!((blend_weight(10.0, 1.0 / 60.0) - 0.9).abs() < 1e-5);
    }

    #[test]
    fn faster_frames_keep_less_so_the_trail_lasts_the_same_time() {
        let slow = blend_weight(5.0, 1.0 / 30.0);
        let fast = blend_weight(5.0, 1.0 / 60.0);
        assert!(fast > slow);
        assert!((fast * fast - slow).abs() < 1e-4);
        assert!(blend_weight(5.0, 1.0 / 240.0) > fast);
    }

    #[test]
    fn weights_stay_below_one_for_any_input() {
        for s in [f32::NAN, f32::INFINITY, -4.0, 0.0, 99.0] {
            for dt in [f32::NAN, f32::INFINITY, -1.0, 0.0, 10.0] {
                let w = blend_weight(s, dt);
                assert!((0.0..1.0).contains(&w), "{s} {dt} {w}");
            }
        }
    }

    #[test]
    fn settings_are_none_when_off_and_default_to_velocity() {
        let mut config = ModConfig::default();
        assert_eq!(settings(&config, false), None);
        assert_eq!(
            settings(&config, true),
            Some((Method::Velocity, DEFAULT_STRENGTH))
        );
        config.set_value(MOTION_BLUR, "strength", SettingValue::Number(8.0));
        config.set_value(MOTION_BLUR, "method", SettingValue::Choice(1));
        assert_eq!(settings(&config, true), Some((Method::Classic, 8.0)));
        assert_eq!(settings(&config, false), None);
    }

    #[test]
    fn a_streak_spans_the_same_motion_at_any_fps() {
        // A turn at a steady speed moves 1/fps of a second per frame; scaled, the streak is the
        // same length at 60, 144 and 360 FPS.
        for fps in [60.0_f32, 144.0, 360.0] {
            let per_frame = 1.0 / fps;
            let streak = per_frame * velocity_scale(5.0, per_frame);
            assert!((streak - 5.0 / 400.0).abs() < 1e-6, "{fps}");
        }
        assert!(velocity_scale(10.0, 1.0 / 60.0) > velocity_scale(1.0, 1.0 / 60.0));
        for dt in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            assert!(velocity_scale(f32::NAN, dt).is_finite());
        }
    }

    #[test]
    fn the_mod_is_off_by_default() {
        assert!(!ModConfig::default().enabled(MOTION_BLUR));
    }
}

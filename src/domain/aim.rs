//! Translation of mouse motion into analog stick deflection.
//!
//! A mouse reports *displacement* while a stick encodes *turn speed*, so the
//! conversion works on mouse velocity: every tick the accumulated motion is
//! divided by the elapsed time, smoothed, shaped by a response curve, and
//! pushed past the game's inner dead zone.

use std::collections::VecDeque;
use std::time::Duration;

use thiserror::Error;

use super::pad::StickVector;

/// Velocities below this (counts per millisecond) are treated as no motion,
/// so smoothing decays to an exact zero instead of drifting forever.
const REST_VELOCITY: f32 = 1e-3;

/// Tuning of the mouse-to-stick response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AimSettings {
    /// Stick deflection produced by a velocity of one count per millisecond,
    /// before the response curve is applied.
    pub sensitivity: f32,
    /// Response curve exponent. Values below 1 amplify slow, precise motion;
    /// values above 1 dampen it.
    pub exponent: f32,
    /// Deflection the game ignores. Any motion starts right past it so small
    /// mouse movements are never swallowed. Range `[0.0, 1.0)`.
    pub inner_deadzone: f32,
    /// Weight of the previous velocity in the exponential moving average.
    /// `0.0` disables smoothing. Range `[0.0, 1.0)`.
    pub smoothing: f32,
    /// Multiplier applied to vertical motion only.
    pub vertical_ratio: f32,
    pub invert_y: bool,
    /// Span over which mouse velocity is measured. Mice report every 1-8 ms,
    /// so measuring over a single short tick sees empty ticks as "stopped"
    /// and makes the stick stutter. Zero measures each tick on its own.
    pub velocity_window: Duration,
}

/// Longest accepted velocity window; longer ones would make aim feel laggy.
pub const MAX_VELOCITY_WINDOW: Duration = Duration::from_millis(50);

impl Default for AimSettings {
    fn default() -> Self {
        Self {
            sensitivity: 0.15,
            exponent: 0.8,
            inner_deadzone: 0.12,
            smoothing: 0.5,
            vertical_ratio: 1.0,
            invert_y: false,
            velocity_window: Duration::from_millis(8),
        }
    }
}

#[derive(Debug, Error, PartialEq)]
pub enum AimSettingsError {
    #[error("aim.sensitivity must be greater than 0 (got {0})")]
    Sensitivity(f32),
    #[error("aim.exponent must be greater than 0 (got {0})")]
    Exponent(f32),
    #[error("aim.inner_deadzone must be in [0, 1) (got {0})")]
    InnerDeadzone(f32),
    #[error("aim.smoothing must be in [0, 1) (got {0})")]
    Smoothing(f32),
    #[error("aim.vertical_ratio must be greater than 0 (got {0})")]
    VerticalRatio(f32),
    #[error("aim.velocity_window_ms must be at most {max} (got {0})", max = MAX_VELOCITY_WINDOW.as_millis())]
    VelocityWindow(u128),
}

impl AimSettings {
    pub fn validate(&self) -> Result<(), AimSettingsError> {
        let positive = |value: f32| value.is_finite() && value > 0.0;
        let unit_interval = |value: f32| (0.0..1.0).contains(&value);

        if !positive(self.sensitivity) {
            return Err(AimSettingsError::Sensitivity(self.sensitivity));
        }
        if !positive(self.exponent) {
            return Err(AimSettingsError::Exponent(self.exponent));
        }
        if !unit_interval(self.inner_deadzone) {
            return Err(AimSettingsError::InnerDeadzone(self.inner_deadzone));
        }
        if !unit_interval(self.smoothing) {
            return Err(AimSettingsError::Smoothing(self.smoothing));
        }
        if !positive(self.vertical_ratio) {
            return Err(AimSettingsError::VerticalRatio(self.vertical_ratio));
        }
        if self.velocity_window > MAX_VELOCITY_WINDOW {
            return Err(AimSettingsError::VelocityWindow(
                self.velocity_window.as_millis(),
            ));
        }
        Ok(())
    }
}

/// Stateful mouse-to-stick converter.
#[derive(Debug, Clone)]
pub struct MouseAim {
    settings: AimSettings,
    /// Smoothed velocity in counts per millisecond.
    velocity: (f32, f32),
    /// Motion `(dx, dy, milliseconds)` of the ticks inside the window.
    recent: VecDeque<(i32, i32, f32)>,
}

impl MouseAim {
    pub fn new(settings: AimSettings) -> Self {
        Self {
            settings,
            velocity: (0.0, 0.0),
            recent: VecDeque::new(),
        }
    }

    /// Converts the motion accumulated during `elapsed` into a stick deflection.
    pub fn update(&mut self, dx: i32, dy: i32, elapsed: Duration) -> StickVector {
        let millis = elapsed.as_secs_f32() * 1000.0;
        if millis <= 0.0 {
            return self.deflection();
        }

        let (dx, dy, millis) = self.windowed(dx, dy, millis);
        let y_sign = if self.settings.invert_y { -1.0 } else { 1.0 };
        let raw = (
            dx as f32 / millis,
            dy as f32 / millis * self.settings.vertical_ratio * y_sign,
        );
        let keep = self.settings.smoothing;
        self.velocity = (
            keep * self.velocity.0 + (1.0 - keep) * raw.0,
            keep * self.velocity.1 + (1.0 - keep) * raw.1,
        );
        if self.velocity.0.hypot(self.velocity.1) < REST_VELOCITY {
            self.velocity = (0.0, 0.0);
        }

        self.deflection()
    }

    /// Drops any motion history, e.g. when capture is switched off.
    pub fn reset(&mut self) {
        self.velocity = (0.0, 0.0);
        self.recent.clear();
    }

    /// Motion and duration of the ticks within the velocity window, the
    /// current one included.
    fn windowed(&mut self, dx: i32, dy: i32, millis: f32) -> (i64, i64, f32) {
        self.recent.push_back((dx, dy, millis));
        let window = self.settings.velocity_window.as_secs_f32() * 1000.0;
        let mut total: f32 = self.recent.iter().map(|(_, _, ms)| ms).sum();
        while self.recent.len() > 1 {
            let oldest = self.recent[0].2;
            // Tolerance for float sums of tick durations.
            if total - oldest < window - 1e-3 {
                break;
            }
            total -= oldest;
            self.recent.pop_front();
        }
        let (sum_x, sum_y) = self
            .recent
            .iter()
            .fold((0i64, 0i64), |(x, y), (dx, dy, _)| {
                (x + i64::from(*dx), y + i64::from(*dy))
            });
        (sum_x, sum_y, total)
    }

    fn deflection(&self) -> StickVector {
        let (vx, vy) = self.velocity;
        let speed = vx.hypot(vy);
        if speed == 0.0 {
            return StickVector::NEUTRAL;
        }

        let AimSettings {
            sensitivity,
            exponent,
            inner_deadzone,
            ..
        } = self.settings;
        let shaped = (speed * sensitivity).powf(exponent).min(1.0);
        let magnitude = (inner_deadzone + (1.0 - inner_deadzone) * shaped).min(1.0);

        StickVector::new(vx / speed, vy / speed).scaled(magnitude)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(4);

    fn linear_settings() -> AimSettings {
        AimSettings {
            sensitivity: 0.1,
            exponent: 1.0,
            inner_deadzone: 0.0,
            smoothing: 0.0,
            vertical_ratio: 1.0,
            invert_y: false,
            velocity_window: Duration::ZERO,
        }
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn no_motion_leaves_the_stick_neutral() {
        let mut aim = MouseAim::new(AimSettings::default());

        assert_eq!(aim.update(0, 0, TICK), StickVector::NEUTRAL);
    }

    #[test]
    fn deflection_is_proportional_to_velocity_with_a_linear_curve() {
        let mut aim = MouseAim::new(linear_settings());

        // 8 counts in 4 ms = 2 counts/ms -> 0.2 deflection.
        let stick = aim.update(8, 0, TICK);

        assert_close(stick.x, 0.2);
        assert_close(stick.y, 0.0);
    }

    #[test]
    fn fast_motion_saturates_at_full_deflection() {
        let mut aim = MouseAim::new(linear_settings());

        let stick = aim.update(4_000, 0, TICK);

        assert_close(stick.magnitude(), 1.0);
    }

    #[test]
    fn any_motion_starts_past_the_inner_deadzone() {
        let mut aim = MouseAim::new(AimSettings {
            inner_deadzone: 0.25,
            ..linear_settings()
        });

        let stick = aim.update(1, 0, TICK);

        assert!(stick.x > 0.25);
    }

    #[test]
    fn direction_follows_the_mouse() {
        let mut aim = MouseAim::new(linear_settings());

        let stick = aim.update(-3, 4, TICK);

        assert!(stick.x < 0.0 && stick.y > 0.0);
        assert_close(stick.y / stick.x, 4.0 / -3.0);
    }

    #[test]
    fn invert_y_flips_vertical_motion_only() {
        let mut aim = MouseAim::new(AimSettings {
            invert_y: true,
            ..linear_settings()
        });

        let stick = aim.update(4, 4, TICK);

        assert!(stick.x > 0.0 && stick.y < 0.0);
    }

    #[test]
    fn vertical_ratio_scales_vertical_motion() {
        let mut aim = MouseAim::new(AimSettings {
            vertical_ratio: 0.5,
            ..linear_settings()
        });

        let stick = aim.update(4, 4, TICK);

        assert_close(stick.y / stick.x, 0.5);
    }

    #[test]
    fn exponent_below_one_amplifies_slow_motion() {
        let mut linear = MouseAim::new(linear_settings());
        let mut concave = MouseAim::new(AimSettings {
            exponent: 0.5,
            ..linear_settings()
        });

        assert!(concave.update(4, 0, TICK).x > linear.update(4, 0, TICK).x);
    }

    #[test]
    fn smoothing_decays_to_rest_after_motion_stops() {
        let mut aim = MouseAim::new(AimSettings {
            smoothing: 0.5,
            ..linear_settings()
        });

        let moving = aim.update(8, 0, TICK);
        let decaying = aim.update(0, 0, TICK);
        let mut resting = decaying;
        for _ in 0..50 {
            resting = aim.update(0, 0, TICK);
        }

        assert!(decaying.x > 0.0 && decaying.x < moving.x);
        assert_eq!(resting, StickVector::NEUTRAL);
    }

    #[test]
    fn reset_discards_motion_history() {
        let mut aim = MouseAim::new(AimSettings {
            smoothing: 0.9,
            ..linear_settings()
        });
        aim.update(100, 0, TICK);

        aim.reset();

        assert_eq!(aim.update(0, 0, TICK), StickVector::NEUTRAL);
    }

    #[test]
    fn validation_rejects_out_of_range_values() {
        let invalid = AimSettings {
            inner_deadzone: 1.0,
            ..AimSettings::default()
        };

        assert_eq!(
            invalid.validate(),
            Err(AimSettingsError::InnerDeadzone(1.0))
        );
        assert_eq!(AimSettings::default().validate(), Ok(()));
    }

    const TICK_2MS: Duration = Duration::from_millis(2);

    fn windowed() -> AimSettings {
        AimSettings {
            velocity_window: Duration::from_millis(8),
            ..linear_settings()
        }
    }

    #[test]
    fn sparse_mouse_reports_give_a_steady_deflection() {
        let mut aim = MouseAim::new(windowed());

        // A mouse reporting every 8 ms while the gamepad updates every 2 ms:
        // one tick carries the motion, the next three carry nothing.
        let deflections: Vec<f32> = (0..40)
            .map(|tick| aim.update(if tick % 4 == 0 { 8 } else { 0 }, 0, TICK_2MS).x)
            .collect();

        for x in &deflections[8..] {
            assert_close(*x, 0.1);
        }
    }

    #[test]
    fn the_stick_centres_once_the_window_passes_without_motion() {
        let mut aim = MouseAim::new(windowed());
        for _ in 0..8 {
            aim.update(8, 0, TICK_2MS);
        }

        let still_moving: Vec<StickVector> = (0..3).map(|_| aim.update(0, 0, TICK_2MS)).collect();
        let stopped = aim.update(0, 0, TICK_2MS);

        assert!(still_moving.iter().all(|stick| stick.x > 0.0));
        assert_eq!(stopped, StickVector::NEUTRAL);
    }
}

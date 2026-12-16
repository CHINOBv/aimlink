//! Gradual analog output from digital keys.
//!
//! A key is either fully pressed or released, so a trigger or stick bound to
//! it jumps between 0 and 100 %. A ramp moves the output towards that target
//! at a limited speed instead: holding a key builds up throttle or steering,
//! and tapping it gives a partial value.

use std::time::Duration;

use thiserror::Error;

/// Longest accepted ramp: anything slower makes the controls unusable.
pub const MAX_RAMP: Duration = Duration::from_secs(5);

/// How fast analog outputs follow digital keys. A zero duration means the
/// output jumps immediately, as without a ramp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RampSettings {
    /// Time for a trigger (L2/R2) to go from released to fully pressed.
    pub trigger_rise: Duration,
    /// Time for a trigger to go from fully pressed to released.
    pub trigger_fall: Duration,
    /// Time for horizontal left-stick deflection (steering) to go from
    /// centre to full lock.
    pub steer_rise: Duration,
    /// Time for steering to return from full lock to centre.
    pub steer_return: Duration,
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("ramp `{field}` must be at most {max_ms} ms (got {got_ms} ms)")]
pub struct RampSettingsError {
    pub field: &'static str,
    pub got_ms: u128,
    pub max_ms: u128,
}

impl RampSettings {
    pub fn validate(&self) -> Result<(), RampSettingsError> {
        let fields = [
            ("trigger_rise_ms", self.trigger_rise),
            ("trigger_fall_ms", self.trigger_fall),
            ("steer_rise_ms", self.steer_rise),
            ("steer_return_ms", self.steer_return),
        ];
        match fields.into_iter().find(|(_, value)| *value > MAX_RAMP) {
            Some((field, value)) => Err(RampSettingsError {
                field,
                got_ms: value.as_millis(),
                max_ms: MAX_RAMP.as_millis(),
            }),
            None => Ok(()),
        }
    }
}

/// Moves `current` towards `target` for `elapsed`, using `rise` while the
/// magnitude grows and `fall` while it shrinks. Durations are for the full
/// `0.0..=1.0` range. A sign change first returns to zero at the `fall` rate.
pub fn approach(
    current: f32,
    target: f32,
    rise: Duration,
    fall: Duration,
    elapsed: Duration,
) -> f32 {
    let crossing_zero = current != 0.0 && target != 0.0 && current.signum() != target.signum();
    let growing = !crossing_zero && target.abs() > current.abs();
    let (goal, duration) = if crossing_zero {
        (0.0, fall)
    } else if growing {
        (target, rise)
    } else {
        (target, fall)
    };

    if duration.is_zero() {
        return goal;
    }
    let max_step = elapsed.as_secs_f32() / duration.as_secs_f32();
    let delta = goal - current;
    if delta.abs() <= max_step {
        goal
    } else {
        current + max_step.copysign(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS_100: Duration = Duration::from_millis(100);
    const MS_400: Duration = Duration::from_millis(400);

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn rises_at_the_rise_rate() {
        assert_close(approach(0.0, 1.0, MS_400, MS_100, MS_100), 0.25);
    }

    #[test]
    fn falls_at_the_fall_rate() {
        assert_close(
            approach(1.0, 0.0, MS_400, MS_100, Duration::from_millis(50)),
            0.5,
        );
    }

    #[test]
    fn never_overshoots_the_target() {
        assert_close(approach(0.9, 1.0, MS_400, MS_100, MS_400), 1.0);
        assert_close(approach(0.05, 0.0, MS_400, MS_100, MS_100), 0.0);
    }

    #[test]
    fn negative_values_ramp_symmetrically() {
        assert_close(approach(0.0, -1.0, MS_400, MS_100, MS_100), -0.25);
        assert_close(
            approach(-1.0, 0.0, MS_400, MS_100, Duration::from_millis(50)),
            -0.5,
        );
    }

    #[test]
    fn reversing_returns_through_zero_first() {
        let passing = approach(0.1, -1.0, MS_400, MS_100, MS_100);
        let next = approach(passing, -1.0, MS_400, MS_100, MS_100);

        assert_close(passing, 0.0);
        assert_close(next, -0.25);
    }

    #[test]
    fn zero_duration_jumps_immediately() {
        assert_close(
            approach(0.0, 1.0, Duration::ZERO, MS_100, Duration::from_millis(1)),
            1.0,
        );
        assert_close(
            approach(1.0, 0.0, MS_400, Duration::ZERO, Duration::from_millis(1)),
            0.0,
        );
    }

    #[test]
    fn validation_rejects_ramps_longer_than_the_maximum() {
        let slow = RampSettings {
            steer_rise: Duration::from_secs(6),
            ..RampSettings::default()
        };

        assert_eq!(
            slow.validate(),
            Err(RampSettingsError {
                field: "steer_rise_ms",
                got_ms: 6_000,
                max_ms: 5_000
            })
        );
        assert_eq!(RampSettings::default().validate(), Ok(()));
    }
}

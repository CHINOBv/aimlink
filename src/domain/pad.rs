//! Virtual gamepad state, independent of any device technology.

/// Digital buttons of a PlayStation-style gamepad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadButton {
    Cross,
    Circle,
    Square,
    Triangle,
    L1,
    R1,
    L3,
    R3,
    Create,
    Options,
    Ps,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
}

impl PadButton {
    const fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

/// Analog triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trigger {
    L2,
    R2,
}

/// Analog sticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stick {
    Left,
    Right,
}

/// Direction a digital input pushes a stick towards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Set of pressed buttons, stored as a bit mask.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ButtonSet(u16);

impl ButtonSet {
    pub fn insert(&mut self, button: PadButton) {
        self.0 |= button.bit();
    }

    pub fn contains(self, button: PadButton) -> bool {
        self.0 & button.bit() != 0
    }
}

/// Stick deflection. Both axes are in `[-1.0, 1.0]`; positive `y` points down,
/// matching the Linux input convention.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StickVector {
    pub x: f32,
    pub y: f32,
}

impl StickVector {
    pub const NEUTRAL: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn magnitude(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn scaled(self, factor: f32) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }

    /// Adds two deflections and keeps the result inside the unit circle.
    pub fn combined(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y).clamped_to_unit_circle()
    }

    pub fn clamped_to_unit_circle(self) -> Self {
        let magnitude = self.magnitude();
        if magnitude > 1.0 {
            self.scaled(1.0 / magnitude)
        } else {
            self
        }
    }
}

/// Complete snapshot of the virtual gamepad.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PadState {
    pub buttons: ButtonSet,
    pub left_stick: StickVector,
    pub right_stick: StickVector,
    /// Trigger pressure in `[0.0, 1.0]`.
    pub l2: f32,
    /// Trigger pressure in `[0.0, 1.0]`.
    pub r2: f32,
}

impl PadState {
    pub const NEUTRAL: Self = Self {
        buttons: ButtonSet(0),
        left_stick: StickVector::NEUTRAL,
        right_stick: StickVector::NEUTRAL,
        l2: 0.0,
        r2: 0.0,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_set_tracks_each_button_independently() {
        let mut set = ButtonSet::default();
        set.insert(PadButton::Cross);
        set.insert(PadButton::DpadRight);

        assert!(set.contains(PadButton::Cross));
        assert!(set.contains(PadButton::DpadRight));
        assert!(!set.contains(PadButton::Circle));
    }

    #[test]
    fn combined_vectors_stay_inside_unit_circle() {
        let combined = StickVector::new(1.0, 0.0).combined(StickVector::new(0.0, 1.0));

        assert!((combined.magnitude() - 1.0).abs() < 1e-6);
        assert!((combined.x - combined.y).abs() < 1e-6);
    }
}

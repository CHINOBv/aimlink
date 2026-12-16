//! Physical input as the domain sees it.

/// Identifier of a key or mouse button. The numeric values follow the Linux
/// input event codes, which keeps the domain free of conversions while staying
/// independent of any input library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InputCode(pub u16);

impl InputCode {
    /// Mouse wheel notches. Linux reports the wheel as an axis, so these
    /// codes sit above every Linux key code (`KEY_MAX` is 0x2ff).
    pub const WHEEL_UP: Self = Self(0x300);
    pub const WHEEL_DOWN: Self = Self(0x301);
}

/// A single physical input event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    /// A key or mouse button changed state.
    Key { code: InputCode, pressed: bool },
    /// A pressure-sensitive key (e.g. a Hall effect keyboard in analog mode)
    /// pressed to `pressure` in `[0.0, 1.0]`; `0.0` means released.
    Analog { code: InputCode, pressure: f32 },
    /// A momentary input with no release of its own, such as one mouse
    /// wheel notch: it acts like a quick press and release.
    Tap { code: InputCode },
    /// Relative mouse motion in device counts.
    Motion { dx: i32, dy: i32 },
}

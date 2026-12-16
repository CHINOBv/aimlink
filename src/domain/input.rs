//! Physical input as the domain sees it.

/// Identifier of a key or mouse button. The numeric values follow the Linux
/// input event codes, which keeps the domain free of conversions while staying
/// independent of any input library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InputCode(pub u16);

/// A single physical input event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    /// A key or mouse button changed state.
    Key { code: InputCode, pressed: bool },
    /// A pressure-sensitive key (e.g. a Hall effect keyboard in analog mode)
    /// pressed to `pressure` in `[0.0, 1.0]`; `0.0` means released.
    Analog { code: InputCode, pressure: f32 },
    /// Relative mouse motion in device counts.
    Motion { dx: i32, dy: i32 },
}

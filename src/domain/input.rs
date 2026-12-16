//! Physical input as the domain sees it.

/// Identifier of a key or mouse button. The numeric values follow the Linux
/// input event codes, which keeps the domain free of conversions while staying
/// independent of any input library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InputCode(pub u16);

/// A single physical input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// A key or mouse button changed state.
    Key { code: InputCode, pressed: bool },
    /// Relative mouse motion in device counts.
    Motion { dx: i32, dy: i32 },
}

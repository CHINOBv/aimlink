//! Boundaries between the runtime and the outside world.

use std::time::{Duration, Instant};

use crate::app::Settings;
use crate::domain::input::InputEvent;
use crate::domain::pad::PadState;

/// Source of physical keyboard and mouse events.
pub trait InputSource {
    /// Waits up to `timeout` and returns the events that arrived meanwhile.
    fn poll(&mut self, timeout: Duration) -> anyhow::Result<Vec<InputEvent>>;

    /// When captured, events are consumed exclusively by this program instead
    /// of reaching the desktop.
    fn set_captured(&mut self, captured: bool) -> anyhow::Result<()>;
}

/// Source of new settings while the runtime is running (e.g. a config file
/// that was saved again).
pub trait SettingsSource {
    /// New settings when they changed since the last call, or why they could
    /// not be loaded.
    fn changed(&mut self) -> Option<anyhow::Result<Settings>>;
}

/// Virtual gamepad that games and streaming clients can read.
pub trait VirtualPad {
    fn publish(&mut self, state: &PadState) -> anyhow::Result<()>;
}

/// Short user-facing status messages (capture on/off, active layer).
pub trait Notifier {
    fn notify(&mut self, message: &str);
}

/// Notifier that only logs, used when notifications are disabled.
#[derive(Debug, Default, Clone, Copy)]
pub struct LogNotifier;

impl Notifier for LogNotifier {
    fn notify(&mut self, message: &str) {
        log::info!("{message}");
    }
}

impl<T: Notifier + ?Sized> Notifier for Box<T> {
    fn notify(&mut self, message: &str) {
        (**self).notify(message);
    }
}

/// Monotonic time source, injectable for tests.
pub trait Clock {
    fn now(&self) -> Instant;
}

/// The real system clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

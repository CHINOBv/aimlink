//! One input source made of the evdev keyboards and mice plus, when present,
//! the analog travel stream of an HE68 keyboard.

use std::time::Duration;

use anyhow::{Context, bail};
use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};

use super::evdev_input::EvdevInput;
use super::he68::He68Analog;
use crate::domain::input::InputEvent;
use crate::ports::InputSource;

pub struct MergedInput {
    devices: EvdevInput,
    analog: Option<He68Analog>,
}

impl MergedInput {
    pub fn new(devices: EvdevInput, analog: Option<He68Analog>) -> Self {
        Self { devices, analog }
    }
}

impl InputSource for MergedInput {
    fn poll(&mut self, timeout: Duration) -> anyhow::Result<Vec<InputEvent>> {
        if self.devices.is_empty() {
            bail!("every input device was disconnected");
        }

        // Both kinds of devices share one wait, so analog travel arrives as
        // fast as regular key events.
        let (ready_devices, analog_ready) = {
            let mut fds: Vec<PollFd> = self
                .devices
                .fds()
                .map(|fd| PollFd::new(fd, PollFlags::POLLIN))
                .collect();
            let device_count = fds.len();
            if let Some(analog) = &self.analog {
                fds.push(PollFd::new(analog.fd(), PollFlags::POLLIN));
            }
            match poll(&mut fds, timeout_millis(timeout)) {
                Ok(_) => {}
                Err(Errno::EINTR) => return Ok(Vec::new()),
                Err(error) => return Err(error).context("cannot wait for input"),
            }
            let is_ready = |fd: &PollFd| fd.revents().is_some_and(|flags| !flags.is_empty());
            let ready: Vec<usize> = (0..device_count).filter(|&i| is_ready(&fds[i])).collect();
            (ready, fds.get(device_count).is_some_and(is_ready))
        };

        let mut events = self.devices.read_ready(&ready_devices);
        if analog_ready {
            match self.analog.as_mut().and_then(He68Analog::read_ready) {
                Some(analog_events) => events.extend(analog_events),
                None => self.analog = None,
            }
        }
        Ok(events)
    }

    fn set_captured(&mut self, captured: bool) -> anyhow::Result<()> {
        self.devices.set_captured(captured)
    }
}

/// Rounds up so a sub-millisecond wait does not turn into a busy loop.
fn timeout_millis(timeout: Duration) -> PollTimeout {
    let millis = timeout.as_micros().div_ceil(1000);
    PollTimeout::from(u16::try_from(millis).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeouts_round_up_to_whole_milliseconds() {
        assert_eq!(timeout_millis(Duration::ZERO), PollTimeout::from(0u16));
        assert_eq!(
            timeout_millis(Duration::from_micros(1)),
            PollTimeout::from(1u16)
        );
        assert_eq!(
            timeout_millis(Duration::from_micros(4_000)),
            PollTimeout::from(4u16)
        );
    }
}

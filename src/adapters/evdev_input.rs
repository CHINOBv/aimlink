//! Keyboards and mice read from `/dev/input/event*`.

use std::os::fd::AsFd;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, bail};
use evdev::{Device, EventSummary, KeyCode, RelativeAxisCode};
use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};

use crate::domain::input::{InputCode, InputEvent};
use crate::ports::InputSource;

/// Kind of physical device this program can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
}

/// A usable device found on the system.
#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub path: PathBuf,
    pub name: String,
    pub kind: DeviceKind,
}

struct OpenDevice {
    info: DeviceInfo,
    device: Device,
}

pub struct EvdevInput {
    devices: Vec<OpenDevice>,
}

impl EvdevInput {
    /// Opens every keyboard and mouse whose name contains one of `filter`
    /// (all of them when `filter` is empty).
    pub fn open(filter: &[String]) -> anyhow::Result<Self> {
        let devices: Vec<OpenDevice> = evdev::enumerate()
            .filter_map(|(path, device)| {
                let info = describe(path, &device)?;
                let wanted = filter.is_empty()
                    || filter
                        .iter()
                        .any(|needle| info.name.contains(needle.as_str()));
                wanted.then_some(OpenDevice { info, device })
            })
            .collect();

        if devices.is_empty() {
            bail!(
                "no keyboard or mouse found. Make sure your user can read /dev/input \
                 (e.g. `sudo usermod -aG input $USER`, then log in again) and that \
                 [devices].include matches a device name"
            );
        }
        for open in &devices {
            open.device
                .set_nonblocking(true)
                .with_context(|| format!("cannot configure {}", open.info.path.display()))?;
            log::info!(
                "using {:?} `{}` ({})",
                open.info.kind,
                open.info.name,
                open.info.path.display()
            );
        }
        Ok(Self { devices })
    }

    fn read_ready(&mut self, ready: &[usize]) -> Vec<InputEvent> {
        let mut events = Vec::new();
        let mut lost = Vec::new();

        for &index in ready {
            let open = &mut self.devices[index];
            match open.device.fetch_events() {
                Ok(batch) => events.extend(batch.filter_map(translate)),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => {
                    log::warn!("lost `{}`: {error}", open.info.name);
                    lost.push(index);
                }
            }
        }
        // Remove from the back so earlier indices stay valid.
        for index in lost.into_iter().rev() {
            self.devices.swap_remove(index);
        }
        events
    }
}

impl InputSource for EvdevInput {
    fn poll(&mut self, timeout: Duration) -> anyhow::Result<Vec<InputEvent>> {
        if self.devices.is_empty() {
            bail!("every input device was disconnected");
        }

        let ready: Vec<usize> = {
            let mut fds: Vec<PollFd> = self
                .devices
                .iter()
                .map(|open| PollFd::new(open.device.as_fd(), PollFlags::POLLIN))
                .collect();
            match poll(&mut fds, timeout_millis(timeout)) {
                Ok(_) => {}
                Err(Errno::EINTR) => return Ok(Vec::new()),
                Err(error) => return Err(error).context("cannot wait for input"),
            }
            fds.iter()
                .enumerate()
                .filter(|(_, fd)| fd.revents().is_some_and(|flags| !flags.is_empty()))
                .map(|(index, _)| index)
                .collect()
        };

        Ok(self.read_ready(&ready))
    }

    fn set_captured(&mut self, captured: bool) -> anyhow::Result<()> {
        for open in &mut self.devices {
            let result = if captured {
                open.device.grab()
            } else {
                open.device.ungrab()
            };
            result.with_context(|| {
                format!(
                    "cannot {} `{}`",
                    if captured { "grab" } else { "release" },
                    open.info.name
                )
            })?;
        }
        Ok(())
    }
}

/// Lists every keyboard and mouse the current user can open.
pub fn list_devices() -> Vec<DeviceInfo> {
    evdev::enumerate()
        .filter_map(|(path, device)| describe(path, &device))
        .collect()
}

fn describe(path: PathBuf, device: &Device) -> Option<DeviceInfo> {
    let kind = classify(device)?;
    Some(DeviceInfo {
        path,
        name: device.name().unwrap_or("unnamed device").to_owned(),
        kind,
    })
}

fn classify(device: &Device) -> Option<DeviceKind> {
    let keys = device.supported_keys();
    let has_key = |key| keys.is_some_and(|keys| keys.contains(key));
    let relative = device.supported_relative_axes();
    let has_axis = |axis| relative.is_some_and(|axes| axes.contains(axis));

    if has_axis(RelativeAxisCode::REL_X)
        && has_axis(RelativeAxisCode::REL_Y)
        && has_key(KeyCode::BTN_LEFT)
    {
        Some(DeviceKind::Mouse)
    } else if has_key(KeyCode::KEY_A) && has_key(KeyCode::KEY_Z) && has_key(KeyCode::KEY_ENTER) {
        Some(DeviceKind::Keyboard)
    } else {
        None
    }
}

fn translate(event: evdev::InputEvent) -> Option<InputEvent> {
    match event.destructure() {
        // Value 2 is key auto-repeat, which a gamepad has no use for.
        EventSummary::Key(_, key, value @ (0 | 1)) => Some(InputEvent::Key {
            code: InputCode(key.code()),
            pressed: value == 1,
        }),
        EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, dx) => {
            Some(InputEvent::Motion { dx, dy: 0 })
        }
        EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, dy) => {
            Some(InputEvent::Motion { dx: 0, dy })
        }
        _ => None,
    }
}

/// Rounds up so a sub-millisecond wait never turns into a busy loop.
fn timeout_millis(timeout: Duration) -> PollTimeout {
    let millis = timeout.as_micros().div_ceil(1000);
    PollTimeout::from(u16::try_from(millis).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::EventType;

    fn raw(event_type: EventType, code: u16, value: i32) -> evdev::InputEvent {
        evdev::InputEvent::new(event_type.0, code, value)
    }

    #[test]
    fn key_presses_and_releases_are_translated() {
        let code = KeyCode::KEY_W.code();

        assert_eq!(
            translate(raw(EventType::KEY, code, 1)),
            Some(InputEvent::Key {
                code: InputCode(code),
                pressed: true
            })
        );
        assert_eq!(
            translate(raw(EventType::KEY, code, 0)),
            Some(InputEvent::Key {
                code: InputCode(code),
                pressed: false
            })
        );
    }

    #[test]
    fn auto_repeat_and_unrelated_events_are_dropped() {
        assert_eq!(
            translate(raw(EventType::KEY, KeyCode::KEY_W.code(), 2)),
            None
        );
        assert_eq!(
            translate(raw(EventType::RELATIVE, RelativeAxisCode::REL_WHEEL.0, 1)),
            None
        );
    }

    #[test]
    fn mouse_motion_is_translated_per_axis() {
        assert_eq!(
            translate(raw(EventType::RELATIVE, RelativeAxisCode::REL_X.0, -7)),
            Some(InputEvent::Motion { dx: -7, dy: 0 })
        );
        assert_eq!(
            translate(raw(EventType::RELATIVE, RelativeAxisCode::REL_Y.0, 3)),
            Some(InputEvent::Motion { dx: 0, dy: 3 })
        );
    }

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

//! Keyboards and mice read from `/dev/input/event*`.

use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use evdev::{Device, EventSummary, KeyCode, RelativeAxisCode};

use crate::domain::input::{InputCode, InputEvent};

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
        warn_about_unusable_setup(&devices);
        Ok(Self { devices })
    }

    pub(crate) fn read_ready(&mut self, ready: &[usize]) -> Vec<InputEvent> {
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

impl EvdevInput {
    pub(crate) fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    pub(crate) fn fds(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.devices.iter().map(|open| open.device.as_fd())
    }

    pub(crate) fn set_captured(&mut self, captured: bool) -> anyhow::Result<()> {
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

const INPUT_DIR: &str = "/dev/input";

/// Device enumeration silently skips nodes the user cannot open, which hides
/// the most common setup problem: a mouse readable only by the `input` group.
fn warn_about_unusable_setup(devices: &[OpenDevice]) {
    let unreadable = unreadable_event_nodes(Path::new(INPUT_DIR));
    if !unreadable.is_empty() {
        let names: Vec<String> = unreadable
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        log::warn!(
            "cannot read {} input devices in {INPUT_DIR} ({}), so they are ignored; \
             if your mouse is missing, run `sudo usermod -aG input $USER` and log in again",
            names.len(),
            names.join(" ")
        );
    }
    if !devices
        .iter()
        .any(|open| open.info.kind == DeviceKind::Mouse)
    {
        log::warn!("no mouse found: mouse aim will not work");
    }
}

/// `event*` nodes in `dir` that exist but cannot be opened for reading.
fn unreadable_event_nodes(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut nodes: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("event"))
        })
        .filter(|path| {
            std::fs::File::open(path)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
        })
        .collect();
    nodes.sort();
    nodes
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
        // Positive values scroll up. A fast flick may report several notches
        // at once; one tap per event keeps them from piling up.
        EventSummary::RelativeAxis(_, RelativeAxisCode::REL_WHEEL, notches) if notches != 0 => {
            let code = if notches > 0 {
                InputCode::WHEEL_UP
            } else {
                InputCode::WHEEL_DOWN
            };
            Some(InputEvent::Tap { code })
        }
        _ => None,
    }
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
            translate(raw(EventType::RELATIVE, RelativeAxisCode::REL_HWHEEL.0, 1)),
            None
        );
    }

    #[test]
    fn wheel_notches_become_taps() {
        let notch = |value| {
            translate(raw(
                EventType::RELATIVE,
                RelativeAxisCode::REL_WHEEL.0,
                value,
            ))
        };

        assert_eq!(
            notch(1),
            Some(InputEvent::Tap {
                code: InputCode::WHEEL_UP
            })
        );
        assert_eq!(
            notch(-1),
            Some(InputEvent::Tap {
                code: InputCode::WHEEL_DOWN
            })
        );
        assert_eq!(notch(0), None);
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
    fn unreadable_event_nodes_are_reported_and_others_ignored() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("aimlink-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let locked = dir.join("event17");
        let readable = dir.join("event5");
        let unrelated = dir.join("mouse0");
        for path in [&locked, &readable, &unrelated] {
            std::fs::write(path, b"").unwrap();
        }
        for path in [&locked, &unrelated] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
        }

        let unreadable = unreadable_event_nodes(&dir);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(unreadable, vec![locked]);
    }
}

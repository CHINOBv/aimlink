//! Per-key travel from the EPOMAKER HE68 Hall effect keyboard.
//!
//! The keyboard measures how deep every key is pressed but only reports it
//! after a vendor command. The protocol was observed from the vendor's web
//! configurator (EPOMAKER Hub):
//!
//! - Commands are 64-byte feature reports on USB interface 2. Byte 7 is a
//!   checksum: `0xff - sum(bytes 0..7)`.
//! - `82` asks for device information and must precede the stream command.
//! - `1b 01` starts the travel stream and `1b 00` stops it.
//! - Interface 1 then sends input reports `05 1b <travel u16 LE> <key u16 LE>`
//!   with travel in hundredths of a millimetre and the key as a matrix index.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::Context;
use thiserror::Error;

use crate::domain::input::{InputCode, InputEvent};

const VENDOR_ID: u32 = 0x3151;
const PRODUCT_ID: u32 = 0x502d;
const STREAM_INTERFACE: u8 = 1;
const COMMAND_INTERFACE: u8 = 2;
const COMMAND_LEN: usize = 64;

const CMD_DEVICE_INFO: u8 = 0x82;
const CMD_TRAVEL_STREAM: u8 = 0x1b;
const TRAVEL_REPORT_ID: u8 = 0x05;

/// Physical travel of the switches, in millimetres.
pub const MAX_TRAVEL_MM: f32 = 4.0;

/// Which keys report pressure and how travel maps to it.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalogSettings {
    pub enabled: bool,
    pub keys: Vec<InputCode>,
    /// Travel ignored as resting noise.
    pub deadzone_mm: f32,
    /// Travel that counts as fully pressed.
    pub full_travel_mm: f32,
}

impl Default for AnalogSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            // KEY_W, KEY_A, KEY_S, KEY_D
            keys: [17, 30, 31, 32].map(InputCode).to_vec(),
            deadzone_mm: 0.3,
            full_travel_mm: 3.0,
        }
    }
}

#[derive(Debug, Error, PartialEq)]
pub enum AnalogSettingsError {
    #[error("analog key code {0} has no known position on the HE68")]
    UnknownKey(u16),
    #[error(
        "analog travel must satisfy 0 <= deadzone_mm < full_travel_mm <= {MAX_TRAVEL_MM} \
         (got {deadzone} and {full})"
    )]
    InvalidTravel { deadzone: f32, full: f32 },
}

impl AnalogSettings {
    pub fn validate(&self) -> Result<(), AnalogSettingsError> {
        let (deadzone, full) = (self.deadzone_mm, self.full_travel_mm);
        if !(0.0 <= deadzone && deadzone < full && full <= MAX_TRAVEL_MM) {
            return Err(AnalogSettingsError::InvalidTravel { deadzone, full });
        }
        match self.keys.iter().find(|code| matrix_index(**code).is_none()) {
            Some(code) => Err(AnalogSettingsError::UnknownKey(code.0)),
            None => Ok(()),
        }
    }

    /// Pressure in `[0.0, 1.0]` for a travel in hundredths of a millimetre.
    pub fn pressure(&self, travel: u16) -> f32 {
        let millimetres = f32::from(travel) / 100.0;
        ((millimetres - self.deadzone_mm) / (self.full_travel_mm - self.deadzone_mm))
            .clamp(0.0, 1.0)
    }
}

/// Key at a matrix index. The firmware numbers keys column by column, six
/// rows per column: row 1 is the number row, 2 the Q row, 3 the A row, and 5
/// the space bar row. Only keys whose position was confirmed or follows the
/// confirmed pattern are listed.
pub fn key_at(index: u8) -> Option<InputCode> {
    let (column, row) = (index / 6, index % 6);
    let code = match (column, row) {
        (0, 1) => 1,                // Esc
        (0, 2) => 15,               // Tab
        (0, 3) => 58,               // Caps Lock
        (1..=10, 1) => 1 + column,  // 1..0
        (1..=10, 2) => 15 + column, // Q..P
        (1..=10, 3) => 29 + column, // A..;
        (6, 5) => 57,               // Space
        _ => return None,
    };
    Some(InputCode(u16::from(code)))
}

fn matrix_index(code: InputCode) -> Option<u8> {
    (0..=u8::MAX).find(|&index| key_at(index) == Some(code))
}

/// Builds a command report with its checksum.
fn command(cmd: u8, arg: u8) -> [u8; COMMAND_LEN] {
    let mut report = [0; COMMAND_LEN];
    report[0] = cmd;
    report[1] = arg;
    let sum = report[..7]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    report[7] = 0xff_u8.wrapping_sub(sum);
    report
}

/// Travel and matrix index from a stream report.
fn decode(report: &[u8]) -> Option<(u8, u16)> {
    match report {
        [TRAVEL_REPORT_ID, CMD_TRAVEL_STREAM, low, high, index, ..] => {
            Some((*index, u16::from_le_bytes([*low, *high])))
        }
        _ => None,
    }
}

nix::ioctl_readwrite_buf!(hid_set_feature, b'H', 0x06, u8);
nix::ioctl_readwrite_buf!(hid_get_feature, b'H', 0x07, u8);

fn send(device: &File, cmd: u8, arg: u8) -> anyhow::Result<()> {
    // hidraw expects the report number first; this interface uses report 0.
    let mut buffer = [0; COMMAND_LEN + 1];
    buffer[1..].copy_from_slice(&command(cmd, arg));
    // SAFETY: the fd is an open hidraw node and the buffer outlives the call.
    unsafe { hid_set_feature(device.as_raw_fd(), &mut buffer) }
        .with_context(|| format!("cannot send HE68 command {cmd:#04x}"))?;
    Ok(())
}

fn receive(device: &File) -> anyhow::Result<()> {
    let mut buffer = [0; COMMAND_LEN + 1];
    // SAFETY: as in `send`.
    unsafe { hid_get_feature(device.as_raw_fd(), &mut buffer) }
        .context("cannot read the HE68 reply")?;
    Ok(())
}

/// Travel stream of a connected HE68.
pub struct He68Analog {
    stream: File,
    command: File,
    settings: AnalogSettings,
    last: HashMap<u8, f32>,
}

impl He68Analog {
    /// Starts the travel stream, or returns `None` when no HE68 is connected.
    pub fn open(settings: AnalogSettings) -> anyhow::Result<Option<Self>> {
        let Some((stream_path, command_path)) = find_nodes(Path::new(SYSFS_HIDRAW)) else {
            return Ok(None);
        };
        let hint = "add a udev rule giving your user access to the HE68 hidraw nodes (see README)";
        let stream = OpenOptions::new()
            .read(true)
            .custom_flags(nix::libc::O_NONBLOCK)
            .open(&stream_path)
            .with_context(|| format!("cannot open {}; {hint}", stream_path.display()))?;
        let command = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&command_path)
            .with_context(|| format!("cannot open {}; {hint}", command_path.display()))?;

        send(&command, CMD_DEVICE_INFO, 0)?;
        receive(&command)?;
        send(&command, CMD_TRAVEL_STREAM, 1)?;
        log::info!(
            "using analog keys of the EPOMAKER HE68 ({})",
            stream_path.display()
        );

        Ok(Some(Self {
            stream,
            command,
            settings,
            last: HashMap::new(),
        }))
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    /// Reads every pending report. Returns `None` once the keyboard is gone;
    /// keys still pressed are released first.
    pub fn read_ready(&mut self) -> Option<Vec<InputEvent>> {
        let mut events = Vec::new();
        let mut report = [0; COMMAND_LEN];
        loop {
            match self.stream.read(&mut report) {
                Ok(0) => return self.lost("end of stream", events),
                Ok(len) => events.extend(self.translate(&report[..len])),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    return Some(events);
                }
                Err(error) => return self.lost(&error.to_string(), events),
            }
        }
    }

    /// Raw readings, for `--analog-monitor`.
    pub fn read_raw(&mut self) -> Option<Vec<(u8, u16)>> {
        let mut readings = Vec::new();
        let mut report = [0; COMMAND_LEN];
        loop {
            match self.stream.read(&mut report) {
                Ok(len) if len > 0 => readings.extend(decode(&report[..len])),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    return Some(readings);
                }
                _ => return None,
            }
        }
    }

    fn translate(&mut self, report: &[u8]) -> Option<InputEvent> {
        let (index, travel) = decode(report)?;
        let code = key_at(index).filter(|code| self.settings.keys.contains(code))?;
        let pressure = self.settings.pressure(travel);
        let previous = self.last.insert(index, pressure).unwrap_or(0.0);
        (pressure != previous).then_some(InputEvent::Analog { code, pressure })
    }

    fn lost(&mut self, reason: &str, mut events: Vec<InputEvent>) -> Option<Vec<InputEvent>> {
        log::warn!("lost the HE68 analog stream: {reason}");
        let released = self
            .last
            .drain()
            .filter(|(_, pressure)| *pressure > 0.0)
            .filter_map(|(index, _)| key_at(index))
            .map(|code| InputEvent::Analog {
                code,
                pressure: 0.0,
            });
        events.extend(released);
        // Callers stop polling after `None`, so hand the releases over first.
        if events.is_empty() {
            None
        } else {
            Some(events)
        }
    }
}

impl Drop for He68Analog {
    fn drop(&mut self) {
        if let Err(error) = send(&self.command, CMD_TRAVEL_STREAM, 0) {
            log::debug!("{error:#}");
        }
    }
}

const SYSFS_HIDRAW: &str = "/sys/class/hidraw";

/// Stream and command hidraw nodes of a connected HE68.
fn find_nodes(sysfs: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut stream = None;
    let mut command = None;
    for entry in std::fs::read_dir(sysfs).ok()?.flatten() {
        let uevent =
            std::fs::read_to_string(entry.path().join("device/uevent")).unwrap_or_default();
        let node = Path::new("/dev").join(entry.file_name());
        match he68_interface(&uevent) {
            Some(STREAM_INTERFACE) => stream = Some(node),
            Some(COMMAND_INTERFACE) => command = Some(node),
            _ => {}
        }
    }
    stream.zip(command)
}

/// USB interface number of a hidraw node when it belongs to an HE68.
fn he68_interface(uevent: &str) -> Option<u8> {
    let field = |name: &str| {
        uevent
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
    };
    let id = field("HID_ID")?;
    let mut parts = id.split(':').map(|part| u32::from_str_radix(part, 16).ok());
    let (_bus, vendor, product) = (parts.next()??, parts.next()??, parts.next()??);
    if (vendor, product) != (VENDOR_ID, PRODUCT_ID) {
        return None;
    }
    field("HID_PHYS")?.rsplit_once("/input")?.1.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_W: InputCode = InputCode(17);
    const KEY_A: InputCode = InputCode(30);
    const KEY_S: InputCode = InputCode(31);
    const KEY_D: InputCode = InputCode(32);

    #[test]
    fn commands_carry_the_observed_checksums() {
        assert_eq!(command(0x1b, 1)[..8], [0x1b, 1, 0, 0, 0, 0, 0, 0xe3]);
        assert_eq!(command(0x1b, 0)[..8], [0x1b, 0, 0, 0, 0, 0, 0, 0xe4]);
        assert_eq!(command(0x82, 0)[..8], [0x82, 0, 0, 0, 0, 0, 0, 0x7d]);
    }

    #[test]
    fn stream_reports_decode_to_index_and_travel() {
        let report = [0x05, 0x1b, 0x5e, 0x01, 0x0e, 0, 0, 0];

        assert_eq!(decode(&report), Some((0x0e, 350)));
        assert_eq!(decode(&[0x05, 0x82, 0, 0, 0]), None);
    }

    #[test]
    fn observed_matrix_positions_map_to_wasd() {
        assert_eq!(key_at(0x0e), Some(KEY_W));
        assert_eq!(key_at(0x09), Some(KEY_A));
        assert_eq!(key_at(0x0f), Some(KEY_S));
        assert_eq!(key_at(0x15), Some(KEY_D));
        assert_eq!(key_at(0x00), None);
    }

    #[test]
    fn travel_maps_to_pressure_past_the_deadzone() {
        let settings = AnalogSettings::default();

        assert_eq!(settings.pressure(20), 0.0);
        assert!((settings.pressure(165) - 0.5).abs() < 1e-6);
        assert_eq!(settings.pressure(350), 1.0);
    }

    #[test]
    fn settings_reject_unmapped_keys_and_bad_travel() {
        let unmapped = AnalogSettings {
            keys: vec![InputCode(44)], // KEY_Z
            ..AnalogSettings::default()
        };
        let inverted = AnalogSettings {
            deadzone_mm: 2.0,
            full_travel_mm: 1.0,
            ..AnalogSettings::default()
        };

        assert_eq!(
            unmapped.validate(),
            Err(AnalogSettingsError::UnknownKey(44))
        );
        assert!(matches!(
            inverted.validate(),
            Err(AnalogSettingsError::InvalidTravel { .. })
        ));
        assert_eq!(AnalogSettings::default().validate(), Ok(()));
    }

    #[test]
    fn hidraw_uevents_identify_he68_interfaces() {
        let stream = "DRIVER=hid-generic\nHID_ID=0003:00003151:0000502D\n\
                      HID_NAME=Epomaker HE68\nHID_PHYS=usb-0000:6a:00.4-1/input1\n";
        let other = "HID_ID=0003:00001532:000000C0\nHID_PHYS=usb-0000:6a:00.4-2/input1\n";

        assert_eq!(he68_interface(stream), Some(1));
        assert_eq!(he68_interface(other), None);
    }
}

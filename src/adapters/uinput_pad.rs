//! Virtual gamepad exposed through `/dev/uinput`.
//!
//! The device mimics a wired Xbox 360 pad as created by the kernel `xpad`
//! driver: same identity, buttons and axis ranges. SDL (and therefore
//! chiaki-ng) ships a mapping for it, so it works without configuration.

use anyhow::Context;
use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode,
    UinputAbsSetup,
};

use crate::domain::pad::{PadButton, PadState};
use crate::ports::VirtualPad;

const DEVICE_NAME: &str = "Microsoft X-Box 360 pad";
const XBOX_VENDOR: u16 = 0x045e;
const XBOX_360_PRODUCT: u16 = 0x028e;
const XPAD_VERSION: u16 = 0x0114;

const STICK_MAX: i32 = i16::MAX as i32;
const TRIGGER_MAX: i32 = 255;

/// PlayStation button -> Xbox 360 button code. Square/Triangle sit on the
/// Xbox X/Y positions, which the kernel calls `BTN_NORTH`/`BTN_WEST`.
const BUTTON_CODES: [(PadButton, KeyCode); 11] = [
    (PadButton::Cross, KeyCode::BTN_SOUTH),
    (PadButton::Circle, KeyCode::BTN_EAST),
    (PadButton::Square, KeyCode::BTN_NORTH),
    (PadButton::Triangle, KeyCode::BTN_WEST),
    (PadButton::L1, KeyCode::BTN_TL),
    (PadButton::R1, KeyCode::BTN_TR),
    (PadButton::Create, KeyCode::BTN_SELECT),
    (PadButton::Options, KeyCode::BTN_START),
    (PadButton::Ps, KeyCode::BTN_MODE),
    (PadButton::L3, KeyCode::BTN_THUMBL),
    (PadButton::R3, KeyCode::BTN_THUMBR),
];

pub struct UinputPad {
    device: VirtualDevice,
}

impl UinputPad {
    pub fn create() -> anyhow::Result<Self> {
        let buttons: AttributeSet<KeyCode> = BUTTON_CODES.iter().map(|(_, code)| *code).collect();
        let stick = AbsInfo::new(0, -STICK_MAX - 1, STICK_MAX, 16, 128, 0);
        let trigger = AbsInfo::new(0, 0, TRIGGER_MAX, 0, 0, 0);
        let hat = AbsInfo::new(0, -1, 1, 0, 0, 0);
        let axes = [
            (AbsoluteAxisCode::ABS_X, stick),
            (AbsoluteAxisCode::ABS_Y, stick),
            (AbsoluteAxisCode::ABS_Z, trigger),
            (AbsoluteAxisCode::ABS_RX, stick),
            (AbsoluteAxisCode::ABS_RY, stick),
            (AbsoluteAxisCode::ABS_RZ, trigger),
            (AbsoluteAxisCode::ABS_HAT0X, hat),
            (AbsoluteAxisCode::ABS_HAT0Y, hat),
        ];

        let mut builder = VirtualDevice::builder()
            .context("cannot open /dev/uinput")?
            .name(DEVICE_NAME)
            .input_id(InputId::new(
                BusType::BUS_USB,
                XBOX_VENDOR,
                XBOX_360_PRODUCT,
                XPAD_VERSION,
            ))
            .with_keys(&buttons)?;
        for (code, info) in axes {
            builder = builder.with_absolute_axis(&UinputAbsSetup::new(code, info))?;
        }
        let device = builder
            .build()
            .context("cannot create the virtual gamepad")?;
        Ok(Self { device })
    }
}

impl VirtualPad for UinputPad {
    fn publish(&mut self, state: &PadState) -> anyhow::Result<()> {
        let events = encode(state);
        self.device
            .emit(&events)
            .context("cannot write to the virtual gamepad")
    }
}

/// Full device report for a state; the kernel drops values that did not change.
fn encode(state: &PadState) -> Vec<InputEvent> {
    let key =
        |code: KeyCode, down: bool| InputEvent::new(EventType::KEY.0, code.0, i32::from(down));
    let abs =
        |code: AbsoluteAxisCode, value: i32| InputEvent::new(EventType::ABSOLUTE.0, code.0, value);
    let pressed = |button| state.buttons.contains(button);
    let hat = |negative, positive| i32::from(pressed(positive)) - i32::from(pressed(negative));

    let mut events: Vec<InputEvent> = BUTTON_CODES
        .iter()
        .map(|(button, code)| key(*code, pressed(*button)))
        .collect();
    events.extend([
        abs(AbsoluteAxisCode::ABS_X, stick_value(state.left_stick.x)),
        abs(AbsoluteAxisCode::ABS_Y, stick_value(state.left_stick.y)),
        abs(AbsoluteAxisCode::ABS_RX, stick_value(state.right_stick.x)),
        abs(AbsoluteAxisCode::ABS_RY, stick_value(state.right_stick.y)),
        abs(AbsoluteAxisCode::ABS_Z, trigger_value(state.l2)),
        abs(AbsoluteAxisCode::ABS_RZ, trigger_value(state.r2)),
        abs(
            AbsoluteAxisCode::ABS_HAT0X,
            hat(PadButton::DpadLeft, PadButton::DpadRight),
        ),
        abs(
            AbsoluteAxisCode::ABS_HAT0Y,
            hat(PadButton::DpadUp, PadButton::DpadDown),
        ),
    ]);
    events
}

fn stick_value(axis: f32) -> i32 {
    (axis.clamp(-1.0, 1.0) * STICK_MAX as f32).round() as i32
}

fn trigger_value(pressure: f32) -> i32 {
    (pressure.clamp(0.0, 1.0) * TRIGGER_MAX as f32).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pad::StickVector;

    fn value_of(events: &[InputEvent], event_type: EventType, code: u16) -> i32 {
        events
            .iter()
            .find(|event| event.event_type() == event_type && event.code() == code)
            .map(InputEvent::value)
            .expect("event present")
    }

    #[test]
    fn neutral_state_releases_everything() {
        let events = encode(&PadState::NEUTRAL);

        assert!(events.iter().all(|event| event.value() == 0));
    }

    #[test]
    fn analog_values_use_xpad_ranges() {
        let state = PadState {
            left_stick: StickVector::new(-1.0, 1.0),
            right_stick: StickVector::new(0.5, 0.0),
            r2: 1.0,
            ..PadState::NEUTRAL
        };

        let events = encode(&state);
        let abs = |code: AbsoluteAxisCode| value_of(&events, EventType::ABSOLUTE, code.0);

        assert_eq!(abs(AbsoluteAxisCode::ABS_X), -STICK_MAX);
        assert_eq!(abs(AbsoluteAxisCode::ABS_Y), STICK_MAX);
        assert_eq!(abs(AbsoluteAxisCode::ABS_RX), 16_384);
        assert_eq!(abs(AbsoluteAxisCode::ABS_RZ), TRIGGER_MAX);
    }

    #[test]
    fn buttons_and_dpad_map_to_xbox_layout() {
        let mut state = PadState::NEUTRAL;
        state.buttons.insert(PadButton::Square);
        state.buttons.insert(PadButton::DpadUp);

        let events = encode(&state);

        assert_eq!(value_of(&events, EventType::KEY, KeyCode::BTN_NORTH.0), 1);
        assert_eq!(value_of(&events, EventType::KEY, KeyCode::BTN_WEST.0), 0);
        assert_eq!(
            value_of(&events, EventType::ABSOLUTE, AbsoluteAxisCode::ABS_HAT0Y.0),
            -1
        );
    }
}

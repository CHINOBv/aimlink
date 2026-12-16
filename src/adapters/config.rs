//! TOML configuration file, translated into domain types.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use evdev::KeyCode;
use serde::Deserialize;
use thiserror::Error;

use super::he68::{AnalogSettings, AnalogSettingsError};
use crate::app::RuntimeSettings;
use crate::app::Settings;
use crate::domain::aim::{AimSettings, AimSettingsError};
use crate::domain::binding::{Action, Bindings, BindingsError, LayerId};
use crate::domain::input::InputCode;
use crate::domain::mapper::Mapper;
use crate::domain::pad::{Direction, PadButton, Stick, Trigger};
use crate::domain::ramp::{RampSettings, RampSettingsError};

/// The configuration shipped with the program, also used when the user has
/// no configuration file.
pub const DEFAULT_CONFIG: &str = include_str!("../../config/default.toml");

const TICK_RANGE_MS: std::ops::RangeInclusive<u64> = 1..=50;

/// Everything the program needs, validated.
#[derive(Debug)]
pub struct Profile {
    pub runtime: RuntimeSettings,
    pub aim: AimSettings,
    pub bindings: Bindings,
    pub device_filter: Vec<String>,
    /// Show desktop notifications when capture or the layer changes.
    pub notifications: bool,
    /// Trigger and steering ramps per layer.
    pub ramps: Vec<(LayerId, RampSettings)>,
    /// Pressure-sensitive keys of an HE68 keyboard.
    pub analog: AnalogSettings,
}

impl Profile {
    /// What the runtime uses, and can swap while running.
    pub fn settings(&self) -> Settings {
        let mapper = self.ramps.iter().fold(
            Mapper::new(self.bindings.clone(), self.aim),
            |mapper, (layer, ramp)| mapper.with_ramps(*layer, *ramp),
        );
        Settings {
            mapper,
            runtime: self.runtime,
        }
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid configuration syntax: {0}")]
    Syntax(#[from] toml::de::Error),
    #[error("unknown input `{0}` (run `aimlink --list-keys` for valid names)")]
    UnknownInput(String),
    #[error("`{0}`: the action list is empty")]
    EmptyActions(String),
    #[error("`{input}`: unknown action `{action}`")]
    UnknownAction { input: String, action: String },
    #[error("`{input}`: scale must be in (0, 1] (got `{value}`)")]
    InvalidScale { input: String, value: String },
    #[error("tick_ms must be within 1..=50 (got {0})")]
    TickOutOfRange(u64),
    #[error("capture_toggle `{0}` must not also be bound to an action")]
    ToggleKeyBound(String),
    #[error(transparent)]
    Aim(#[from] AimSettingsError),
    #[error("analog: {0}")]
    Analog(#[from] AnalogSettingsError),
    #[error("ramps.{layer}: {source}")]
    Ramp {
        layer: String,
        source: RampSettingsError,
    },
    #[error(transparent)]
    Bindings(#[from] BindingsError),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default = "default_toggle")]
    capture_toggle: String,
    #[serde(default = "default_tick_ms")]
    tick_ms: u64,
    #[serde(default)]
    aim: RawAim,
    #[serde(default)]
    devices: RawDevices,
    #[serde(default = "default_notifications")]
    notifications: bool,
    #[serde(default)]
    bindings: BTreeMap<String, RawActions>,
    #[serde(default)]
    layers: BTreeMap<String, BTreeMap<String, RawActions>>,
    #[serde(default)]
    ramps: BTreeMap<String, RawRamp>,
    #[serde(default)]
    analog: RawAnalog,
}

/// Ramp durations in milliseconds; omitted fields respond immediately.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawRamp {
    trigger_rise_ms: u64,
    trigger_fall_ms: u64,
    steer_rise_ms: u64,
    steer_return_ms: u64,
}

impl From<&RawRamp> for RampSettings {
    fn from(raw: &RawRamp) -> Self {
        Self {
            trigger_rise: Duration::from_millis(raw.trigger_rise_ms),
            trigger_fall: Duration::from_millis(raw.trigger_fall_ms),
            steer_rise: Duration::from_millis(raw.steer_rise_ms),
            steer_return: Duration::from_millis(raw.steer_return_ms),
        }
    }
}

/// A binding value: one action, or a list triggered together in order.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawActions {
    One(String),
    Many(Vec<String>),
}

impl RawActions {
    fn as_slice(&self) -> &[String] {
        match self {
            Self::One(action) => std::slice::from_ref(action),
            Self::Many(actions) => actions,
        }
    }
}

fn default_notifications() -> bool {
    true
}

fn default_toggle() -> String {
    "KEY_F8".to_owned()
}

fn default_tick_ms() -> u64 {
    4
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawAim {
    sensitivity: f32,
    exponent: f32,
    inner_deadzone: f32,
    smoothing: f32,
    vertical_ratio: f32,
    invert_y: bool,
    velocity_window_ms: u64,
}

impl Default for RawAim {
    fn default() -> Self {
        let defaults = AimSettings::default();
        Self {
            sensitivity: defaults.sensitivity,
            exponent: defaults.exponent,
            inner_deadzone: defaults.inner_deadzone,
            smoothing: defaults.smoothing,
            vertical_ratio: defaults.vertical_ratio,
            invert_y: defaults.invert_y,
            velocity_window_ms: u64::try_from(defaults.velocity_window.as_millis()).unwrap_or(0),
        }
    }
}

impl From<RawAim> for AimSettings {
    fn from(raw: RawAim) -> Self {
        Self {
            sensitivity: raw.sensitivity,
            exponent: raw.exponent,
            inner_deadzone: raw.inner_deadzone,
            smoothing: raw.smoothing,
            vertical_ratio: raw.vertical_ratio,
            invert_y: raw.invert_y,
            velocity_window: Duration::from_millis(raw.velocity_window_ms),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawDevices {
    include: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawAnalog {
    enabled: bool,
    keys: Vec<String>,
    deadzone_mm: f32,
    full_travel_mm: f32,
}

impl Default for RawAnalog {
    fn default() -> Self {
        let defaults = AnalogSettings::default();
        Self {
            enabled: defaults.enabled,
            keys: ["KEY_W", "KEY_A", "KEY_S", "KEY_D"]
                .map(str::to_owned)
                .to_vec(),
            deadzone_mm: defaults.deadzone_mm,
            full_travel_mm: defaults.full_travel_mm,
        }
    }
}

fn build_analog(raw: &RawAnalog) -> Result<AnalogSettings, ConfigError> {
    let settings = AnalogSettings {
        enabled: raw.enabled,
        keys: raw
            .keys
            .iter()
            .map(|name| parse_input(name))
            .collect::<Result<_, _>>()?,
        deadzone_mm: raw.deadzone_mm,
        full_travel_mm: raw.full_travel_mm,
    };
    settings.validate()?;
    Ok(settings)
}

/// Default location: `$XDG_CONFIG_HOME/aimlink/config.toml`, falling back to
/// `~/.config/aimlink/config.toml`.
pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("aimlink").join("config.toml"))
}

pub fn load_file(path: &Path) -> Result<Profile, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Profile, ConfigError> {
    let raw: RawConfig = toml::from_str(text)?;

    if !TICK_RANGE_MS.contains(&raw.tick_ms) {
        return Err(ConfigError::TickOutOfRange(raw.tick_ms));
    }
    let aim = AimSettings::from(raw.aim);
    aim.validate()?;

    let capture_toggle = parse_input(&raw.capture_toggle)?;
    let bindings = build_bindings(&raw.bindings, &raw.layers)?;
    if bindings.is_bound(capture_toggle) {
        return Err(ConfigError::ToggleKeyBound(raw.capture_toggle));
    }
    let ramps = build_ramps(&raw.ramps, &bindings)?;
    let analog = build_analog(&raw.analog)?;

    Ok(Profile {
        runtime: RuntimeSettings {
            capture_toggle,
            tick: Duration::from_millis(raw.tick_ms),
        },
        aim,
        bindings,
        device_filter: raw.devices.include,
        notifications: raw.notifications,
        ramps,
        analog,
    })
}

fn build_ramps(
    raw: &BTreeMap<String, RawRamp>,
    bindings: &Bindings,
) -> Result<Vec<(LayerId, RampSettings)>, ConfigError> {
    raw.iter()
        .map(|(layer, ramp)| {
            let id = bindings.require_layer(layer)?;
            let settings = RampSettings::from(ramp);
            settings.validate().map_err(|source| ConfigError::Ramp {
                layer: layer.clone(),
                source,
            })?;
            Ok((id, settings))
        })
        .collect()
}

fn build_bindings(
    base: &BTreeMap<String, RawActions>,
    layers: &BTreeMap<String, BTreeMap<String, RawActions>>,
) -> Result<Bindings, ConfigError> {
    let mut bindings = Bindings::default();
    // Declare every layer first so any binding can toggle any layer.
    let layer_ids = layers
        .keys()
        .map(|name| Ok((name.as_str(), bindings.add_layer(name)?)))
        .collect::<Result<Vec<(&str, LayerId)>, ConfigError>>()?;

    for (input, raw) in base {
        let actions = parse_actions(input, raw, &bindings)?;
        bindings.bind_all(parse_input(input)?, actions);
    }
    for (name, layer) in layer_ids {
        for (input, raw) in &layers[name] {
            let actions = parse_actions(input, raw, &bindings)?;
            bindings.bind_all_in_layer(layer, parse_input(input)?, actions);
        }
    }
    Ok(bindings)
}

fn parse_actions(
    input: &str,
    raw: &RawActions,
    bindings: &Bindings,
) -> Result<Vec<Action>, ConfigError> {
    let texts = raw.as_slice();
    if texts.is_empty() {
        return Err(ConfigError::EmptyActions(input.to_owned()));
    }
    texts
        .iter()
        .map(|text| parse_action(input, text, bindings))
        .collect()
}

/// Input names that are not Linux key codes.
pub const WHEEL_INPUTS: [(&str, InputCode); 2] = [
    ("WHEEL_UP", InputCode::WHEEL_UP),
    ("WHEEL_DOWN", InputCode::WHEEL_DOWN),
];

/// Highest key code defined by the Linux input subsystem (`KEY_MAX`).
const LINUX_KEY_MAX: u16 = 0x2ff;

/// Every input name the config accepts: `KEY_*` and `BTN_*` codes plus the
/// mouse wheel directions.
pub fn input_names() -> Vec<String> {
    (0..=LINUX_KEY_MAX)
        .map(|code| format!("{:?}", KeyCode::new(code)))
        .filter(|name| name.starts_with("KEY_") || name.starts_with("BTN_"))
        .chain(WHEEL_INPUTS.map(|(name, _)| name.to_owned()))
        .collect()
}

fn parse_input(name: &str) -> Result<InputCode, ConfigError> {
    if let Some((_, code)) = WHEEL_INPUTS.iter().find(|(wheel, _)| *wheel == name) {
        return Ok(*code);
    }
    KeyCode::from_str(name)
        .map(|key| InputCode(key.code()))
        .map_err(|_| ConfigError::UnknownInput(name.to_owned()))
}

fn parse_action(input: &str, text: &str, bindings: &Bindings) -> Result<Action, ConfigError> {
    let unknown = || ConfigError::UnknownAction {
        input: input.to_owned(),
        action: text.to_owned(),
    };

    if let Some((kind, argument)) = text.split_once(':') {
        return match kind {
            "toggle_layer" => Ok(Action::ToggleLayer(bindings.require_layer(argument)?)),
            "left_stick_scale" => Ok(Action::StickScale(
                Stick::Left,
                parse_scale(input, argument)?,
            )),
            "right_stick_scale" => Ok(Action::StickScale(
                Stick::Right,
                parse_scale(input, argument)?,
            )),
            _ => Err(unknown()),
        };
    }

    if let Some(button) = parse_button(text) {
        return Ok(Action::Button(button));
    }
    match text {
        "l2" => return Ok(Action::Trigger(Trigger::L2)),
        "r2" => return Ok(Action::Trigger(Trigger::R2)),
        _ => {}
    }
    parse_stick_push(text).ok_or_else(unknown)
}

fn parse_button(text: &str) -> Option<PadButton> {
    Some(match text {
        "cross" => PadButton::Cross,
        "circle" => PadButton::Circle,
        "square" => PadButton::Square,
        "triangle" => PadButton::Triangle,
        "l1" => PadButton::L1,
        "r1" => PadButton::R1,
        "l3" => PadButton::L3,
        "r3" => PadButton::R3,
        "create" => PadButton::Create,
        "options" => PadButton::Options,
        "ps" => PadButton::Ps,
        "dpad_up" => PadButton::DpadUp,
        "dpad_down" => PadButton::DpadDown,
        "dpad_left" => PadButton::DpadLeft,
        "dpad_right" => PadButton::DpadRight,
        _ => return None,
    })
}

fn parse_stick_push(text: &str) -> Option<Action> {
    let (stick, direction) = if let Some(rest) = text.strip_prefix("left_stick_") {
        (Stick::Left, rest)
    } else {
        (Stick::Right, text.strip_prefix("right_stick_")?)
    };
    let direction = match direction {
        "up" => Direction::Up,
        "down" => Direction::Down,
        "left" => Direction::Left,
        "right" => Direction::Right,
        _ => return None,
    };
    Some(Action::StickPush(stick, direction))
}

fn parse_scale(input: &str, value: &str) -> Result<f32, ConfigError> {
    value
        .parse::<f32>()
        .ok()
        .filter(|scale| *scale > 0.0 && *scale <= 1.0)
        .ok_or_else(|| ConfigError::InvalidScale {
            input: input.to_owned(),
            value: value.to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(name: &str) -> InputCode {
        parse_input(name).unwrap()
    }

    /// The action of an input bound to exactly one action.
    fn single(profile: &Profile, name: &str, layer: Option<LayerId>) -> Option<Action> {
        match profile.bindings.resolve(code(name), layer)? {
            [action] => Some(*action),
            other => panic!("{name} has {} actions", other.len()),
        }
    }

    #[test]
    fn shipped_default_config_is_valid() {
        let profile = parse(DEFAULT_CONFIG).unwrap();

        assert_eq!(profile.runtime.capture_toggle, code("KEY_F8"));
        assert_eq!(profile.runtime.tick, Duration::from_millis(4));
        assert!(profile.notifications);
        assert_eq!(
            single(&profile, "BTN_LEFT", None),
            Some(Action::Trigger(Trigger::R2))
        );
        let vehicle = profile.bindings.layer_id("vehicle").unwrap();
        assert_eq!(
            single(&profile, "KEY_W", Some(vehicle)),
            Some(Action::Trigger(Trigger::R2))
        );
        assert_eq!(
            profile.bindings.resolve(code("KEY_F"), None),
            Some(
                &[
                    Action::Button(PadButton::Triangle),
                    Action::ToggleLayer(vehicle)
                ][..]
            )
        );
    }

    #[test]
    fn action_lists_parse_in_order() {
        let profile = parse(
            r#"
            notifications = false
            [bindings]
            KEY_F = ["triangle", "toggle_layer:car"]
            [layers.car]
            KEY_W = "r2"
            "#,
        )
        .unwrap();
        let car = profile.bindings.layer_id("car").unwrap();

        assert!(!profile.notifications);
        assert_eq!(
            profile.bindings.resolve(code("KEY_F"), None),
            Some(
                &[
                    Action::Button(PadButton::Triangle),
                    Action::ToggleLayer(car)
                ][..]
            )
        );
    }

    #[test]
    fn empty_action_lists_are_rejected() {
        let error = parse("[bindings]\nKEY_F = []").unwrap_err();

        assert!(matches!(error, ConfigError::EmptyActions(name) if name == "KEY_F"));
    }

    #[test]
    fn empty_config_uses_defaults() {
        let profile = parse("").unwrap();

        assert_eq!(profile.aim, AimSettings::default());
        assert_eq!(profile.runtime.capture_toggle, code("KEY_F8"));
    }

    #[test]
    fn every_action_kind_parses() {
        let profile = parse(
            r#"
            [bindings]
            KEY_A = "triangle"
            KEY_B = "l2"
            KEY_C = "right_stick_down"
            KEY_D = "left_stick_scale:0.5"
            KEY_E = "toggle_layer:boat"
            [layers.boat]
            KEY_A = "dpad_up"
            "#,
        )
        .unwrap();
        let resolve = |name| single(&profile, name, None);

        assert_eq!(resolve("KEY_A"), Some(Action::Button(PadButton::Triangle)));
        assert_eq!(resolve("KEY_B"), Some(Action::Trigger(Trigger::L2)));
        assert_eq!(
            resolve("KEY_C"),
            Some(Action::StickPush(Stick::Right, Direction::Down))
        );
        assert_eq!(resolve("KEY_D"), Some(Action::StickScale(Stick::Left, 0.5)));
        assert!(matches!(resolve("KEY_E"), Some(Action::ToggleLayer(_))));
    }

    #[test]
    fn unknown_input_names_are_rejected() {
        let error = parse("[bindings]\nKEY_NOPE = \"cross\"").unwrap_err();

        assert!(matches!(error, ConfigError::UnknownInput(name) if name == "KEY_NOPE"));
    }

    #[test]
    fn unknown_actions_are_rejected() {
        let error = parse("[bindings]\nKEY_A = \"jump\"").unwrap_err();

        assert!(matches!(error, ConfigError::UnknownAction { action, .. } if action == "jump"));
    }

    #[test]
    fn toggling_an_undeclared_layer_is_rejected() {
        let error = parse("[bindings]\nKEY_A = \"toggle_layer:boat\"").unwrap_err();

        assert!(matches!(
            error,
            ConfigError::Bindings(BindingsError::UnknownLayer(name)) if name == "boat"
        ));
    }

    #[test]
    fn scale_outside_unit_interval_is_rejected() {
        let error = parse("[bindings]\nKEY_A = \"left_stick_scale:1.5\"").unwrap_err();

        assert!(matches!(error, ConfigError::InvalidScale { .. }));
    }

    #[test]
    fn capture_toggle_cannot_be_bound() {
        let error = parse("[layers.car]\nKEY_F8 = \"cross\"").unwrap_err();

        assert!(matches!(error, ConfigError::ToggleKeyBound(_)));
    }

    #[test]
    fn invalid_aim_and_tick_values_are_rejected() {
        assert!(matches!(
            parse("[aim]\nsmoothing = 1.0").unwrap_err(),
            ConfigError::Aim(AimSettingsError::Smoothing(_))
        ));
        assert!(matches!(
            parse("tick_ms = 0").unwrap_err(),
            ConfigError::TickOutOfRange(0)
        ));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        assert!(matches!(
            parse("[aim]\nsensitivty = 0.2").unwrap_err(),
            ConfigError::Syntax(_)
        ));
    }

    #[test]
    fn ramps_parse_per_layer_in_milliseconds() {
        let profile = parse(
            r#"
            [layers.car]
            KEY_W = "r2"
            [ramps.car]
            trigger_rise_ms = 400
            steer_return_ms = 150
            "#,
        )
        .unwrap();
        let car = profile.bindings.layer_id("car").unwrap();

        assert_eq!(
            profile.ramps,
            vec![(
                car,
                RampSettings {
                    trigger_rise: Duration::from_millis(400),
                    steer_return: Duration::from_millis(150),
                    ..RampSettings::default()
                }
            )]
        );
    }

    #[test]
    fn ramps_for_unknown_layers_or_too_slow_are_rejected() {
        assert!(matches!(
            parse("[ramps.boat]\ntrigger_rise_ms = 100").unwrap_err(),
            ConfigError::Bindings(BindingsError::UnknownLayer(name)) if name == "boat"
        ));
        assert!(matches!(
            parse("[layers.car]\nKEY_W = \"r2\"\n[ramps.car]\nsteer_rise_ms = 9000").unwrap_err(),
            ConfigError::Ramp { layer, .. } if layer == "car"
        ));
    }

    #[test]
    fn analog_keys_default_to_wasd_and_can_be_changed() {
        let defaults = parse("").unwrap().analog;
        let custom = parse("[analog]\nkeys = [\"KEY_W\"]\ndeadzone_mm = 0.5")
            .unwrap()
            .analog;

        assert_eq!(defaults, AnalogSettings::default());
        assert_eq!(custom.keys, vec![InputCode(17)]);
        assert_eq!(custom.deadzone_mm, 0.5);
    }

    #[test]
    fn analog_keys_without_a_known_position_are_rejected() {
        assert!(matches!(
            parse("[analog]\nkeys = [\"KEY_Z\"]").unwrap_err(),
            ConfigError::Analog(AnalogSettingsError::UnknownKey(44))
        ));
    }

    #[test]
    fn wheel_inputs_can_be_bound() {
        let profile =
            parse("[bindings]\nWHEEL_UP = \"dpad_up\"\nWHEEL_DOWN = \"dpad_down\"").unwrap();

        assert!(profile.bindings.is_bound(InputCode::WHEEL_UP));
        assert!(profile.bindings.is_bound(InputCode::WHEEL_DOWN));
    }
}

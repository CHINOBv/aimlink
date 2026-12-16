//! Turns a stream of physical input events into virtual gamepad states.

use std::collections::HashMap;
use std::time::Duration;

use super::aim::{AimSettings, MouseAim};
use super::binding::{Action, Actions, Bindings, LayerId};
use super::input::{InputCode, InputEvent};
use super::pad::{Direction, PadState, Stick, StickVector, Trigger};
use super::ramp::{RampSettings, approach};

/// How far each direction of one stick is pushed, in `[0.0, 1.0]`.
#[derive(Debug, Default, Clone, Copy)]
struct HeldDirections {
    up: f32,
    down: f32,
    left: f32,
    right: f32,
}

impl HeldDirections {
    fn hold(&mut self, direction: Direction, pressure: f32) {
        let slot = match direction {
            Direction::Up => &mut self.up,
            Direction::Down => &mut self.down,
            Direction::Left => &mut self.left,
            Direction::Right => &mut self.right,
        };
        *slot = slot.max(pressure);
    }

    /// Deflection towards the held directions. Opposite directions cancel
    /// out and diagonals stay inside the unit circle.
    fn to_vector(self) -> StickVector {
        StickVector::new(self.right - self.left, self.down - self.up).clamped_to_unit_circle()
    }
}

/// Keyboard contribution to one stick.
#[derive(Debug, Clone, Copy)]
struct StickInput {
    directions: HeldDirections,
    scale: f32,
}

impl Default for StickInput {
    fn default() -> Self {
        Self {
            directions: HeldDirections::default(),
            scale: 1.0,
        }
    }
}

impl StickInput {
    fn deflection(self) -> StickVector {
        self.directions.to_vector().scaled(self.scale)
    }
}

/// An input that is currently down.
#[derive(Debug, Clone)]
struct HeldInput {
    /// Actions resolved when the input was pressed. Remembering them keeps a
    /// release correct even if the layer changed while the input was held.
    actions: Actions,
    /// `1.0` for a regular key; analog keys report how deep they are pressed.
    pressure: f32,
}

/// Outputs smoothed by ramps, carried between ticks.
#[derive(Debug, Default, Clone, Copy)]
struct RampedOutputs {
    l2: f32,
    r2: f32,
    steer: f32,
}

/// Stateful translator from input events to gamepad states.
#[derive(Debug)]
pub struct Mapper {
    bindings: Bindings,
    aim: MouseAim,
    ramps: HashMap<LayerId, RampSettings>,
    active_layer: Option<LayerId>,
    held: HashMap<InputCode, HeldInput>,
    ramped: RampedOutputs,
    pending_motion: (i32, i32),
}

impl Mapper {
    pub fn new(bindings: Bindings, aim: AimSettings) -> Self {
        Self {
            bindings,
            aim: MouseAim::new(aim),
            ramps: HashMap::new(),
            active_layer: None,
            held: HashMap::new(),
            ramped: RampedOutputs::default(),
            pending_motion: (0, 0),
        }
    }

    /// Smooths triggers and steering while `layer` is active.
    pub fn with_ramps(mut self, layer: LayerId, settings: RampSettings) -> Self {
        self.ramps.insert(layer, settings);
        self
    }

    pub fn handle(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key {
                code,
                pressed: true,
            } => {
                // Analog keyboards also send a regular press once a key
                // actuates; it must not override the measured pressure.
                if !self.held.contains_key(&code) {
                    self.press(code, 1.0);
                }
            }
            InputEvent::Key {
                code,
                pressed: false,
            } => {
                // Always honoured, so a key cannot stay stuck if the pressure
                // stream stops while it is held.
                self.held.remove(&code);
            }
            InputEvent::Analog { code, pressure } => {
                let pressure = pressure.clamp(0.0, 1.0);
                if pressure == 0.0 {
                    self.held.remove(&code);
                } else if let Some(held) = self.held.get_mut(&code) {
                    held.pressure = pressure;
                } else {
                    self.press(code, pressure);
                }
            }
            InputEvent::Motion { dx, dy } => {
                self.pending_motion.0 = self.pending_motion.0.saturating_add(dx);
                self.pending_motion.1 = self.pending_motion.1.saturating_add(dy);
            }
        }
    }

    /// Produces the gamepad state for a tick that lasted `elapsed`, consuming
    /// the mouse motion accumulated since the previous tick.
    pub fn tick(&mut self, elapsed: Duration) -> PadState {
        let mut state = self.target_state();
        self.apply_ramps(&mut state, elapsed);

        let (dx, dy) = std::mem::take(&mut self.pending_motion);
        let mouse = self.aim.update(dx, dy, elapsed);
        state.right_stick = state.right_stick.combined(mouse);
        state
    }

    /// Releases every held input and forgets mouse motion. The active layer is
    /// kept so capture can resume where the player left it.
    pub fn reset(&mut self) {
        self.held.clear();
        self.ramped = RampedOutputs::default();
        self.pending_motion = (0, 0);
        self.aim.reset();
    }

    pub fn active_layer_name(&self) -> Option<&str> {
        self.active_layer
            .map(|layer| self.bindings.layer_name(layer))
    }

    /// The state the held inputs ask for, before ramps and mouse aim.
    fn target_state(&self) -> PadState {
        let mut state = PadState::NEUTRAL;
        let mut left = StickInput::default();
        let mut right = StickInput::default();

        for held in self.held.values() {
            for action in &held.actions {
                match *action {
                    Action::Button(button) => state.buttons.insert(button),
                    Action::Trigger(Trigger::L2) => state.l2 = state.l2.max(held.pressure),
                    Action::Trigger(Trigger::R2) => state.r2 = state.r2.max(held.pressure),
                    Action::StickPush(stick, direction) => {
                        pick(stick, &mut left, &mut right)
                            .directions
                            .hold(direction, held.pressure);
                    }
                    Action::StickScale(stick, factor) => {
                        let input = pick(stick, &mut left, &mut right);
                        input.scale = input.scale.min(factor);
                    }
                    Action::ToggleLayer(_) => {}
                }
            }
        }

        state.left_stick = left.deflection();
        state.right_stick = right.deflection();
        state
    }

    /// Limits how fast triggers and steering follow their targets in layers
    /// with ramps; elsewhere outputs follow immediately.
    fn apply_ramps(&mut self, state: &mut PadState, elapsed: Duration) {
        let settings = self
            .active_layer
            .and_then(|layer| self.ramps.get(&layer))
            .copied()
            .unwrap_or_default();

        self.ramped.l2 = approach(
            self.ramped.l2,
            state.l2,
            settings.trigger_rise,
            settings.trigger_fall,
            elapsed,
        );
        self.ramped.r2 = approach(
            self.ramped.r2,
            state.r2,
            settings.trigger_rise,
            settings.trigger_fall,
            elapsed,
        );
        self.ramped.steer = approach(
            self.ramped.steer,
            state.left_stick.x,
            settings.steer_rise,
            settings.steer_return,
            elapsed,
        );

        state.l2 = self.ramped.l2;
        state.r2 = self.ramped.r2;
        state.left_stick.x = self.ramped.steer;
    }

    fn press(&mut self, code: InputCode, pressure: f32) {
        // Resolve every action with the layer active at press time, then
        // apply layer switches, so e.g. "enter vehicle + switch to the
        // vehicle layer" sends the same button in both directions.
        let Some(actions) = self.bindings.resolve(code, self.active_layer) else {
            return;
        };
        let actions = actions.to_vec();
        for action in &actions {
            if let Action::ToggleLayer(layer) = *action {
                self.active_layer = (self.active_layer != Some(layer)).then_some(layer);
            }
        }
        self.held.insert(code, HeldInput { actions, pressure });
    }
}

fn pick<'a>(
    stick: Stick,
    left: &'a mut StickInput,
    right: &'a mut StickInput,
) -> &'a mut StickInput {
    match stick {
        Stick::Left => left,
        Stick::Right => right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pad::PadButton;
    use crate::domain::ramp::RampSettings;

    const TICK: Duration = Duration::from_millis(4);
    const KEY_W: InputCode = InputCode(17);
    const KEY_A: InputCode = InputCode(30);
    const KEY_S: InputCode = InputCode(31);
    const KEY_D: InputCode = InputCode(32);
    const KEY_ALT: InputCode = InputCode(56);
    const KEY_CAPS: InputCode = InputCode(58);
    const KEY_SPACE: InputCode = InputCode(57);
    const KEY_F: InputCode = InputCode(33);

    fn press(code: InputCode) -> InputEvent {
        InputEvent::Key {
            code,
            pressed: true,
        }
    }

    fn release(code: InputCode) -> InputEvent {
        InputEvent::Key {
            code,
            pressed: false,
        }
    }

    fn on_foot_and_vehicle() -> Bindings {
        let mut bindings = Bindings::default();
        bindings.bind(KEY_W, Action::StickPush(Stick::Left, Direction::Up));
        bindings.bind(KEY_A, Action::StickPush(Stick::Left, Direction::Left));
        bindings.bind(KEY_S, Action::StickPush(Stick::Left, Direction::Down));
        bindings.bind(KEY_D, Action::StickPush(Stick::Left, Direction::Right));
        bindings.bind(KEY_ALT, Action::StickScale(Stick::Left, 0.5));
        bindings.bind(KEY_SPACE, Action::Button(PadButton::Square));
        let vehicle = bindings.add_layer("vehicle").unwrap();
        bindings.bind(KEY_CAPS, Action::ToggleLayer(vehicle));
        bindings.bind_in_layer(vehicle, KEY_W, Action::Trigger(Trigger::R2));
        bindings
    }

    fn mapper() -> Mapper {
        Mapper::new(on_foot_and_vehicle(), AimSettings::default())
    }

    #[test]
    fn button_is_held_until_released() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_SPACE));
        let pressed = mapper.tick(TICK);
        mapper.handle(release(KEY_SPACE));
        let released = mapper.tick(TICK);

        assert!(pressed.buttons.contains(PadButton::Square));
        assert!(!released.buttons.contains(PadButton::Square));
    }

    #[test]
    fn diagonal_movement_keeps_unit_length() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_W));
        mapper.handle(press(KEY_D));
        let stick = mapper.tick(TICK).left_stick;

        assert!((stick.magnitude() - 1.0).abs() < 1e-6);
        assert!(stick.x > 0.0 && stick.y < 0.0);
    }

    #[test]
    fn opposite_directions_cancel_out() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_A));
        mapper.handle(press(KEY_D));

        assert_eq!(mapper.tick(TICK).left_stick, StickVector::NEUTRAL);
    }

    #[test]
    fn scale_modifier_reduces_keyboard_deflection() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_W));
        mapper.handle(press(KEY_ALT));

        assert!((mapper.tick(TICK).left_stick.y + 0.5).abs() < 1e-6);
    }

    #[test]
    fn layer_toggle_switches_bindings_both_ways() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_CAPS));
        mapper.handle(release(KEY_CAPS));
        mapper.handle(press(KEY_W));
        let in_vehicle = mapper.tick(TICK);
        mapper.handle(release(KEY_W));
        mapper.handle(press(KEY_CAPS));
        mapper.handle(release(KEY_CAPS));
        mapper.handle(press(KEY_W));
        let on_foot = mapper.tick(TICK);

        assert_eq!(in_vehicle.r2, 1.0);
        assert_eq!(in_vehicle.left_stick, StickVector::NEUTRAL);
        assert_eq!(on_foot.r2, 0.0);
        assert!(on_foot.left_stick.y < 0.0);
        assert_eq!(mapper.active_layer_name(), None);
    }

    #[test]
    fn release_undoes_the_action_resolved_at_press_time() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_W));
        mapper.handle(press(KEY_CAPS));
        mapper.handle(release(KEY_W));

        assert_eq!(mapper.tick(TICK), PadState::NEUTRAL);
    }

    #[test]
    fn combined_binding_presses_button_and_switches_layer_both_ways() {
        let mut bindings = on_foot_and_vehicle();
        let vehicle = bindings.layer_id("vehicle").unwrap();
        bindings.bind_all(
            KEY_F,
            vec![
                Action::Button(PadButton::Triangle),
                Action::ToggleLayer(vehicle),
            ],
        );
        let mut mapper = Mapper::new(bindings, AimSettings::default());

        mapper.handle(press(KEY_F));
        let entering = mapper.tick(TICK);
        mapper.handle(release(KEY_F));
        let layer_in_vehicle = mapper.active_layer_name().map(str::to_owned);
        mapper.handle(press(KEY_F));
        let leaving = mapper.tick(TICK);

        assert!(entering.buttons.contains(PadButton::Triangle));
        assert_eq!(layer_in_vehicle.as_deref(), Some("vehicle"));
        assert!(leaving.buttons.contains(PadButton::Triangle));
        assert_eq!(mapper.active_layer_name(), None);
    }

    #[test]
    fn mouse_motion_moves_the_right_stick_once_per_tick() {
        let mut mapper = Mapper::new(
            Bindings::default(),
            AimSettings {
                smoothing: 0.0,
                ..AimSettings::default()
            },
        );

        mapper.handle(InputEvent::Motion { dx: 10, dy: 0 });
        let moving = mapper.tick(TICK);
        let after = mapper.tick(TICK);

        assert!(moving.right_stick.x > 0.0);
        assert_eq!(after.right_stick, StickVector::NEUTRAL);
    }

    #[test]
    fn reset_releases_everything() {
        let mut mapper = mapper();
        mapper.handle(press(KEY_W));
        mapper.handle(press(KEY_SPACE));
        mapper.handle(InputEvent::Motion { dx: 50, dy: 50 });

        mapper.reset();

        assert_eq!(mapper.tick(TICK), PadState::NEUTRAL);
    }

    #[test]
    fn unbound_inputs_are_ignored() {
        let mut mapper = mapper();

        mapper.handle(press(InputCode(999)));

        assert_eq!(mapper.tick(TICK), PadState::NEUTRAL);
    }

    fn vehicle_with_ramps() -> Mapper {
        let bindings = on_foot_and_vehicle();
        let vehicle = bindings.layer_id("vehicle").unwrap();
        let ramps = RampSettings {
            trigger_rise: Duration::from_millis(400),
            trigger_fall: Duration::from_millis(100),
            steer_rise: Duration::from_millis(200),
            steer_return: Duration::from_millis(100),
        };
        let mut mapper = Mapper::new(bindings, AimSettings::default()).with_ramps(vehicle, ramps);
        mapper.handle(press(KEY_CAPS));
        mapper.handle(release(KEY_CAPS));
        mapper
    }

    fn ticks(mapper: &mut Mapper, count: usize) -> PadState {
        (0..count).fold(PadState::NEUTRAL, |_, _| mapper.tick(TICK))
    }

    #[test]
    fn throttle_builds_up_while_held_and_drops_on_release() {
        let mut mapper = vehicle_with_ramps();

        mapper.handle(press(KEY_W));
        let after_100ms = ticks(&mut mapper, 25);
        let after_400ms = ticks(&mut mapper, 75);
        mapper.handle(release(KEY_W));
        let released_50ms = ticks(&mut mapper, 12);

        assert!((after_100ms.r2 - 0.25).abs() < 1e-3, "{}", after_100ms.r2);
        assert!((after_400ms.r2 - 1.0).abs() < 1e-3);
        assert!(released_50ms.r2 < 0.55 && released_50ms.r2 > 0.4);
    }

    #[test]
    fn steering_ramps_up_and_returns_to_centre() {
        let mut mapper = vehicle_with_ramps();

        mapper.handle(press(KEY_D));
        let turning = ticks(&mut mapper, 25);
        let full_lock = ticks(&mut mapper, 50);
        mapper.handle(release(KEY_D));
        let centred = ticks(&mut mapper, 25);

        assert!(
            (turning.left_stick.x - 0.5).abs() < 1e-3,
            "{}",
            turning.left_stick.x
        );
        assert!((full_lock.left_stick.x - 1.0).abs() < 1e-3);
        assert_eq!(centred.left_stick.x, 0.0);
    }

    #[test]
    fn layers_without_ramps_respond_immediately() {
        let mut mapper = Mapper::new(on_foot_and_vehicle(), AimSettings::default());

        mapper.handle(press(KEY_D));

        assert_eq!(mapper.tick(TICK).left_stick.x, 1.0);
    }

    #[test]
    fn analog_pressure_sets_partial_deflection() {
        let mut mapper = mapper();

        mapper.handle(InputEvent::Analog {
            code: KEY_W,
            pressure: 0.4,
        });
        let light = mapper.tick(TICK);
        mapper.handle(InputEvent::Analog {
            code: KEY_W,
            pressure: 0.9,
        });
        let deep = mapper.tick(TICK);
        mapper.handle(InputEvent::Analog {
            code: KEY_W,
            pressure: 0.0,
        });
        let released = mapper.tick(TICK);

        assert!((light.left_stick.y + 0.4).abs() < 1e-6);
        assert!((deep.left_stick.y + 0.9).abs() < 1e-6);
        assert_eq!(released, PadState::NEUTRAL);
    }

    fn analog(code: InputCode, pressure: f32) -> InputEvent {
        InputEvent::Analog { code, pressure }
    }

    #[test]
    fn digital_press_does_not_override_pressure() {
        let mut mapper = mapper();

        mapper.handle(analog(KEY_W, 0.3));
        mapper.handle(press(KEY_W));

        assert!((mapper.tick(TICK).left_stick.y + 0.3).abs() < 1e-6);
    }

    #[test]
    fn digital_release_frees_an_analog_key_even_if_pressure_stops() {
        let mut mapper = mapper();

        mapper.handle(analog(KEY_W, 0.6));
        mapper.handle(press(KEY_W));
        // The travel stream stops (e.g. the vendor app turned it off), so only
        // the regular release arrives.
        mapper.handle(release(KEY_W));

        assert_eq!(mapper.tick(TICK), PadState::NEUTRAL);
    }

    #[test]
    fn pressure_takes_over_a_digitally_held_key() {
        let mut mapper = mapper();

        mapper.handle(press(KEY_W));
        mapper.handle(analog(KEY_W, 0.5));

        assert!((mapper.tick(TICK).left_stick.y + 0.5).abs() < 1e-6);
    }
}

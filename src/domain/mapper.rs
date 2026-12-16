//! Turns a stream of physical input events into virtual gamepad states.

use std::collections::HashMap;
use std::time::Duration;

use super::aim::{AimSettings, MouseAim};
use super::binding::{Action, Actions, Bindings, LayerId};
use super::input::{InputCode, InputEvent};
use super::pad::{Direction, PadState, Stick, StickVector, Trigger};

/// Digital directions currently held for one stick.
#[derive(Debug, Default, Clone, Copy)]
struct HeldDirections {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
}

impl HeldDirections {
    fn hold(&mut self, direction: Direction) {
        match direction {
            Direction::Up => self.up = true,
            Direction::Down => self.down = true,
            Direction::Left => self.left = true,
            Direction::Right => self.right = true,
        }
    }

    /// Full deflection towards the held directions; diagonals keep unit length
    /// and opposite directions cancel out.
    fn to_vector(self) -> StickVector {
        let axis = |negative: bool, positive: bool| f32::from(positive) - f32::from(negative);
        let raw = StickVector::new(axis(self.left, self.right), axis(self.up, self.down));
        let magnitude = raw.magnitude();
        if magnitude == 0.0 {
            raw
        } else {
            raw.scaled(1.0 / magnitude)
        }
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

/// Stateful translator from input events to gamepad states.
#[derive(Debug)]
pub struct Mapper {
    bindings: Bindings,
    aim: MouseAim,
    active_layer: Option<LayerId>,
    /// Actions resolved when each input was pressed. Remembering them keeps a
    /// release correct even if the layer changed while the input was held.
    held: HashMap<InputCode, Actions>,
    pending_motion: (i32, i32),
}

impl Mapper {
    pub fn new(bindings: Bindings, aim: AimSettings) -> Self {
        Self {
            bindings,
            aim: MouseAim::new(aim),
            active_layer: None,
            held: HashMap::new(),
            pending_motion: (0, 0),
        }
    }

    pub fn handle(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key {
                code,
                pressed: true,
            } => self.press(code),
            InputEvent::Key {
                code,
                pressed: false,
            } => {
                self.held.remove(&code);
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
        let mut state = PadState::NEUTRAL;
        let mut left = StickInput::default();
        let mut right = StickInput::default();

        for action in self.held.values().flatten() {
            match *action {
                Action::Button(button) => state.buttons.insert(button),
                Action::Trigger(Trigger::L2) => state.l2 = 1.0,
                Action::Trigger(Trigger::R2) => state.r2 = 1.0,
                Action::StickPush(stick, direction) => {
                    pick(stick, &mut left, &mut right)
                        .directions
                        .hold(direction);
                }
                Action::StickScale(stick, factor) => {
                    let input = pick(stick, &mut left, &mut right);
                    input.scale = input.scale.min(factor);
                }
                Action::ToggleLayer(_) => {}
            }
        }

        let (dx, dy) = std::mem::take(&mut self.pending_motion);
        let mouse = self.aim.update(dx, dy, elapsed);
        state.left_stick = left.deflection();
        state.right_stick = right.deflection().combined(mouse);
        state
    }

    /// Releases every held input and forgets mouse motion. The active layer is
    /// kept so capture can resume where the player left it.
    pub fn reset(&mut self) {
        self.held.clear();
        self.pending_motion = (0, 0);
        self.aim.reset();
    }

    pub fn active_layer_name(&self) -> Option<&str> {
        self.active_layer
            .map(|layer| self.bindings.layer_name(layer))
    }

    fn press(&mut self, code: InputCode) {
        if self.held.contains_key(&code) {
            return;
        }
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
        self.held.insert(code, actions);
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
}

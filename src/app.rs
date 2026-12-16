//! Runtime loop: reads input, drives the mapper at a fixed tick and publishes
//! gamepad states.

use std::time::{Duration, Instant};

use crate::domain::input::{InputCode, InputEvent};
use crate::domain::mapper::Mapper;
use crate::domain::pad::PadState;
use crate::ports::{Clock, InputSource, Notifier, SettingsSource, VirtualPad};

/// Runtime parameters that are not part of the mapping itself.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeSettings {
    /// Key that switches capture on and off. It acts on release so the
    /// desktop never sees a press without its matching release.
    pub capture_toggle: InputCode,
    /// Interval between gamepad updates.
    pub tick: Duration,
}

/// Everything a config file decides that can change while running.
pub struct Settings {
    pub mapper: Mapper,
    pub runtime: RuntimeSettings,
}

/// The outside world the runtime talks to.
pub struct Ports<I, P, C, N> {
    pub input: I,
    pub pad: P,
    pub clock: C,
    pub notifier: N,
}

pub struct Runtime<I, P, C, N> {
    input: I,
    pad: P,
    clock: C,
    notifier: N,
    mapper: Mapper,
    settings: RuntimeSettings,
    captured: bool,
    last_published: Option<PadState>,
    last_tick: Instant,
    next_tick: Instant,
    reload: Option<Box<dyn SettingsSource>>,
}

impl<I: InputSource, P: VirtualPad, C: Clock, N: Notifier> Runtime<I, P, C, N> {
    pub fn new(ports: Ports<I, P, C, N>, mapper: Mapper, settings: RuntimeSettings) -> Self {
        let Ports {
            input,
            pad,
            clock,
            notifier,
        } = ports;
        let now = clock.now();
        Self {
            input,
            pad,
            clock,
            notifier,
            mapper,
            settings,
            captured: false,
            last_published: None,
            last_tick: now,
            next_tick: now,
            reload: None,
        }
    }

    /// Applies new settings from `source` as soon as they change.
    pub fn with_reload(mut self, source: Box<dyn SettingsSource>) -> Self {
        self.reload = Some(source);
        self
    }

    pub fn run(&mut self) -> anyhow::Result<()> {
        loop {
            self.step()?;
        }
    }

    /// One iteration: wait for input until the next tick, apply it, and emit
    /// a new state when the tick is due.
    pub fn step(&mut self) -> anyhow::Result<()> {
        let timeout = self.next_tick.saturating_duration_since(self.clock.now());
        for event in self.input.poll(timeout)? {
            self.handle(event)?;
        }
        self.reload_if_changed();

        let now = self.clock.now();
        if now >= self.next_tick {
            let elapsed = now - self.last_tick;
            self.last_tick = now;
            // Schedule from `now` rather than the missed deadline so a stall
            // never causes a burst of catch-up ticks.
            self.next_tick = now + self.settings.tick;
            let state = if self.captured {
                self.mapper.tick(elapsed)
            } else {
                PadState::NEUTRAL
            };
            self.publish_if_changed(state)?;
        }
        Ok(())
    }

    pub fn is_captured(&self) -> bool {
        self.captured
    }

    fn handle(&mut self, event: InputEvent) -> anyhow::Result<()> {
        match event {
            InputEvent::Key { code, pressed } if code == self.settings.capture_toggle => {
                if !pressed {
                    self.toggle_capture()?;
                }
            }
            _ if self.captured => {
                let layer_before = self.mapper.active_layer_name().map(str::to_owned);
                self.mapper.handle(event);
                let layer_after = self.mapper.active_layer_name();
                if layer_after != layer_before.as_deref() {
                    let message = format!("Layer: {}", layer_after.unwrap_or("base"));
                    self.notifier.notify(&message);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn reload_if_changed(&mut self) {
        let Some(source) = self.reload.as_mut() else {
            return;
        };
        match source.changed() {
            None => {}
            Some(Ok(Settings {
                mut mapper,
                runtime,
            })) => {
                // Keys held right now are released; the layer the player is
                // in (e.g. driving) is kept when the new config still has it.
                mapper.select_layer(self.mapper.active_layer_name());
                self.mapper = mapper;
                self.settings = runtime;
                self.notifier.notify("Config reloaded");
            }
            Some(Err(error)) => self.notifier.notify(&format!("Config error: {error:#}")),
        }
    }

    fn toggle_capture(&mut self) -> anyhow::Result<()> {
        let captured = !self.captured;
        self.input.set_captured(captured)?;
        self.captured = captured;
        self.mapper.reset();
        if captured {
            self.notifier
                .notify("Capture ON: keyboard and mouse drive the gamepad");
        } else {
            self.notifier
                .notify("Capture OFF: keyboard and mouse back to the desktop");
            self.publish_if_changed(PadState::NEUTRAL)?;
        }
        Ok(())
    }

    fn publish_if_changed(&mut self, state: PadState) -> anyhow::Result<()> {
        if self.last_published != Some(state) {
            self.pad.publish(&state)?;
            self.last_published = Some(state);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::rc::Rc;

    use super::*;
    use crate::domain::aim::AimSettings;
    use crate::domain::binding::{Action, Bindings};
    use crate::domain::pad::PadButton;

    const TOGGLE: InputCode = InputCode(66);
    const KEY_SPACE: InputCode = InputCode(57);
    const KEY_CAPS: InputCode = InputCode(58);
    const TICK: Duration = Duration::from_millis(4);

    #[derive(Clone)]
    struct FakeClock(Rc<Cell<Instant>>);

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            self.0.get()
        }
    }

    /// Returns one scripted batch per poll and lets the timeout elapse.
    struct FakeInput {
        clock: FakeClock,
        batches: VecDeque<Vec<InputEvent>>,
        captured: Rc<RefCell<Vec<bool>>>,
    }

    impl InputSource for FakeInput {
        fn poll(&mut self, timeout: Duration) -> anyhow::Result<Vec<InputEvent>> {
            let now = self.clock.0.get();
            self.clock
                .0
                .set(now + timeout.max(Duration::from_millis(1)));
            Ok(self.batches.pop_front().unwrap_or_default())
        }

        fn set_captured(&mut self, captured: bool) -> anyhow::Result<()> {
            self.captured.borrow_mut().push(captured);
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct FakeNotifier(Rc<RefCell<Vec<String>>>);

    impl Notifier for FakeNotifier {
        fn notify(&mut self, message: &str) {
            self.0.borrow_mut().push(message.to_owned());
        }
    }

    #[derive(Clone, Default)]
    struct FakePad(Rc<RefCell<Vec<PadState>>>);

    impl VirtualPad for FakePad {
        fn publish(&mut self, state: &PadState) -> anyhow::Result<()> {
            self.0.borrow_mut().push(*state);
            Ok(())
        }
    }

    struct Harness {
        runtime: Runtime<FakeInput, FakePad, FakeClock, FakeNotifier>,
        published: Rc<RefCell<Vec<PadState>>>,
        notifications: Rc<RefCell<Vec<String>>>,
        captured: Rc<RefCell<Vec<bool>>>,
    }

    fn harness(batches: Vec<Vec<InputEvent>>) -> Harness {
        let clock = FakeClock(Rc::new(Cell::new(Instant::now())));
        let captured = Rc::new(RefCell::new(Vec::new()));
        let input = FakeInput {
            clock: clock.clone(),
            batches: batches.into(),
            captured: Rc::clone(&captured),
        };
        let pad = FakePad::default();
        let published = Rc::clone(&pad.0);
        let notifier = FakeNotifier::default();
        let notifications = Rc::clone(&notifier.0);
        let mut bindings = Bindings::default();
        bindings.bind(KEY_SPACE, Action::Button(PadButton::Cross));
        let vehicle = bindings.add_layer("vehicle").unwrap();
        bindings.bind(KEY_CAPS, Action::ToggleLayer(vehicle));
        let mapper = Mapper::new(bindings, AimSettings::default());
        let settings = RuntimeSettings {
            capture_toggle: TOGGLE,
            tick: TICK,
        };
        Harness {
            runtime: Runtime::new(
                Ports {
                    input,
                    pad,
                    clock,
                    notifier,
                },
                mapper,
                settings,
            ),
            published,
            notifications,
            captured,
        }
    }

    fn key(code: InputCode, pressed: bool) -> InputEvent {
        InputEvent::Key { code, pressed }
    }

    fn run_steps(harness: &mut Harness, steps: usize) {
        for _ in 0..steps {
            harness.runtime.step().unwrap();
        }
    }

    fn cross_pressed(state: &PadState) -> bool {
        state.buttons.contains(PadButton::Cross)
    }

    #[test]
    fn input_is_ignored_until_capture_is_enabled() {
        let mut h = harness(vec![vec![key(KEY_SPACE, true)]]);

        run_steps(&mut h, 3);

        assert!(!h.runtime.is_captured());
        assert!(h.published.borrow().iter().all(|s| *s == PadState::NEUTRAL));
    }

    #[test]
    fn capture_toggles_on_release_not_on_press() {
        let mut h = harness(vec![vec![key(TOGGLE, true)], vec![]]);
        run_steps(&mut h, 2);
        assert!(!h.runtime.is_captured());

        let mut h = harness(vec![vec![key(TOGGLE, true)], vec![key(TOGGLE, false)]]);
        run_steps(&mut h, 2);
        assert!(h.runtime.is_captured());
        assert_eq!(*h.captured.borrow(), vec![true]);
    }

    #[test]
    fn captured_input_reaches_the_virtual_pad() {
        let mut h = harness(vec![
            vec![key(TOGGLE, true), key(TOGGLE, false)],
            vec![key(KEY_SPACE, true)],
        ]);

        run_steps(&mut h, 3);

        assert!(h.published.borrow().iter().any(cross_pressed));
    }

    #[test]
    fn disabling_capture_releases_held_input_and_the_devices() {
        let mut h = harness(vec![
            vec![key(TOGGLE, true), key(TOGGLE, false)],
            vec![key(KEY_SPACE, true)],
            vec![key(TOGGLE, true), key(TOGGLE, false)],
        ]);

        run_steps(&mut h, 4);

        assert!(!h.runtime.is_captured());
        assert_eq!(*h.captured.borrow(), vec![true, false]);
        assert_eq!(h.published.borrow().last(), Some(&PadState::NEUTRAL));
    }

    #[test]
    fn unchanged_states_are_published_once() {
        let mut h = harness(vec![]);

        run_steps(&mut h, 10);

        assert_eq!(h.published.borrow().len(), 1);
    }

    #[test]
    fn capture_and_layer_changes_are_announced() {
        let mut h = harness(vec![
            vec![key(TOGGLE, true), key(TOGGLE, false)],
            vec![key(KEY_CAPS, true), key(KEY_CAPS, false)],
            vec![key(KEY_SPACE, true), key(KEY_SPACE, false)],
            vec![key(KEY_CAPS, true), key(KEY_CAPS, false)],
            vec![key(TOGGLE, true), key(TOGGLE, false)],
        ]);

        run_steps(&mut h, 5);

        assert_eq!(
            *h.notifications.borrow(),
            vec![
                "Capture ON: keyboard and mouse drive the gamepad",
                "Layer: vehicle",
                "Layer: base",
                "Capture OFF: keyboard and mouse back to the desktop",
            ]
        );
    }

    /// Hands out one scripted answer per check.
    struct FakeSettings(VecDeque<Option<anyhow::Result<Settings>>>);

    impl SettingsSource for FakeSettings {
        fn changed(&mut self) -> Option<anyhow::Result<Settings>> {
            self.0.pop_front().flatten()
        }
    }

    fn settings_with(space: PadButton, space_in_vehicle: PadButton) -> Settings {
        let mut bindings = Bindings::default();
        bindings.bind(KEY_SPACE, Action::Button(space));
        let vehicle = bindings.add_layer("vehicle").unwrap();
        bindings.bind(KEY_CAPS, Action::ToggleLayer(vehicle));
        bindings.bind_in_layer(vehicle, KEY_SPACE, Action::Button(space_in_vehicle));
        Settings {
            mapper: Mapper::new(bindings, AimSettings::default()),
            runtime: RuntimeSettings {
                capture_toggle: TOGGLE,
                tick: TICK,
            },
        }
    }

    #[test]
    fn reloaded_settings_apply_without_restart_and_keep_the_layer() {
        let mut h = harness(vec![
            vec![key(TOGGLE, true), key(TOGGLE, false)],
            vec![key(KEY_CAPS, true), key(KEY_CAPS, false)],
            vec![],
            vec![key(KEY_SPACE, true)],
        ]);
        let reload = settings_with(PadButton::Triangle, PadButton::Circle);
        h.runtime = h.runtime.with_reload(Box::new(FakeSettings(VecDeque::from([
            None,
            None,
            Some(Ok(reload)),
        ]))));

        run_steps(&mut h, 5);

        let last = *h.published.borrow().last().unwrap();
        assert!(last.buttons.contains(PadButton::Circle));
        assert!(
            h.notifications
                .borrow()
                .contains(&"Config reloaded".to_owned())
        );
    }

    #[test]
    fn invalid_config_keeps_the_previous_settings_and_reports_why() {
        let mut h = harness(vec![
            vec![key(TOGGLE, true), key(TOGGLE, false)],
            vec![key(KEY_SPACE, true)],
            vec![],
        ]);
        h.runtime = h
            .runtime
            .with_reload(Box::new(FakeSettings(VecDeque::from([Some(Err(
                anyhow::anyhow!("aim.sensitivity must be positive"),
            ))]))));

        run_steps(&mut h, 3);

        assert!(cross_pressed(h.published.borrow().last().unwrap()));
        assert!(
            h.notifications
                .borrow()
                .contains(&"Config error: aim.sensitivity must be positive".to_owned())
        );
    }
}

//! What each physical input does on the virtual gamepad.

use std::collections::HashMap;

use thiserror::Error;

use super::input::InputCode;
use super::pad::{Direction, PadButton, Stick, Trigger};

/// Index of a layer inside [`Bindings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerId(usize);

/// Effect of holding an input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Button(PadButton),
    Trigger(Trigger),
    StickPush(Stick, Direction),
    /// Multiplies a stick's keyboard deflection while held (e.g. walk key).
    StickScale(Stick, f32),
    /// Switches the layer on press; pressing again returns to the base layer.
    ToggleLayer(LayerId),
}

/// Actions triggered together by one input, in the order they were declared.
pub type Actions = Vec<Action>;

/// A named set of bindings that overrides the base set while active.
#[derive(Debug, Clone, PartialEq)]
struct Layer {
    name: String,
    actions: HashMap<InputCode, Actions>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum BindingsError {
    #[error("layer `{0}` is defined twice")]
    DuplicateLayer(String),
    #[error("unknown layer `{0}`")]
    UnknownLayer(String),
}

/// Base bindings plus optional overriding layers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bindings {
    base: HashMap<InputCode, Actions>,
    layers: Vec<Layer>,
}

impl Bindings {
    pub fn bind(&mut self, code: InputCode, action: Action) {
        self.bind_all(code, vec![action]);
    }

    pub fn bind_all(&mut self, code: InputCode, actions: Actions) {
        self.base.insert(code, actions);
    }

    /// Declares an empty layer and returns its id.
    pub fn add_layer(&mut self, name: &str) -> Result<LayerId, BindingsError> {
        if self.layer_id(name).is_some() {
            return Err(BindingsError::DuplicateLayer(name.to_owned()));
        }
        self.layers.push(Layer {
            name: name.to_owned(),
            actions: HashMap::new(),
        });
        Ok(LayerId(self.layers.len() - 1))
    }

    pub fn bind_in_layer(&mut self, layer: LayerId, code: InputCode, action: Action) {
        self.bind_all_in_layer(layer, code, vec![action]);
    }

    pub fn bind_all_in_layer(&mut self, layer: LayerId, code: InputCode, actions: Actions) {
        self.layers[layer.0].actions.insert(code, actions);
    }

    pub fn layer_id(&self, name: &str) -> Option<LayerId> {
        self.layers
            .iter()
            .position(|layer| layer.name == name)
            .map(LayerId)
    }

    pub fn require_layer(&self, name: &str) -> Result<LayerId, BindingsError> {
        self.layer_id(name)
            .ok_or_else(|| BindingsError::UnknownLayer(name.to_owned()))
    }

    pub fn layer_name(&self, layer: LayerId) -> &str {
        &self.layers[layer.0].name
    }

    /// Whether the input has an action in the base set or any layer.
    pub fn is_bound(&self, code: InputCode) -> bool {
        self.base.contains_key(&code)
            || self
                .layers
                .iter()
                .any(|layer| layer.actions.contains_key(&code))
    }

    /// Resolves an input, preferring the active layer over the base set.
    pub fn resolve(&self, code: InputCode, active: Option<LayerId>) -> Option<&[Action]> {
        active
            .and_then(|layer| self.layers[layer.0].actions.get(&code))
            .or_else(|| self.base.get(&code))
            .map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_W: InputCode = InputCode(17);
    const KEY_E: InputCode = InputCode(18);

    #[test]
    fn active_layer_overrides_base_and_falls_back_to_it() {
        let mut bindings = Bindings::default();
        bindings.bind(KEY_W, Action::StickPush(Stick::Left, Direction::Up));
        bindings.bind(KEY_E, Action::Button(PadButton::Triangle));
        let vehicle = bindings.add_layer("vehicle").unwrap();
        bindings.bind_in_layer(vehicle, KEY_W, Action::Trigger(Trigger::R2));

        assert_eq!(
            bindings.resolve(KEY_W, None),
            Some(&[Action::StickPush(Stick::Left, Direction::Up)][..])
        );
        assert_eq!(
            bindings.resolve(KEY_W, Some(vehicle)),
            Some(&[Action::Trigger(Trigger::R2)][..])
        );
        assert_eq!(
            bindings.resolve(KEY_E, Some(vehicle)),
            Some(&[Action::Button(PadButton::Triangle)][..])
        );
    }

    #[test]
    fn one_input_can_trigger_several_actions_in_order() {
        let mut bindings = Bindings::default();
        let vehicle = bindings.add_layer("vehicle").unwrap();
        let both = vec![
            Action::Button(PadButton::Triangle),
            Action::ToggleLayer(vehicle),
        ];
        bindings.bind_all(KEY_E, both.clone());

        assert_eq!(bindings.resolve(KEY_E, None), Some(both.as_slice()));
    }

    #[test]
    fn layers_must_have_unique_names() {
        let mut bindings = Bindings::default();
        bindings.add_layer("vehicle").unwrap();

        assert_eq!(
            bindings.add_layer("vehicle"),
            Err(BindingsError::DuplicateLayer("vehicle".into()))
        );
    }

    #[test]
    fn unknown_layers_are_reported() {
        assert_eq!(
            Bindings::default().require_layer("boat"),
            Err(BindingsError::UnknownLayer("boat".into()))
        );
    }
}

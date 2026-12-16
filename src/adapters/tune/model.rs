//! Tuning values shown by `aimlink --tune`, edited inside the TOML document
//! so the user's comments and layout survive.

use toml_edit::{DocumentMut, Item, Table};

use crate::adapters::config::{self, DEFAULT_CONFIG};

/// How a value is edited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Float {
        step: f64,
        min: f64,
        max: f64,
        decimals: i32,
    },
    Int {
        step: i64,
        min: i64,
        max: i64,
    },
    Bool,
}

/// One editable setting.
#[derive(Debug)]
pub struct Field {
    pub section: &'static str,
    pub path: &'static [&'static str],
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    /// What aimlink uses when the file leaves the value out, if that differs
    /// from the default config (a missing ramp table means no ramp at all).
    pub when_missing: Option<FieldValue>,
}

const fn float(step: f64, min: f64, max: f64, decimals: i32) -> Kind {
    Kind::Float {
        step,
        min,
        max,
        decimals,
    }
}

const fn ms(step: i64, max: i64) -> Kind {
    Kind::Int { step, min: 0, max }
}

pub const FIELDS: &[Field] = &[
    Field {
        section: "Aim",
        path: &["aim", "sensitivity"],
        label: "Sensitivity",
        help: "Stick deflection per mouse speed. Higher turns faster with less mouse movement.",
        when_missing: None,
        kind: float(0.01, 0.01, 5.0, 2),
    },
    Field {
        section: "Aim",
        path: &["aim", "exponent"],
        label: "Curve exponent",
        help: "Below 1 boosts small movements (precision); above 1 favours big flicks.",
        when_missing: None,
        kind: float(0.05, 0.1, 3.0, 2),
    },
    Field {
        section: "Aim",
        path: &["aim", "inner_deadzone"],
        label: "Inner dead zone",
        help: "Part of the stick the game ignores. Raise it if tiny mouse moves do nothing.",
        when_missing: None,
        kind: float(0.01, 0.0, 0.9, 2),
    },
    Field {
        section: "Aim",
        path: &["aim", "smoothing"],
        label: "Smoothing",
        help: "0 = raw and instant, closer to 1 = smoother but laggier.",
        when_missing: None,
        kind: float(0.05, 0.0, 0.95, 2),
    },
    Field {
        section: "Aim",
        path: &["aim", "vertical_ratio"],
        label: "Vertical ratio",
        help: "Vertical sensitivity relative to horizontal.",
        when_missing: None,
        kind: float(0.05, 0.1, 3.0, 2),
    },
    Field {
        section: "Aim",
        path: &["aim", "velocity_window_ms"],
        label: "Velocity window (ms)",
        help: "Span used to measure mouse speed. Raise it if the aim stutters (slow-reporting mouse); lower = more direct.",
        when_missing: None,
        kind: Kind::Int {
            step: 1,
            min: 0,
            max: 50,
        },
    },
    Field {
        section: "Aim",
        path: &["aim", "invert_y"],
        label: "Invert Y",
        help: "Moving the mouse up looks down.",
        when_missing: None,
        kind: Kind::Bool,
    },
    Field {
        section: "Driving (vehicle layout)",
        path: &["ramps", "vehicle", "trigger_rise_ms"],
        label: "Throttle/brake build-up (ms)",
        help: "Time for W/S to reach full throttle or brake. 0 = instant.",
        when_missing: Some(FieldValue::Int(0)),
        kind: ms(25, 5000),
    },
    Field {
        section: "Driving (vehicle layout)",
        path: &["ramps", "vehicle", "trigger_fall_ms"],
        label: "Throttle/brake release (ms)",
        help: "Time for throttle or brake to drop back to zero. 0 = instant.",
        when_missing: Some(FieldValue::Int(0)),
        kind: ms(25, 5000),
    },
    Field {
        section: "Driving (vehicle layout)",
        path: &["ramps", "vehicle", "steer_rise_ms"],
        label: "Steering build-up (ms)",
        help: "Time for A/D to reach full lock. 0 = instant (best with analog keys).",
        when_missing: Some(FieldValue::Int(0)),
        kind: ms(10, 5000),
    },
    Field {
        section: "Driving (vehicle layout)",
        path: &["ramps", "vehicle", "steer_return_ms"],
        label: "Steering return (ms)",
        help: "Time for the steering to return to centre. 0 = instant.",
        when_missing: Some(FieldValue::Int(0)),
        kind: ms(10, 5000),
    },
    Field {
        section: "Analog keys (HE68, applies after restart)",
        path: &["analog", "deadzone_mm"],
        label: "Dead zone (mm)",
        help: "Key travel ignored as resting noise.",
        when_missing: None,
        kind: float(0.05, 0.0, 3.9, 2),
    },
    Field {
        section: "Analog keys (HE68, applies after restart)",
        path: &["analog", "full_travel_mm"],
        label: "Full press at (mm)",
        help: "Key travel that counts as fully pressed. Lower = full speed with a lighter press.",
        when_missing: None,
        kind: float(0.1, 0.1, 4.0, 1),
    },
    Field {
        section: "Runtime",
        path: &["tick_ms"],
        label: "Update interval (ms)",
        help: "How often the virtual gamepad is updated. Lower = less latency, more CPU.",
        when_missing: None,
        kind: Kind::Int {
            step: 1,
            min: 1,
            max: 50,
        },
    },
];

/// A field's current value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldValue {
    Float(f64),
    Int(i64),
    Bool(bool),
}

/// The config being tuned, plus the defaults for values it leaves out.
#[derive(Debug, Clone)]
pub struct Tuner {
    doc: DocumentMut,
    defaults: DocumentMut,
}

impl Tuner {
    /// Starts from a config file's text, which must already be valid.
    pub fn new(text: &str) -> Result<Self, String> {
        config::parse(text).map_err(|error| error.to_string())?;
        Ok(Self {
            doc: text
                .parse()
                .map_err(|error: toml_edit::TomlError| error.to_string())?,
            defaults: DEFAULT_CONFIG
                .parse()
                .expect("the built-in default config is valid TOML"),
        })
    }

    pub fn text(&self) -> String {
        self.doc.to_string()
    }

    pub fn value(&self, field: &Field) -> FieldValue {
        read(&self.doc, field)
            .or(field.when_missing)
            .or_else(|| read(&self.defaults, field))
            .unwrap_or(match field.kind {
                Kind::Float { min, .. } => FieldValue::Float(min),
                Kind::Int { min, .. } => FieldValue::Int(min),
                Kind::Bool => FieldValue::Bool(false),
            })
    }

    pub fn display(&self, field: &Field) -> String {
        match (self.value(field), field.kind) {
            (FieldValue::Float(value), Kind::Float { decimals, .. }) => {
                format!("{value:.*}", usize::try_from(decimals).unwrap_or(2))
            }
            (FieldValue::Int(value), _) => value.to_string(),
            (FieldValue::Bool(value), _) => if value { "on" } else { "off" }.to_owned(),
            (FieldValue::Float(value), _) => value.to_string(),
        }
    }

    pub fn is_default(&self, field: &Field) -> bool {
        read(&self.defaults, field).is_none_or(|default| default == self.value(field))
    }

    /// Moves a value by `steps` (negative goes down; booleans toggle),
    /// clamped to the field's range. Invalid results are refused and the
    /// previous value kept.
    pub fn adjust(&mut self, field: &Field, steps: i64) -> Result<(), String> {
        let next = match (self.value(field), field.kind) {
            (
                FieldValue::Float(value),
                Kind::Float {
                    step,
                    min,
                    max,
                    decimals,
                },
            ) => {
                let scale = 10f64.powi(decimals);
                let raw = (value + step * steps as f64).clamp(min, max);
                FieldValue::Float((raw * scale).round() / scale)
            }
            (FieldValue::Int(value), Kind::Int { step, min, max }) => FieldValue::Int(
                value
                    .saturating_add(step.saturating_mul(steps))
                    .clamp(min, max),
            ),
            (FieldValue::Bool(value), Kind::Bool) => FieldValue::Bool(!value),
            (value, _) => value,
        };
        self.set(field, next)
    }

    /// Puts back the built-in default.
    pub fn reset(&mut self, field: &Field) -> Result<(), String> {
        match read(&self.defaults, field) {
            Some(default) => self.set(field, default),
            None => Ok(()),
        }
    }

    fn set(&mut self, field: &Field, value: FieldValue) -> Result<(), String> {
        let previous = self.doc.clone();
        write(&mut self.doc, field, value);
        config::parse(&self.doc.to_string())
            .map(|_| ())
            .map_err(|error| {
                self.doc = previous;
                error.to_string()
            })
    }
}

fn read(doc: &DocumentMut, field: &Field) -> Option<FieldValue> {
    let (key, tables) = field.path.split_last()?;
    let mut table: &dyn toml_edit::TableLike = doc.as_table();
    for name in tables {
        table = table.get(name)?.as_table_like()?;
    }
    let value = table.get(key)?.as_value()?;
    match field.kind {
        Kind::Float { .. } => value
            .as_float()
            .or_else(|| value.as_integer().map(|int| int as f64))
            .map(FieldValue::Float),
        Kind::Int { .. } => value.as_integer().map(FieldValue::Int),
        Kind::Bool => value.as_bool().map(FieldValue::Bool),
    }
}

fn write(doc: &mut DocumentMut, field: &Field, value: FieldValue) {
    let Some((key, tables)) = field.path.split_last() else {
        return;
    };
    let mut table: &mut Table = doc.as_table_mut();
    for name in tables {
        let entry = table.entry(name).or_insert_with(|| {
            let mut new = Table::new();
            // `[ramps.vehicle]` rather than an empty `[ramps]` header.
            new.set_implicit(true);
            Item::Table(new)
        });
        let Some(next) = entry.as_table_mut() else {
            return;
        };
        table = next;
    }
    let mut new = match value {
        FieldValue::Float(value) => toml_edit::value(value),
        FieldValue::Int(value) => toml_edit::value(value),
        FieldValue::Bool(value) => toml_edit::value(value),
    };
    match table.get_mut(key) {
        // Replace the value in place: the key keeps the comment lines above
        // it, and the value keeps its spacing and trailing `# comment`.
        Some(existing) => {
            if let (Some(old), Some(fresh)) = (existing.as_value(), new.as_value_mut()) {
                *fresh.decor_mut() = old.decor().clone();
            }
            *existing = new;
        }
        None => {
            table.insert(key, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(label: &str) -> &'static Field {
        FIELDS.iter().find(|field| field.label == label).unwrap()
    }

    const SENSITIVITY: &str = "Sensitivity";

    #[test]
    fn values_come_from_the_file_or_the_defaults() {
        let tuner = Tuner::new("[aim]\nsensitivity = 0.3\n").unwrap();

        assert_eq!(tuner.value(field(SENSITIVITY)), FieldValue::Float(0.3));
        assert_eq!(tuner.value(field("Smoothing")), FieldValue::Float(0.5));
        assert!(!tuner.is_default(field(SENSITIVITY)));
        assert!(tuner.is_default(field("Smoothing")));
    }

    #[test]
    fn adjusting_steps_rounds_and_keeps_comments() {
        let mut tuner =
            Tuner::new("# my aim\n[aim]\n# Stick deflection.\nsensitivity = 0.3 # tuned for GTA\n")
                .unwrap();

        tuner.adjust(field(SENSITIVITY), 5).unwrap();

        assert_eq!(tuner.display(field(SENSITIVITY)), "0.35");
        assert_eq!(
            tuner.text(),
            "# my aim\n[aim]\n# Stick deflection.\nsensitivity = 0.35 # tuned for GTA\n"
        );
    }

    #[test]
    fn values_are_clamped_to_their_range() {
        let mut tuner = Tuner::new("").unwrap();

        tuner.adjust(field("Update interval (ms)"), -100).unwrap();

        assert_eq!(
            tuner.value(field("Update interval (ms)")),
            FieldValue::Int(1)
        );
    }

    #[test]
    fn missing_values_are_added_under_their_table() {
        let mut tuner = Tuner::new("[layers.vehicle]\nKEY_W = \"r2\"\n").unwrap();

        tuner.adjust(field("Steering build-up (ms)"), 3).unwrap();

        assert!(
            tuner.text().contains("[ramps.vehicle]\nsteer_rise_ms = 30"),
            "{}",
            tuner.text()
        );
        assert!(!tuner.text().contains("[ramps]\n"));
    }

    #[test]
    fn invalid_changes_are_refused_and_reverted() {
        // The ramp table names a layer this file does not define.
        let mut tuner = Tuner::new("").unwrap();
        let text = tuner.text();

        let error = tuner
            .adjust(field("Steering build-up (ms)"), 1)
            .unwrap_err();

        assert!(error.contains("vehicle"), "{error}");
        assert_eq!(tuner.text(), text);
    }

    #[test]
    fn booleans_toggle_and_reset_restores_the_default() {
        let mut tuner = Tuner::new("[aim]\nsensitivity = 0.9\n").unwrap();

        tuner.adjust(field("Invert Y"), 1).unwrap();
        tuner.reset(field(SENSITIVITY)).unwrap();

        assert_eq!(tuner.value(field("Invert Y")), FieldValue::Bool(true));
        assert_eq!(tuner.value(field(SENSITIVITY)), FieldValue::Float(0.15));
    }

    #[test]
    fn every_field_reads_from_the_default_config() {
        let tuner = Tuner::new(DEFAULT_CONFIG).unwrap();

        for field in FIELDS {
            assert!(
                read(&tuner.doc, field).is_some(),
                "{} missing from defaults",
                field.label
            );
        }
    }
}

use crate::hash::HashMap;
use serde::{Deserialize, Serialize};

use crate::control_path::ActionId;
use crate::interaction::InteractionDescriptor;
use crate::processor::Processor;
use crate::types::{ActionPhase, ActionType, CustomValueSchema, InputValue, InputValueKind, custom_value_type_id};

#[derive(Debug, Clone)]
pub struct ActionDef {
    pub name: String,
    pub key: String,
    pub action_type: ActionType,
    pub value_type: InputValueKind,
    pub action_id: ActionId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BindingSource {
    Simple {
        path: String,
    },
    /// A role such as `Submit`, bound on each device to the control its
    /// layout gives the role, or the control its provider moves it to.
    Usage {
        usage: String,
    },
    Composite(CompositeBinding),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CompositeBinding {
    TwoKey {
        negative: String,
        positive: String,
    },
    Directions {
        up: String,
        down: String,
        left: String,
        right: String,
    },
    OneModifier {
        modifier: String,
        binding: String,
    },
    TwoModifier {
        modifier1: String,
        modifier2: String,
        binding: String,
    },
}

impl BindingSource {
    fn modifier_count(&self) -> usize {
        match self {
            BindingSource::Composite(CompositeBinding::TwoModifier { .. }) => 2,
            BindingSource::Composite(CompositeBinding::OneModifier { .. }) => 1,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub id: Option<String>,
    pub source: BindingSource,
    pub scheme: String,
    pub processors: Vec<Processor>,
    pub interaction: Option<InteractionDescriptor>,
}

#[derive(Debug, Clone)]
pub struct ActionMap {
    pub name: String,
    pub key: String,
    pub map_id: crate::MapId,
    pub default: bool,
    pub actions: HashMap<String, ActionDef>,
    pub bindings: HashMap<ActionId, Vec<Binding>>,
}

impl ActionMap {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            key: name.clone(),
            map_id: crate::MapId::from_key(&name),
            name,
            default: false,
            actions: HashMap::default(),
            bindings: HashMap::default(),
        }
    }
}

/// A set of devices the game can be played with, known by its name.
#[derive(Debug, Clone, Default)]
pub struct ControlScheme {
    pub name: String,
    pub(crate) requires: Vec<String>,
    pub(crate) default: bool,
}

impl ControlScheme {
    /// No scheme: the one with an empty name.
    pub const NONE: Self = Self {
        name: String::new(),
        requires: Vec::new(),
        default: false,
    };

    /// The scheme an event names, without what it requires.
    pub(crate) fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::NONE
        }
    }

    /// Whether a device of `layout` is one this scheme requires: a layout
    /// fills a required one it is or extends.
    pub(crate) fn takes(&self, layouts: &crate::layout::LayoutTable, layout: &str) -> bool {
        self.requires.iter().any(|required| layouts.is(layout, required))
    }

    /// Whether every layout this scheme requires has a device in `devices`.
    pub(crate) fn is_connected(
        &self,
        layouts: &crate::layout::LayoutTable,
        devices: &[(crate::InputDeviceId, std::borrow::Cow<'static, str>)],
    ) -> bool {
        self.requires
            .iter()
            .all(|required| devices.iter().any(|(_, layout)| layouts.is(layout, required)))
    }
}

impl PartialEq for ControlScheme {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for ControlScheme {}

impl std::hash::Hash for ControlScheme {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

#[derive(Debug, Clone)]
pub struct ActionMapSet {
    pub maps: HashMap<String, ActionMap>,
    pub schemes: Vec<ControlScheme>,
    pub value_schemas: HashMap<u64, CustomValueSchema>,
}

impl ActionMapSet {
    pub fn new() -> Self {
        Self {
            maps: HashMap::default(),
            schemes: Vec::new(),
            value_schemas: HashMap::default(),
        }
    }

    pub fn active_action_ids(&self, active_maps: &[&str]) -> Vec<ActionId> {
        let mut ids = Vec::new();
        self.active_action_ids_into(active_maps, &mut ids);
        ids
    }

    pub fn active_action_ids_into(&self, active_maps: &[&str], ids: &mut Vec<ActionId>) {
        ids.clear();
        for map_name in active_maps {
            if let Some(map) = self.maps.get(*map_name) {
                for action_def in map.actions.values() {
                    ids.push(action_def.action_id);
                }
            }
        }
    }

    pub(crate) fn active_action_ids_for_map_names_into(&self, active_maps: &[String], ids: &mut Vec<ActionId>) {
        ids.clear();
        for map_name in active_maps {
            if let Some(map) = self.maps.get(map_name.as_str()) {
                for action_def in map.actions.values() {
                    ids.push(action_def.action_id);
                }
            }
        }
    }

    pub fn custom_value_schema(&self, type_id: u64) -> Option<&CustomValueSchema> {
        self.value_schemas.get(&type_id)
    }

    pub fn action_value_type(&self, action_id: ActionId) -> Option<&InputValueKind> {
        for map in self.maps.values() {
            for action in map.actions.values() {
                if action.action_id == action_id {
                    return Some(&action.value_type);
                }
            }
        }
        None
    }

    pub fn custom_value_schema_hash(&self, type_id: u64) -> u64 {
        self.custom_value_schema(type_id)
            .map(|schema| schema.schema_hash)
            .unwrap_or(0)
    }

    pub fn action_value_schema_hash(&self, action_id: ActionId) -> u64 {
        self.action_value_type(action_id)
            .map(|value_type| self.value_type_schema_hash(value_type))
            .unwrap_or(0)
    }

    pub fn value_type_schema_hash(&self, value_type: &InputValueKind) -> u64 {
        match value_type {
            InputValueKind::Custom(name) => self.custom_value_schema_hash(custom_value_type_id(name)),
            _ => 0,
        }
    }

    pub fn validate_custom_payload(&self, type_id: u64, schema_hash: u64, bytes: &[u8]) -> bool {
        self.custom_value_schema(type_id)
            .is_some_and(|schema| schema.schema_hash == schema_hash && bytes.len() == schema.payload_size as usize)
    }

    pub fn validate_action_value(&self, expected_type: &InputValueKind, value: &InputValue) -> bool {
        match value {
            InputValue::None => true,
            InputValue::Custom {
                type_id,
                schema_hash,
                actuated: _,
                actuation_amount: _,
                bytes,
            } => {
                if !self.validate_custom_payload(*type_id, *schema_hash, bytes) {
                    return false;
                }
                match expected_type {
                    InputValueKind::None => true,
                    InputValueKind::Custom(name) => *type_id == custom_value_type_id(name),
                    _ => false,
                }
            }
            _ => !matches!(expected_type, InputValueKind::Custom(_)),
        }
    }

    pub fn normalize_action_value(&self, value: InputValue) -> InputValue {
        match value {
            InputValue::Custom {
                type_id,
                schema_hash,
                actuated,
                actuation_amount,
                bytes,
            } => {
                let Some(schema) = self.custom_value_schema(type_id) else {
                    return InputValue::Custom {
                        type_id,
                        schema_hash,
                        actuated,
                        actuation_amount,
                        bytes,
                    };
                };
                if schema.schema_hash != schema_hash || bytes.len() != schema.payload_size as usize {
                    return InputValue::Custom {
                        type_id,
                        schema_hash,
                        actuated,
                        actuation_amount,
                        bytes,
                    };
                }
                schema.value(bytes)
            }
            other => other,
        }
    }
}

impl Default for ActionMapSet {
    fn default() -> Self {
        Self::new()
    }
}

mod cancel;
mod resolve;
pub(crate) use cancel::cancel_inactive_bindings;
pub(crate) use resolve::neutral_value;
pub use resolve::resolve_bindings;
pub(crate) use resolve::resolve_bindings_for_maps;

mod blocking;
pub(crate) use blocking::{MapResolution, context_maps, ui_keyboard_arbitration};
pub(crate) mod source;

mod held;
pub(crate) use held::{HeldButtons, ReadableActions};

mod control;

#[cfg(test)]
use crate::raw_control::resolve_control_value;
#[cfg(test)]
use control::resolve_composite;

#[cfg(test)]
#[path = "tests/mapping/mod.rs"]
mod tests;

mod identity;

pub(crate) mod candidates;

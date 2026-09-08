use crate::hash::HashMap;
use serde::{Deserialize, Serialize};

use crate::accessibility::AccessibilityState;
use crate::control_path::{ActionId, ControlId, ControlPathInterner};
use crate::intent_log::{ActionIntent, IntentLog};
use crate::interaction::{Interaction, InteractionDescriptor};
use crate::plugin::ActionEvent;
use crate::processor::{apply_chain, Processor};
use crate::raw::RawDeviceState;
use crate::types::{
    custom_value_type_id, ActionPhase, ActionType, ActionValue, ActionValueType, CustomValueSchema,
};

#[derive(Debug, Clone)]
pub struct ActionDef {
    pub name: String,
    pub action_type: ActionType,
    pub value_type: ActionValueType,
    pub action_id: ActionId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BindingSource {
    Simple { path: String },
    Composite(CompositeBinding),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CompositeBinding {
    Wasd,
    ArrowKeys,
    DpadButtons,
    TwoKey {
        negative: String,
        positive: String,
    },
    Custom {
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
    pub source: BindingSource,
    pub scheme: String,
    pub processors: Vec<Processor>,
    pub interaction: Option<InteractionDescriptor>,
}

#[derive(Debug, Clone)]
pub struct ActionMap {
    pub name: String,
    pub actions: HashMap<String, ActionDef>,
    pub bindings: HashMap<ActionId, Vec<Binding>>,
}

impl ActionMap {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            actions: HashMap::default(),
            bindings: HashMap::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ControlScheme {
    pub name: String,
    pub devices: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ActionMapSet {
    pub maps: HashMap<String, ActionMap>,
    pub schemes: Vec<ControlScheme>,
    pub active_scheme: Option<String>,
    pub value_schemas: HashMap<u64, CustomValueSchema>,
}

impl ActionMapSet {
    pub fn new() -> Self {
        Self {
            maps: HashMap::default(),
            schemes: Vec::new(),
            active_scheme: None,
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

    pub(crate) fn active_action_ids_for_map_names_into(
        &self,
        active_maps: &[String],
        ids: &mut Vec<ActionId>,
    ) {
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

    pub fn action_value_type(&self, action_id: ActionId) -> Option<&ActionValueType> {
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

    pub fn value_type_schema_hash(&self, value_type: &ActionValueType) -> u64 {
        match value_type {
            ActionValueType::Custom(name) => {
                self.custom_value_schema_hash(custom_value_type_id(name))
            }
            _ => 0,
        }
    }

    pub fn validate_custom_payload(&self, type_id: u64, schema_hash: u64, bytes: &[u8]) -> bool {
        self.custom_value_schema(type_id).is_some_and(|schema| {
            schema.schema_hash == schema_hash && bytes.len() == schema.payload_size as usize
        })
    }

    pub fn validate_action_value(
        &self,
        expected_type: &ActionValueType,
        value: &ActionValue,
    ) -> bool {
        match value {
            ActionValue::None => true,
            ActionValue::Custom {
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
                    ActionValueType::None => true,
                    ActionValueType::Custom(name) => *type_id == custom_value_type_id(name),
                    _ => false,
                }
            }
            _ => !matches!(expected_type, ActionValueType::Custom(_)),
        }
    }

    pub fn normalize_action_value(&self, value: ActionValue) -> ActionValue {
        match value {
            ActionValue::Custom {
                type_id,
                schema_hash,
                actuated,
                actuation_amount,
                bytes,
            } => {
                let Some(schema) = self.custom_value_schema(type_id) else {
                    return ActionValue::Custom {
                        type_id,
                        schema_hash,
                        actuated,
                        actuation_amount,
                        bytes,
                    };
                };
                if schema.schema_hash != schema_hash || bytes.len() != schema.payload_size as usize
                {
                    return ActionValue::Custom {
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

#[allow(clippy::too_many_arguments)]
pub fn resolve_bindings(
    action_maps: &ActionMapSet,
    active_map_names: &[&str],
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    prev_values: &mut HashMap<ActionId, ActionValue>,
    pending_action_events: &mut Vec<ActionEvent>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    dt: f64,
) {
    resolve_bindings_impl(
        action_maps,
        active_map_names.iter().copied(),
        raw_state,
        interner,
        intent_log,
        accessibility,
        current_time,
        current_frame,
        prev_values,
        pending_action_events,
        interaction_states,
        dt,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_bindings_for_map_names(
    action_maps: &ActionMapSet,
    active_map_names: &[String],
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    prev_values: &mut HashMap<ActionId, ActionValue>,
    pending_action_events: &mut Vec<ActionEvent>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    dt: f64,
    transitions_only: bool,
) {
    resolve_bindings_impl(
        action_maps,
        active_map_names.iter().map(String::as_str),
        raw_state,
        interner,
        intent_log,
        accessibility,
        current_time,
        current_frame,
        prev_values,
        pending_action_events,
        interaction_states,
        dt,
        transitions_only,
    );
}

#[allow(clippy::too_many_arguments)]
fn resolve_bindings_impl<'a>(
    action_maps: &ActionMapSet,
    active_map_names: impl IntoIterator<Item = &'a str>,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    prev_values: &mut HashMap<ActionId, ActionValue>,
    pending_action_events: &mut Vec<ActionEvent>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    dt: f64,
    transitions_only: bool,
) {
    let active_scheme = action_maps.active_scheme.as_deref().unwrap_or("");

    for map_name in active_map_names {
        let Some(map) = action_maps.maps.get(map_name) else {
            continue;
        };

        for action_def in map.actions.values() {
            let action_id = action_def.action_id;
            if transitions_only && action_def.action_type != ActionType::Button {
                continue;
            }

            let Some(binding_list) = map.bindings.get(&action_id) else {
                continue;
            };

            let mut matching_bindings: Vec<&Binding> = binding_list
                .iter()
                .filter(|b| b.scheme.is_empty() || b.scheme == active_scheme)
                .collect();

            matching_bindings
                .sort_by_key(|binding| std::cmp::Reverse(binding.source.modifier_count()));

            if matching_bindings.is_empty() {
                continue;
            }

            // PassThrough actions fire independently for every active binding.
            if action_def.action_type == ActionType::PassThrough {
                resolve_passthrough(
                    action_maps,
                    action_id,
                    &action_def.value_type,
                    &matching_bindings,
                    raw_state,
                    interner,
                    intent_log,
                    accessibility,
                    current_time,
                    current_frame,
                    pending_action_events,
                );
                continue;
            }

            let (mut processed, winning_interaction) = resolve_best_binding_with_interaction(
                action_maps,
                &matching_bindings,
                raw_state,
                interner,
            );
            processed = action_maps.normalize_action_value(processed);
            if !action_maps.validate_action_value(&action_def.value_type, &processed) {
                processed = ActionValue::None;
            }

            let previous = prev_values.get(&action_id).cloned().unwrap_or_default();
            if processed == previous
                && (transitions_only
                    || (action_def.action_type == ActionType::Button
                        && pending_action_events.iter().any(|event| {
                            event.action_id == action_id && event.frame == current_frame
                        })))
            {
                // Event samples only advance changed buttons. The final frame
                // sample must not turn a press already emitted this tick into
                // an extra held/interaction event.
                continue;
            }
            let now_active = is_active(&processed);

            // If the winning binding has an interaction, delegate phase logic to it.
            let phase = if let Some(descriptor) = winning_interaction {
                // Look up or create the interaction state for this action.
                let entry = interaction_states
                    .entry(action_id)
                    .or_insert_with(|| (descriptor.clone(), descriptor.create()));

                // If the descriptor changed (e.g. scheme switch), replace the instance.
                if entry.0 != *descriptor {
                    *entry = (descriptor.clone(), descriptor.create());
                }

                match entry
                    .1
                    .process(processed.clone(), now_active, current_time, dt)
                {
                    Some(phase) => phase,
                    None => {
                        prev_values.insert(action_id, processed);
                        continue;
                    }
                }
            } else {
                // No interaction — standard phase transition logic.
                let prev = prev_values.get(&action_id).cloned().unwrap_or_default();
                let was_active = is_active(&prev);

                let phase = match (was_active, now_active) {
                    (false, true) => ActionPhase::Started,
                    (true, true) => ActionPhase::Performed,
                    (true, false) => ActionPhase::Canceled,
                    (false, false) => ActionPhase::Waiting,
                };

                if phase == ActionPhase::Waiting {
                    prev_values.insert(action_id, processed);
                    continue;
                }

                phase
            };

            let intent = ActionIntent {
                action_id,
                phase,
                value: processed.clone(),
                timestamp: current_time,
                frame: current_frame,
                consumed: 0,
            };

            let transformed = accessibility.transform(intent, current_time);
            for t in &transformed {
                pending_action_events.push(ActionEvent {
                    action_id: t.action_id,
                    phase: t.phase,
                    value: t.value.clone(),
                    timestamp: t.timestamp,
                    frame: t.frame,
                });
            }
            for t in transformed {
                intent_log.push(t);
            }

            prev_values.insert(action_id, processed);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_passthrough(
    action_maps: &ActionMapSet,
    action_id: ActionId,
    value_type: &ActionValueType,
    bindings: &[&Binding],
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    pending_action_events: &mut Vec<ActionEvent>,
) {
    for binding in bindings {
        let raw_value = match &binding.source {
            BindingSource::Simple { path } => resolve_control_value(path, raw_state, interner),
            BindingSource::Composite(composite) => {
                resolve_composite(composite, raw_state, interner)
            }
        };

        let processed =
            action_maps.normalize_action_value(apply_chain(&binding.processors, raw_value));
        if !action_maps.validate_action_value(value_type, &processed) {
            continue;
        }
        let now_active = is_active(&processed);

        if !now_active {
            continue;
        }

        // Emit Performed directly (no Started/Canceled).
        let intent = ActionIntent {
            action_id,
            phase: ActionPhase::Performed,
            value: processed,
            timestamp: current_time,
            frame: current_frame,
            consumed: 0,
        };

        let transformed = accessibility.transform(intent, current_time);
        for t in &transformed {
            pending_action_events.push(ActionEvent {
                action_id: t.action_id,
                phase: t.phase,
                value: t.value.clone(),
                timestamp: t.timestamp,
                frame: t.frame,
            });
        }
        for t in transformed {
            intent_log.push(t);
        }
    }
}

fn resolve_best_binding_with_interaction<'a>(
    action_maps: &ActionMapSet,
    bindings: &[&'a Binding],
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> (ActionValue, Option<&'a InteractionDescriptor>) {
    for binding in bindings {
        let value = action_maps.normalize_action_value(match &binding.source {
            BindingSource::Simple { path } => resolve_control_value(path, raw_state, interner),
            BindingSource::Composite(composite) => {
                resolve_composite(composite, raw_state, interner)
            }
        });
        if is_active(&value) {
            return (
                apply_chain(&binding.processors, value),
                binding.interaction.as_ref(),
            );
        }
    }
    if let Some(first) = bindings.first() {
        let value = action_maps.normalize_action_value(match &first.source {
            BindingSource::Simple { path } => resolve_control_value(path, raw_state, interner),
            BindingSource::Composite(composite) => {
                resolve_composite(composite, raw_state, interner)
            }
        });
        (
            apply_chain(&first.processors, value),
            first.interaction.as_ref(),
        )
    } else {
        (ActionValue::default(), None)
    }
}

fn is_active(value: &ActionValue) -> bool {
    value.as_bool()
}

mod control;

use control::resolve_composite;
pub use control::resolve_control_value;

#[cfg(test)]
#[path = "tests/mapping/mod.rs"]
mod tests;

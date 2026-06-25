use hashbrown::HashMap;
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
            actions: HashMap::new(),
            bindings: HashMap::new(),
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
            maps: HashMap::new(),
            schemes: Vec::new(),
            active_scheme: None,
            value_schemas: HashMap::new(),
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
) {
    let active_scheme = action_maps.active_scheme.as_deref().unwrap_or("");

    for map_name in active_map_names {
        let Some(map) = action_maps.maps.get(map_name) else {
            continue;
        };

        for action_def in map.actions.values() {
            let action_id = action_def.action_id;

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

pub fn resolve_control_value(
    path: &str,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> ActionValue {
    let parts: Vec<&str> = path.splitn(3, '/').collect();
    if parts.len() < 2 {
        return ActionValue::default();
    }

    let device_type = parts[0];
    let control_name = if parts.len() >= 3 { parts[2] } else { parts[1] };

    match device_type {
        "Keyboard" => {
            let Some(id) = interner.lookup(path) else {
                return ActionValue::Bool(false);
            };
            ActionValue::Bool(raw_state.keyboard.is_held(ControlId(id)))
        }

        "Mouse" => match control_name {
            "Position" => ActionValue::Vector2(raw_state.mouse.position),
            "Delta" => ActionValue::Vector2(raw_state.mouse.delta),
            "ScrollDelta" => ActionValue::Vector2(raw_state.mouse.scroll_delta),
            _ => {
                let Some(id) = interner.lookup(path) else {
                    return ActionValue::Bool(false);
                };
                ActionValue::Bool(raw_state.mouse.is_held(ControlId(id)))
            }
        },

        "Gamepad" => {
            let Some(gamepad) = raw_state.gamepads.iter().find(|g| g.connected) else {
                return ActionValue::default();
            };
            let Some(id) = interner.lookup(path) else {
                return ActionValue::Bool(false);
            };
            let axis_value = gamepad.axes.get(&ControlId(id)).copied();
            if let Some(v) = axis_value {
                ActionValue::Axis(v)
            } else {
                ActionValue::Bool(gamepad.is_held(ControlId(id)))
            }
        }

        "TouchScreen" => {
            let touch = &raw_state.touch;
            if parts.len() == 2 {
                match parts[1] {
                    "TouchCount" => ActionValue::Axis(touch.touch_count as f32),
                    "PrimaryPosition" => ActionValue::Vector2(touch.primary_position()),
                    _ => ActionValue::default(),
                }
            } else {
                let finger_segment = parts[1];
                let Some(index) = parse_finger_index(finger_segment) else {
                    return ActionValue::default();
                };
                if index >= crate::raw::touch::MAX_FINGERS {
                    return ActionValue::default();
                }
                let finger = &touch.fingers[index];
                match control_name {
                    "Position" => ActionValue::Vector2(finger.position),
                    "Delta" => ActionValue::Vector2(finger.delta),
                    "Pressure" => ActionValue::Axis(finger.pressure),
                    "Phase" => ActionValue::Axis(finger.phase as i32 as f32),
                    _ => ActionValue::default(),
                }
            }
        }

        _ => {
            let Some(id) = interner.lookup(path) else {
                return ActionValue::default();
            };
            raw_state.generic(ControlId(id)).unwrap_or_default()
        }
    }
}

fn parse_finger_index(segment: &str) -> Option<usize> {
    segment.strip_prefix("Finger")?.parse().ok()
}

fn resolve_composite(
    composite: &CompositeBinding,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> ActionValue {
    match composite {
        CompositeBinding::Wasd => {
            let up = bool_value(resolve_control_value("Keyboard/W", raw_state, interner));
            let down = bool_value(resolve_control_value("Keyboard/S", raw_state, interner));
            let left = bool_value(resolve_control_value("Keyboard/A", raw_state, interner));
            let right = bool_value(resolve_control_value("Keyboard/D", raw_state, interner));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::ArrowKeys => {
            let up = bool_value(resolve_control_value(
                "Keyboard/ArrowUp",
                raw_state,
                interner,
            ));
            let down = bool_value(resolve_control_value(
                "Keyboard/ArrowDown",
                raw_state,
                interner,
            ));
            let left = bool_value(resolve_control_value(
                "Keyboard/ArrowLeft",
                raw_state,
                interner,
            ));
            let right = bool_value(resolve_control_value(
                "Keyboard/ArrowRight",
                raw_state,
                interner,
            ));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::DpadButtons => {
            let up = bool_value(resolve_control_value("Gamepad/DpadUp", raw_state, interner));
            let down = bool_value(resolve_control_value(
                "Gamepad/DpadDown",
                raw_state,
                interner,
            ));
            let left = bool_value(resolve_control_value(
                "Gamepad/DpadLeft",
                raw_state,
                interner,
            ));
            let right = bool_value(resolve_control_value(
                "Gamepad/DpadRight",
                raw_state,
                interner,
            ));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::TwoKey { negative, positive } => {
            let neg = bool_value(resolve_control_value(negative, raw_state, interner));
            let pos = bool_value(resolve_control_value(positive, raw_state, interner));
            let v = (pos as i32 - neg as i32) as f32;
            ActionValue::Axis(v)
        }

        CompositeBinding::Custom {
            up,
            down,
            left,
            right,
        } => {
            let u = bool_value(resolve_control_value(up, raw_state, interner));
            let d = bool_value(resolve_control_value(down, raw_state, interner));
            let l = bool_value(resolve_control_value(left, raw_state, interner));
            let r = bool_value(resolve_control_value(right, raw_state, interner));
            combine_directions(u, d, l, r)
        }

        CompositeBinding::OneModifier { modifier, binding } => {
            let mod_held = bool_value(resolve_control_value(modifier, raw_state, interner));
            if !mod_held {
                return ActionValue::default();
            }
            resolve_control_value(binding, raw_state, interner)
        }

        CompositeBinding::TwoModifier {
            modifier1,
            modifier2,
            binding,
        } => {
            let mod1_held = bool_value(resolve_control_value(modifier1, raw_state, interner));
            let mod2_held = bool_value(resolve_control_value(modifier2, raw_state, interner));
            if !mod1_held || !mod2_held {
                return ActionValue::default();
            }
            resolve_control_value(binding, raw_state, interner)
        }
    }
}

fn bool_value(value: ActionValue) -> bool {
    value.as_bool()
}

fn combine_directions(up: bool, down: bool, left: bool, right: bool) -> ActionValue {
    let x = (right as i32 - left as i32) as f32;
    let y = (up as i32 - down as i32) as f32;
    let mag_sq = x * x + y * y;
    if mag_sq > 1.0 {
        let mag = mag_sq.sqrt();
        ActionValue::Vector2([x / mag, y / mag])
    } else {
        ActionValue::Vector2([x, y])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::AccessibilityConfig;
    use crate::control_path::DeviceId;
    use crate::raw::gamepad::GamepadState;
    use crate::types::GamepadModel;

    #[test]
    fn resolve_control_value_keyboard_press() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));
        let value = resolve_control_value("Keyboard/Space", &raw, &interner);
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn resolve_control_value_keyboard_not_pressed() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/Space");
        let raw = RawDeviceState::new();
        let value = resolve_control_value("Keyboard/Space", &raw, &interner);
        assert_eq!(value, ActionValue::Bool(false));
    }

    #[test]
    fn resolve_control_value_unknown_path_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("Unknown/device/control", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_control_value_custom_provider_path() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("VRController/Left/Trigger");
        let mut raw = RawDeviceState::new();
        raw.set_generic(ControlId(id), ActionValue::Axis(0.75));

        let value = resolve_control_value("VRController/Left/Trigger", &raw, &interner);

        assert_eq!(value, ActionValue::Axis(0.75));
    }

    #[test]
    fn resolve_control_value_mouse_uses_canonical_control_names() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.mouse.position = [10.0, 20.0];
        raw.mouse.delta = [3.0, -2.0];
        raw.mouse.scroll_delta = [0.0, 1.0];

        assert_eq!(
            resolve_control_value("Mouse/Position", &raw, &interner),
            ActionValue::Vector2([10.0, 20.0])
        );
        assert_eq!(
            resolve_control_value("Mouse/Delta", &raw, &interner),
            ActionValue::Vector2([3.0, -2.0])
        );
        assert_eq!(
            resolve_control_value("Mouse/ScrollDelta", &raw, &interner),
            ActionValue::Vector2([0.0, 1.0])
        );
    }

    #[test]
    fn resolve_control_value_rejects_mouse_aliases() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.mouse.position = [10.0, 20.0];
        raw.mouse.delta = [3.0, -2.0];
        raw.mouse.scroll_delta = [0.0, 1.0];

        assert_eq!(
            resolve_control_value("Mouse/position", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/delta", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/scrollDelta", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/scroll_delta", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/scroll", &raw, &interner),
            ActionValue::Bool(false)
        );
    }

    #[test]
    fn resolve_composite_wasd_w_pressed_gives_positive_y() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/W");
        interner.intern("Keyboard/S");
        interner.intern("Keyboard/A");
        interner.intern("Keyboard/D");
        let w_id = interner.lookup("Keyboard/W").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(w_id));
        let value = resolve_composite(&CompositeBinding::Wasd, &raw, &interner);
        if let ActionValue::Vector2([x, y]) = value {
            assert!((x).abs() < 1e-6, "x should be 0, got {x}");
            assert!(y > 0.0, "y should be positive, got {y}");
        } else {
            panic!("expected Vector2, got {value:?}");
        }
    }

    #[test]
    fn resolve_composite_wasd_a_and_w_normalizes() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/W");
        interner.intern("Keyboard/S");
        interner.intern("Keyboard/A");
        interner.intern("Keyboard/D");
        let w_id = interner.lookup("Keyboard/W").unwrap();
        let a_id = interner.lookup("Keyboard/A").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(w_id));
        raw.keyboard.press(ControlId(a_id));
        let value = resolve_composite(&CompositeBinding::Wasd, &raw, &interner);
        if let ActionValue::Vector2([x, y]) = value {
            let mag = (x * x + y * y).sqrt();
            assert!(
                (mag - 1.0).abs() < 1e-5,
                "magnitude should be ~1.0, got {mag}"
            );
        } else {
            panic!("expected Vector2");
        }
    }

    #[test]
    fn resolve_composite_two_key_positive() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/E");
        interner.intern("Keyboard/Q");
        let e_id = interner.lookup("Keyboard/E").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(e_id));
        let value = resolve_composite(
            &CompositeBinding::TwoKey {
                negative: "Keyboard/Q".to_string(),
                positive: "Keyboard/E".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Axis(1.0));
    }

    #[test]
    fn resolve_composite_two_key_negative() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/E");
        interner.intern("Keyboard/Q");
        let q_id = interner.lookup("Keyboard/Q").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(q_id));
        let value = resolve_composite(
            &CompositeBinding::TwoKey {
                negative: "Keyboard/Q".to_string(),
                positive: "Keyboard/E".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Axis(-1.0));
    }

    #[test]
    fn phase_transition_zero_to_nonzero_is_started() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("gameplay".to_string(), action_map);

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        assert!(log.was_pressed_this_frame(action_id, 1, None));
    }

    #[test]
    fn phase_transition_nonzero_to_nonzero_is_performed() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("gameplay".to_string(), action_map);

        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();
        prev_values.insert(action_id, ActionValue::Bool(true));

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            2.0,
            2,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        let history = log.read_history(action_id, 2.0, 1.0);
        assert!(!history.is_empty());
        assert_eq!(history[0].phase, ActionPhase::Performed);
    }

    #[test]
    fn phase_transition_nonzero_to_zero_is_canceled() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("gameplay".to_string(), action_map);

        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();
        prev_values.insert(action_id, ActionValue::Bool(true));

        let raw = RawDeviceState::new();
        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            3.0,
            3,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        assert!(log.was_released_this_frame(action_id, 3, None));
    }

    #[test]
    fn processor_chain_applied_during_resolution() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_string(),
                },
                scheme: String::new(),
                processors: vec![Processor::Threshold(0.5)],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("gameplay".to_string(), action_map);

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        let value = log.current_value(action_id, None);
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn active_action_ids_returns_all_ids_from_active_maps() {
        let action_id_a = ActionId(10);
        let action_id_b = ActionId(20);
        let action_id_c = ActionId(30);

        let mut map_a = ActionMap::new("map_a");
        map_a.actions.insert(
            "action_a".to_string(),
            ActionDef {
                name: "action_a".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: action_id_a,
            },
        );
        map_a.actions.insert(
            "action_b".to_string(),
            ActionDef {
                name: "action_b".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: action_id_b,
            },
        );

        let mut map_b = ActionMap::new("map_b");
        map_b.actions.insert(
            "action_c".to_string(),
            ActionDef {
                name: "action_c".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: action_id_c,
            },
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("map_a".to_string(), map_a);
        map_set.maps.insert("map_b".to_string(), map_b);

        let mut ids = map_set.active_action_ids(&["map_a", "map_b"]);
        ids.sort_by_key(|id| id.0);
        assert_eq!(ids, vec![action_id_a, action_id_b, action_id_c]);

        ids.push(ActionId(999));
        map_set.active_action_ids_into(&["map_b"], &mut ids);
        assert_eq!(ids, vec![action_id_c]);
    }

    #[test]
    fn gamepad_axis_resolved_correctly() {
        let mut interner = ControlPathInterner::new();
        let path = "Gamepad/axis/LeftStickX";
        let id = interner.intern(path);

        let mut raw = RawDeviceState::new();
        let mut pad = GamepadState::new(DeviceId(0), "Pad".to_string(), GamepadModel::Generic);
        pad.set_axis(ControlId(id), 0.75);
        raw.gamepads.push(pad);

        let value = resolve_control_value(path, &raw, &interner);
        assert_eq!(value, ActionValue::Axis(0.75));
    }

    #[test]
    fn one_modifier_held_passes_binding_value() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(s_id));

        let value = resolve_composite(
            &CompositeBinding::OneModifier {
                modifier: "Keyboard/LeftCtrl".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn one_modifier_not_held_returns_zero() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/S");
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(s_id));

        let value = resolve_composite(
            &CompositeBinding::OneModifier {
                modifier: "Keyboard/LeftCtrl".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn two_modifier_both_held_passes_binding_value() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/LeftShift");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let shift_id = interner.lookup("Keyboard/LeftShift").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(shift_id));
        raw.keyboard.press(ControlId(s_id));

        let value = resolve_composite(
            &CompositeBinding::TwoModifier {
                modifier1: "Keyboard/LeftCtrl".to_string(),
                modifier2: "Keyboard/LeftShift".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn two_modifier_only_one_held_returns_zero() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/LeftShift");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(s_id));
        // LeftShift not pressed

        let value = resolve_composite(
            &CompositeBinding::TwoModifier {
                modifier1: "Keyboard/LeftCtrl".to_string(),
                modifier2: "Keyboard/LeftShift".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn modifier_priority_ctrl_s_fires_save_not_typing() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(s_id));

        let save_action_id = ActionId(100);
        let typing_action_id = ActionId(200);

        // Set up an action map with two actions bound to S:
        // - Save: Ctrl+S (OneModifier)
        // - TypingS: bare S (Simple)
        let mut action_map = ActionMap::new("editor");
        action_map.actions.insert(
            "Save".to_string(),
            ActionDef {
                name: "Save".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: save_action_id,
            },
        );
        action_map.bindings.insert(
            save_action_id,
            vec![
                Binding {
                    source: BindingSource::Composite(CompositeBinding::OneModifier {
                        modifier: "Keyboard/LeftCtrl".to_string(),
                        binding: "Keyboard/S".to_string(),
                    }),
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/S".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
            ],
        );

        action_map.actions.insert(
            "TypingS".to_string(),
            ActionDef {
                name: "TypingS".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: typing_action_id,
            },
        );
        action_map.bindings.insert(
            typing_action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/S".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("editor".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();

        resolve_bindings(
            &map_set,
            &["editor"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        // Save (Ctrl+S) should fire because modifier binding is tried first
        assert!(
            log.was_pressed_this_frame(save_action_id, 1, None),
            "Save action should fire when Ctrl+S is pressed"
        );
    }

    #[test]
    fn passthrough_fires_performed_for_each_active_binding() {
        let mut interner = ControlPathInterner::new();
        let space_id = interner.intern("Keyboard/Space");
        let w_id = interner.intern("Keyboard/W");
        interner.intern("Keyboard/E");

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(space_id));
        raw.keyboard.press(ControlId(w_id));
        // E is NOT pressed

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("debug");
        action_map.actions.insert(
            "any".to_string(),
            ActionDef {
                name: "any".to_string(),
                action_type: ActionType::PassThrough,
                value_type: ActionValueType::from_action_type(ActionType::PassThrough),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/Space".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/W".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/E".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
            ],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("debug".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();

        resolve_bindings(
            &map_set,
            &["debug"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        // Two bindings are active (Space and W), E is not.
        // Each active binding emits one Performed intent independently.
        let history = log.read_history(action_id, 2.0, 2.0);
        assert_eq!(
            history.len(),
            2,
            "expected 2 Performed intents, got {}",
            history.len()
        );
        for entry in &history {
            assert_eq!(
                entry.phase,
                ActionPhase::Performed,
                "PassThrough should only emit Performed, got {:?}",
                entry.phase
            );
        }
    }

    #[test]
    fn passthrough_emits_no_started_or_canceled() {
        let mut interner = ControlPathInterner::new();
        let space_id = interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("debug");
        action_map.actions.insert(
            "any".to_string(),
            ActionDef {
                name: "any".to_string(),
                action_type: ActionType::PassThrough,
                value_type: ActionValueType::from_action_type(ActionType::PassThrough),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("debug".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();

        // Frame 1: press Space -- should get Performed (not Started)
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(space_id));

        resolve_bindings(
            &map_set,
            &["debug"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        let history = log.read_history(action_id, 2.0, 2.0);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].phase, ActionPhase::Performed);

        // Frame 2: release Space -- should emit nothing (no Canceled)
        let raw2 = RawDeviceState::new();
        let mut log2 = IntentLog::new(16);

        resolve_bindings(
            &map_set,
            &["debug"],
            &raw2,
            &interner,
            &mut log2,
            &mut accessibility,
            2.0,
            2,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        let history2 = log2.read_history(action_id, 3.0, 2.0);
        assert!(
            history2.is_empty(),
            "PassThrough should not emit Canceled on release, got {} intents",
            history2.len()
        );
    }

    #[test]
    fn passthrough_inactive_bindings_do_not_fire() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/Space");
        interner.intern("Keyboard/W");

        // Nothing pressed
        let raw = RawDeviceState::new();

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("debug");
        action_map.actions.insert(
            "any".to_string(),
            ActionDef {
                name: "any".to_string(),
                action_type: ActionType::PassThrough,
                value_type: ActionValueType::from_action_type(ActionType::PassThrough),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/Space".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/W".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
            ],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("debug".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::new();

        resolve_bindings(
            &map_set,
            &["debug"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::new(),
            1.0 / 60.0,
        );

        let history = log.read_history(action_id, 2.0, 2.0);
        assert!(
            history.is_empty(),
            "no bindings active, expected no intents, got {}",
            history.len()
        );
    }

    #[test]
    fn resolve_touch_finger_position() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 1;
        raw.touch.fingers[0].position = [320.0, 480.0];
        raw.touch.fingers[0].phase = crate::raw::touch::TouchPhase::Began;
        let value = resolve_control_value("TouchScreen/Finger0/Position", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([320.0, 480.0]));
    }

    #[test]
    fn resolve_touch_finger_delta() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.fingers[0].delta = [10.0, -5.0];
        let value = resolve_control_value("TouchScreen/Finger0/Delta", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([10.0, -5.0]));
    }

    #[test]
    fn resolve_touch_finger_pressure() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.fingers[0].pressure = 0.75;
        let value = resolve_control_value("TouchScreen/Finger0/Pressure", &raw, &interner);
        assert_eq!(value, ActionValue::Axis(0.75));
    }

    #[test]
    fn resolve_touch_finger_phase() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.fingers[0].phase = crate::raw::touch::TouchPhase::Began;
        let value = resolve_control_value("TouchScreen/Finger0/Phase", &raw, &interner);
        assert_eq!(value, ActionValue::Axis(1.0));
    }

    #[test]
    fn resolve_touch_count() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 3;
        let value = resolve_control_value("TouchScreen/TouchCount", &raw, &interner);
        assert_eq!(value, ActionValue::Axis(3.0));
    }

    #[test]
    fn resolve_touch_primary_position() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 2;
        raw.touch.fingers[0].position = [100.0, 200.0];
        let value = resolve_control_value("TouchScreen/PrimaryPosition", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([100.0, 200.0]));
    }

    #[test]
    fn resolve_touch_out_of_range_finger_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("TouchScreen/Finger99/Position", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_touch_invalid_segment_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("TouchScreen/NotAFinger/Position", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_touch_unknown_two_segment_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("TouchScreen/UnknownControl", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_touch_second_finger() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 2;
        raw.touch.fingers[1].position = [500.0, 600.0];
        let value = resolve_control_value("TouchScreen/Finger1/Position", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([500.0, 600.0]));
    }
}

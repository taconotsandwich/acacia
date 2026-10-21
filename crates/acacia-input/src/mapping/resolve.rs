use super::control::resolve_composite;
use super::*;
use crate::accessibility::AccessibilityState;
use crate::control_path::ControlPathInterner;
use crate::intent_log::{ActionIntent, IntentLog};
use crate::interaction::Interaction;
use crate::plugin::ActionEvent;
use crate::processor::apply_chain;
use crate::raw::RawDeviceState;

fn record_intent(intent: ActionIntent, intent_log: &mut IntentLog, events: &mut Vec<ActionEvent>) {
    events.push(ActionEvent {
        action_id: intent.action_id,
        phase: intent.phase,
        value: intent.value.clone(),
        timestamp: intent.timestamp,
        frame: intent.frame,
    });
    intent_log.push(intent);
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

            let mode = accessibility.get_mode(action_id);
            let (phase, perform_on_start) = if let Some(descriptor) = winning_interaction {
                let entry = interaction_states
                    .entry(action_id)
                    .or_insert_with(|| (descriptor.clone(), descriptor.create()));
                if entry.0 != *descriptor {
                    *entry = (descriptor.clone(), descriptor.create());
                }
                (
                    entry
                        .1
                        .process(processed.clone(), now_active, current_time, dt),
                    false,
                )
            } else {
                match (is_active(&previous), now_active) {
                    (false, true) => (Some(ActionPhase::Started), true),
                    (true, false) => (Some(ActionPhase::Canceled), false),
                    (true, true) if mode == crate::types::AccessibilityMode::AutoRepeat => {
                        (Some(ActionPhase::Performed), false)
                    }
                    _ => (None, false),
                }
            };

            if let Some(phase) = phase {
                let intent = ActionIntent {
                    action_id,
                    phase,
                    value: processed.clone(),
                    timestamp: current_time,
                    frame: current_frame,
                    consumed: 0,
                };
                for transformed in accessibility.transform(intent, current_time) {
                    let performed = (perform_on_start && transformed.phase == ActionPhase::Started)
                        .then(|| ActionIntent {
                            phase: ActionPhase::Performed,
                            ..transformed.clone()
                        });
                    record_intent(transformed, intent_log, pending_action_events);
                    if let Some(performed) = performed {
                        record_intent(performed, intent_log, pending_action_events);
                    }
                }
            }
            let (live_value, actuated) = match mode {
                crate::types::AccessibilityMode::HoldToTap => (neutral_value(&processed), false),
                crate::types::AccessibilityMode::Toggle
                | crate::types::AccessibilityMode::TapToHold => {
                    let toggled = accessibility
                        .toggle_state
                        .get(&action_id)
                        .copied()
                        .unwrap_or(false);
                    let value = if !toggled {
                        neutral_value(&processed)
                    } else if now_active {
                        processed.clone()
                    } else {
                        intent_log.current_value(action_id, None)
                    };
                    (value, toggled)
                }
                _ => (processed.clone(), now_active),
            };
            intent_log.set_current_value(action_id, live_value, actuated, current_frame);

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
        for intent in transformed {
            record_intent(intent, intent_log, pending_action_events);
        }
    }
}

fn resolve_best_binding_with_interaction<'a>(
    action_maps: &ActionMapSet,
    bindings: &[&'a Binding],
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> (ActionValue, Option<&'a InteractionDescriptor>) {
    let mut best: Option<(ActionValue, Option<&InteractionDescriptor>)> = None;
    for binding in bindings {
        let raw = match &binding.source {
            BindingSource::Simple { path } => resolve_control_value(path, raw_state, interner),
            BindingSource::Composite(composite) => {
                resolve_composite(composite, raw_state, interner)
            }
        };
        let processed = action_maps.normalize_action_value(apply_chain(
            &binding.processors,
            action_maps.normalize_action_value(raw),
        ));
        let replace = best.as_ref().is_none_or(|(value, _)| {
            (is_active(&processed) && !is_active(value))
                || (is_active(&processed) == is_active(value)
                    && processed.as_f32().abs() > value.as_f32().abs())
        });
        if replace {
            best = Some((processed, binding.interaction.as_ref()));
        }
    }
    best.unwrap_or_default()
}

fn is_active(value: &ActionValue) -> bool {
    value.as_bool()
}

fn neutral_value(value: &ActionValue) -> ActionValue {
    match value {
        ActionValue::None => ActionValue::None,
        ActionValue::Bool(_) => ActionValue::Bool(false),
        ActionValue::Axis(_) => ActionValue::Axis(0.0),
        ActionValue::Vector2(_) => ActionValue::Vector2([0.0; 2]),
        ActionValue::Vector3(_) => ActionValue::Vector3([0.0; 3]),
        ActionValue::Quaternion(_) => ActionValue::Quaternion([0.0, 0.0, 0.0, 1.0]),
        ActionValue::Pose { .. } => ActionValue::Pose {
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        },
        ActionValue::Custom {
            type_id,
            schema_hash,
            bytes,
            ..
        } => ActionValue::Custom {
            type_id: *type_id,
            schema_hash: *schema_hash,
            actuated: false,
            actuation_amount: 0.0,
            bytes: vec![0; bytes.len()],
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cancel_inactive_bindings(
    action_maps: &ActionMapSet,
    active_maps: &[String],
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    prev_values: &mut HashMap<ActionId, ActionValue>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    events: &mut Vec<ActionEvent>,
    time: f64,
    frame: u64,
) {
    let mut active = Vec::new();
    action_maps.active_action_ids_for_map_names_into(active_maps, &mut active);
    let mut tracked: Vec<_> = prev_values.keys().copied().collect();
    for id in intent_log.actuated_action_ids() {
        if !tracked.contains(&id) {
            tracked.push(id);
        }
    }
    let inactive: Vec<_> = tracked
        .into_iter()
        .filter(|id| !active.contains(id))
        .collect();
    for action_id in inactive {
        let previous = prev_values
            .remove(&action_id)
            .unwrap_or_else(|| intent_log.current_value(action_id, None));
        let value = neutral_value(&previous);
        if intent_log.is_pressed(action_id, None) {
            record_intent(
                ActionIntent {
                    action_id,
                    phase: ActionPhase::Canceled,
                    value: value.clone(),
                    timestamp: time,
                    frame,
                    consumed: 0,
                },
                intent_log,
                events,
            );
        }
        intent_log.set_current_value(action_id, value, false, frame);
        interaction_states.remove(&action_id);
        accessibility.toggle_state.remove(&action_id);
        accessibility.auto_repeat_timers.remove(&action_id);
    }
}

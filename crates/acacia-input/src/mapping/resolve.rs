use super::blocking::MapResolution;
use super::cancel::cancel_action;
use super::candidates::{BindingInput, ControlValues, DeviceView};
use super::held::HeldButtons;
use super::source::{binding_value, capture_source, evaluate_sources};
use super::*;
use crate::accessibility::AccessibilityState;
use crate::control_path::ControlPathInterner;
use crate::hash::HashSet;
use crate::intent_log::{InputIntent, IntentLog};
use crate::interaction::Interaction;
use crate::plugin::ActionPhaseEvent;
use crate::raw::RawDeviceState;
use acacia_core::{Quaternion, Vector2, Vector3};

pub(super) fn record_intent(
    mut intent: InputIntent,
    device: Option<crate::InputDeviceId>,
    intent_log: &mut IntentLog,
    events: &mut Vec<ActionPhaseEvent>,
) {
    events.push(ActionPhaseEvent {
        device,
        order: intent_log.sample_order(),
        action_id: intent.action_id,
        phase: intent.phase,
        value: intent.value.clone(),
        timestamp: intent.timestamp,
        frame: intent.frame,
    });
    intent.device_id = device;
    intent_log.push(intent);
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_bindings(
    action_maps: &ActionMapSet,
    active_scheme: Option<&str>,
    active_map_names: &[&str],
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    prev_values: &mut HashMap<ActionId, InputValue>,
    pending_action_events: &mut Vec<ActionPhaseEvent>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    dt: f64,
) {
    let blocked = HashSet::default();
    resolve_bindings_impl(
        action_maps,
        active_scheme,
        active_map_names.iter().map(|name| (*name, &blocked, false, false)),
        None,
        &HashMap::default(),
        &mut HeldButtons::default(),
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
pub(crate) fn resolve_bindings_for_maps(
    action_maps: &ActionMapSet,
    active_scheme: Option<&str>,
    device_views: &[DeviceView<'_>],
    maps: &[MapResolution],
    provided: &HashMap<ActionId, crate::users::ProvidedAction>,
    held: &mut HeldButtons,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    prev_values: &mut HashMap<ActionId, InputValue>,
    pending_action_events: &mut Vec<ActionPhaseEvent>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    dt: f64,
    transitions_only: bool,
) {
    resolve_bindings_impl(
        action_maps,
        active_scheme,
        maps.iter().map(|map| {
            (
                map.name.as_str(),
                &map.blocked_controls,
                map.blocks_keyboard,
                map.block_text_edit_keys,
            )
        }),
        Some(device_views),
        provided,
        held,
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
    active_scheme: Option<&str>,
    active_map_names: impl IntoIterator<Item = (&'a str, &'a HashSet<String>, bool, bool)> + Clone,
    device_views: Option<&[DeviceView<'_>]>,
    provided: &HashMap<ActionId, crate::users::ProvidedAction>,
    held: &mut HeldButtons,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    prev_values: &mut HashMap<ActionId, InputValue>,
    pending_action_events: &mut Vec<ActionPhaseEvent>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    dt: f64,
    transitions_only: bool,
) {
    let scheme = active_scheme.unwrap_or("");

    // Actions whose bindings read other actions (chords and combos) resolve
    // in a second pass, after every action they could read.
    for reads_actions in [false, true] {
        for (map_name, blocked_controls, blocks_keyboard, block_text_edit_keys) in active_map_names.clone() {
            let base_controls = ControlValues {
                raw_state,
                devices: device_views,
                interner,
                blocked: blocked_controls,
                blocks_keyboard,
                block_text_edit_keys,
                allow_arrow_keys: false,
            };
            let Some(map) = action_maps.maps.get(map_name) else {
                continue;
            };

            for action_def in map
                .actions
                .values()
                .filter(|action| binding_reads_actions(map, action.action_id) == reads_actions)
            {
                let controls = ControlValues {
                    allow_arrow_keys: action_def.key == "UI/Navigate",
                    ..base_controls
                };
                let action_id = action_def.action_id;
                if transitions_only && !matches!(action_def.action_type, ActionType::Button | ActionType::PassThrough) {
                    continue;
                }

                // An action-mode provider's value competes with the bindings,
                // as one more binding would.
                let provided = provided
                    .get(&action_id)
                    .map(|provided| &provided.value)
                    .filter(|value| !held.masks_provided(action_id, value));
                let Some(binding_list) = map
                    .bindings
                    .get(&action_id)
                    .map(Vec::as_slice)
                    .or(provided.map(|_| &[][..]))
                else {
                    continue;
                };

                let mut matching_bindings: Vec<&Binding> = binding_list
                    .iter()
                    .filter(|b| b.scheme.is_empty() || b.scheme == scheme)
                    .collect();

                matching_bindings.sort_by_key(|binding| std::cmp::Reverse(binding.source.modifier_count()));

                matching_bindings.retain(|binding| !controls.unavailable(&binding.source));
                if matching_bindings.is_empty() && provided.is_none() {
                    cancel_action(
                        action_id,
                        intent_log,
                        accessibility,
                        prev_values,
                        interaction_states,
                        pending_action_events,
                        current_time,
                        current_frame,
                    );
                    continue;
                }

                let (mut processed, mut winning_binding) = resolve_best_binding_with_interaction(
                    action_maps,
                    action_id,
                    binding_list,
                    &matching_bindings,
                    held,
                    &controls,
                    dt,
                );
                if let Some(value) = provided
                    && (winning_binding.is_none() || preferred_value(value, &processed))
                {
                    processed = value.clone();
                    winning_binding = None;
                }
                if processed.as_bool() {
                    intent_log.set_sample_delta(
                        action_id,
                        winning_binding
                            .as_ref()
                            .is_some_and(|(binding, _)| crate::fixed::binding_is_delta(binding)),
                    );
                }
                processed = action_maps.normalize_action_value(processed);
                if !action_maps.validate_action_value(&action_def.value_type, &processed) {
                    processed = InputValue::None;
                }
                if let Some((binding, _)) = &winning_binding
                    && let Some(interaction) = &binding.interaction
                    && !interaction.admits_press(action_id, intent_log, current_time)
                {
                    processed = InputValue::None;
                }

                let now_active = is_active(&processed);
                let sources = intent_log.binding_samples(action_id);
                let source_value = evaluate_sources(action_maps, active_scheme, binding_list, &sources, &controls);
                let mode = accessibility.get_mode(action_id);
                let stateful = interaction_states.contains_key(&action_id)
                    || matches!(
                        mode,
                        crate::types::AccessibilityMode::Toggle | crate::types::AccessibilityMode::TapToHold
                    );
                if source_value.changed
                    && !is_active(&source_value.value)
                    && (intent_log.is_pressed(action_id) || interaction_states.contains_key(&action_id))
                    && (!now_active || stateful)
                {
                    cancel_action(
                        action_id,
                        intent_log,
                        accessibility,
                        prev_values,
                        interaction_states,
                        pending_action_events,
                        current_time,
                        current_frame,
                    );
                    if !now_active {
                        continue;
                    }
                } else if source_value.changed
                    && !now_active
                    && action_def.action_type == ActionType::PassThrough
                    && intent_log.is_pressed(action_id)
                {
                    intent_log.set_current_value(action_id, source_value.value.clone(), true);
                }

                if now_active {
                    intent_log.set_action_device(
                        action_id,
                        winning_binding
                            .as_ref()
                            .and_then(|(_, input)| input.source_device(&controls, true)),
                    );
                }

                // PassThrough actions fire independently for every active binding.
                if action_def.action_type == ActionType::PassThrough {
                    resolve_passthrough(
                        action_maps,
                        active_scheme,
                        action_id,
                        &action_def.value_type,
                        &matching_bindings,
                        provided,
                        binding_list,
                        &controls,
                        intent_log,
                        accessibility,
                        current_time,
                        current_frame,
                        pending_action_events,
                        dt,
                    );
                    continue;
                }

                let previous = prev_values.get(&action_id).cloned().unwrap_or_default();
                if processed == previous
                    && (transitions_only
                        || (action_def.action_type == ActionType::Button
                            && pending_action_events
                                .iter()
                                .any(|event| event.action_id == action_id && event.frame == current_frame)))
                {
                    // Event samples only advance changed buttons. The final frame
                    // sample must not turn a press already emitted this tick into
                    // an extra held/interaction event.
                    continue;
                }
                let winning_interaction = winning_binding
                    .as_ref()
                    .and_then(|(binding, _)| binding.interaction.as_ref());
                let (phase, perform_on_start) = if let Some(descriptor) = winning_interaction {
                    let entry = interaction_states
                        .entry(action_id)
                        .or_insert_with(|| (descriptor.clone(), descriptor.create()));
                    if entry.0 != *descriptor {
                        *entry = (descriptor.clone(), descriptor.create());
                    }
                    (
                        entry.1.process(
                            processed.clone(),
                            now_active,
                            current_time,
                            if transitions_only { 0.0 } else { dt },
                        ),
                        descriptor.performs_on_start(),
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
                    let intent = InputIntent {
                        action_id,
                        phase,
                        value: processed.clone(),
                        timestamp: current_time,
                        frame: current_frame,
                        ..Default::default()
                    };
                    for transformed in accessibility.transform(intent, current_time) {
                        let performed =
                            (perform_on_start && transformed.phase == ActionPhase::Started).then(|| InputIntent {
                                phase: ActionPhase::Performed,
                                ..transformed.clone()
                            });
                        record_intent(
                            transformed,
                            intent_log.action_device(action_id),
                            intent_log,
                            pending_action_events,
                        );
                        if let Some(performed) = performed {
                            record_intent(
                                performed,
                                intent_log.action_device(action_id),
                                intent_log,
                                pending_action_events,
                            );
                        }
                    }
                }
                let (live_value, actuated) = live_action_value(
                    action_id,
                    &processed,
                    &source_value.value,
                    !sources.is_empty(),
                    accessibility,
                    intent_log,
                );
                if actuated && !now_active && source_value.changed {
                    intent_log.set_action_device(action_id, source_value.device);
                }
                intent_log.set_current_value(action_id, live_value, actuated);
                if !actuated {
                    intent_log.set_action_device(action_id, None);
                }
                if !actuated && winning_interaction.is_none() {
                    intent_log.clear_binding_samples(action_id);
                }
                if actuated
                    && now_active
                    && let Some((winner, input)) = &winning_binding
                {
                    let index = binding_list
                        .iter()
                        .position(|binding| std::ptr::eq(binding, *winner))
                        .expect("winning binding belongs to the action");
                    intent_log.set_binding_samples(action_id, vec![capture_source(index, input, &winner.source, dt)]);
                }

                prev_values.insert(action_id, processed);
            }
        }
    }
}

/// Whether a binding of `action` in `map` has an interaction that reads other
/// actions.
fn binding_reads_actions(map: &ActionMap, action: ActionId) -> bool {
    map.bindings.get(&action).is_some_and(|bindings| {
        bindings.iter().any(|binding| {
            binding
                .interaction
                .as_ref()
                .is_some_and(|interaction| !interaction.named_actions().is_empty())
        })
    })
}

#[allow(clippy::too_many_arguments)]
fn resolve_passthrough(
    action_maps: &ActionMapSet,
    active_scheme: Option<&str>,
    action_id: ActionId,
    value_type: &InputValueKind,
    bindings: &[&Binding],
    provided: Option<&InputValue>,
    all_bindings: &[Binding],
    controls: &ControlValues<'_>,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    current_time: f64,
    current_frame: u64,
    pending_action_events: &mut Vec<ActionPhaseEvent>,
    frame_delta: f64,
) {
    let previous = intent_log.binding_samples(action_id);
    let previous_values = intent_log.take_passthrough_values(action_id);
    let mut current_values = HashMap::default();
    let mut sources = Vec::new();
    let mut live_value = InputValue::None;
    let mut record_sample = |key, processed: InputValue, device| {
        if preferred_value(&processed, &live_value) || matches!(live_value, InputValue::None) {
            live_value = processed.clone();
        }
        let changed = previous_values
            .get(&key)
            .map_or_else(|| processed != neutral_value(&processed), |before| *before != processed);
        current_values.insert(key, processed.clone());
        if changed {
            let intent = InputIntent {
                action_id,
                phase: ActionPhase::Performed,
                value: processed,
                timestamp: current_time,
                frame: current_frame,
                ..Default::default()
            };
            for transformed in accessibility.transform(intent, current_time) {
                record_intent(transformed, device, intent_log, pending_action_events);
            }
        }
    };
    for binding in bindings {
        let index = all_bindings
            .iter()
            .position(|candidate| std::ptr::eq(candidate, *binding))
            .expect("matching bindings belong to the action");
        for input in controls.inputs(&binding.source) {
            let processed = binding_value(action_maps, binding, &input, frame_delta);
            if !action_maps.validate_action_value(value_type, &processed) {
                continue;
            }
            let now_active = is_active(&processed);
            let sample = capture_source(index, &input, &binding.source, frame_delta);
            record_sample(sample.key(), processed, input.source_device(controls, now_active));
            if now_active {
                sources.push(sample);
            }
        }
    }
    if let Some(value) = provided {
        record_sample(super::source::BindingSourceKey::Provider, value.clone(), None);
    }
    let retained = evaluate_sources(action_maps, active_scheme, all_bindings, &previous, controls);
    let (live_value, actuated) = live_action_value(
        action_id,
        &live_value,
        &retained.value,
        !previous.is_empty(),
        accessibility,
        intent_log,
    );
    intent_log.set_current_value(action_id, live_value, actuated);
    if !actuated {
        intent_log.set_action_device(action_id, None);
    }
    intent_log.set_binding_samples(action_id, sources);
    intent_log.set_passthrough_values(action_id, current_values);
}

fn preferred_value(candidate: &InputValue, current: &InputValue) -> bool {
    (is_active(candidate) && !is_active(current))
        || (is_active(candidate) == is_active(current) && candidate.as_f32().abs() > current.as_f32().abs())
}

#[allow(clippy::too_many_arguments)]
fn resolve_best_binding_with_interaction<'a>(
    action_maps: &ActionMapSet,
    action_id: ActionId,
    binding_list: &[Binding],
    bindings: &[&'a Binding],
    held: &mut HeldButtons,
    controls: &ControlValues<'_>,
    frame_delta: f64,
) -> (InputValue, Option<(&'a Binding, BindingInput)>) {
    let mut best: Option<(InputValue, Option<(&Binding, BindingInput)>)> = None;
    for binding in bindings {
        for input in controls.inputs(&binding.source) {
            let mut processed = binding_value(action_maps, binding, &input, frame_delta);
            if held.masks(action_id, binding_list, binding, &input, &processed) {
                processed = neutral_value(&processed);
            }
            if best
                .as_ref()
                .is_none_or(|(value, _)| preferred_value(&processed, value))
            {
                best = Some((processed, Some((*binding, input))));
            }
        }
    }
    best.unwrap_or_default()
}

fn live_action_value(
    action: ActionId,
    processed: &InputValue,
    retained: &InputValue,
    has_sources: bool,
    accessibility: &AccessibilityState,
    intent_log: &IntentLog,
) -> (InputValue, bool) {
    match accessibility.get_mode(action) {
        crate::types::AccessibilityMode::HoldToTap => (neutral_value(processed), false),
        crate::types::AccessibilityMode::Toggle | crate::types::AccessibilityMode::TapToHold => {
            let toggled = accessibility.toggle_state.get(&action).copied().unwrap_or(false);
            let value = if !toggled {
                neutral_value(processed)
            } else if is_active(processed) {
                processed.clone()
            } else if has_sources {
                retained.clone()
            } else {
                intent_log.current_value(action)
            };
            (value, toggled)
        }
        _ => (processed.clone(), is_active(processed)),
    }
}

fn is_active(value: &InputValue) -> bool {
    value.as_bool()
}

pub(crate) fn neutral_value(value: &InputValue) -> InputValue {
    match value {
        InputValue::None => InputValue::None,
        InputValue::Bool(_) => InputValue::Bool(false),
        InputValue::Axis(_) => InputValue::Axis(0.0),
        InputValue::Vector2(_) => InputValue::Vector2(Vector2::ZERO),
        InputValue::Vector3(_) => InputValue::Vector3(Vector3::ZERO),
        InputValue::Quaternion(_) => InputValue::Quaternion(Quaternion::IDENTITY),
        InputValue::Pose { .. } => InputValue::Pose {
            position: Vector3::ZERO,
            rotation: Quaternion::IDENTITY,
        },
        InputValue::Custom {
            type_id,
            schema_hash,
            bytes,
            ..
        } => InputValue::Custom {
            type_id: *type_id,
            schema_hash: *schema_hash,
            actuated: false,
            actuation_amount: 0.0,
            bytes: vec![0; bytes.len()],
        },
    }
}

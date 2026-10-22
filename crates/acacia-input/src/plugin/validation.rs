use super::*;
#[cfg(feature = "action-maps")]
use crate::snapshot::FrameInput;

/// Where a raw event's value came from, named by its control's path.
fn raw_event_location(event: &RawInputEvent, interner: &ControlPathInterner) -> InputValueLocation {
    InputValueLocation::RawEvent {
        control_path: interner
            .resolve(event.control.0)
            .unwrap_or_default()
            .to_owned(),
    }
}

/// Rejects NaN and infinite components, which no control can report and which
/// would otherwise poison every processor and interaction downstream.
pub(super) fn validate_raw_event_finite(
    event: &RawInputEvent,
    interner: &ControlPathInterner,
) -> Result<(), InputPollError> {
    if is_finite(&event.value) {
        Ok(())
    } else {
        Err(InputPollError::NonFiniteValue {
            location: raw_event_location(event, interner),
        })
    }
}

fn is_finite(value: &ActionValue) -> bool {
    match value {
        ActionValue::None | ActionValue::Bool(_) => true,
        ActionValue::Axis(value) => value.is_finite(),
        ActionValue::Vector2(value) => value.iter().all(|v| v.is_finite()),
        ActionValue::Vector3(value) => value.iter().all(|v| v.is_finite()),
        ActionValue::Quaternion(value) => value.iter().all(|v| v.is_finite()),
        ActionValue::Pose { position, rotation } => position
            .iter()
            .chain(rotation.iter())
            .all(|v| v.is_finite()),
        ActionValue::Custom {
            actuation_amount, ..
        } => actuation_amount.is_finite(),
    }
}

/// Rejects what an injected frame rejects, and non-finite values, which a
/// provider can write.
#[cfg(feature = "action-maps")]
pub(super) fn validate_provider_action(
    action_maps: &ActionMapSet,
    event: &crate::provider::ProviderActionEvent,
) -> Result<(), InputPollError> {
    if !is_finite(&event.value) {
        return Err(InputPollError::NonFiniteValue {
            location: InputValueLocation::InjectedAction {
                action_id: event.action,
            },
        });
    }
    validate_action_write(action_maps, event.action, &event.value)
}

#[cfg(feature = "action-maps")]
pub(super) fn validate_raw_event_value(
    action_maps: &ActionMapSet,
    event: &RawInputEvent,
    interner: &ControlPathInterner,
) -> Result<(), InputPollError> {
    validate_raw_event_finite(event, interner)?;
    match &event.value {
        ActionValue::Custom {
            type_id,
            schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } => validate_custom_value(
            action_maps,
            raw_event_location(event, interner),
            *type_id,
            *schema_hash,
            bytes,
        ),
        _ => Ok(()),
    }
}

#[cfg(feature = "action-maps")]
pub(super) fn validate_frame_input(
    action_maps: &ActionMapSet,
    frame_input: &FrameInput,
) -> Result<(), InputPollError> {
    for state in frame_input.actions.iter().chain(&frame_input.actuated) {
        validate_frame_action(action_maps, state)?;
    }
    Ok(())
}

#[cfg(feature = "action-maps")]
pub(super) fn validate_frame_action(
    action_maps: &ActionMapSet,
    state: &crate::snapshot::FrameActionState,
) -> Result<(), InputPollError> {
    validate_action_write(action_maps, state.action_id, &state.value)
}

#[cfg(feature = "action-maps")]
fn validate_action_write(
    action_maps: &ActionMapSet,
    action_id: ActionId,
    value: &ActionValue,
) -> Result<(), InputPollError> {
    let location = InputValueLocation::InjectedAction { action_id };
    if let ActionValue::Custom {
        type_id,
        schema_hash,
        actuated: _,
        actuation_amount: _,
        bytes,
    } = value
    {
        validate_custom_value(action_maps, location, *type_id, *schema_hash, bytes)?;
    }
    if let Some(expected) = action_maps.action_value_type(action_id) {
        if !action_maps.validate_action_value(expected, value) {
            return Err(InputPollError::InjectedActionValueTypeMismatch {
                action_id,
                expected: expected.clone(),
                actual: action_value_type(action_maps, value),
            });
        }
    }
    Ok(())
}

#[cfg(feature = "action-maps")]
pub(super) fn validate_custom_value(
    action_maps: &ActionMapSet,
    location: InputValueLocation,
    type_id: u64,
    schema_hash: u64,
    bytes: &[u8],
) -> Result<(), InputPollError> {
    let Some(schema) = action_maps.custom_value_schema(type_id) else {
        return Err(InputPollError::UnregisteredCustomValue { location, type_id });
    };
    if schema.schema_hash != schema_hash {
        return Err(InputPollError::CustomValueSchemaHashMismatch {
            location,
            value_type: schema.name.clone(),
            type_id,
            expected: schema.schema_hash,
            actual: schema_hash,
        });
    }
    let expected = schema.payload_size as usize;
    if expected != bytes.len() {
        return Err(InputPollError::CustomValuePayloadSizeMismatch {
            location,
            value_type: schema.name.clone(),
            type_id,
            expected,
            actual: bytes.len(),
        });
    }
    Ok(())
}

#[cfg(feature = "action-maps")]
pub(super) fn action_value_type(
    action_maps: &ActionMapSet,
    value: &ActionValue,
) -> ActionValueType {
    match value {
        ActionValue::None => ActionValueType::None,
        ActionValue::Bool(_) => ActionValueType::Button,
        ActionValue::Axis(_) => ActionValueType::Axis,
        ActionValue::Vector2(_) => ActionValueType::Vector2,
        ActionValue::Vector3(_) => ActionValueType::Vector3,
        ActionValue::Quaternion(_) => ActionValueType::Quaternion,
        ActionValue::Pose { .. } => ActionValueType::Pose,
        ActionValue::Custom { type_id, .. } => action_maps
            .custom_value_schema(*type_id)
            .map(|schema| ActionValueType::Custom(schema.name.clone()))
            .unwrap_or_else(|| ActionValueType::Custom(format!("type-id-{type_id}"))),
    }
}

#[cfg(feature = "action-maps")]
pub(super) fn normalize_frame_input(action_maps: &ActionMapSet, frame_input: &mut FrameInput) {
    frame_input
        .delta_actions
        .retain(|action| action_maps.action_value_type(*action).is_some());
    frame_input.delta_actions.sort_by_key(|action| action.0);
    frame_input.delta_actions.dedup();
    for state in frame_input
        .actions
        .iter_mut()
        .chain(&mut frame_input.actuated)
    {
        state.value = action_maps.normalize_action_value(std::mem::take(&mut state.value));
    }
    frame_input.actuated.retain(|state| state.value.as_bool());
}

#[cfg(feature = "action-maps")]
pub(super) fn filter_valid_frame_input(action_maps: &ActionMapSet, frame_input: &mut FrameInput) {
    frame_input
        .delta_actions
        .retain(|action| action_maps.action_value_type(*action).is_some());
    frame_input.delta_actions.sort_by_key(|action| action.0);
    frame_input.delta_actions.dedup();
    for states in [&mut frame_input.actions, &mut frame_input.actuated] {
        states.retain_mut(|state| match validate_frame_action(action_maps, state) {
            Ok(()) => {
                state.value = action_maps.normalize_action_value(std::mem::take(&mut state.value));
                true
            }
            Err(error) => {
                tracing::warn!(?error, "Rejected malformed injected input action");
                false
            }
        });
    }
    frame_input.actuated.retain(|state| state.value.as_bool());
}

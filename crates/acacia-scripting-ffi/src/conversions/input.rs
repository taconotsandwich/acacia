use acacia_scripting_core::*;

pub fn action_phase_to_ffi(p: acacia_input::ActionPhase) -> FfiActionPhase {
    match p {
        acacia_input::ActionPhase::Waiting => FfiActionPhase::WAITING,
        acacia_input::ActionPhase::Started => FfiActionPhase::STARTED,
        acacia_input::ActionPhase::Performed => FfiActionPhase::PERFORMED,
        acacia_input::ActionPhase::Canceled => FfiActionPhase::CANCELED,
    }
}

pub fn action_phase_from_ffi(p: FfiActionPhase) -> acacia_input::ActionPhase {
    match p {
        FfiActionPhase::STARTED => acacia_input::ActionPhase::Started,
        FfiActionPhase::PERFORMED => acacia_input::ActionPhase::Performed,
        FfiActionPhase::CANCELED => acacia_input::ActionPhase::Canceled,
        _ => acacia_input::ActionPhase::Waiting,
    }
}

pub fn gamepad_model_to_ffi(m: acacia_input::GamepadModel) -> FfiGamepadModel {
    match m {
        acacia_input::GamepadModel::Xbox => FfiGamepadModel::XBOX,
        acacia_input::GamepadModel::PlayStation => FfiGamepadModel::PLAY_STATION,
        acacia_input::GamepadModel::Switch => FfiGamepadModel::SWITCH,
        acacia_input::GamepadModel::Generic => FfiGamepadModel::GENERIC,
    }
}

pub fn gamepad_model_from_ffi(m: FfiGamepadModel) -> acacia_input::GamepadModel {
    match m {
        FfiGamepadModel::XBOX => acacia_input::GamepadModel::Xbox,
        FfiGamepadModel::PLAY_STATION => acacia_input::GamepadModel::PlayStation,
        FfiGamepadModel::SWITCH => acacia_input::GamepadModel::Switch,
        _ => acacia_input::GamepadModel::Generic,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FfiActionValueParts {
    pub value_type: u8,
    pub values: [f32; 7],
    pub custom_type_id: u64,
    pub custom_schema_hash: u64,
    pub custom_actuated: u8,
    pub payload_len: i32,
}

pub(crate) fn action_value_to_ffi_parts(value: &acacia_input::ActionValue) -> FfiActionValueParts {
    match value {
        acacia_input::ActionValue::None => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::None.ffi_kind(),
            values: [0.0; 7],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Bool(value) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Button.ffi_kind(),
            values: [if *value { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Axis(value) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Axis.ffi_kind(),
            values: [*value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Vector2([x, y]) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Vector2.ffi_kind(),
            values: [*x, *y, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Vector3([x, y, z]) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Vector3.ffi_kind(),
            values: [*x, *y, *z, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Quaternion([x, y, z, w]) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Quaternion.ffi_kind(),
            values: [*x, *y, *z, *w, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Pose { position, rotation } => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Pose.ffi_kind(),
            values: [
                position[0],
                position[1],
                position[2],
                rotation[0],
                rotation[1],
                rotation[2],
                rotation[3],
            ],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Custom {
            type_id,
            schema_hash,
            actuated,
            actuation_amount: _,
            bytes,
        } => FfiActionValueParts {
            value_type: 255,
            values: [0.0; 7],
            custom_type_id: *type_id,
            custom_schema_hash: *schema_hash,
            custom_actuated: u8::from(*actuated),
            payload_len: i32::try_from(bytes.len()).unwrap_or(i32::MAX),
        },
    }
}

pub fn intent_to_ffi_entry(i: &acacia_input::ActionIntent) -> FfiIntentEntry {
    let value = action_value_to_ffi_parts(&i.value);
    FfiIntentEntry {
        action_id: i.action_id.0 as u64 + 1,
        phase: action_phase_to_ffi(i.phase),
        value_type: value.value_type,
        value_f0: value.values[0],
        value_f1: value.values[1],
        value_f2: value.values[2],
        value_f3: value.values[3],
        value_f4: value.values[4],
        value_f5: value.values[5],
        value_f6: value.values[6],
        custom_type_id: value.custom_type_id,
        custom_schema_hash: value.custom_schema_hash,
        custom_actuated: value.custom_actuated,
        payload_offset: -1,
        payload_len: value.payload_len,
        timestamp: i.timestamp,
        frame: i.frame,
        consumed: i.consumed,
    }
}

pub fn intent_to_ffi_event(i: &acacia_input::ActionIntent) -> FfiActionEvent {
    let value = action_value_to_ffi_parts(&i.value);
    FfiActionEvent {
        action_id: i.action_id.0 as u64 + 1,
        phase: action_phase_to_ffi(i.phase),
        value_type: value.value_type,
        value_f0: value.values[0],
        value_f1: value.values[1],
        value_f2: value.values[2],
        value_f3: value.values[3],
        value_f4: value.values[4],
        value_f5: value.values[5],
        value_f6: value.values[6],
        custom_type_id: value.custom_type_id,
        custom_schema_hash: value.custom_schema_hash,
        custom_actuated: value.custom_actuated,
        payload_offset: -1,
        payload_len: value.payload_len,
        timestamp: i.timestamp,
        frame: i.frame,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_phase_round_trip() {
        for phase in [
            acacia_input::ActionPhase::Waiting,
            acacia_input::ActionPhase::Started,
            acacia_input::ActionPhase::Performed,
            acacia_input::ActionPhase::Canceled,
        ] {
            let ffi = action_phase_to_ffi(phase);
            let back = action_phase_from_ffi(ffi);
            assert_eq!(phase, back);
        }
    }

    #[test]
    fn gamepad_model_round_trip() {
        for model in [
            acacia_input::GamepadModel::Xbox,
            acacia_input::GamepadModel::PlayStation,
            acacia_input::GamepadModel::Switch,
            acacia_input::GamepadModel::Generic,
        ] {
            let ffi = gamepad_model_to_ffi(model);
            let back = gamepad_model_from_ffi(ffi);
            assert_eq!(model, back);
        }
    }
}

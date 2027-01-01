#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiActionEvent;
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiActionPhase;
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiIntentEntry;

#[cfg(feature = "input-maps")]
pub fn action_phase_to_ffi(p: acacia_input::ActionPhase) -> FfiActionPhase {
    match p {
        acacia_input::ActionPhase::Waiting => FfiActionPhase::WAITING,
        acacia_input::ActionPhase::Started => FfiActionPhase::STARTED,
        acacia_input::ActionPhase::Performed => FfiActionPhase::PERFORMED,
        acacia_input::ActionPhase::Canceled => FfiActionPhase::CANCELED,
    }
}

#[cfg(feature = "input-maps")]
pub fn action_phase_from_ffi(p: FfiActionPhase) -> acacia_input::ActionPhase {
    match p {
        FfiActionPhase::STARTED => acacia_input::ActionPhase::Started,
        FfiActionPhase::PERFORMED => acacia_input::ActionPhase::Performed,
        FfiActionPhase::CANCELED => acacia_input::ActionPhase::Canceled,
        _ => acacia_input::ActionPhase::Waiting,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FfiActionValueParts {
    pub value_type: u8,
    pub values: [f32; 7],
    pub custom_type_id: u64,
    pub custom_schema_hash: u64,
    pub custom_actuated: u8,
    pub payload_len: i32,
}

pub fn action_value_to_ffi_parts(value: &acacia_input::InputValue) -> FfiActionValueParts {
    let parts = acacia_input::engine::action_value_parts(value);
    FfiActionValueParts {
        value_type: parts.value_type,
        values: parts.values,
        custom_type_id: parts.custom_type_id,
        custom_schema_hash: parts.custom_schema_hash,
        custom_actuated: parts.custom_actuated,
        payload_len: i32::try_from(parts.payload.len()).unwrap_or(i32::MAX),
    }
}

#[cfg(feature = "input-maps")]
pub fn intent_to_ffi_entry(i: &acacia_input::InputIntent) -> FfiIntentEntry {
    let value = action_value_to_ffi_parts(&i.value);
    FfiIntentEntry {
        action_id: i.action_id.0,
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
        sequence: i.sequence,
        device_id: i.device_id.map_or(0, |device| device.0),
        has_device: u8::from(i.device_id.is_some()),
    }
}

#[cfg(feature = "input-maps")]
pub fn intent_to_ffi_event(i: &acacia_input::InputIntent) -> FfiActionEvent {
    let value = action_value_to_ffi_parts(&i.value);
    FfiActionEvent {
        action_id: i.action_id.0,
        phase: action_phase_to_ffi(i.phase),
        is_actuated: 0,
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

#[cfg(all(test, feature = "input-maps"))]
#[path = "tests/conversions.rs"]
mod tests;

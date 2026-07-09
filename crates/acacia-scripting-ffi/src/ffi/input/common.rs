use acacia_input::{ActionId, ActionValue, ActionValueType, InputResource};
use acacia_scripting_core::FfiControlValue;

pub(super) fn lookup_action(input: &InputResource, name: &str) -> Option<ActionId> {
    input.interner.lookup(name).map(ActionId)
}

pub(super) fn action_id_to_ffi(action_id: ActionId) -> u64 {
    action_id.0 as u64 + 1
}

pub(super) fn action_id_from_ffi(action_id: u64) -> Option<ActionId> {
    let raw = action_id.checked_sub(1)?;
    let raw = u32::try_from(raw).ok()?;
    Some(ActionId(raw))
}

pub(super) fn lookup_action_value_type(
    input: &InputResource,
    action_id: ActionId,
) -> Option<ActionValueType> {
    input.action_maps.action_value_type(action_id).cloned()
}

pub(super) fn action_value_to_ffi_control_value(value: &ActionValue) -> FfiControlValue {
    let value = crate::conversions::action_value_to_ffi_parts(value);
    FfiControlValue {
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
        payload_len: value.payload_len,
    }
}

pub(super) fn ffi_control_value_none() -> FfiControlValue {
    FfiControlValue {
        value_type: ActionValueType::None.ffi_kind(),
        value_f0: 0.0,
        value_f1: 0.0,
        value_f2: 0.0,
        value_f3: 0.0,
        value_f4: 0.0,
        value_f5: 0.0,
        value_f6: 0.0,
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload_len: 0,
    }
}

fn custom_payload_len(value: &ActionValue) -> i32 {
    match value {
        ActionValue::Custom { bytes, .. } => i32::try_from(bytes.len()).unwrap_or(i32::MAX),
        _ => 0,
    }
}

pub(super) fn custom_payload_required<'a>(
    values: impl IntoIterator<Item = &'a ActionValue>,
) -> i32 {
    let total = values
        .into_iter()
        .map(custom_payload_len)
        .fold(0i64, |acc, len| acc.saturating_add(len as i64));
    total.min(i32::MAX as i64) as i32
}

pub(super) fn custom_payload_matches_action(
    input: &InputResource,
    action_id: ActionId,
    type_id: u64,
    schema_hash: u64,
    bytes: &[u8],
) -> bool {
    if !input
        .action_maps
        .validate_custom_payload(type_id, schema_hash, bytes)
    {
        return false;
    }
    match lookup_action_value_type(input, action_id) {
        Some(ActionValueType::None) => true,
        Some(ActionValueType::Custom(name)) => type_id == acacia_input::custom_value_type_id(&name),
        _ => false,
    }
}

pub(super) fn validated_control_value(input: &InputResource, value: ActionValue) -> ActionValue {
    let value = input.action_maps.normalize_action_value(value);
    let ActionValue::Custom {
        type_id,
        schema_hash,
        actuated: _,
        actuation_amount: _,
        bytes,
    } = &value
    else {
        return value;
    };
    if input
        .action_maps
        .validate_custom_payload(*type_id, *schema_hash, bytes)
    {
        value
    } else {
        ActionValue::None
    }
}

pub(super) fn validated_action_value(
    input: &InputResource,
    action_id: ActionId,
    value: ActionValue,
) -> ActionValue {
    let value = input.action_maps.normalize_action_value(value);
    let Some(value_type) = input.action_maps.action_value_type(action_id) else {
        return validated_control_value(input, value);
    };
    if input.action_maps.validate_action_value(value_type, &value) {
        value
    } else {
        ActionValue::None
    }
}

pub(super) unsafe fn write_custom_payload(
    value: &ActionValue,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    payload_cursor: &mut i32,
) -> (i32, i32) {
    let ActionValue::Custom { bytes, .. } = value else {
        return (-1, 0);
    };
    let Ok(len) = i32::try_from(bytes.len()) else {
        return (-1, i32::MAX);
    };
    if len == 0 {
        return (-1, 0);
    }
    let offset = *payload_cursor;
    *payload_cursor = (*payload_cursor).saturating_add(len);
    let end = offset.saturating_add(len);
    if offset < 0 || payload_ptr.is_null() || payload_capacity < end {
        return (-1, len);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            payload_ptr.add(offset as usize),
            len as usize,
        );
    }
    (offset, len)
}

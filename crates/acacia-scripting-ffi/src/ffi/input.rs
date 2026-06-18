use acacia_input::{
    ActionId, ActionValue, ActionValueType, ControlId, DeviceId, InputProvider, InputResource,
    SchemeChangedEvent,
};

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{
    FfiActionEvent, FfiActionPhase, FfiBool, FfiControlValue, FfiGamepadModel, FfiIntentEntry,
    FfiVec2,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// # Safety
/// `ptr` must point to valid UTF-8 bytes of length `len`, or be null.
unsafe fn decode_str<'a>(ptr: *const u8, len: i32) -> Option<&'a str> {
    if ptr.is_null() || len < 0 {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).ok()
}

fn lookup_action(input: &InputResource, name: &str) -> Option<ActionId> {
    input.interner.lookup(name).map(ActionId)
}

fn action_id_to_ffi(action_id: ActionId) -> u64 {
    action_id.0 as u64 + 1
}

fn action_id_from_ffi(action_id: u64) -> Option<ActionId> {
    let raw = action_id.checked_sub(1)?;
    let raw = u32::try_from(raw).ok()?;
    Some(ActionId(raw))
}

fn lookup_action_value_type(input: &InputResource, action_id: ActionId) -> Option<ActionValueType> {
    input.action_maps.action_value_type(action_id).cloned()
}

fn control_id_for(input: &InputResource, path: &str) -> Option<ControlId> {
    input.interner.lookup(path).map(ControlId)
}

/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
unsafe fn write_str_to_buffer(value: &str, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    let bytes = value.as_bytes();
    let required = bytes.len() as i32;
    if out_ptr.is_null() || out_capacity == 0 {
        return required;
    }
    let to_write = (required as usize).min(out_capacity as usize);
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, to_write) };
    required
}

fn action_value_to_ffi_control_value(value: &ActionValue) -> FfiControlValue {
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

fn ffi_control_value_none() -> FfiControlValue {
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

fn custom_payload_required<'a>(values: impl IntoIterator<Item = &'a ActionValue>) -> i32 {
    let total = values
        .into_iter()
        .map(custom_payload_len)
        .fold(0i64, |acc, len| acc.saturating_add(len as i64));
    total.min(i32::MAX as i64) as i32
}

fn custom_payload_matches_action(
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

fn validated_control_value(input: &InputResource, value: ActionValue) -> ActionValue {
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

fn validated_action_value(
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

unsafe fn write_custom_payload(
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

// ---------------------------------------------------------------------------
// Action lookup
// ---------------------------------------------------------------------------

/// # Safety
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_find_action(name_ptr: *const u8, name_len: i32) -> u64 {
    let Some(name) = (unsafe { decode_str(name_ptr, name_len) }) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match lookup_action(input, name) {
            Some(id) => action_id_to_ffi(id),
            None => 0,
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_action_value_kind(action_id: u64) -> u8 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        lookup_action_value_type(input, action_id)
            .map(|value_type| value_type.ffi_kind())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_action_value_type_id(action_id: u64) -> u64 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        lookup_action_value_type(input, action_id)
            .map(|value_type| value_type.type_id())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_action_value_schema_hash(action_id: u64) -> u64 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.action_maps.action_value_schema_hash(action_id)
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Action state queries
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn acacia_input_is_pressed(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.intent_log.is_pressed(action_id, None))
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_pressed(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(
            input
                .intent_log
                .was_pressed_this_frame(action_id, input.frame, None),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_released(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(
            input
                .intent_log
                .was_released_this_frame(action_id, input.frame, None),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_performed(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(
            input
                .intent_log
                .was_performed_this_frame(action_id, input.frame, None),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_value` must point to a valid writable `f32`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value(action_id: u64, out_value: *mut f32) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        unsafe { *out_value = 0.0 };
        return StatusCode::Ok;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let val = input.intent_log.current_value(action_id, None);
        unsafe { *out_value = val.as_f32() };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out_value = 0.0 };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// No pointer parameters; safe to call from any context.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_bool(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let val = input.intent_log.current_value(action_id, None);
        FfiBool::from(val.as_bool())
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_value` must point to a valid writable `FfiVec2`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_vec2(
    action_id: u64,
    out_value: *mut FfiVec2,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        unsafe { *out_value = FfiVec2 { x: 0.0, y: 0.0 } };
        return StatusCode::Ok;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let val = input.intent_log.current_value(action_id, None);
        let v = val.as_vec2();
        unsafe { *out_value = FfiVec2 { x: v[0], y: v[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out_value = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out_value` must point to a valid writable `FfiControlValue`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_tagged(
    action_id: u64,
    out_value: *mut FfiControlValue,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        unsafe { *out_value = ffi_control_value_none() };
        return StatusCode::Ok;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value = input.intent_log.current_value(action_id, None);
        let value = validated_action_value(input, action_id, value);
        unsafe { *out_value = action_value_to_ffi_control_value(&value) };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out_value = ffi_control_value_none() };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
/// `out_required` must point to writable storage.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_custom(
    action_id: u64,
    type_id: u64,
    schema_hash: u64,
    out_ptr: *mut u8,
    out_capacity: i32,
    out_required: *mut i32,
) -> StatusCode {
    if out_required.is_null() || out_capacity < 0 {
        set_last_error("invalid custom input output argument");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_required = 0 };
    let Some(action_id) = action_id_from_ffi(action_id) else {
        set_last_error("invalid action id");
        return StatusCode::InvalidArgument;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value = input.intent_log.current_value(action_id, None);
        let ActionValue::Custom {
            type_id: value_type_id,
            schema_hash: value_schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } = value
        else {
            return StatusCode::ComponentNotFound;
        };
        if value_type_id != type_id || value_schema_hash != schema_hash {
            return StatusCode::ComponentNotFound;
        }
        if !custom_payload_matches_action(
            input,
            action_id,
            value_type_id,
            value_schema_hash,
            &bytes,
        ) {
            return StatusCode::ComponentNotFound;
        }
        let Ok(required) = i32::try_from(bytes.len()) else {
            set_last_error("custom input payload is too large for FFI");
            return StatusCode::InternalError;
        };
        unsafe { *out_required = required };
        if !out_ptr.is_null() {
            if out_capacity as usize >= bytes.len() {
                if !bytes.is_empty() {
                    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len()) };
                }
            } else {
                set_last_error("custom input output buffer is too small");
                return StatusCode::InvalidArgument;
            }
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`, or be null.
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
/// `out_required` must point to writable storage.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_read_control_custom(
    path_ptr: *const u8,
    path_len: i32,
    type_id: u64,
    schema_hash: u64,
    out_ptr: *mut u8,
    out_capacity: i32,
    out_required: *mut i32,
) -> StatusCode {
    if out_required.is_null() || out_capacity < 0 {
        set_last_error("invalid custom control output argument");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_required = 0 };
    let Some(path) = (unsafe { decode_str(path_ptr, path_len) }) else {
        set_last_error("invalid control path string");
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value =
            acacia_input::mapping::resolve_control_value(path, &input.raw_state, &input.interner);
        let value = input.action_maps.normalize_action_value(value);
        let ActionValue::Custom {
            type_id: value_type_id,
            schema_hash: value_schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } = value
        else {
            return StatusCode::ComponentNotFound;
        };
        if value_type_id != type_id || value_schema_hash != schema_hash {
            return StatusCode::ComponentNotFound;
        }
        if !input
            .action_maps
            .validate_custom_payload(value_type_id, value_schema_hash, &bytes)
        {
            return StatusCode::ComponentNotFound;
        }
        let Ok(required) = i32::try_from(bytes.len()) else {
            set_last_error("custom control payload is too large for FFI");
            return StatusCode::InternalError;
        };
        unsafe { *out_required = required };
        if !out_ptr.is_null() {
            if out_capacity as usize >= bytes.len() {
                if !bytes.is_empty() {
                    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len()) };
                }
            } else {
                set_last_error("custom control output buffer is too small");
                return StatusCode::InvalidArgument;
            }
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_input_get_phase(action_id: u64) -> FfiActionPhase {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiActionPhase::WAITING;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let rings = &input.intent_log;
        let val = rings.current_value(action_id, None);
        if val.as_bool() {
            if input
                .intent_log
                .was_pressed_this_frame(action_id, input.frame, None)
            {
                FfiActionPhase::STARTED
            } else {
                FfiActionPhase::PERFORMED
            }
        } else if input
            .intent_log
            .was_released_this_frame(action_id, input.frame, None)
        {
            FfiActionPhase::CANCELED
        } else {
            FfiActionPhase::WAITING
        }
    })
    .unwrap_or(FfiActionPhase::WAITING)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_performed_within(action_id: u64, window_secs: f64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.intent_log.was_performed_within(
            action_id,
            input.time,
            window_secs,
            None,
        ))
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_released_within(action_id: u64, window_secs: f64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.intent_log.was_released_within(
            action_id,
            input.time,
            window_secs,
            None,
        ))
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_phase_duration(action_id: u64) -> f64 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0.0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.intent_log.phase_duration(action_id, input.time)
    })
    .unwrap_or(0.0)
}

#[no_mangle]
pub extern "C" fn acacia_input_press_count(action_id: u64, window_secs: f64) -> u32 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input
            .intent_log
            .press_count(action_id, input.time, window_secs, None)
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` entries, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_read_history(
    action_id: u64,
    window_secs: f64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let history = input
            .intent_log
            .read_history(action_id, input.time, window_secs);
        let count = history.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return count;
        }
        let to_write = count.min(out_capacity) as usize;
        for (i, intent) in history.iter().take(to_write).enumerate() {
            unsafe { *out_ptr.add(i) = crate::conversions::intent_to_ffi_entry(intent) };
        }
        count
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` entries, or be null.
/// `payload_ptr` must point to a writable byte buffer of `payload_capacity`, or be null.
/// `out_payload_required` must point to writable storage, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_read_history_with_payloads(
    action_id: u64,
    window_secs: f64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_payload_required: *mut i32,
) -> i32 {
    if out_capacity < 0 || payload_capacity < 0 {
        return 0;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        if !out_payload_required.is_null() {
            unsafe { *out_payload_required = 0 };
        }
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let history = input
            .intent_log
            .read_history(action_id, input.time, window_secs);
        let payload_required = custom_payload_required(history.iter().map(|intent| &intent.value));
        if !out_payload_required.is_null() {
            unsafe { *out_payload_required = payload_required };
        }

        let count = history.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return count;
        }

        let to_write = count.min(out_capacity) as usize;
        let mut payload_cursor = 0i32;
        for (i, intent) in history.iter().take(to_write).enumerate() {
            let mut entry = crate::conversions::intent_to_ffi_entry(intent);
            let (payload_offset, payload_len) = unsafe {
                write_custom_payload(
                    &intent.value,
                    payload_ptr,
                    payload_capacity,
                    &mut payload_cursor,
                )
            };
            entry.payload_offset = payload_offset;
            entry.payload_len = payload_len;
            unsafe { *out_ptr.add(i) = entry };
        }
        count
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_consume(action_id: u64, consumer_bit: u8) -> StatusCode {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        set_last_error("invalid action id");
        return StatusCode::InvalidArgument;
    };
    match with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        let frame = input.frame;
        input.intent_log.consume(action_id, frame, consumer_bit);
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Raw keyboard queries
// ---------------------------------------------------------------------------

/// # Safety
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_keyboard_is_down(
    key_ptr: *const u8,
    key_len: i32,
) -> FfiBool {
    let Some(key) = (unsafe { decode_str(key_ptr, key_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Keyboard/{key}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(input.raw_state.keyboard.is_down(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_keyboard_is_held(
    key_ptr: *const u8,
    key_len: i32,
) -> FfiBool {
    let Some(key) = (unsafe { decode_str(key_ptr, key_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Keyboard/{key}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(input.raw_state.keyboard.is_held(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_keyboard_is_up(key_ptr: *const u8, key_len: i32) -> FfiBool {
    let Some(key) = (unsafe { decode_str(key_ptr, key_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Keyboard/{key}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(input.raw_state.keyboard.is_up(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_keyboard_text(
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        unsafe {
            write_str_to_buffer(
                input.raw_state.keyboard.text_this_frame(),
                out_ptr,
                out_capacity,
            )
        }
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Raw mouse queries
// ---------------------------------------------------------------------------

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_mouse_is_down(
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Mouse/{button}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(input.raw_state.mouse.is_down(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_mouse_is_held(
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Mouse/{button}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(input.raw_state.mouse.is_held(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_mouse_is_up(
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Mouse/{button}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(input.raw_state.mouse.is_up(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out` must point to a valid writable `FfiVec2`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_mouse_position(out: *mut FfiVec2) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let p = input.raw_state.mouse.position;
        unsafe { *out = FfiVec2 { x: p[0], y: p[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out` must point to a valid writable `FfiVec2`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_mouse_delta(out: *mut FfiVec2) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let d = input.raw_state.mouse.delta;
        unsafe { *out = FfiVec2 { x: d[0], y: d[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out` must point to a valid writable `FfiVec2`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_mouse_scroll_delta(out: *mut FfiVec2) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let s = input.raw_state.mouse.scroll_delta;
        unsafe { *out = FfiVec2 { x: s[0], y: s[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_input_mouse_locked() -> FfiBool {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.raw_state.mouse.locked)
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_mouse_visible() -> FfiBool {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.raw_state.mouse.visible)
    })
    .unwrap_or(FfiBool::TRUE)
}

// ---------------------------------------------------------------------------
// Raw gamepad queries
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn acacia_input_gamepad_count() -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.raw_state.gamepads.len() as i32
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_gamepad_is_connected(index: i32) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match input.raw_state.gamepads.get(index as usize) {
            Some(g) => FfiBool::from(g.connected),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_name(
    index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if index < 0 || out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return 0;
        };
        let name_bytes = g.name.as_bytes();
        let required = name_bytes.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return required;
        }
        let to_write = (required as usize).min(out_capacity as usize);
        unsafe { std::ptr::copy_nonoverlapping(name_bytes.as_ptr(), out_ptr, to_write) };
        required
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_gamepad_model(index: i32) -> FfiGamepadModel {
    if index < 0 {
        return FfiGamepadModel::GENERIC;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match input.raw_state.gamepads.get(index as usize) {
            Some(g) => crate::conversions::gamepad_model_to_ffi(g.model),
            None => FfiGamepadModel::GENERIC,
        }
    })
    .unwrap_or(FfiGamepadModel::GENERIC)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_is_down(
    index: i32,
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return FfiBool::FALSE;
        };
        let path = format!("Gamepad/{button}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(g.is_down(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_is_held(
    index: i32,
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return FfiBool::FALSE;
        };
        let path = format!("Gamepad/{button}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(g.is_held(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_is_up(
    index: i32,
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return FfiBool::FALSE;
        };
        let path = format!("Gamepad/{button}");
        match control_id_for(input, &path) {
            Some(id) => FfiBool::from(g.is_up(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `axis_ptr` must point to valid UTF-8 bytes of length `axis_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_axis(
    index: i32,
    axis_ptr: *const u8,
    axis_len: i32,
) -> f32 {
    if index < 0 {
        return 0.0;
    }
    let Some(axis) = (unsafe { decode_str(axis_ptr, axis_len) }) else {
        return 0.0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return 0.0;
        };
        let path = format!("Gamepad/{axis}");
        match control_id_for(input, &path) {
            Some(id) => g.axis(id),
            None => 0.0,
        }
    })
    .unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// System queries
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn acacia_input_device_count() -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.providers.devices().len() as i32
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_device_id(index: i32) -> u32 {
    if index < 0 {
        return u32::MAX;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input
            .providers
            .devices()
            .get(index as usize)
            .map(|device| device.id.0)
            .unwrap_or(u32::MAX)
    })
    .unwrap_or(u32::MAX)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_device_type(
    device_id: u32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        unsafe { write_str_to_buffer(device.device_type, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_device_name(
    device_id: u32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        unsafe { write_str_to_buffer(&device.name, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_device_control_count(device_id: u32) -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
            .map(|device| device.controls.len() as i32)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_device_control_name(
    device_id: u32,
    control_index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if control_index < 0 || out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        let Some(control) = device.controls.get(control_index as usize) else {
            return 0;
        };
        unsafe { write_str_to_buffer(control.name, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_device_control_value_kind(device_id: u32, control_index: i32) -> u8 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| control.value_type.ffi_kind())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_device_control_binding_kind(
    device_id: u32,
    control_index: i32,
) -> u8 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| control.binding_kind.ffi_kind())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_device_control_value_type_id(
    device_id: u32,
    control_index: i32,
) -> u64 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| control.value_type.type_id())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_device_control_value_schema_hash(
    device_id: u32,
    control_index: i32,
) -> u64 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| {
                input
                    .action_maps
                    .value_type_schema_hash(&control.value_type)
            })
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// # Safety
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`, and
/// `out_value` must point to writable storage.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_read_control(
    path_ptr: *const u8,
    path_len: i32,
    out_value: *mut FfiControlValue,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(path) = (unsafe { decode_str(path_ptr, path_len) }) else {
        set_last_error("invalid control path string");
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value =
            acacia_input::mapping::resolve_control_value(path, &input.raw_state, &input.interner);
        let value = validated_control_value(input, value);
        unsafe { *out_value = action_value_to_ffi_control_value(&value) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            unsafe { *out_value = action_value_to_ffi_control_value(&ActionValue::default()) };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_active_scheme(out_ptr: *mut u8, out_capacity: i32) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(scheme) = &input.active_scheme else {
            return 0;
        };
        let bytes = scheme.as_bytes();
        let required = bytes.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return required;
        }
        let to_write = (required as usize).min(out_capacity as usize);
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, to_write) };
        required
    })
    .unwrap_or(0)
}

/// # Safety
/// `scheme_ptr` must point to valid UTF-8 bytes of length `scheme_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_set_scheme(
    scheme_ptr: *const u8,
    scheme_len: i32,
) -> StatusCode {
    let Some(scheme) = (unsafe { decode_str(scheme_ptr, scheme_len) }) else {
        set_last_error("invalid scheme string");
        return StatusCode::InvalidArgument;
    };
    match with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        if input.active_scheme.as_deref() != Some(scheme) {
            let old_scheme = input.active_scheme.take();
            let new_scheme = scheme.to_string();
            input.pending_scheme_changes.push(SchemeChangedEvent {
                old_scheme,
                new_scheme: new_scheme.clone(),
            });
            input.action_maps.active_scheme = Some(new_scheme.clone());
            input.active_scheme = Some(new_scheme);
        }
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Returns the byte length of the latest new scheme name if any scheme change
/// events are pending this frame, or 0 if none. If `out_new_ptr` is non-null,
/// copies the new scheme name into the buffer (up to `out_new_capacity` bytes).
///
/// # Safety
/// `out_new_ptr` must point to a writable buffer of at least `out_new_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_drain_scheme_changes(
    out_new_ptr: *mut u8,
    out_new_capacity: i32,
) -> i32 {
    if out_new_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(latest) = input.pending_scheme_changes.last() else {
            return 0;
        };
        let bytes = latest.new_scheme.as_bytes();
        let required = bytes.len() as i32;
        if !out_new_ptr.is_null() && out_new_capacity > 0 {
            let to_write = (required as usize).min(out_new_capacity as usize);
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_new_ptr, to_write) };
        }
        required
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_has_keyboard() -> FfiBool {
    FfiBool::TRUE
}

#[no_mangle]
pub extern "C" fn acacia_input_has_mouse() -> FfiBool {
    FfiBool::TRUE
}

/// # Safety
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`, or be null.
/// `maps_ptr` must point to valid UTF-8 bytes of length `maps_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_push_context(
    name_ptr: *const u8,
    name_len: i32,
    priority: i32,
    maps_ptr: *const u8,
    maps_len: i32,
    consume_all: u8,
    modal: u8,
) -> u32 {
    let Some(name) = (unsafe { decode_str(name_ptr, name_len) }) else {
        return u32::MAX;
    };
    let maps_str = unsafe { decode_str(maps_ptr, maps_len) }.unwrap_or("");
    let maps: Vec<String> = maps_str
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        let desc = acacia_input::InputContextDescriptor {
            name: name.to_string(),
            priority,
            maps,
            consume_all: consume_all != 0,
            modal: modal != 0,
        };
        let ctx = input.context_stack.push(desc);
        ctx.id
    })
    .unwrap_or(u32::MAX)
}

#[no_mangle]
pub extern "C" fn acacia_input_pop_context(context_id: u32) -> StatusCode {
    match with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        match input.context_stack.pop(context_id) {
            Some(_) => StatusCode::Ok,
            None => {
                set_last_error("context not found");
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_input_context_consumer_bit(context_id: u32) -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match input.context_stack.consumer_bit_for(context_id) {
            Some(bit) => bit as i32,
            None => -1,
        }
    })
    .unwrap_or(-1)
}

#[no_mangle]
pub extern "C" fn acacia_input_get_frame_number() -> u64 {
    with_world(|world| world.resource::<InputResource>().frame).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_get_frame_timestamp() -> f64 {
    with_world(|world| world.resource::<InputResource>().time).unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// Drain events (for callback dispatch)
// ---------------------------------------------------------------------------

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` `FfiActionEvent` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_drain_events(
    out_ptr: *mut FfiActionEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(snapshot) = input.last_snapshot() else {
            return 0;
        };
        let count = snapshot.actions.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return count;
        }
        let to_write = count.min(out_capacity) as usize;
        for (i, action_state) in snapshot.actions.iter().take(to_write).enumerate() {
            let value = crate::conversions::action_value_to_ffi_parts(&action_state.value);
            unsafe {
                *out_ptr.add(i) = FfiActionEvent {
                    action_id: action_id_to_ffi(action_state.action_id),
                    phase: crate::conversions::action_phase_to_ffi(action_state.phase),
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
                    timestamp: snapshot.timestamp,
                    frame: snapshot.frame,
                }
            };
        }
        count
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` entries, or be null.
/// `payload_ptr` must point to a writable byte buffer of `payload_capacity`, or be null.
/// `out_payload_required` must point to writable storage, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_drain_events_with_payloads(
    out_ptr: *mut FfiActionEvent,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_payload_required: *mut i32,
) -> i32 {
    if out_capacity < 0 || payload_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(snapshot) = input.last_snapshot() else {
            if !out_payload_required.is_null() {
                unsafe { *out_payload_required = 0 };
            }
            return 0;
        };
        let payload_required =
            custom_payload_required(snapshot.actions.iter().map(|state| &state.value));
        if !out_payload_required.is_null() {
            unsafe { *out_payload_required = payload_required };
        }

        let count = snapshot.actions.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return count;
        }

        let to_write = count.min(out_capacity) as usize;
        let mut payload_cursor = 0i32;
        for (i, action_state) in snapshot.actions.iter().take(to_write).enumerate() {
            let value = crate::conversions::action_value_to_ffi_parts(&action_state.value);
            let (payload_offset, payload_len) = if value.payload_len > 0 {
                unsafe {
                    write_custom_payload(
                        &action_state.value,
                        payload_ptr,
                        payload_capacity,
                        &mut payload_cursor,
                    )
                }
            } else {
                (-1, 0)
            };
            unsafe {
                *out_ptr.add(i) = FfiActionEvent {
                    action_id: action_id_to_ffi(action_state.action_id),
                    phase: crate::conversions::action_phase_to_ffi(action_state.phase),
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
                    payload_offset,
                    payload_len,
                    timestamp: snapshot.timestamp,
                    frame: snapshot.frame,
                }
            };
        }
        count
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Cursor
// ---------------------------------------------------------------------------

/// Ensure `CursorState` resource exists, inserting a default if absent.
fn ensure_cursor_state(world: &mut acacia_ecs::world::World) -> &mut acacia_input::CursorState {
    if world.get_resource::<acacia_input::CursorState>().is_none() {
        world.insert_resource(acacia_input::CursorState::new());
    }
    world.resource_mut::<acacia_input::CursorState>()
}

/// Set a custom cursor texture. Pass `texture_handle = 0` to restore the
/// default OS cursor.
#[no_mangle]
pub extern "C" fn acacia_cursor_set_custom(
    texture_handle: u64,
    hotspot_x: f32,
    hotspot_y: f32,
    mode: u8,
) -> StatusCode {
    match with_world_mut(|world| {
        let cursor = ensure_cursor_state(world);
        cursor.set_custom(texture_handle, hotspot_x, hotspot_y, mode);
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set cursor visibility. `visible = 1` means visible, `0` means hidden.
#[no_mangle]
pub extern "C" fn acacia_cursor_set_visible(visible: u8) -> StatusCode {
    match with_world_mut(|world| {
        let cursor = ensure_cursor_state(world);
        cursor.visible = visible != 0;
        cursor.dirty = true;
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set cursor lock mode. `mode`: 0 = None, 1 = Locked, 2 = Confined.
#[no_mangle]
pub extern "C" fn acacia_cursor_set_lock_mode(mode: u8) -> StatusCode {
    match with_world_mut(|world| {
        let cursor = ensure_cursor_state(world);
        cursor.lock_mode = acacia_input::CursorLockMode::from_u8(mode);
        cursor.dirty = true;
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;
    use acacia_input::{
        ActionId, ActionPhase, ActionValue, DeviceId, InputResource, RawInputEvent,
    };

    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    use super::*;

    fn setup_world_with_input() -> World {
        let mut world = World::new();
        world.insert_resource(InputResource::new());
        world
    }

    fn setup_world_with_typed_action(action_name: &str, action_type: &str) -> (World, u32) {
        setup_world_with_typed_value_action(action_name, action_type, None)
    }

    fn setup_world_with_typed_value_action(
        action_name: &str,
        action_type: &str,
        value_type: Option<&str>,
    ) -> (World, u32) {
        let value_line = value_type
            .map(|value| format!("value = \"{value}\""))
            .unwrap_or_default();
        let schema_lines = value_type
            .and_then(
                |value| match acacia_input::ActionValueType::from_editor_name(value) {
                    acacia_input::ActionValueType::Custom(_) => Some(format!(
                        r#"[valueTypes.{value}]
fields = [
  {{ name = "B0", type = "Button" }},
  {{ name = "B1", type = "Button" }},
  {{ name = "B2", type = "Button" }},
  {{ name = "B3", type = "Button" }},
]
"#
                    )),
                    _ => None,
                },
            )
            .unwrap_or_default();
        let toml_str = format!(
            r#"
[input]
{schema_lines}
[input.maps.Test.actions.{action_name}]
type = "{action_type}"
{value_line}
[[input.maps.Test.actions.{action_name}.bindings]]
path = "Keyboard/Space"
"#
        );
        let config = acacia_input::config::InputConfig::from_toml(&toml_str).unwrap();
        let res = InputResource::with_config(&config).unwrap();
        let action_path = format!("Test/{action_name}");
        let action_id = res.interner.lookup(&action_path).unwrap();
        let mut world = World::new();
        world.insert_resource(res);
        (world, action_id)
    }

    fn setup_world_with_zero_byte_custom_value_action(
        action_name: &str,
        value_name: &str,
    ) -> (World, u32) {
        let toml_str = format!(
            r#"
[input]
[valueTypes.{value_name}]
fields = []
[input.maps.Test.actions.{action_name}]
type = "PassThrough"
value = "{value_name}"
[[input.maps.Test.actions.{action_name}.bindings]]
path = "Keyboard/Space"
"#
        );
        let config = acacia_input::config::InputConfig::from_toml(&toml_str).unwrap();
        let res = InputResource::with_config(&config).unwrap();
        let action_path = format!("Test/{action_name}");
        let action_id = res.interner.lookup(&action_path).unwrap();
        let mut world = World::new();
        world.insert_resource(res);
        (world, action_id)
    }

    fn register_four_byte_custom_schema(input: &mut InputResource, name: &str) {
        let type_id = acacia_input::custom_value_type_id(name);
        input.action_maps.value_schemas.insert(
            type_id,
            acacia_input::CustomValueSchema {
                name: name.to_string(),
                type_id,
                schema_hash: acacia_input::custom_value_schema_hash(
                    name,
                    [
                        ("B0", "bool"),
                        ("B1", "bool"),
                        ("B2", "bool"),
                        ("B3", "bool"),
                    ],
                ),
                payload_size: 4,
                actuation: acacia_input::CustomValueActuation::PayloadNonEmpty,
                fields: vec![
                    acacia_input::CustomValueFieldSchema {
                        name: "B0".to_string(),
                        field_type: "bool".to_string(),
                        offset: 0,
                        size: 1,
                    },
                    acacia_input::CustomValueFieldSchema {
                        name: "B1".to_string(),
                        field_type: "bool".to_string(),
                        offset: 1,
                        size: 1,
                    },
                    acacia_input::CustomValueFieldSchema {
                        name: "B2".to_string(),
                        field_type: "bool".to_string(),
                        offset: 2,
                        size: 1,
                    },
                    acacia_input::CustomValueFieldSchema {
                        name: "B3".to_string(),
                        field_type: "bool".to_string(),
                        offset: 3,
                        size: 1,
                    },
                ],
            },
        );
    }

    fn register_zero_byte_custom_schema(input: &mut InputResource, name: &str) {
        let type_id = acacia_input::custom_value_type_id(name);
        input.action_maps.value_schemas.insert(
            type_id,
            acacia_input::CustomValueSchema {
                name: name.to_string(),
                type_id,
                schema_hash: acacia_input::custom_value_schema_hash(
                    name,
                    std::iter::empty::<(&str, &str)>(),
                ),
                payload_size: 0,
                actuation: acacia_input::CustomValueActuation::PayloadNonEmpty,
                fields: Vec::new(),
            },
        );
    }

    fn setup_world_with_action(action_name: &str) -> (World, u32) {
        setup_world_with_typed_action(action_name, "Button")
    }

    struct StaticProvider {
        devices: Vec<acacia_input::provider::DeviceInfo>,
    }

    impl acacia_input::InputProvider for StaticProvider {
        fn poll(&mut self, _events: &mut Vec<RawInputEvent>) {}

        fn devices(&self) -> &[acacia_input::provider::DeviceInfo] {
            &self.devices
        }

        fn set_haptics(
            &mut self,
            _device_id: DeviceId,
            _low: f32,
            _high: f32,
            _duration_secs: f32,
        ) {
        }

        fn stop_haptics(&mut self, _device_id: DeviceId) {}
    }

    // --- find_action ---

    #[test]
    fn find_action_null_ptr_returns_zero() {
        let id = unsafe { acacia_input_find_action(std::ptr::null(), 5) };
        assert_eq!(id, 0);
    }

    #[test]
    fn find_action_negative_len_returns_zero() {
        let name = b"Jump";
        let id = unsafe { acacia_input_find_action(name.as_ptr(), -1) };
        assert_eq!(id, 0);
    }

    #[test]
    fn find_action_invalid_utf8_returns_zero() {
        let bad = [0xFF, 0xFE];
        let id = unsafe { acacia_input_find_action(bad.as_ptr(), bad.len() as i32) };
        assert_eq!(id, 0);
    }

    #[test]
    fn find_action_no_world_returns_zero() {
        clear_world_ptr();
        let name = b"Test/Jump";
        let id = unsafe { acacia_input_find_action(name.as_ptr(), name.len() as i32) };
        assert_eq!(id, 0);
    }

    #[test]
    fn find_action_with_world_finds_interned_action() {
        let (mut world, expected_id) = setup_world_with_action("Jump");
        set_world_ptr(&mut world as *mut World);
        let name = b"Test/Jump";
        let id = unsafe { acacia_input_find_action(name.as_ptr(), name.len() as i32) };
        assert_eq!(id, expected_id as u64 + 1);
        clear_world_ptr();
    }

    #[test]
    fn find_action_unknown_name_returns_zero() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let name = b"Unknown/Action";
        let id = unsafe { acacia_input_find_action(name.as_ptr(), name.len() as i32) };
        assert_eq!(id, 0);
        clear_world_ptr();
    }

    #[test]
    fn action_value_kind_no_world_returns_none() {
        clear_world_ptr();
        assert_eq!(acacia_input_action_value_kind(1), 0);
    }

    #[test]
    fn action_value_kind_reports_declared_type() {
        let (mut world, jump_id) = setup_world_with_typed_action("Jump", "Button");
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_action_value_kind(jump_id as u64 + 1), 1);
        clear_world_ptr();

        let (mut world, aim_id) = setup_world_with_typed_action("Aim", "Axis");
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_action_value_kind(aim_id as u64 + 1), 2);
        clear_world_ptr();

        let (mut world, move_id) = setup_world_with_typed_action("Move", "Vector2");
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_action_value_kind(move_id as u64 + 1), 3);
        clear_world_ptr();

        let (mut world, pose_id) =
            setup_world_with_typed_value_action("HandPose", "PassThrough", Some("Pose"));
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_action_value_kind(pose_id as u64 + 1), 6);
        clear_world_ptr();

        let (mut world, custom_id) =
            setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_action_value_kind(custom_id as u64 + 1), 255);
        clear_world_ptr();
    }

    #[test]
    fn action_value_type_id_reports_custom_hash() {
        let (mut world, custom_id) =
            setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
        set_world_ptr(&mut world as *mut World);

        assert_eq!(
            acacia_input_action_value_type_id(custom_id as u64 + 1),
            acacia_input::custom_value_type_id("HandJoint")
        );

        clear_world_ptr();
    }

    // --- is_pressed / was_pressed / was_released ---

    #[test]
    fn is_pressed_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_is_pressed(1), FfiBool::FALSE);
    }

    #[test]
    fn is_pressed_with_world_no_intents_returns_false() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_is_pressed(1), FfiBool::FALSE);
        clear_world_ptr();
    }

    #[test]
    fn is_pressed_with_intent() {
        let (mut world, action_id) = setup_world_with_action("Jump");
        {
            let input = world.resource_mut::<InputResource>();
            input.intent_log.push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Started,
                value: ActionValue::Bool(true),
                timestamp: 0.1,
                frame: 1,
                consumed: 0,
            });
        }
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_is_pressed(action_id as u64 + 1), FfiBool::TRUE);
        clear_world_ptr();
    }

    #[test]
    fn was_pressed_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_was_pressed(1), FfiBool::FALSE);
    }

    #[test]
    fn was_released_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_was_released(1), FfiBool::FALSE);
    }

    // --- get_value ---

    #[test]
    fn get_value_null_returns_invalid_argument() {
        let status = unsafe { acacia_input_get_value(1, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn get_value_no_world_writes_zero() {
        clear_world_ptr();
        let mut value: f32 = 999.0;
        let status = unsafe { acacia_input_get_value(1, &mut value as *mut f32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value, 0.0);
    }

    #[test]
    fn get_value_with_axis_intent() {
        let (mut world, action_id) = setup_world_with_action("Aim");
        {
            let input = world.resource_mut::<InputResource>();
            input.intent_log.push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::Axis(0.75),
                timestamp: 0.1,
                frame: 1,
                consumed: 0,
            });
        }
        set_world_ptr(&mut world as *mut World);
        let mut value: f32 = 0.0;
        let status =
            unsafe { acacia_input_get_value(action_id as u64 + 1, &mut value as *mut f32) };
        assert_eq!(status, StatusCode::Ok);
        assert!((value - 0.75).abs() < 1e-6);
        clear_world_ptr();
    }

    // --- get_value_bool ---

    #[test]
    fn get_value_bool_no_world_returns_false() {
        clear_world_ptr();
        let result = unsafe { acacia_input_get_value_bool(1) };
        assert_eq!(result, FfiBool::FALSE);
    }

    // --- get_value_vec2 ---

    #[test]
    fn get_value_vec2_null_returns_invalid_argument() {
        let status = unsafe { acacia_input_get_value_vec2(1, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn get_value_vec2_no_world_writes_zero() {
        clear_world_ptr();
        let mut v = FfiVec2 { x: 99.0, y: 99.0 };
        let status = unsafe { acacia_input_get_value_vec2(1, &mut v as *mut FfiVec2) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(v.x, 0.0);
        assert_eq!(v.y, 0.0);
    }

    #[test]
    fn get_value_tagged_null_returns_invalid_argument() {
        let status = unsafe { acacia_input_get_value_tagged(1, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn get_value_tagged_no_world_writes_none() {
        clear_world_ptr();
        let mut value = FfiControlValue {
            value_type: 99,
            value_f0: 1.0,
            value_f1: 1.0,
            value_f2: 1.0,
            value_f3: 1.0,
            value_f4: 1.0,
            value_f5: 1.0,
            value_f6: 1.0,
            custom_type_id: 99,
            custom_schema_hash: 99,
            custom_actuated: 99,
            payload_len: 99,
        };
        let status = unsafe { acacia_input_get_value_tagged(1, &mut value) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 0);
        assert_eq!(value.payload_len, 0);
    }

    #[test]
    fn get_value_tagged_reads_pose_value() {
        let (mut world, action_id) =
            setup_world_with_typed_value_action("HandPose", "PassThrough", Some("Pose"));
        {
            let input = world.resource_mut::<InputResource>();
            input.intent_log.push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::Pose {
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.5, 0.0, 0.8660254],
                },
                timestamp: 0.1,
                frame: 1,
                consumed: 0,
            });
        }
        set_world_ptr(&mut world as *mut World);

        let mut value = ffi_control_value_none();
        let status = unsafe { acacia_input_get_value_tagged(action_id as u64 + 1, &mut value) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 6);
        assert_eq!(value.value_f0, 1.0);
        assert_eq!(value.value_f1, 2.0);
        assert_eq!(value.value_f2, 3.0);
        assert_eq!(value.value_f3, 0.0);
        assert_eq!(value.value_f4, 0.5);
        assert_eq!(value.value_f5, 0.0);
        assert_eq!(value.value_f6, 0.8660254);

        clear_world_ptr();
    }

    #[test]
    fn get_value_custom_reads_matching_payload() {
        let (mut world, action_id) =
            setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
        let type_id = acacia_input::custom_value_type_id("HandJoint");
        {
            let input = world.resource_mut::<InputResource>();
            let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
            input.intent_log.push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
                timestamp: 0.1,
                frame: 1,
                consumed: 0,
            });
        }
        set_world_ptr(&mut world as *mut World);

        let mut required = -1;
        let status = unsafe {
            acacia_input_get_value_custom(
                action_id as u64 + 1,
                type_id,
                acacia_input_action_value_schema_hash(action_id as u64 + 1),
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 4);

        let mut payload = [0u8; 4];
        let status = unsafe {
            acacia_input_get_value_custom(
                action_id as u64 + 1,
                type_id,
                acacia_input_action_value_schema_hash(action_id as u64 + 1),
                payload.as_mut_ptr(),
                payload.len() as i32,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 4);
        assert_eq!(payload, [1, 2, 3, 4]);

        clear_world_ptr();
    }

    #[test]
    fn get_value_custom_distinguishes_empty_payload_from_missing_value() {
        let (mut world, action_id) =
            setup_world_with_zero_byte_custom_value_action("Marker", "Marker");
        let type_id = acacia_input::custom_value_type_id("Marker");
        let schema_hash = world
            .resource::<InputResource>()
            .action_maps
            .custom_value_schema_hash(type_id);
        set_world_ptr(&mut world as *mut World);

        let mut required = -1;
        let status = unsafe {
            acacia_input_get_value_custom(
                action_id as u64 + 1,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(required, 0);

        clear_world_ptr();
        {
            let input = world.resource_mut::<InputResource>();
            input.intent_log.push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, []),
                timestamp: 0.1,
                frame: 1,
                consumed: 0,
            });
        }
        set_world_ptr(&mut world as *mut World);

        required = -1;
        let status = unsafe {
            acacia_input_get_value_custom(
                action_id as u64 + 1,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 0);

        clear_world_ptr();
    }

    // --- get_phase ---

    #[test]
    fn get_phase_no_world_returns_waiting() {
        clear_world_ptr();
        assert_eq!(acacia_input_get_phase(1), FfiActionPhase::WAITING);
    }

    // --- was_performed_within / was_released_within ---

    #[test]
    fn was_performed_within_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_was_performed_within(1, 1.0), FfiBool::FALSE);
    }

    #[test]
    fn was_released_within_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_was_released_within(1, 1.0), FfiBool::FALSE);
    }

    // --- phase_duration ---

    #[test]
    fn phase_duration_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_input_phase_duration(1), 0.0);
    }

    // --- press_count ---

    #[test]
    fn press_count_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_input_press_count(1, 1.0), 0);
    }

    // --- read_history ---

    #[test]
    fn read_history_null_ptr_returns_count() {
        clear_world_ptr();
        let count = unsafe { acacia_input_read_history(1, 1.0, std::ptr::null_mut(), 0) };
        assert_eq!(count, 0);
    }

    #[test]
    fn read_history_negative_capacity_returns_zero() {
        let count = unsafe { acacia_input_read_history(1, 1.0, std::ptr::null_mut(), -1) };
        assert_eq!(count, 0);
    }

    #[test]
    fn read_history_with_payloads_copies_custom_payload() {
        let (mut world, action_id) =
            setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
        let type_id = acacia_input::custom_value_type_id("HandJoint");
        {
            let input = world.resource_mut::<InputResource>();
            let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
            input.time = 0.1;
            input.intent_log.push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, [9, 8, 7, 6]),
                timestamp: 0.1,
                frame: 1,
                consumed: 0,
            });
        }
        set_world_ptr(&mut world as *mut World);
        let schema_hash = acacia_input_action_value_schema_hash(action_id as u64 + 1);

        let mut payload_required = 0;
        let count = unsafe {
            acacia_input_read_history_with_payloads(
                action_id as u64 + 1,
                1.0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                &mut payload_required,
            )
        };
        assert_eq!(count, 1);
        assert_eq!(payload_required, 4);

        let mut entry = FfiIntentEntry {
            action_id: 0,
            phase: FfiActionPhase::WAITING,
            value_type: 0,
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
            payload_offset: -1,
            payload_len: 0,
            timestamp: 0.0,
            frame: 0,
            consumed: 0,
        };
        let mut payload = [0u8; 4];
        let count = unsafe {
            acacia_input_read_history_with_payloads(
                action_id as u64 + 1,
                1.0,
                &mut entry,
                1,
                payload.as_mut_ptr(),
                payload.len() as i32,
                &mut payload_required,
            )
        };
        assert_eq!(count, 1);
        assert_eq!(entry.value_type, 255);
        assert_eq!(entry.custom_type_id, type_id);
        assert_eq!(entry.custom_schema_hash, schema_hash);
        assert_eq!(entry.custom_actuated, 1);
        assert_eq!(entry.payload_offset, 0);
        assert_eq!(entry.payload_len, 4);
        assert_eq!(payload, [9, 8, 7, 6]);

        clear_world_ptr();
    }

    // --- consume ---

    #[test]
    fn consume_no_world_returns_error() {
        clear_world_ptr();
        assert_eq!(acacia_input_consume(1, 0), StatusCode::InternalError);
    }

    #[test]
    fn consume_with_world_succeeds() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_consume(1, 0), StatusCode::Ok);
        clear_world_ptr();
    }

    // --- keyboard ---

    #[test]
    fn keyboard_is_down_null_returns_false() {
        let result = unsafe { acacia_input_keyboard_is_down(std::ptr::null(), 0) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn keyboard_is_down_no_world_returns_false() {
        clear_world_ptr();
        let key = b"Space";
        let result = unsafe { acacia_input_keyboard_is_down(key.as_ptr(), key.len() as i32) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn keyboard_is_held_null_returns_false() {
        let result = unsafe { acacia_input_keyboard_is_held(std::ptr::null(), 0) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn keyboard_is_up_null_returns_false() {
        let result = unsafe { acacia_input_keyboard_is_up(std::ptr::null(), 0) };
        assert_eq!(result, FfiBool::FALSE);
    }

    // --- mouse ---

    #[test]
    fn mouse_is_down_null_returns_false() {
        let result = unsafe { acacia_input_mouse_is_down(std::ptr::null(), 0) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn mouse_position_null_returns_invalid_argument() {
        let status = unsafe { acacia_input_mouse_position(std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn mouse_position_no_world_writes_zero() {
        clear_world_ptr();
        let mut v = FfiVec2 { x: 99.0, y: 99.0 };
        let status = unsafe { acacia_input_mouse_position(&mut v as *mut FfiVec2) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(v.x, 0.0);
        assert_eq!(v.y, 0.0);
    }

    #[test]
    fn mouse_delta_null_returns_invalid_argument() {
        let status = unsafe { acacia_input_mouse_delta(std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn mouse_scroll_delta_null_returns_invalid_argument() {
        let status = unsafe { acacia_input_mouse_scroll_delta(std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn mouse_locked_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_mouse_locked(), FfiBool::FALSE);
    }

    #[test]
    fn mouse_visible_no_world_returns_true() {
        clear_world_ptr();
        assert_eq!(acacia_input_mouse_visible(), FfiBool::TRUE);
    }

    // --- gamepad ---

    #[test]
    fn gamepad_count_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_input_gamepad_count(), 0);
    }

    #[test]
    fn gamepad_is_connected_negative_index_returns_false() {
        assert_eq!(acacia_input_gamepad_is_connected(-1), FfiBool::FALSE);
    }

    #[test]
    fn gamepad_is_connected_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_input_gamepad_is_connected(0), FfiBool::FALSE);
    }

    #[test]
    fn gamepad_name_no_world_returns_zero() {
        clear_world_ptr();
        let len = unsafe { acacia_input_gamepad_name(0, std::ptr::null_mut(), 0) };
        assert_eq!(len, 0);
    }

    #[test]
    fn gamepad_model_negative_index_returns_generic() {
        assert_eq!(acacia_input_gamepad_model(-1), FfiGamepadModel::GENERIC);
    }

    #[test]
    fn gamepad_is_down_negative_index_returns_false() {
        let btn = b"South";
        let result = unsafe { acacia_input_gamepad_is_down(-1, btn.as_ptr(), btn.len() as i32) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn gamepad_axis_negative_index_returns_zero() {
        let axis = b"LeftStickX";
        let result = unsafe { acacia_input_gamepad_axis(-1, axis.as_ptr(), axis.len() as i32) };
        assert_eq!(result, 0.0);
    }

    // --- system ---

    #[test]
    fn active_scheme_no_world_returns_zero() {
        clear_world_ptr();
        let len = unsafe { acacia_input_active_scheme(std::ptr::null_mut(), 0) };
        assert_eq!(len, 0);
    }

    #[test]
    fn active_scheme_with_world_no_scheme_returns_zero() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let len = unsafe { acacia_input_active_scheme(std::ptr::null_mut(), 0) };
        assert_eq!(len, 0);
        clear_world_ptr();
    }

    #[test]
    fn has_keyboard_returns_true() {
        assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
    }

    #[test]
    fn has_mouse_returns_true() {
        assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
    }

    // --- provider device descriptors ---

    #[test]
    fn device_descriptors_read_provider_devices_and_controls() {
        let mut world = World::new();
        let mut input = InputResource::new();
        input.set_provider(Box::new(
            acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
        ));
        world.insert_resource(input);
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_input_device_count(), 2);
        let keyboard_id = acacia_input_device_id(0);
        assert_ne!(keyboard_id, u32::MAX);

        let mut device_type = [0u8; 32];
        let type_len =
            unsafe { acacia_input_device_type(keyboard_id, device_type.as_mut_ptr(), 32) };
        assert_eq!(&device_type[..type_len as usize], b"Keyboard");

        let control_count = acacia_input_device_control_count(keyboard_id);
        assert!(control_count > 0);
        let mut control_name = [0u8; 32];
        let control_len = unsafe {
            acacia_input_device_control_name(keyboard_id, 0, control_name.as_mut_ptr(), 32)
        };
        assert_eq!(&control_name[..control_len as usize], b"Space");
        assert_eq!(acacia_input_device_control_value_kind(keyboard_id, 0), 1);
        assert_eq!(
            acacia_input_device_control_binding_kind(keyboard_id, 0),
            acacia_input::ControlBindingKind::Button.ffi_kind()
        );

        clear_world_ptr();
    }

    #[test]
    fn device_descriptors_report_custom_value_type_id() {
        let type_id = acacia_input::custom_value_type_id("HandJoint");
        let mut world = World::new();
        let mut input = InputResource::new();
        input.set_provider(Box::new(StaticProvider {
            devices: vec![acacia_input::provider::DeviceInfo {
                id: DeviceId(7),
                device_type: "XRController",
                name: "XR Left".to_string(),
                controls: vec![acacia_input::provider::ControlInfo::typed(
                    "Joint",
                    acacia_input::ControlBindingKind::None,
                    acacia_input::ActionValueType::Custom("HandJoint".to_string()),
                )],
            }],
        }));
        world.insert_resource(input);
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_input_device_count(), 1);
        assert_eq!(acacia_input_device_control_value_kind(7, 0), 255);
        assert_eq!(acacia_input_device_control_value_type_id(7, 0), type_id);
        assert_eq!(acacia_input_device_control_binding_kind(7, 0), 0);

        clear_world_ptr();
    }

    #[test]
    fn device_descriptor_invalid_indices_return_empty_values() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_input_device_id(-1), u32::MAX);
        assert_eq!(acacia_input_device_control_count(999), 0);
        assert_eq!(acacia_input_device_control_value_kind(999, 0), 0);
        assert_eq!(acacia_input_device_control_binding_kind(999, 0), 0);
        assert_eq!(acacia_input_device_control_value_type_id(999, 0), 0);

        clear_world_ptr();
    }

    // --- raw control read ---

    #[test]
    fn read_control_null_out_returns_invalid_argument() {
        let path = b"Keyboard/Space";
        let status = unsafe {
            acacia_input_read_control(path.as_ptr(), path.len() as i32, std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn read_control_custom_provider_path_returns_tagged_value() {
        let mut world = setup_world_with_input();
        {
            let input = world.resource_mut::<InputResource>();
            acacia_input::plugin::process_raw_event(
                &RawInputEvent {
                    device_id: DeviceId(42),
                    control_path: "VRController/Left/Trigger".to_string(),
                    value: ActionValue::Axis(0.75),
                },
                &mut input.raw_state,
                &mut input.interner,
            );
        }
        set_world_ptr(&mut world as *mut World);

        let path = b"VRController/Left/Trigger";
        let mut value = FfiControlValue {
            value_type: 0,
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
        };
        let status =
            unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 2);
        assert!((value.value_f0 - 0.75).abs() < 1e-6);
        assert_eq!(value.value_f1, 0.0);

        clear_world_ptr();
    }

    #[test]
    fn read_control_custom_provider_path_returns_payload() {
        let mut world = setup_world_with_input();
        let type_id = acacia_input::custom_value_type_id("HandJoint");
        let schema_hash;
        {
            let input = world.resource_mut::<InputResource>();
            register_four_byte_custom_schema(input, "HandJoint");
            schema_hash = input.action_maps.custom_value_schema_hash(type_id);
            acacia_input::plugin::process_raw_event(
                &RawInputEvent {
                    device_id: DeviceId(42),
                    control_path: "XRController/Left/Joint".to_string(),
                    value: ActionValue::custom(type_id, schema_hash, [5, 6, 7, 8]),
                },
                &mut input.raw_state,
                &mut input.interner,
            );
        }
        set_world_ptr(&mut world as *mut World);

        let path = b"XRController/Left/Joint";
        let mut value = FfiControlValue {
            value_type: 0,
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
        };
        let status =
            unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 255);
        assert_eq!(value.custom_type_id, type_id);
        assert_eq!(value.custom_schema_hash, schema_hash);
        assert_eq!(value.custom_actuated, 1);
        assert_eq!(value.payload_len, 4);

        let mut payload = [0u8; 4];
        let mut required = -1;
        let status = unsafe {
            acacia_input_read_control_custom(
                path.as_ptr(),
                path.len() as i32,
                type_id,
                schema_hash,
                payload.as_mut_ptr(),
                payload.len() as i32,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 4);
        assert_eq!(payload, [5, 6, 7, 8]);

        clear_world_ptr();
    }

    #[test]
    fn read_control_custom_distinguishes_empty_payload_from_missing_value() {
        let mut world = setup_world_with_input();
        let type_id = acacia_input::custom_value_type_id("Marker");
        let schema_hash;
        {
            let input = world.resource_mut::<InputResource>();
            register_zero_byte_custom_schema(input, "Marker");
            schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        }
        set_world_ptr(&mut world as *mut World);

        let path = b"XRController/Left/Marker";
        let mut required = -1;
        let status = unsafe {
            acacia_input_read_control_custom(
                path.as_ptr(),
                path.len() as i32,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(required, 0);

        clear_world_ptr();
        {
            let input = world.resource_mut::<InputResource>();
            acacia_input::plugin::process_raw_event(
                &RawInputEvent {
                    device_id: DeviceId(42),
                    control_path: "XRController/Left/Marker".to_string(),
                    value: ActionValue::custom(type_id, schema_hash, []),
                },
                &mut input.raw_state,
                &mut input.interner,
            );
        }
        set_world_ptr(&mut world as *mut World);

        required = -1;
        let status = unsafe {
            acacia_input_read_control_custom(
                path.as_ptr(),
                path.len() as i32,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 0);

        clear_world_ptr();
    }

    #[test]
    fn read_control_custom_provider_path_returns_vector3() {
        let mut world = setup_world_with_input();
        {
            let input = world.resource_mut::<InputResource>();
            acacia_input::plugin::process_raw_event(
                &RawInputEvent {
                    device_id: DeviceId(42),
                    control_path: "XRController/Left/Velocity".to_string(),
                    value: ActionValue::Vector3([1.0, 2.0, 3.0]),
                },
                &mut input.raw_state,
                &mut input.interner,
            );
        }
        set_world_ptr(&mut world as *mut World);

        let path = b"XRController/Left/Velocity";
        let mut value = ffi_control_value_none();
        let status =
            unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 4);
        assert_eq!(value.value_f0, 1.0);
        assert_eq!(value.value_f1, 2.0);
        assert_eq!(value.value_f2, 3.0);

        clear_world_ptr();
    }

    #[test]
    fn read_control_mouse_scroll_delta_uses_public_control_name() {
        let mut world = setup_world_with_input();
        {
            let input = world.resource_mut::<InputResource>();
            acacia_input::plugin::process_raw_event(
                &RawInputEvent {
                    device_id: DeviceId(1),
                    control_path: "Mouse/ScrollDelta".to_string(),
                    value: ActionValue::Vector2([0.0, 2.0]),
                },
                &mut input.raw_state,
                &mut input.interner,
            );
        }
        set_world_ptr(&mut world as *mut World);

        let path = b"Mouse/ScrollDelta";
        let mut value = FfiControlValue {
            value_type: 0,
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
        };
        let status =
            unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 3);
        assert_eq!(value.value_f0, 0.0);
        assert_eq!(value.value_f1, 2.0);

        clear_world_ptr();
    }

    // --- push/pop context ---

    #[test]
    fn push_context_null_name_returns_max() {
        let id =
            unsafe { acacia_input_push_context(std::ptr::null(), 0, 0, std::ptr::null(), 0, 0, 0) };
        assert_eq!(id, u32::MAX);
    }

    #[test]
    fn push_context_no_world_returns_max() {
        clear_world_ptr();
        let name = b"test";
        let id = unsafe {
            acacia_input_push_context(
                name.as_ptr(),
                name.len() as i32,
                0,
                std::ptr::null(),
                0,
                0,
                0,
            )
        };
        assert_eq!(id, u32::MAX);
    }

    #[test]
    fn push_pop_context_round_trip() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let name = b"gameplay";
        let maps = b"Gameplay";
        let id = unsafe {
            acacia_input_push_context(
                name.as_ptr(),
                name.len() as i32,
                0,
                maps.as_ptr(),
                maps.len() as i32,
                0,
                0,
            )
        };
        assert_ne!(id, u32::MAX);
        assert_eq!(acacia_input_pop_context(id), StatusCode::Ok);
        clear_world_ptr();
    }

    #[test]
    fn pop_context_no_world_returns_error() {
        clear_world_ptr();
        assert_eq!(acacia_input_pop_context(0), StatusCode::InternalError);
    }

    #[test]
    fn pop_context_unknown_id_returns_invalid() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_input_pop_context(999), StatusCode::InvalidArgument);
        clear_world_ptr();
    }

    // --- context consumer bit ---

    #[test]
    fn context_consumer_bit_no_world_returns_negative() {
        clear_world_ptr();
        assert_eq!(acacia_input_context_consumer_bit(0), -1);
    }

    // --- frame ---

    #[test]
    fn get_frame_number_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_input_get_frame_number(), 0);
    }

    #[test]
    fn get_frame_timestamp_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_input_get_frame_timestamp(), 0.0);
    }

    // --- drain events ---

    #[test]
    fn drain_events_null_ptr_returns_count() {
        clear_world_ptr();
        let count = unsafe { acacia_input_drain_events(std::ptr::null_mut(), 0) };
        assert_eq!(count, 0);
    }

    #[test]
    fn drain_events_negative_capacity_returns_zero() {
        let count = unsafe { acacia_input_drain_events(std::ptr::null_mut(), -1) };
        assert_eq!(count, 0);
    }

    #[test]
    fn drain_events_with_payloads_copies_custom_payload() {
        let (mut world, action_id) =
            setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
        let type_id = acacia_input::custom_value_type_id("HandJoint");
        {
            let input = world.resource_mut::<InputResource>();
            let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
            input.inject_frame_input(acacia_input::FrameInput {
                frame: 9,
                timestamp: 0.25,
                actions: vec![acacia_input::FrameActionState {
                    action_id: ActionId(action_id),
                    phase: ActionPhase::Performed,
                    value: ActionValue::custom(type_id, schema_hash, [3, 1, 4, 1]),
                }],
            });
            input.poll_tick();
        }
        set_world_ptr(&mut world as *mut World);
        let schema_hash = acacia_input_action_value_schema_hash(action_id as u64 + 1);

        let mut payload_required = 0;
        let count = unsafe {
            acacia_input_drain_events_with_payloads(
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                &mut payload_required,
            )
        };
        assert_eq!(count, 1);
        assert_eq!(payload_required, 4);

        let mut event = FfiActionEvent {
            action_id: 0,
            phase: FfiActionPhase::WAITING,
            value_type: 0,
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
            payload_offset: -1,
            payload_len: 0,
            timestamp: 0.0,
            frame: 0,
        };
        let mut payload = [0u8; 4];
        let count = unsafe {
            acacia_input_drain_events_with_payloads(
                &mut event,
                1,
                payload.as_mut_ptr(),
                payload.len() as i32,
                &mut payload_required,
            )
        };
        assert_eq!(count, 1);
        assert_eq!(event.action_id, action_id as u64 + 1);
        assert_eq!(event.value_type, 255);
        assert_eq!(event.custom_type_id, type_id);
        assert_eq!(event.custom_schema_hash, schema_hash);
        assert_eq!(event.custom_actuated, 1);
        assert_eq!(event.payload_offset, 0);
        assert_eq!(event.payload_len, 4);
        assert_eq!(payload, [3, 1, 4, 1]);

        clear_world_ptr();
    }

    // --- set scheme ---

    #[test]
    fn set_scheme_changes_active_scheme() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let scheme = b"gamepad";
        let status = unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        let mut buf = [0u8; 64];
        let len = unsafe { acacia_input_active_scheme(buf.as_mut_ptr(), 64) };
        assert_eq!(&buf[..len as usize], b"gamepad");
        clear_world_ptr();
    }

    #[test]
    fn set_scheme_same_value_is_noop() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let scheme = b"gamepad";
        unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
        // Clear the event from the first set
        let input = world.resource_mut::<InputResource>();
        input.pending_scheme_changes.clear();
        set_world_ptr(&mut world as *mut World);
        // Set again with same value
        unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
        let input = world.resource::<InputResource>();
        assert!(input.pending_scheme_changes.is_empty());
        clear_world_ptr();
    }

    #[test]
    fn set_scheme_null_ptr_returns_invalid() {
        let status = unsafe { acacia_input_set_scheme(std::ptr::null(), 5) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn set_scheme_no_world_returns_error() {
        clear_world_ptr();
        let scheme = b"gamepad";
        let status = unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- drain scheme changes ---

    #[test]
    fn drain_scheme_changes_returns_zero_when_none() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let count = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
        assert_eq!(count, 0);
        clear_world_ptr();
    }

    #[test]
    fn drain_scheme_changes_returns_len_and_copies_name() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let scheme = b"keyboard_mouse";
        unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
        let mut buf = [0u8; 64];
        let len = unsafe { acacia_input_drain_scheme_changes(buf.as_mut_ptr(), 64) };
        assert_eq!(len, 14);
        assert_eq!(&buf[..14], b"keyboard_mouse");
        clear_world_ptr();
    }

    #[test]
    fn drain_scheme_changes_null_buffer_returns_len() {
        let mut world = setup_world_with_input();
        set_world_ptr(&mut world as *mut World);
        let scheme = b"touch";
        unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
        let len = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
        assert_eq!(len, 5);
        clear_world_ptr();
    }
}

use super::common::{action_id_from_ffi, custom_payload_required, write_custom_payload};
use acacia_input::InputResource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiActionPhase, FfiBool, FfiIntentEntry, StatusCode};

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

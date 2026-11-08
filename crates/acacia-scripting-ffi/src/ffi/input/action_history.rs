use super::common::{action_id_from_ffi, custom_payload_required, write_custom_payload};
use super::user_access::read_user;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{FfiActionPhase, FfiBool, FfiIntentEntry};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_phase(user_index: i32, action_id: u64) -> FfiActionPhase {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiActionPhase::WAITING;
    };
    read_user(user_index, |input, user| {
        let rings = &user.intent_log;
        let val = rings.current_value(action_id);
        if val.as_bool() {
            if user
                .intent_log
                .was_pressed_this_frame(action_id, input.frame)
            {
                FfiActionPhase::STARTED
            } else {
                FfiActionPhase::PERFORMED
            }
        } else if user
            .intent_log
            .was_released_this_frame(action_id, input.frame)
        {
            FfiActionPhase::CANCELED
        } else {
            FfiActionPhase::WAITING
        }
    })
    .unwrap_or(FfiActionPhase::WAITING)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_performed_within(
    user_index: i32,
    action_id: u64,
    window_secs: f64,
) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    read_user(user_index, |input, user| {
        FfiBool::from(
            user.intent_log
                .was_performed_within(action_id, input.time, window_secs),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_released_within(
    user_index: i32,
    action_id: u64,
    window_secs: f64,
) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    read_user(user_index, |input, user| {
        FfiBool::from(
            user.intent_log
                .was_released_within(action_id, input.time, window_secs),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_phase_duration(user_index: i32, action_id: u64) -> f64 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0.0;
    };
    read_user(user_index, |input, user| {
        user.intent_log.phase_duration(action_id, input.time)
    })
    .unwrap_or(0.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_press_count(
    user_index: i32,
    action_id: u64,
    window_secs: f64,
) -> u32 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    read_user(user_index, |input, user| {
        user.intent_log
            .press_count(action_id, input.time, window_secs)
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` entries, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_history(
    user_index: i32,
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
    read_user(user_index, |input, user| {
        let history = user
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_history_with_payloads(
    user_index: i32,
    action_id: u64,
    window_secs: f64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    mut out_payload_required: Out<'_, i32>,
) -> i32 {
    if let Some(out) = out_payload_required.as_deref_mut() {
        out.write(0);
    }
    if out_capacity < 0 || payload_capacity < 0 {
        return 0;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        if let Some(out) = out_payload_required {
            out.write(0);
        }
        return 0;
    };
    read_user(user_index, |input, user| {
        let history = user
            .intent_log
            .read_history(action_id, input.time, window_secs);
        unsafe {
            copy_intents(
                &history,
                out_ptr,
                out_capacity,
                payload_ptr,
                payload_capacity,
                out_payload_required,
            )
        }
    })
    .unwrap_or(0)
}

/// # Safety
/// Buffers must be writable for their capacities, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_trace_with_payloads(
    user_index: i32,
    since: u64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    mut out_payload_required: Out<'_, i32>,
) -> i32 {
    if let Some(out) = out_payload_required.as_deref_mut() {
        out.write(0);
    }
    if out_capacity < 0 || payload_capacity < 0 {
        return 0;
    }
    read_user(user_index, |_input, user| unsafe {
        copy_intents(
            &user.intent_log.read_trace(since),
            out_ptr,
            out_capacity,
            payload_ptr,
            payload_capacity,
            out_payload_required,
        )
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` holds `out_capacity` writable entries and `payload_ptr` holds
/// `payload_capacity` writable bytes, each or null.
unsafe fn copy_intents(
    history: &[acacia_input::ActionIntent],
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_payload_required: Out<'_, i32>,
) -> i32 {
    let payload_required = custom_payload_required(history.iter().map(|intent| &intent.value));
    if let Some(out) = out_payload_required {
        out.write(payload_required);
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
}

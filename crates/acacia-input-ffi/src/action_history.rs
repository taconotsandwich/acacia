#[cfg(feature = "input-maps")]
use super::common::{action_id_from_ffi, custom_payload_required, write_custom_payload};
#[cfg(feature = "input-maps")]
use super::user_access::read_user;
use crate::ffi_types::{FfiActionPhase, FfiIntentEntry};
use acacia_scripting_core::{FfiBool, abi::Out};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{abi::query_out_slice, report};
#[cfg(feature = "input-maps")]
use std::mem::MaybeUninit;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_phase(user_index: i32, action_id: u64) -> FfiActionPhase {
    acacia_scripting_core::abi::guard_or(
        || FfiActionPhase::WAITING,
        || {
            crate::with_input_maps!((user_index, action_id), FfiActionPhase::WAITING, {
                let Some(action_id) = action_id_from_ffi(action_id) else {
                    return FfiActionPhase::WAITING;
                };
                read_user(user_index, |input, user| {
                    let rings = &user.intent_log;
                    let val = rings.current_value(action_id);
                    if val.as_bool() {
                        if user.intent_log.was_pressed_this_frame(action_id, input.frame) {
                            FfiActionPhase::STARTED
                        } else {
                            FfiActionPhase::PERFORMED
                        }
                    } else if user.intent_log.was_released_this_frame(action_id, input.frame) {
                        FfiActionPhase::CANCELED
                    } else {
                        FfiActionPhase::WAITING
                    }
                })
                .unwrap_or(FfiActionPhase::WAITING)
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_performed_within(user_index: i32, action_id: u64, window_secs: f64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, window_secs), FfiBool::FALSE, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return FfiBool::FALSE;
            };
            read_user(user_index, |input, user| {
                FfiBool::from(user.intent_log.was_performed_within(action_id, input.time, window_secs))
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_released_within(user_index: i32, action_id: u64, window_secs: f64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, window_secs), FfiBool::FALSE, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return FfiBool::FALSE;
            };
            read_user(user_index, |input, user| {
                FfiBool::from(user.intent_log.was_released_within(action_id, input.time, window_secs))
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_phase_duration(user_index: i32, action_id: u64) -> f64 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), 0.0, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return 0.0;
            };
            read_user(user_index, |input, user| {
                user.intent_log.phase_duration(action_id, input.time)
            })
            .unwrap_or(0.0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_press_count(user_index: i32, action_id: u64, window_secs: f64) -> u32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, window_secs), 0, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return 0;
            };
            read_user(user_index, |input, user| {
                user.intent_log.press_count(action_id, input.time, window_secs)
            })
            .unwrap_or(0)
        })
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable entries.
///
/// A negative `out_capacity`, or a misaligned `out_ptr` with a nonzero
/// `out_capacity`, is refused with the last error set; a null `out_ptr` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_history(
    user_index: i32,
    action_id: u64,
    window_secs: f64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, window_secs, out_ptr, out_capacity), 0, {
            // SAFETY: C# passes `out_ptr` as `out_capacity` writable entries, or null to query the count.
            let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                Ok(out) => out,
                Err(err) => {
                    report("out_ptr", err);
                    return 0;
                }
            };
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return 0;
            };
            read_user(user_index, |input, user| {
                let history = user.intent_log.read_history(action_id, input.time, window_secs);
                for (slot, intent) in out.iter_mut().zip(&history) {
                    slot.write(crate::conversions::intent_to_ffi_entry(intent));
                }
                history.len() as i32
            })
            .unwrap_or(0)
        })
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable entries, and
/// `payload_ptr` is null or points to `payload_capacity` writable bytes.
///
/// A negative `out_capacity` or `payload_capacity`, or a misaligned `out_ptr`
/// with a nonzero `out_capacity`, is refused with the last error set; a null
/// `out_ptr` or `payload_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_history_with_payloads(
    user_index: i32,
    action_id: u64,
    window_secs: f64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_payload_required: Out<'_, i32>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!(
            (
                user_index,
                action_id,
                window_secs,
                out_ptr,
                out_capacity,
                payload_ptr,
                payload_capacity,
                out_payload_required
            ),
            0,
            {
                let mut out_payload_required = out_payload_required;
                out_payload_required.reborrow().write(0);
                // SAFETY: C# passes `out_ptr` as `out_capacity` writable entries, or null to query the count.
                let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                    Ok(out) => out,
                    Err(err) => {
                        report("out_ptr", err);
                        return 0;
                    }
                };
                // SAFETY: C# passes `payload_ptr` as `payload_capacity` writable bytes, or null to query the size.
                let payload = match unsafe { query_out_slice(payload_ptr, payload_capacity) } {
                    Ok(payload) => payload,
                    Err(err) => {
                        report("payload_ptr", err);
                        return 0;
                    }
                };
                let Some(action_id) = action_id_from_ffi(action_id) else {
                    return 0;
                };
                read_user(user_index, |input, user| {
                    let history = user.intent_log.read_history(action_id, input.time, window_secs);
                    copy_intents(&history, out, payload, out_payload_required)
                })
                .unwrap_or(0)
            }
        )
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable entries, and
/// `payload_ptr` is null or points to `payload_capacity` writable bytes.
///
/// A negative `out_capacity` or `payload_capacity`, or a misaligned `out_ptr`
/// with a nonzero `out_capacity`, is refused with the last error set; a null
/// `out_ptr` or `payload_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_trace_with_payloads(
    user_index: i32,
    since: u64,
    out_ptr: *mut FfiIntentEntry,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_payload_required: Out<'_, i32>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!(
            (
                user_index,
                since,
                out_ptr,
                out_capacity,
                payload_ptr,
                payload_capacity,
                out_payload_required
            ),
            0,
            {
                let mut out_payload_required = out_payload_required;
                out_payload_required.reborrow().write(0);
                // SAFETY: C# passes `out_ptr` as `out_capacity` writable entries, or null to query the count.
                let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                    Ok(out) => out,
                    Err(err) => {
                        report("out_ptr", err);
                        return 0;
                    }
                };
                // SAFETY: C# passes `payload_ptr` as `payload_capacity` writable bytes, or null to query the size.
                let payload = match unsafe { query_out_slice(payload_ptr, payload_capacity) } {
                    Ok(payload) => payload,
                    Err(err) => {
                        report("payload_ptr", err);
                        return 0;
                    }
                };
                read_user(user_index, |_input, user| {
                    copy_intents(&user.intent_log.read_trace(since), out, payload, out_payload_required)
                })
                .unwrap_or(0)
            }
        )
    })
}

/// Writes as many intents as `out` holds, each custom payload into `payload`,
/// and returns the full intent count.
#[cfg(feature = "input-maps")]
fn copy_intents(
    history: &[acacia_input::ActionIntent],
    out: &mut [MaybeUninit<FfiIntentEntry>],
    payload: &mut [MaybeUninit<u8>],
    out_payload_required: Out<'_, i32>,
) -> i32 {
    let payload_required = custom_payload_required(history.iter().map(|intent| &intent.value));
    out_payload_required.write(payload_required);
    let mut payload_cursor = 0i32;
    for (slot, intent) in out.iter_mut().zip(history) {
        let mut entry = crate::conversions::intent_to_ffi_entry(intent);
        let (payload_offset, payload_len) = write_custom_payload(&intent.value, payload, &mut payload_cursor);
        entry.payload_offset = payload_offset;
        entry.payload_len = payload_len;
        slot.write(entry);
    }
    history.len() as i32
}

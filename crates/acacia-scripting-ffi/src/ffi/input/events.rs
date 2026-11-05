use super::common::{action_id_to_ffi, custom_payload_required, write_custom_payload};
use super::user_access::read_user;
use acacia_input::{
    snapshot::{FrameActionState, FrameInput},
    ActionPhase,
};
use acacia_scripting_core::FfiActionEvent;

// ---------------------------------------------------------------------------
// Drain events (for callback dispatch)
// ---------------------------------------------------------------------------

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` `FfiActionEvent` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_events(
    user_index: i32,
    out_ptr: *mut FfiActionEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    read_user(user_index, |_input, user| {
        let Some(snapshot) = user.last_snapshot() else {
            return 0;
        };
        let actions = frame_events(snapshot);
        let count = actions.clone().count() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return count;
        }
        let to_write = count.min(out_capacity) as usize;
        for (i, (action_state, is_actuated)) in actions.take(to_write).enumerate() {
            let value = crate::conversions::action_value_to_ffi_parts(&action_state.value);
            unsafe {
                *out_ptr.add(i) = FfiActionEvent {
                    action_id: action_id_to_ffi(action_state.action_id),
                    phase: crate::conversions::action_phase_to_ffi(action_state.phase),
                    is_actuated: u8::from(is_actuated),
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_events_with_payloads(
    user_index: i32,
    out_ptr: *mut FfiActionEvent,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_payload_required: *mut i32,
) -> i32 {
    if !out_payload_required.is_null() {
        unsafe { *out_payload_required = 0 };
    }
    if out_capacity < 0 || payload_capacity < 0 {
        return 0;
    }
    read_user(user_index, |_input, user| {
        let Some(snapshot) = user.last_snapshot() else {
            if !out_payload_required.is_null() {
                unsafe { *out_payload_required = 0 };
            }
            return 0;
        };
        let payload_required =
            custom_payload_required(frame_events(snapshot).map(|(state, _)| &state.value));
        if !out_payload_required.is_null() {
            unsafe { *out_payload_required = payload_required };
        }

        let actions = frame_events(snapshot);
        let count = actions.clone().count() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return count;
        }

        let to_write = count.min(out_capacity) as usize;
        let mut payload_cursor = 0i32;
        for (i, (action_state, is_actuated)) in actions.take(to_write).enumerate() {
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
                    is_actuated: u8::from(is_actuated),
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

fn frame_events(snapshot: &FrameInput) -> impl Iterator<Item = (&FrameActionState, bool)> + Clone {
    snapshot
        .actions
        .iter()
        .filter(|state| state.phase != ActionPhase::Waiting)
        .map(|state| (state, false))
        .chain(snapshot.actuated.iter().map(|state| (state, true)))
}

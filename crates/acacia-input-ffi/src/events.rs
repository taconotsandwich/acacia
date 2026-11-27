use super::common::{action_id_to_ffi, custom_payload_required, write_custom_payload};
use super::user_access::read_user;
use crate::ffi_types::FfiActionEvent;
use acacia_input::{
    ActionPhase,
    snapshot::{FrameActionState, FrameInput},
};
use acacia_scripting_core::abi::{Out, query_out_slice};
use acacia_scripting_core::report;

// ---------------------------------------------------------------------------
// Drain events (for callback dispatch)
// ---------------------------------------------------------------------------

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable events.
///
/// A negative `out_capacity`, or a misaligned `out_ptr` with a nonzero
/// `out_capacity`, is refused with the last error set; a null `out_ptr` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_events(
    user_index: i32,
    out_ptr: *mut FfiActionEvent,
    out_capacity: i32,
) -> i32 {
    // SAFETY: C# passes `out_ptr` as `out_capacity` writable events, or null to query the count.
    let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return 0;
        }
    };
    read_user(user_index, |_input, user| {
        let Some(snapshot) = user.last_snapshot() else {
            return 0;
        };
        let actions = frame_events(snapshot);
        let count = actions.clone().count() as i32;
        for (slot, (action_state, is_actuated)) in out.iter_mut().zip(actions) {
            slot.write(action_event(snapshot, action_state, is_actuated, |len| {
                (-1, len)
            }));
        }
        count
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable events, and
/// `payload_ptr` is null or points to `payload_capacity` writable bytes.
///
/// A negative `out_capacity` or `payload_capacity`, or a misaligned `out_ptr`
/// with a nonzero `out_capacity`, is refused with the last error set; a null
/// `out_ptr` or `payload_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_events_with_payloads(
    user_index: i32,
    out_ptr: *mut FfiActionEvent,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    mut out_payload_required: Out<'_, i32>,
) -> i32 {
    out_payload_required.reborrow().write(0);
    // SAFETY: C# passes `out_ptr` as `out_capacity` writable events, or null to query the count.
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
        let Some(snapshot) = user.last_snapshot() else {
            return 0;
        };
        let payload_required =
            custom_payload_required(frame_events(snapshot).map(|(state, _)| &state.value));
        out_payload_required.write(payload_required);

        let actions = frame_events(snapshot);
        let count = actions.clone().count() as i32;
        let mut payload_cursor = 0i32;
        for (slot, (action_state, is_actuated)) in out.iter_mut().zip(actions) {
            slot.write(action_event(snapshot, action_state, is_actuated, |len| {
                if len > 0 {
                    write_custom_payload(&action_state.value, payload, &mut payload_cursor)
                } else {
                    (-1, 0)
                }
            }));
        }
        count
    })
    .unwrap_or(0)
}

/// Builds the event for one action; `payload_slot` maps the value's payload
/// length to the `(offset, len)` the event reports.
fn action_event(
    snapshot: &FrameInput,
    action_state: &FrameActionState,
    is_actuated: bool,
    payload_slot: impl FnOnce(i32) -> (i32, i32),
) -> FfiActionEvent {
    let value = crate::conversions::action_value_to_ffi_parts(&action_state.value);
    let (payload_offset, payload_len) = payload_slot(value.payload_len);
    FfiActionEvent {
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
}

fn frame_events(snapshot: &FrameInput) -> impl Iterator<Item = (&FrameActionState, bool)> + Clone {
    snapshot
        .actions
        .iter()
        .filter(|state| state.phase != ActionPhase::Waiting)
        .map(|state| (state, false))
        .chain(snapshot.actuated.iter().map(|state| (state, true)))
}

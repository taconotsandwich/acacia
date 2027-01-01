#[cfg(feature = "input-maps")]
use super::common::{action_value_to_ffi_control_value, write_custom_payload};
#[cfg(feature = "input-maps")]
use super::user_access::write_user;
#[cfg(not(feature = "input-maps"))]
use crate::ffi_types::FfiFixedActionSample;
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiFixedActionSample;
#[cfg(not(feature = "input-maps"))]
use acacia_ffi_abi::Out;
#[cfg(feature = "input-maps")]
use acacia_ffi_abi::{Out, query_out_slice};
#[cfg(feature = "input-maps")]
use acacia_input::MapId;
#[cfg(feature = "input-maps")]
use acacia_input::engine::InputState;
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::FfiBool;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::ffi::access::write_world;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::ffi::time::fixed_tick_count;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{FfiBool, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_fixed_reader_create(user_index: i32, map_id: u64) -> u64 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, map_id), 0, {
            write_user(user_index, acacia_input::InputUserError::InvalidUser, |input, user| {
                input
                    .allocate_fixed_reader(user, MapId(map_id), None)
                    .unwrap_or_else(|error| {
                        set_last_error(&error.to_string());
                        0
                    })
            })
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_fixed_reader_release(reader: u64) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((reader), FfiBool::FALSE, {
            crate::write_input(|input| FfiBool::from(input.release_fixed_reader(reader))).unwrap_or(FfiBool::FALSE)
        })
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable samples, and
/// `payload_ptr` is null or points to `payload_capacity` writable bytes.
///
/// A negative `out_capacity` or `payload_capacity`, or a misaligned `out_ptr`
/// with a nonzero `out_capacity`, is refused with the last error set; a null
/// `out_ptr` or `payload_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_fixed_reader_sample(
    reader: u64,
    out_ptr: *mut FfiFixedActionSample,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_tick: Out<'_, u32>,
    out_overrun: Out<'_, u8>,
    out_payload_required: Out<'_, i32>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!(
            (
                reader,
                out_ptr,
                out_capacity,
                payload_ptr,
                payload_capacity,
                out_tick,
                out_overrun,
                out_payload_required
            ),
            0,
            {
                let mut out_tick = out_tick;
                let mut out_overrun = out_overrun;
                let mut out_payload_required = out_payload_required;
                out_tick.reborrow().write(0);
                out_overrun.reborrow().write(0);
                out_payload_required.reborrow().write(0);
                // A null sample buffer is a size query: the frame is reported, not consumed.
                let size_query = out_ptr.is_null();
                // SAFETY: C# passes `out_ptr` as `out_capacity` writable samples, or null to query the count.
                let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                    Ok(out) => out,
                    Err(err) => {
                        report("out_ptr", err);
                        return -1;
                    }
                };
                // SAFETY: C# passes `payload_ptr` as `payload_capacity` writable bytes, or null to query the size.
                let payload = match unsafe { query_out_slice(payload_ptr, payload_capacity) } {
                    Ok(payload) => payload,
                    Err(err) => {
                        report("payload_ptr", err);
                        return -1;
                    }
                };
                // The tick C# reads as Time.FixedTickCount, truncated to the 32-bit input
                // sequence: zero before the first fixed step or without a fixed clock.
                let tick = fixed_tick_count() as u32;
                write_world(|world| {
                    let mut input = world.get_resource_mut::<acacia_input::Input>()?;
                    let input = InputState::of_mut(&mut input);
                    let prepared = input.prepare_fixed_frame(reader, tick).ok()?;
                    let count = i32::try_from(prepared.frame.actions.len()).ok()?;
                    let required =
                        checked_payload_size(prepared.frame.actions.iter().map(|sample| match &sample.value {
                            acacia_input::InputValue::Custom { bytes, .. } => bytes.len(),
                            _ => 0,
                        }))?;
                    out_tick.write(prepared.frame.tick);
                    out_overrun.write(u8::from(prepared.frame.overrun));
                    out_payload_required.write(required);
                    if size_query || out.len() < prepared.frame.actions.len() || payload.len() < required as usize {
                        return Some(count);
                    }
                    let mut payload_cursor = 0;
                    for (slot, sample) in out.iter_mut().zip(&prepared.frame.actions) {
                        let (payload_offset, _) = write_custom_payload(&sample.value, payload, &mut payload_cursor);
                        slot.write(FfiFixedActionSample {
                            action_id: sample.action.0,
                            button_flags: u8::from(sample.button.is_pressed)
                                | (u8::from(sample.button.was_pressed) << 1)
                                | (u8::from(sample.button.was_released) << 2),
                            press_count: sample.button.press_count,
                            value: action_value_to_ffi_control_value(&sample.value),
                            payload_offset,
                        });
                    }
                    input.commit_fixed_frame(prepared).ok()?;
                    Some(count)
                })
                .flatten()
                .unwrap_or(-1)
            }
        )
    })
}

#[cfg(feature = "input-maps")]
pub(super) fn checked_payload_size(lengths: impl IntoIterator<Item = usize>) -> Option<i32> {
    let total = lengths
        .into_iter()
        .try_fold(0usize, |sum, length| sum.checked_add(length))?;
    i32::try_from(total).ok()
}

use super::common::{action_value_to_ffi_control_value, write_custom_payload};
use super::user_access::write_user;
use acacia_input::{InputResource, MapId};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{write_resource, write_world};
use acacia_scripting_core::ffi::time::acacia_time_get_fixed_tick_count;
use acacia_scripting_core::{FfiBool, FfiFixedActionSample};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_fixed_reader_create(user_index: i32, map_id: u64) -> u64 {
    write_user(user_index, |input, user| {
        input
            .allocate_fixed_reader(user, MapId(map_id))
            .unwrap_or_else(|error| {
                set_last_error(&error.to_string());
                0
            })
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_fixed_reader_release(reader: u64) -> FfiBool {
    write_resource::<InputResource, _>(|input| FfiBool::from(input.release_fixed_reader(reader)))
        .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// Output pointers are null or writable for their stated element capacities.
/// The scalar outputs are null or point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_fixed_reader_sample(
    reader: u64,
    out_ptr: *mut FfiFixedActionSample,
    out_capacity: i32,
    payload_ptr: *mut u8,
    payload_capacity: i32,
    out_tick: *mut u32,
    out_overrun: *mut u8,
    out_payload_required: *mut i32,
) -> i32 {
    if !out_tick.is_null() {
        unsafe { *out_tick = 0 };
    }
    if !out_overrun.is_null() {
        unsafe { *out_overrun = 0 };
    }
    if !out_payload_required.is_null() {
        unsafe { *out_payload_required = 0 };
    }
    if out_capacity < 0 || payload_capacity < 0 {
        return -1;
    }
    // The tick C# reads as Time.FixedTickCount, truncated to the 32-bit input
    // sequence: zero before the first fixed step or without a fixed clock.
    let tick = acacia_time_get_fixed_tick_count() as u32;
    write_world(|world| {
        let input = world.get_resource_mut::<InputResource>()?;
        let prepared = input.prepare_fixed_frame(reader, tick).ok()?;
        let count = i32::try_from(prepared.frame.actions.len()).ok()?;
        let required =
            checked_payload_size(prepared.frame.actions.iter().map(
                |sample| match &sample.value {
                    acacia_input::ActionValue::Custom { bytes, .. } => bytes.len(),
                    _ => 0,
                },
            ))?;
        if !out_tick.is_null() {
            unsafe { *out_tick = prepared.frame.tick };
        }
        if !out_overrun.is_null() {
            unsafe { *out_overrun = u8::from(prepared.frame.overrun) };
        }
        if !out_payload_required.is_null() {
            unsafe { *out_payload_required = required };
        }
        if out_ptr.is_null()
            || out_capacity < count
            || payload_capacity < required
            || (required > 0 && payload_ptr.is_null())
        {
            return Some(count);
        }
        let mut payload_cursor = 0;
        for (index, sample) in prepared.frame.actions.iter().enumerate() {
            let (payload_offset, _) = unsafe {
                write_custom_payload(
                    &sample.value,
                    payload_ptr,
                    payload_capacity,
                    &mut payload_cursor,
                )
            };
            unsafe {
                *out_ptr.add(index) = FfiFixedActionSample {
                    action_id: sample.action.0,
                    button_flags: u8::from(sample.button.is_pressed)
                        | (u8::from(sample.button.was_pressed) << 1)
                        | (u8::from(sample.button.was_released) << 2),
                    press_count: sample.button.press_count,
                    value: action_value_to_ffi_control_value(&sample.value),
                    payload_offset,
                };
            }
        }
        input.commit_fixed_frame(prepared).ok()?;
        Some(count)
    })
    .flatten()
    .unwrap_or(-1)
}

pub(super) fn checked_payload_size(lengths: impl IntoIterator<Item = usize>) -> Option<i32> {
    let total = lengths
        .into_iter()
        .try_fold(0usize, |sum, length| sum.checked_add(length))?;
    i32::try_from(total).ok()
}

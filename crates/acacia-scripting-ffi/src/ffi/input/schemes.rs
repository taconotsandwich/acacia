use super::helpers::decode_str;
use acacia_input::InputResource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiSchemeChange, StatusCode};

/// # Safety
/// `out_ptr` must point to a writable buffer of `out_capacity` bytes, or be null.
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
        let Ok(required) = i32::try_from(scheme.len()) else {
            return 0;
        };
        if !out_ptr.is_null() && out_capacity >= required {
            unsafe { std::ptr::copy_nonoverlapping(scheme.as_ptr(), out_ptr, scheme.len()) };
        }
        required
    })
    .unwrap_or(0)
}

/// # Safety
/// `scheme_ptr` must point to `scheme_len` valid UTF-8 bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_set_scheme(
    scheme_ptr: *const u8,
    scheme_len: i32,
) -> StatusCode {
    let Some(scheme) = (unsafe { decode_str(scheme_ptr, scheme_len) }) else {
        set_last_error("invalid scheme string");
        return StatusCode::InvalidArgument;
    };
    with_world_mut(
        |world| match world.resource_mut::<InputResource>().set_scheme(scheme) {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
        },
    )
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Returns the number of eligible changes, without consuming on a size query or
/// an insufficient buffer. A successful copy consumes the complete ordered batch.
/// # Safety
/// Output pointers must be null or writable for their corresponding capacities.
/// `out_utf8_required` must be null or point to a writable i32.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_drain_scheme_changes(
    out_ptr: *mut FfiSchemeChange,
    out_capacity: i32,
    utf8_ptr: *mut u8,
    utf8_capacity: i32,
    out_utf8_required: *mut i32,
) -> i32 {
    if out_capacity < 0 || utf8_capacity < 0 {
        return 0;
    }
    if !out_utf8_required.is_null() {
        unsafe {
            *out_utf8_required = 0;
        }
    }
    with_world_mut(|world| {
        let Some(input) = world.get_resource_mut::<InputResource>() else {
            return 0;
        };
        let frame = input.frame;
        let eligible = input
            .pending_scheme_changes
            .iter()
            .filter(|change| change.frame < frame);
        let Ok(count) = i32::try_from(eligible.clone().count()) else {
            return 0;
        };
        let Some(required) = eligible
            .clone()
            .try_fold(0usize, |sum, change| {
                sum.checked_add(change.old_scheme.as_ref().map_or(0, String::len))?
                    .checked_add(change.new_scheme.len())
            })
            .and_then(|size| i32::try_from(size).ok())
        else {
            return 0;
        };
        if !out_utf8_required.is_null() {
            unsafe {
                *out_utf8_required = required;
            }
        }
        if count == 0
            || out_ptr.is_null()
            || out_capacity < count
            || utf8_capacity < required
            || (required > 0 && utf8_ptr.is_null())
        {
            return count;
        }
        let mut cursor = 0usize;
        for (index, change) in eligible.enumerate() {
            let old = change.old_scheme.as_deref().unwrap_or("").as_bytes();
            let new = change.new_scheme.as_bytes();
            let old_offset = cursor as i32;
            if !old.is_empty() {
                unsafe {
                    std::ptr::copy_nonoverlapping(old.as_ptr(), utf8_ptr.add(cursor), old.len())
                };
            }
            cursor += old.len();
            let new_offset = cursor as i32;
            if !new.is_empty() {
                unsafe {
                    std::ptr::copy_nonoverlapping(new.as_ptr(), utf8_ptr.add(cursor), new.len())
                };
            }
            cursor += new.len();
            unsafe {
                *out_ptr.add(index) = FfiSchemeChange {
                    previous_offset: old_offset,
                    previous_len: old.len() as i32,
                    current_offset: new_offset,
                    current_len: new.len() as i32,
                };
            }
        }
        input
            .pending_scheme_changes
            .retain(|change| change.frame >= frame);
        count
    })
    .unwrap_or(0)
}

/// Bytes of the length prefix before each drained scheme name.
const SCHEME_LENGTH_BYTES: usize = std::mem::size_of::<u32>();

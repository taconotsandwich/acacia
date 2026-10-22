use super::helpers::decode_str;
use acacia_input::{InputResource, SchemeChangedEvent};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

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

/// Drains every pending scheme change into `out_ptr`, oldest first. Each change
/// is its new scheme name: a little-endian `u32` byte length, then the UTF-8
/// bytes. Returns the byte length all pending changes need, 0 when none are
/// pending, or -1 on error.
///
/// The changes are copied and cleared only when `out_capacity` holds all of
/// them. Otherwise nothing is written or cleared, so the caller can call again
/// with a buffer of the returned length.
///
/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_drain_scheme_changes(
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world_mut(|world| {
        let Some(input) = world.get_resource_mut::<InputResource>() else {
            return 0;
        };
        let required: usize = input
            .pending_scheme_changes
            .iter()
            .map(|change| SCHEME_LENGTH_BYTES + change.new_scheme.len())
            .sum();
        let Ok(required_len) = i32::try_from(required) else {
            set_last_error("pending scheme changes exceed i32::MAX bytes");
            return -1;
        };
        if required == 0 || out_ptr.is_null() || (out_capacity as usize) < required {
            return required_len;
        }

        let out = unsafe { std::slice::from_raw_parts_mut(out_ptr, required) };
        let mut offset = 0;
        for change in input.pending_scheme_changes.drain(..) {
            let name = change.new_scheme.as_bytes();
            out[offset..offset + SCHEME_LENGTH_BYTES]
                .copy_from_slice(&(name.len() as u32).to_le_bytes());
            offset += SCHEME_LENGTH_BYTES;
            out[offset..offset + name.len()].copy_from_slice(name);
            offset += name.len();
        }
        required_len
    })
    .unwrap_or(0)
}

/// Bytes of the length prefix before each drained scheme name.
const SCHEME_LENGTH_BYTES: usize = std::mem::size_of::<u32>();

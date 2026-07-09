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

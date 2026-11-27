use super::user_access::{read_user, write_user};
use crate::ffi_types::FfiSchemeChange;
use acacia_scripting_core::abi::{Out, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_active_scheme(
    user_index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
    let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return 0;
        }
    };
    read_user(user_index, |_input, user| {
        let Some(scheme) = &user.active_scheme else {
            return 0;
        };
        i32::try_from(copy_exact(out, scheme.as_bytes()).required).unwrap_or(0)
    })
    .unwrap_or(0)
}

/// # Safety
/// `scheme_ptr` points to `scheme_len` readable bytes, or `scheme_len` is 0.
///
/// A negative `scheme_len`, or a null `scheme_ptr` with a nonzero `scheme_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_set_scheme(
    user_index: i32,
    scheme_ptr: *const u8,
    scheme_len: i32,
) -> StatusCode {
    // SAFETY: C# passes `scheme_ptr` as `scheme_len` readable UTF-8 bytes.
    let scheme = match unsafe { utf8(scheme_ptr, scheme_len) } {
        Ok(scheme) => scheme,
        Err(err) => return report("scheme_ptr", err),
    };
    write_user(user_index, |input, user| {
        match input.set_scheme(user, scheme) {
            Ok(()) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or_else(|status| status)
}

/// Returns the number of eligible changes, without consuming on a size query or
/// an insufficient buffer. A successful copy consumes the complete ordered batch.
/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable changes, and
/// `utf8_ptr` is null or points to `utf8_capacity` writable bytes.
///
/// A negative `out_capacity` or `utf8_capacity`, or a misaligned `out_ptr` with
/// a nonzero `out_capacity`, is refused with the last error set; a null
/// `out_ptr` or `utf8_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_scheme_changes(
    user_index: i32,
    out_ptr: *mut FfiSchemeChange,
    out_capacity: i32,
    utf8_ptr: *mut u8,
    utf8_capacity: i32,
    mut out_utf8_required: Out<'_, i32>,
) -> i32 {
    // SAFETY: C# passes `out_ptr` as `out_capacity` writable changes, or null to query the count.
    let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return 0;
        }
    };
    // SAFETY: C# passes `utf8_ptr` as `utf8_capacity` writable bytes, or null to query the size.
    let utf8 = match unsafe { query_out_slice(utf8_ptr, utf8_capacity) } {
        Ok(utf8) => utf8,
        Err(err) => {
            report("utf8_ptr", err);
            return 0;
        }
    };
    out_utf8_required.reborrow().write(0);
    write_user(user_index, |input, handle| {
        let frame = input.frame;
        let user = input.user_mut(handle).expect("user was validated");
        let eligible: Vec<_> = user
            .pending_scheme_changes
            .iter()
            .filter(|change| change.frame < frame)
            .collect();
        let Ok(count) = i32::try_from(eligible.len()) else {
            return 0;
        };
        let names: String = eligible
            .iter()
            .flat_map(|change| {
                [
                    change.old_scheme.as_deref().unwrap_or(""),
                    change.new_scheme.as_str(),
                ]
            })
            .collect();
        let Ok(required) = i32::try_from(names.len()) else {
            return 0;
        };
        out_utf8_required.write(required);
        if count == 0
            || out.len() < eligible.len()
            || !copy_exact(utf8, names.as_bytes()).is_complete()
        {
            return count;
        }
        let mut cursor = 0usize;
        for (slot, change) in out.iter_mut().zip(&eligible) {
            let previous_len = change.old_scheme.as_ref().map_or(0, String::len);
            let current_len = change.new_scheme.len();
            slot.write(FfiSchemeChange {
                previous_offset: cursor as i32,
                previous_len: previous_len as i32,
                current_offset: (cursor + previous_len) as i32,
                current_len: current_len as i32,
            });
            cursor += previous_len + current_len;
        }
        user.pending_scheme_changes
            .retain(|change| change.frame >= frame);
        count
    })
    .unwrap_or(0)
}

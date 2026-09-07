use super::*;

/// Execute one canonical presentation batch. The returned allocation belongs
/// to the caller until `acacia_ui_presentation_result_release` is called.
///
/// # Safety
/// Input bytes and both writable outputs must be valid for this call.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_execute(
    input: *const u8,
    input_len: i32,
    out_message: *mut *mut u8,
    out_len: *mut i32,
) -> StatusCode {
    if out_message.is_null() || out_len.is_null() {
        return StatusCode::InvalidArgument;
    }
    unsafe {
        *out_message = std::ptr::null_mut();
        *out_len = 0;
    }
    if input.is_null() || input_len < 0 || input_len as u32 > acacia_ui::UI_ABI_MAX_MESSAGE_BYTES {
        set_last_error("invalid UI command message input");
        return StatusCode::InvalidArgument;
    }
    let input = unsafe { std::slice::from_raw_parts(input, input_len as usize) };
    with_world(
        |world| match acacia_ui::execute_presentation_message(world, input) {
            Ok(message) => {
                let message = message.into_boxed_slice();
                unsafe {
                    *out_len = message.len() as i32;
                    *out_message = Box::into_raw(message) as *mut u8;
                }
                StatusCode::Ok
            }
            Err(error) => {
                set_last_error(&format!("invalid UI command message: {error}"));
                StatusCode::InvalidArgument
            }
        },
    )
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Release one result returned by `acacia_ui_presentation_execute`.
///
/// # Safety
/// Pointer and length must be the unchanged pair from one successful call,
/// released exactly once, after all readers have finished.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_result_release(message: *mut u8, len: i32) {
    if !message.is_null() && len > 0 {
        unsafe {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                message,
                len as usize,
            )));
        }
    }
}

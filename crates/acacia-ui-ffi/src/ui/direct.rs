use super::*;
use acacia_ui_script::{UiPresentationProxy, UiProxyError};

/// Execute one canonical presentation batch. The returned allocation belongs
/// to the caller until `acacia_ui_presentation_result_release` is called.
///
/// The batch runs against the world entered on this thread. A thread that
/// enters no world but has a presentation proxy bound answers it through the
/// proxy instead: lookups from the facts the owning thread forwarded, writes
/// recorded for the owning thread to apply, and a batch that reads the live
/// presentation refused with `Unsupported`.
///
/// # Safety
/// `input` points to `input_len` readable bytes.
///
/// A negative `input_len`, or a null `input` with a nonzero `input_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_presentation_execute(
    input: *const u8,
    input_len: i32,
    out_message: Out<'_, *mut u8>,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_message.is_null() {
            return report("out_message", ArgError::Null { len: None });
        }
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        let mut out_message = out_message;
        let mut out_len = out_len;
        out_message.reborrow().write(std::ptr::null_mut());
        out_len.reborrow().write(0);
        // SAFETY: C# passes `input` as `input_len` readable bytes.
        let input = match unsafe { slice(input, input_len) } {
            Ok(input) => input,
            Err(err) => return report("input", err),
        };
        if input.len() > acacia_ui_api::UI_ABI_MAX_MESSAGE_BYTES as usize {
            set_last_error("invalid UI command message input");
            return StatusCode::InvalidArgument;
        }
        let answer = with_world(|world| {
            acacia_ui_script::execute_presentation_message(world, input).map_err(UiProxyError::Message)
        })
        .or_else(|| UiPresentationProxy::bound().map(|proxy| proxy.execute(input)));
        match answer {
            Some(Ok(message)) => {
                let message = message.into_boxed_slice();
                out_len.write(message.len() as i32);
                out_message.write(acacia_scripting_core::abi::raw_box::slice_into_raw(message));
                StatusCode::Ok
            }
            Some(Err(error @ UiProxyError::Message(_))) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
            Some(Err(error @ UiProxyError::NeedsWorld(_))) => {
                set_last_error(&error.to_string());
                StatusCode::Unsupported
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Release one result returned by `acacia_ui_presentation_execute`.
///
/// # Safety
/// Pointer and length must be the unchanged pair from one successful call,
/// released exactly once, after all readers have finished.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_presentation_result_release(message: *mut u8, len: i32) {
    acacia_scripting_core::abi::guard(|| {
        if len > 0 {
            // SAFETY: the caller hands back the pointer and length of one boxed
            // slice that `acacia_ui_presentation_execute` leaked, at most once.
            let _ = unsafe { acacia_scripting_core::abi::raw_box::release_slice::<u8>(message, len as usize) };
        }
    })
}

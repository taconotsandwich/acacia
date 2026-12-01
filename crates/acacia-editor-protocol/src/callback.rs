use std::cell::RefCell;
use std::ptr;

use crate::{EditorHostErrorKind, EditorHostResponse};
use serde::de::DeserializeOwned;

pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

/// Failure returned by a two-phase `(ptr, len, out_ptr, cap) -> i32` callback exchange.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExchangeError {
    RequestTooLarge,
    InvalidSize(i32),
    ChangedDuringCopy(i32),
}

/// Validates pointer and length bounds for a two-phase callback exchange.
pub fn valid_exchange_buffers(request: *const u8, length: i32, output: *mut u8, capacity: i32) -> bool {
    length >= 0
        && capacity >= 0
        && length as usize <= MAX_MESSAGE_BYTES
        && capacity as usize <= MAX_MESSAGE_BYTES
        && (length == 0 || !request.is_null())
        && (capacity == 0 || !output.is_null())
}

/// Calls a two-phase byte exchange once to measure, then copies its retained response.
///
/// # Safety
/// `dispatch` must implement the two-phase `(ptr, len, out_ptr, cap) -> i32`
/// exchange ABI and keep its response alive until the copy call completes.
pub unsafe fn exchange_bytes(
    request: &[u8],
    dispatch: impl Fn(*const u8, i32, *mut u8, i32) -> i32,
) -> Result<Vec<u8>, ExchangeError> {
    let length = i32::try_from(request.len())
        .ok()
        .filter(|&len| len as usize <= MAX_MESSAGE_BYTES)
        .ok_or(ExchangeError::RequestTooLarge)?;
    let request_ptr = if request.is_empty() {
        ptr::null()
    } else {
        request.as_ptr()
    };
    let required = dispatch(request_ptr, length, ptr::null_mut(), 0);
    let Some(size) = usize::try_from(required)
        .ok()
        .filter(|size| *size > 0 && *size <= MAX_MESSAGE_BYTES)
    else {
        return Err(ExchangeError::InvalidSize(required));
    };
    let mut output = vec![0; size];
    let copied = dispatch(ptr::null(), 0, output.as_mut_ptr(), required);
    if copied != required {
        return Err(ExchangeError::ChangedDuringCopy(copied));
    }
    Ok(output)
}

/// Reads a response from a no-input two-phase `(out_ptr, cap) -> i32` reader.
///
/// # Safety
/// `read` must ignore null `out_ptr` when `cap == 0`, return the required byte
/// size, and copy that exact payload when called again with `cap == size`.
pub unsafe fn read_bytes(read: impl Fn(*mut u8, i32) -> i32) -> Result<Vec<u8>, ExchangeError> {
    // SAFETY: Caller supplies a compliant two-phase reader; `exchange_bytes`
    // passes an empty request and performs the size-probe then copy sequence.
    unsafe { exchange_bytes(&[], |_, _, output, capacity| read(output, capacity)) }
}

/// Retains one UTF-8 response between the managed caller's dispatch and copy.
/// The copy call never dispatches the request again.
#[derive(Default)]
pub struct CallbackResponse(RefCell<Vec<u8>>);

impl CallbackResponse {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// # Safety
    /// A non-null request must reference `length` readable bytes, and a non-null
    /// output must reference `capacity` writable bytes. The buffers must not overlap.
    pub unsafe fn exchange<T: DeserializeOwned>(
        &self,
        request: *const u8,
        length: i32,
        output: *mut u8,
        capacity: i32,
        dispatch: impl FnOnce(T) -> EditorHostResponse,
    ) -> i32 {
        if !valid_exchange_buffers(request, length, output, capacity) {
            return -1;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if length > 0 {
                self.clear();
                // SAFETY: The caller provides the checked readable range.
                let bytes = unsafe { std::slice::from_raw_parts(request, length as usize) };
                let response = match serde_json::from_slice::<T>(bytes) {
                    Ok(request) => dispatch(request),
                    Err(error) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string()),
                };
                let response = crate::encode_response_or_fallback(&response).into_bytes();
                if response.len() > MAX_MESSAGE_BYTES {
                    self.clear();
                    return -3;
                }
                *self.0.borrow_mut() = response;
            }
            let response = self.0.borrow();
            if response.is_empty() {
                return -2;
            }
            let required = response.len() as i32;
            if capacity >= required {
                // SAFETY: The caller provides a separate writable range of
                // capacity bytes, and it holds the entire owned response.
                unsafe { std::ptr::copy_nonoverlapping(response.as_ptr(), output, response.len()) };
            }
            required
        }))
        .unwrap_or(-3)
    }
}

#[cfg(test)]
#[path = "tests/callback/mod.rs"]
mod tests;

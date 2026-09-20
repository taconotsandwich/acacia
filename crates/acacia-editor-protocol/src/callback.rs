use std::cell::RefCell;

use crate::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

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
    pub unsafe fn exchange(
        &self,
        request: *const u8,
        length: i32,
        output: *mut u8,
        capacity: i32,
        dispatch: impl FnOnce(EditorHostRequest) -> EditorHostResponse,
    ) -> i32 {
        if length < 0
            || capacity < 0
            || length as usize > MAX_MESSAGE_BYTES
            || (length > 0 && request.is_null())
            || (capacity > 0 && output.is_null())
        {
            return -1;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if length > 0 {
                self.clear();
                let bytes = unsafe { std::slice::from_raw_parts(request, length as usize) };
                let response = match serde_json::from_slice::<EditorHostRequest>(bytes) {
                    Ok(request) => dispatch(request),
                    Err(error) => EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        error.to_string(),
                    ),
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
                unsafe { std::ptr::copy_nonoverlapping(response.as_ptr(), output, response.len()) };
            }
            required
        }))
        .unwrap_or(-3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copying_a_response_never_replays_a_mutation() {
        let cache = CallbackResponse::default();
        let request = br#"{"api":"edit","arguments":{}}"#;
        let mut calls = 0;
        let required = unsafe {
            cache.exchange(
                request.as_ptr(),
                request.len() as i32,
                std::ptr::null_mut(),
                0,
                |_| {
                    calls += 1;
                    EditorHostResponse::success(Some("changed".into()))
                },
            )
        };
        assert!(required > 0);
        let mut bytes = vec![0; required as usize];
        let copied = unsafe {
            cache.exchange(std::ptr::null(), 0, bytes.as_mut_ptr(), required, |_| {
                panic!("copy must not dispatch")
            })
        };
        assert_eq!(copied, required);
        assert_eq!(calls, 1);
        let response = crate::decode_response(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(response.value, Some("changed".into()));
        cache.clear();
        assert_eq!(
            unsafe {
                cache.exchange(
                    std::ptr::null(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    |_| unreachable!(),
                )
            },
            -2
        );
    }
}

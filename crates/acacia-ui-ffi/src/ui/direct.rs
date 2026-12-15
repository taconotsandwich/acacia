use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use acacia_scripting_core::abi::HandleTable;
use acacia_ui_script::{UiPresentationProxy, UiProxyError};

use super::*;

struct ResultTable {
    buffers: HandleTable<Box<[u8]>>,
    by_ptr: BTreeMap<usize, (u64, usize)>,
}

impl ResultTable {
    const fn new() -> Self {
        Self {
            buffers: HandleTable::new(),
            by_ptr: BTreeMap::new(),
        }
    }

    fn store(&mut self, bytes: Box<[u8]>) -> Option<(*mut u8, usize)> {
        let len = bytes.len();
        let ptr = bytes.as_ptr().cast_mut();
        let id = self.buffers.insert(bytes)?;
        self.by_ptr.insert(ptr as usize, (id, len));
        Some((ptr, len))
    }

    fn release(&mut self, ptr: *mut u8, len: usize) -> Result<(), StatusCode> {
        let key = ptr as usize;
        let Some(&(id, stored_len)) = self.by_ptr.get(&key) else {
            set_last_error("UI presentation result handle is not live");
            return Err(StatusCode::InvalidHandle);
        };
        if stored_len != len {
            set_last_error("UI presentation result length does not match live handle");
            return Err(StatusCode::InvalidArgument);
        }
        self.by_ptr.remove(&key);
        if self.buffers.remove(id).is_some() {
            Ok(())
        } else {
            set_last_error("UI presentation result handle is not live");
            Err(StatusCode::InvalidHandle)
        }
    }
}

static RESULTS: Mutex<ResultTable> = Mutex::new(ResultTable::new());

/// Execute one canonical presentation batch. The returned buffer remains live
/// in the handle table until `acacia_ui_presentation_result_release` is called.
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
                if message.is_empty() {
                    out_len.write(0);
                    out_message.write(std::ptr::null_mut());
                    return StatusCode::Ok;
                }
                let boxed = message.into_boxed_slice();
                let stored = RESULTS.lock().unwrap_or_else(PoisonError::into_inner).store(boxed);
                let Some((ptr, len)) = stored else {
                    set_last_error("UI presentation result table is full");
                    return StatusCode::PoolFull;
                };
                out_len.write(len as i32);
                out_message.write(ptr);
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
/// Releasing a null pointer with zero length is a no-op returning `Ok`.
/// Releasing an already-released or unknown handle returns `InvalidHandle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_presentation_result_release(message: *mut u8, len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if message.is_null() && len == 0 {
            return StatusCode::Ok;
        }
        if message.is_null() || len <= 0 {
            set_last_error("invalid UI presentation result handle or length");
            return StatusCode::InvalidArgument;
        }
        match RESULTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release(message, len as usize)
        {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_release_rejects_double_destroy_and_stale_pointers() {
        let boxed = vec![1_u8, 2, 3, 4].into_boxed_slice();
        let (ptr, len) = RESULTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .store(boxed)
            .expect("slot");
        assert_eq!(acacia_ui_presentation_result_release(ptr, len as i32), StatusCode::Ok);
        assert_eq!(
            acacia_ui_presentation_result_release(ptr, len as i32),
            StatusCode::InvalidHandle
        );
        assert_eq!(
            acacia_ui_presentation_result_release(std::ptr::null_mut(), 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_ui_presentation_result_release(std::ptr::null_mut(), 4),
            StatusCode::InvalidArgument
        );
        let forged = core::ptr::without_provenance_mut::<u8>(0x1234_5678);
        assert_eq!(
            acacia_ui_presentation_result_release(forged, 4),
            StatusCode::InvalidHandle
        );
    }
}

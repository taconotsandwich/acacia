//! The [`ReadbackError`] of the last readback or screen capture call, which
//! C# reads to throw a `ReadbackException`.

use core::cell::Cell;

use acacia_ffi_abi::Out;
use acacia_gpu::engine::readback_error_code;
use acacia_gpu::{ReadbackError, ReadbackStatus};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

/// The code that stands for no error.
pub const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static REFUSED: Cell<Option<ReadbackError>> = const { Cell::new(None) };
}

/// Run a readback or screen capture call, keeping the [`ReadbackError`] it
/// fails with for [`acacia_readback_last_error`], and none of an earlier call.
pub fn readback_call(call: impl FnOnce() -> Result<StatusCode, ReadbackError>) -> StatusCode {
    REFUSED.set(None);
    acacia_ffi_abi::guard(|| match call() {
        Ok(status) => status,
        Err(error) => {
            REFUSED.set(Some(error));
            set_last_error(&error.to_string());
            match error {
                ReadbackError::NotReady => StatusCode::NotReady,
                ReadbackError::ReadbackUnavailable | ReadbackError::GpuFailure => StatusCode::InternalError,
                _ => StatusCode::InvalidArgument,
            }
        }
    })
}

/// Write `status` as 0 for pending, 1 for done or 2 for failed, and the error
/// it failed with as C# `ReadbackError`, or [`NO_ERROR`].
pub fn write_readback_status(status: ReadbackStatus, out_status: Out<'_, u8>, out_error: Out<'_, u8>) {
    let (status, error) = match status {
        ReadbackStatus::Pending => (0, NO_ERROR),
        ReadbackStatus::Done => (1, NO_ERROR),
        ReadbackStatus::Failed(error) => (2, readback_error_code(error)),
    };
    out_status.write(status);
    out_error.write(error);
}

/// The `ReadbackError` the last readback or screen capture call on this thread
/// failed with. 255 when that call succeeded or failed for another reason.
/// Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.get().map_or(NO_ERROR, readback_error_code))
}

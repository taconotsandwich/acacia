//! Why the last `Terrain2D` call failed, which C# reads to throw a
//! `Terrain2DException`.

use core::cell::Cell;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_terrain2d::Terrain2DError;
use acacia_terrain2d::engine::terrain_2d_error_code;

/// The code that stands for no error.
const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static LAST: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// Run an export, forgetting the error an earlier call failed with.
pub(crate) fn call<T: acacia_ffi_abi::ExportReturn>(call: impl FnOnce() -> T) -> T {
    LAST.set(NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Keep `error` for [`acacia_terrain2d_last_error`] and give the status to return.
pub(crate) fn status(error: &Terrain2DError) -> StatusCode {
    LAST.set(terrain_2d_error_code(error));
    StatusCode::InvalidArgument
}

/// [`status`], for an error no checked write reports.
pub(crate) fn refuse(error: Terrain2DError) -> StatusCode {
    set_last_error(&error.to_string());
    status(&error)
}

/// The `Terrain2DError` the last terrain call on this thread failed with, or
/// 255 when that call succeeded or failed for another reason. Reading it does
/// not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || LAST.get())
}

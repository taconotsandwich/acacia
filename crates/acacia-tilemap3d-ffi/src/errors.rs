//! Why the last edit of a tile grid's cells failed, which C# reads to throw a
//! `TilemapBoundsException3D`.

use core::cell::Cell;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_tilemap3d::TilemapBoundsError3D;
use acacia_tilemap3d::engine::tilemap_3d_bounds_error_code;

/// The code that stands for no error.
const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static LAST: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// Run an export, forgetting the error an earlier call failed with.
pub(crate) fn call(call: impl FnOnce() -> StatusCode) -> StatusCode {
    LAST.set(NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Keep `error` for [`acacia_tilemap3d_last_error`] and the last error
/// message, and give the status to return: a cell or bounds too far out is the
/// caller's argument, cells that cannot be allocated are not.
pub(crate) fn status(error: &TilemapBoundsError3D) -> StatusCode {
    LAST.set(tilemap_3d_bounds_error_code(error));
    set_last_error(&error.to_string());
    match error {
        TilemapBoundsError3D::Allocation { .. } => StatusCode::InternalError,
        _ => StatusCode::InvalidArgument,
    }
}

/// The `TilemapBoundsError3D` the last call on this thread failed with, or 255 when
/// that call succeeded or failed for another reason. Reading it does not clear
/// it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || LAST.get())
}

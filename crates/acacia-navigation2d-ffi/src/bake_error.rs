//! The typed reason the last bake call of this thread was refused, which C#
//! reads to throw `BakeException2D`.

use core::cell::Cell;

use acacia_navigation2d::BakeError2D;
use acacia_navigation2d::engine::bake_error_code;
use acacia_scripting_core::error_buffer::set_last_error;

/// The code that stands for no error.
const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static REFUSED: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// Run a bake call, forgetting the error of an earlier one.
pub(crate) fn bake_call<R: acacia_ffi_abi::ExportReturn>(call: impl FnOnce() -> R) -> R {
    REFUSED.set(NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Keep the code of `error` and its text.
pub(crate) fn keep(error: &BakeError2D) {
    REFUSED.set(bake_error_code(error));
    set_last_error(&error.to_string());
}

/// The place in C# `BakeError2D` of the error the last 2D navmesh bake call on
/// this thread was refused with, or 255 when that call succeeded or failed for
/// another reason. Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_bake_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.get())
}

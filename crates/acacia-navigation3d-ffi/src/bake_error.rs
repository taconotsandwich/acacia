//! The typed reason the last bake call of this thread was refused, which C#
//! reads to throw `BakeException3D`.

use core::cell::Cell;

use acacia_navigation3d::bake::BakeError3D;
use acacia_navigation3d::engine::bake_error_code;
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

/// Keep the code of `error` and its text, after the name of the `call` it
/// failed.
pub(crate) fn keep(call: &str, error: &BakeError3D) {
    REFUSED.set(bake_error_code(error));
    set_last_error(&format!("{call} failed: {error}"));
}

/// The place in C# `BakeError3D` of the error the last 3D navmesh bake call on
/// this thread was refused with, or 255 when that call succeeded or failed for
/// another reason. Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_bake_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || REFUSED.get())
}

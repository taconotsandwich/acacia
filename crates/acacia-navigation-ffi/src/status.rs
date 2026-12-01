//! Status codes shared by the 2D and 3D navigation FFI crates.

/// The status code for an argument the entry point cannot act on.
pub const ERROR_INVALID_ARG: i32 = -2;
/// The status code for a call made without an installed world pointer.
pub const ERROR_NO_WORLD: i32 = -3;
/// The status code for a handle that names no live registry entry.
pub const ERROR_INVALID_HANDLE: i32 = -4;
/// The status code for an asynchronous path request that has not completed.
pub const ERROR_PENDING: i32 = -5;
/// The status code for a caller buffer too small to hold the full result,
/// which is still counted into the caller's out-parameter.
pub const TRUNCATED: i32 = -1;
/// The `false` of the `u8`-returning entry points.
pub const FFI_FALSE: u8 = 0;
/// The `true` of the `u8`-returning entry points.
pub const FFI_TRUE: u8 = 1;
/// The value `u8`-returning entry points return when they cannot answer.
///
/// `0` and `1` are the honest answers, so failures need a third value; the
/// managed side reads anything else as "the call failed, read the error buffer".
pub const FFI_ERROR: u8 = 255;

/// Converts a Rust `bool` into the `u8` FFI convention (`FFI_FALSE` / `FFI_TRUE`).
pub fn ffi_bool(value: bool) -> u8 {
    if value { FFI_TRUE } else { FFI_FALSE }
}

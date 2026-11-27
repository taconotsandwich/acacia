//! The status codes of the 2D entry points.
//!
//! They are the managed contract, the same values the 3D entry points return,
//! so a test pins them.

/// The status code for an argument the entry point cannot act on.
pub(crate) const ERROR_INVALID_ARG: i32 = -2;
/// The status code for a call made without an installed world pointer.
pub(crate) const ERROR_NO_WORLD: i32 = -3;
/// The status code for a handle that names no live registry entry.
pub(crate) const ERROR_INVALID_HANDLE: i32 = -4;
/// The status code for an asynchronous path request that has not completed.
pub(crate) const ERROR_PENDING: i32 = -5;
/// The status code for a caller buffer too small to hold the full result,
/// which is still counted into the caller's out-parameter.
pub(crate) const TRUNCATED: i32 = -1;
/// The `false` of the `u8`-returning entry points.
pub(crate) const FFI_FALSE: u8 = 0;
/// The `true` of the `u8`-returning entry points.
pub(crate) const FFI_TRUE: u8 = 1;
/// The value `u8`-returning entry points return when they cannot answer.
pub(crate) const FFI_ERROR: u8 = 255;

pub(crate) fn ffi_bool(value: bool) -> u8 {
    if value { FFI_TRUE } else { FFI_FALSE }
}

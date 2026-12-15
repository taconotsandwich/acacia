//! C-ABI argument types and checked readers for `extern "C"` exports.
//!
//! The managed host passes raw pointers and lengths. This crate turns them into
//! references and slices in one place, so an export keeps no raw pointer past
//! its first lines:
//!
//! - single values: [`In`], [`Out`], [`IdIn`] and [`IdOut`] are ABI-identical
//!   to `*const T` / `*mut T`, so an export declares them as its parameter
//!   types. [`required`] turns a null input into [`ArgError::Null`], and an
//!   [`Out`] can only report a null or take one whole value, which
//!   [`out_value`] reads back without `unsafe`;
//! - buffers: [`slice`], [`slice_mut`], [`out_slice`] and [`utf8`] check a
//!   pointer and length pair and return a slice or an [`ArgError`], and
//!   [`query_out_slice`] also treats a null output pointer as a size query;
//! - NUL-terminated strings: [`c_str`] checks the pointer and the UTF-8;
//! - results: [`copy_truncating`] and [`copy_exact`] fill an output buffer
//!   without `unsafe`;
//! - owned objects: [`HandleTable`] hands out generational `u64` ids, so a
//!   stale or forged id is refused instead of dereferenced.
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(missing_docs, clippy::undocumented_unsafe_blocks)]

extern crate alloc;
#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod error;
mod guard;
mod handle;
#[cfg(feature = "std")]
pub mod last_error;
mod len;
mod out;
pub mod raw_arc;
pub mod raw_box;
mod read;
mod write;

use core::mem::MaybeUninit;

pub use error::ArgError;
pub use guard::{ExportReturn, guard, guard_or};
pub use handle::HandleTable;
#[cfg(feature = "std")]
pub use handle::{HandleError, SyncHandleTable};
pub use len::Len;
pub use out::{Out, out_value};
pub use read::{c_str, out_slice, query_out_slice, slice, slice_mut, utf8};
pub use write::{Copied, copy_exact, copy_truncating, write_iter};

/// Export an Acacia C entry point from an MSVC host image.
#[cfg(all(windows, target_env = "msvc"))]
pub use acacia_derive::native_export;

/// A single-value input parameter, ABI-identical to `*const T`.
///
/// `None` is a null pointer. Otherwise the caller passes an aligned pointer to
/// an initialized `T` that stays unchanged for the call.
pub type In<'a, T> = Option<&'a T>;

/// A 16-byte id input parameter, ABI-identical to `*const [u8; 16]`.
pub type IdIn<'a> = In<'a, [u8; 16]>;

/// A 16-byte id output parameter, ABI-identical to `*mut [u8; 16]`.
pub type IdOut<'a> = Out<'a, [u8; 16]>;

/// Unwraps a single-value input, turning a null pointer into
/// [`ArgError::Null`] without a length.
///
/// ```
/// use acacia_ffi_abi::{ArgError, In, required};
///
/// fn doubled(value: In<'_, u32>) -> Result<u32, ArgError> {
///     Ok(required(value)? * 2)
/// }
///
/// assert_eq!(doubled(Some(&21)), Ok(42));
/// assert_eq!(doubled(None), Err(ArgError::Null { len: None }));
/// ```
///
/// # Errors
///
/// [`ArgError::Null`] when `arg` is `None`.
pub fn required<T>(arg: Option<T>) -> Result<T, ArgError> {
    arg.ok_or(ArgError::Null { len: None })
}

const fn same_layout<A, B>() -> bool {
    size_of::<A>() == size_of::<B>() && align_of::<A>() == align_of::<B>()
}

// The language guarantees these: `Option<&T>` and `Option<&mut T>` use the
// null-pointer niche, `MaybeUninit<T>` has the layout of `T`, and `Out` is
// `repr(transparent)` over `Option<&mut MaybeUninit<T>>`. The asserts keep the
// aliases and the newtype honest.
const _: () = {
    assert!(same_layout::<Option<&'static mut MaybeUninit<u8>>, *mut u8>());
    assert!(same_layout::<Option<&'static mut MaybeUninit<u64>>, *mut u64>());
    assert!(same_layout::<Out<'static, u8>, Option<&'static mut MaybeUninit<u8>>>());
    assert!(same_layout::<Out<'static, u64>, Option<&'static mut MaybeUninit<u64>>>());
    assert!(same_layout::<In<'static, u8>, *const u8>());
    assert!(same_layout::<In<'static, u64>, *const u64>());
    assert!(same_layout::<In<'static, [f32; 4]>, *const [f32; 4]>());
    assert!(same_layout::<Out<'static, u8>, *mut u8>());
    assert!(same_layout::<Out<'static, u64>, *mut u64>());
    assert!(same_layout::<Out<'static, [f32; 4]>, *mut [f32; 4]>());
    assert!(same_layout::<IdIn<'static>, *const [u8; 16]>());
    assert!(same_layout::<IdOut<'static>, *mut [u8; 16]>());
};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

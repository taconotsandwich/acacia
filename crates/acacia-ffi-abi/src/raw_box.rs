//! Checked raw-pointer helpers for heap allocations owned across C ABI calls.

use alloc::boxed::Box;
use core::ptr::slice_from_raw_parts_mut;

use crate::ArgError;

/// Moves `value` onto the heap and returns its raw byte pointer.
#[must_use]
pub fn into_raw<T>(value: T) -> *mut u8 {
    Box::into_raw(Box::new(value)).cast()
}

/// Moves a boxed slice onto the heap and returns its raw data pointer.
#[must_use]
pub fn slice_into_raw<T>(slice: Box<[T]>) -> *mut u8 {
    Box::into_raw(slice).cast()
}

/// Borrows an aligned `Box<T>` pointer created by [`into_raw`].
///
/// Returns `None` when `ptr` is null or misaligned for `T`.
///
/// # Safety
///
/// If non-null and aligned, `ptr` must remain a live, unreleased pointer from
/// [`into_raw`] of type `T` for the entire borrow `'a`, with no concurrent
/// mutable access or release.
pub unsafe fn borrow<'a, T>(ptr: *const u8) -> Option<&'a T> {
    let typed = ptr.cast::<T>();
    if typed.is_null() || !typed.is_aligned() {
        return None;
    }
    // SAFETY: caller upholds live, aligned, non-mutated `T` ownership for `'a`.
    Some(unsafe { &*typed })
}

/// Reclaims a `Box<T>` pointer created by [`into_raw`], treating null as a no-op.
///
/// Returns [`ArgError::Misaligned`] without freeing when a non-null pointer is
/// misaligned.
///
/// # Safety
///
/// If non-null and aligned, `ptr` must be an unreleased pointer from [`into_raw`]
/// of type `T`, released at most once and never concurrently with any borrow.
pub unsafe fn release<T>(ptr: *mut u8) -> Result<(), ArgError> {
    if ptr.is_null() {
        return Ok(());
    }
    let typed = ptr.cast::<T>();
    if !typed.is_aligned() {
        return Err(ArgError::Misaligned { align: align_of::<T>() });
    }
    // SAFETY: caller transfers the single live `Box<T>` allocation once.
    drop(unsafe { Box::from_raw(typed) });
    Ok(())
}

/// Reclaims a boxed slice created by [`slice_into_raw`], ignoring null or
/// zero-length inputs.
///
/// Returns [`ArgError::Misaligned`] when a non-null pointer with `len > 0` is
/// misaligned for `T`.
///
/// # Safety
///
/// When non-null and `len > 0`, `ptr` and `len` must match one unreleased
/// allocation from [`slice_into_raw`], released once after all readers finish.
pub unsafe fn release_slice<T>(ptr: *mut u8, len: usize) -> Result<(), ArgError> {
    if ptr.is_null() || len == 0 {
        return Ok(());
    }
    let typed = ptr.cast::<T>();
    if !typed.is_aligned() {
        return Err(ArgError::Misaligned { align: align_of::<T>() });
    }
    // SAFETY: caller transfers the single live `Box<[T]>` allocation of length `len` once.
    drop(unsafe { Box::from_raw(slice_from_raw_parts_mut(typed, len)) });
    Ok(())
}

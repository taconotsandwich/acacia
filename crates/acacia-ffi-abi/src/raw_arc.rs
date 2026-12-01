//! Checked raw-pointer helpers for shared `Arc<T>` ownership across C ABI calls.

use alloc::sync::Arc;

use crate::ArgError;

/// Converts `value` into a raw opaque pointer without changing its strong count.
#[must_use]
pub fn into_raw<T>(value: Arc<T>) -> *mut u8 {
    Arc::into_raw(value).cast_mut().cast()
}

/// Borrows an aligned `Arc<T>` pointer created by [`into_raw`].
///
/// Returns `None` when `ptr` is null or misaligned for `T`.
///
/// # Safety
///
/// If non-null and aligned, `ptr` must point to an unreleased [`into_raw`]
/// `Arc<T>` allocation that remains live for the duration of `'a`.
pub unsafe fn borrow<'a, T>(ptr: *const u8) -> Option<&'a T> {
    let typed = ptr.cast::<T>();
    if typed.is_null() || !typed.is_aligned() {
        return None;
    }
    // SAFETY: caller guarantees the `Arc<T>` reference outlives `'a`.
    Some(unsafe { &*typed })
}

/// Increments the strong count of a live `Arc<T>` pointer and returns a new
/// owned handle.
///
/// Returns `None` when `ptr` is null or misaligned for `T`.
///
/// # Safety
///
/// If non-null and aligned, `ptr` must represent a live unreleased [`into_raw`]
/// `Arc<T>` handle that stays unreleased while this call executes.
pub unsafe fn retain<T>(ptr: *const u8) -> Option<Arc<T>> {
    let typed = ptr.cast::<T>();
    if typed.is_null() || !typed.is_aligned() {
        return None;
    }
    // SAFETY: caller holds one live unreleased `Arc<T>` ownership during this call.
    unsafe { Arc::increment_strong_count(typed) };
    // SAFETY: consumes only the strong count increment added right above.
    Some(unsafe { Arc::from_raw(typed) })
}

/// Takes ownership back from a raw `Arc<T>` pointer, returning `Ok(None)` for
/// null and [`ArgError::Misaligned`] for a misaligned non-null pointer.
///
/// # Safety
///
/// If non-null and aligned, `ptr` must be an unreleased handle from
/// [`into_raw`], transferred once and never concurrently with other uses of the
/// same ownership token.
pub unsafe fn take<T>(ptr: *mut u8) -> Result<Option<Arc<T>>, ArgError> {
    if ptr.is_null() {
        return Ok(None);
    }
    let typed = ptr.cast::<T>();
    if !typed.is_aligned() {
        return Err(ArgError::Misaligned { align: align_of::<T>() });
    }
    // SAFETY: caller transfers one live `Arc<T>` ownership exactly once.
    Ok(Some(unsafe { Arc::from_raw(typed) }))
}

/// Releases one raw `Arc<T>` pointer returned by [`into_raw`], ignoring null.
///
/// Returns [`ArgError::Misaligned`] without decrementing when a non-null
/// pointer is misaligned.
///
/// # Safety
///
/// Same requirements as [`take`].
pub unsafe fn release<T>(ptr: *mut u8) -> Result<(), ArgError> {
    // SAFETY: caller satisfies the exact ownership transfer contract of `take`.
    unsafe { take::<T>(ptr) }.map(drop)
}

use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;
use core::slice::{from_raw_parts, from_raw_parts_mut};

use crate::{ArgError, Len};

/// Checks a pointer and length pair and returns the element count.
///
/// A count of zero is an empty buffer whatever `ptr` is. A count above zero
/// comes with a non-null pointer, aligned for `T`, whose buffer spans at most
/// `isize::MAX` bytes. Length errors come before pointer errors.
fn checked_len<T>(ptr: *const T, len: impl Len) -> Result<usize, ArgError> {
    let len = len.to_usize()?;
    if len == 0 {
        return Ok(0);
    }
    let fits = len
        .checked_mul(size_of::<T>())
        .is_some_and(|bytes| bytes <= isize::MAX.unsigned_abs());
    if !fits {
        return Err(ArgError::TooLarge { len: len as u64 });
    }
    if ptr.is_null() {
        return Err(ArgError::Null { len: Some(len) });
    }
    if !ptr.is_aligned() {
        return Err(ArgError::Misaligned {
            align: align_of::<T>(),
        });
    }
    Ok(len)
}

/// Borrows a caller-owned input buffer of `len` values.
///
/// A zero `len` is an empty slice for any `ptr`, null included, because C#
/// `fixed` on an empty array passes null. `ptr` is not read in that case.
///
/// # Errors
///
/// [`ArgError::NegativeLength`] or [`ArgError::TooLarge`] for a bad `len`, then
/// [`ArgError::Null`] or [`ArgError::Misaligned`] for a bad `ptr`.
///
/// # Safety
///
/// The C# caller's contract: when `ptr` is non-null and `len` is above zero,
/// `ptr` points to `len` initialized `T` values in one allocation, and they
/// stay valid and unmutated for `'a`. The checks catch a null or misaligned
/// pointer and a bad length, not a dangling pointer or a short buffer.
pub unsafe fn slice<'a, T>(ptr: *const T, len: impl Len) -> Result<&'a [T], ArgError> {
    let len = checked_len(ptr, len)?;
    if len == 0 {
        return Ok(&[]);
    }
    // SAFETY: `checked_len` proved `ptr` non-null and aligned with a byte size
    // of at most `isize::MAX`; the caller's contract makes the `len` values
    // initialized, in one allocation and unmutated for `'a`.
    Ok(unsafe { from_raw_parts(ptr, len) })
}

/// Borrows a caller-owned buffer of `len` values for reading and writing.
///
/// A zero `len` is an empty slice for any `ptr`, null included, and `ptr` is
/// not touched in that case.
///
/// # Errors
///
/// [`ArgError::NegativeLength`] or [`ArgError::TooLarge`] for a bad `len`, then
/// [`ArgError::Null`] or [`ArgError::Misaligned`] for a bad `ptr`.
///
/// # Safety
///
/// The C# caller's contract: when `ptr` is non-null and `len` is above zero,
/// `ptr` points to `len` initialized `T` values in one allocation, they stay
/// valid for `'a`, and nothing else reads or writes them for `'a`.
pub unsafe fn slice_mut<'a, T>(ptr: *mut T, len: impl Len) -> Result<&'a mut [T], ArgError> {
    let len = checked_len(ptr.cast_const(), len)?;
    if len == 0 {
        return Ok(&mut []);
    }
    // SAFETY: `checked_len` proved `ptr` non-null and aligned with a byte size
    // of at most `isize::MAX`; the caller's contract makes the `len` values
    // initialized, in one allocation and unaliased for `'a`.
    Ok(unsafe { from_raw_parts_mut(ptr, len) })
}

/// Borrows a caller-owned output buffer of `len` slots, initialized or not.
///
/// A zero `len` is an empty slice for any `ptr`, null included, and `ptr` is
/// not touched in that case. Fill it with [`copy_truncating`](crate::copy_truncating),
/// [`copy_exact`](crate::copy_exact) or [`MaybeUninit::write`].
///
/// # Errors
///
/// [`ArgError::NegativeLength`] or [`ArgError::TooLarge`] for a bad `len`, then
/// [`ArgError::Null`] or [`ArgError::Misaligned`] for a bad `ptr`.
///
/// # Safety
///
/// The C# caller's contract: when `ptr` is non-null and `len` is above zero,
/// `ptr` points to `len` writable `T` slots in one allocation, they stay valid
/// for `'a`, and nothing else reads or writes them for `'a`. The slots need not
/// be initialized.
pub unsafe fn out_slice<'a, T>(
    ptr: *mut T,
    len: impl Len,
) -> Result<&'a mut [MaybeUninit<T>], ArgError> {
    let len = checked_len(ptr.cast_const(), len)?;
    if len == 0 {
        return Ok(&mut []);
    }
    // SAFETY: `checked_len` proved `ptr` non-null and aligned with a byte size
    // of at most `isize::MAX`; `MaybeUninit<T>` has the layout of `T` and
    // accepts any bytes, and the caller's contract makes the `len` slots
    // writable, in one allocation and unaliased for `'a`.
    Ok(unsafe { from_raw_parts_mut(ptr.cast::<MaybeUninit<T>>(), len) })
}

/// Borrows an output buffer for an export that also answers size queries.
///
/// A null `ptr` is a size query: the result is an empty slice for any valid
/// `len`, so the export writes nothing and still returns the required length.
/// A non-null `ptr` is checked as by [`out_slice`].
///
/// # Errors
///
/// [`ArgError::NegativeLength`] for a negative `len`. For a non-null `ptr`,
/// the errors of [`out_slice`].
///
/// # Safety
///
/// The contract of [`out_slice`] when `ptr` is non-null. A null `ptr` is never
/// touched.
pub unsafe fn query_out_slice<'a, T>(
    ptr: *mut T,
    len: impl Len,
) -> Result<&'a mut [MaybeUninit<T>], ArgError> {
    let len = len.to_usize()?;
    if ptr.is_null() {
        return Ok(&mut []);
    }
    // SAFETY: `ptr` is non-null and the caller upholds the contract of
    // `out_slice` for it.
    unsafe { out_slice(ptr, len) }
}

/// Borrows a caller-owned UTF-8 string of `len` bytes, not NUL-terminated.
///
/// A zero `len` is the empty string for any `ptr`, null included.
///
/// # Errors
///
/// The errors of [`slice`], then [`ArgError::InvalidUtf8`] when the bytes are
/// not UTF-8.
///
/// # Safety
///
/// The contract of [`slice`] for `T = u8`.
pub unsafe fn utf8<'a>(ptr: *const u8, len: impl Len) -> Result<&'a str, ArgError> {
    // SAFETY: The caller upholds the contract of `slice` for these bytes.
    let bytes = unsafe { slice(ptr, len) }?;
    core::str::from_utf8(bytes).map_err(|err| ArgError::InvalidUtf8 {
        valid_up_to: err.valid_up_to(),
    })
}

/// Borrows a caller-owned NUL-terminated UTF-8 string, without the NUL.
///
/// # Errors
///
/// [`ArgError::Null`] for a null `ptr`, then [`ArgError::InvalidUtf8`] when the
/// bytes before the NUL are not UTF-8.
///
/// # Safety
///
/// The C# caller's contract: when `ptr` is non-null, it points to a run of
/// initialized bytes in one allocation that ends with a NUL byte, spans at
/// most `isize::MAX` bytes, and stays valid and unmutated for `'a`. The check
/// catches a null pointer, not a dangling one or a missing terminator.
pub unsafe fn c_str<'a>(ptr: *const c_char) -> Result<&'a str, ArgError> {
    if ptr.is_null() {
        return Err(ArgError::Null { len: None });
    }
    // SAFETY: `ptr` is non-null, and the caller's contract makes it a
    // NUL-terminated string that stays valid and unmutated for `'a`.
    let text = unsafe { CStr::from_ptr(ptr) };
    text.to_str().map_err(|err| ArgError::InvalidUtf8 {
        valid_up_to: err.valid_up_to(),
    })
}

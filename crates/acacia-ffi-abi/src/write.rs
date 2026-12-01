use core::mem::MaybeUninit;

/// What a writer copied into an output buffer.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copied {
    /// The number of elements written to the front of the buffer.
    pub written: usize,
    /// The number of elements the whole source needs: its length.
    pub required: usize,
}

impl Copied {
    /// Whether the whole source was written.
    pub const fn is_complete(&self) -> bool {
        self.written == self.required
    }
}

/// Copies as much of `src` as fits into the front of `dst`.
///
/// This is the "copy what fits, return the required length" pattern: an export
/// reads its buffer with [`out_slice`](crate::out_slice) and returns
/// `copy_truncating(out, bytes).required`. The rest of `dst` is left untouched.
///
/// ```
/// use core::mem::MaybeUninit;
///
/// let mut out = [MaybeUninit::<u8>::uninit(); 4];
/// let copied = acacia_ffi_abi::copy_truncating(&mut out, b"acacia");
/// assert_eq!((copied.written, copied.required), (4, 6));
/// ```
pub fn copy_truncating<T: Copy>(dst: &mut [MaybeUninit<T>], src: &[T]) -> Copied {
    let written = dst.len().min(src.len());
    dst[..written].write_copy_of_slice(&src[..written]);
    Copied {
        written,
        required: src.len(),
    }
}

/// Copies all of `src` into the front of `dst` when it fits, and writes nothing
/// otherwise.
///
/// This is the all-or-nothing pattern: an export reports
/// [`Copied::required`] when [`Copied::is_complete`] is false. The rest of
/// `dst` is left untouched.
///
/// ```
/// use core::mem::MaybeUninit;
///
/// let mut out = [MaybeUninit::<u8>::uninit(); 4];
/// let copied = acacia_ffi_abi::copy_exact(&mut out, b"acacia");
/// assert_eq!((copied.written, copied.required), (0, 6));
/// ```
pub fn copy_exact<T: Copy>(dst: &mut [MaybeUninit<T>], src: &[T]) -> Copied {
    let required = src.len();
    let Some(front) = dst.get_mut(..required) else {
        return Copied { written: 0, required };
    };
    front.write_copy_of_slice(src);
    Copied {
        written: required,
        required,
    }
}

/// Writes elements from `src` into the front of `dst` until either runs out
/// and returns how many were written. The remainder of `dst` is untouched.
///
/// ```
/// use core::mem::MaybeUninit;
///
/// let mut out = [MaybeUninit::<u32>::uninit(); 3];
/// let written = acacia_ffi_abi::write_iter(&mut out, [10, 20, 30, 40]);
/// assert_eq!(written, 3);
/// ```
pub fn write_iter<T>(dst: &mut [MaybeUninit<T>], src: impl IntoIterator<Item = T>) -> usize {
    let mut written = 0;
    for (slot, item) in dst.iter_mut().zip(src) {
        slot.write(item);
        written += 1;
    }
    written
}

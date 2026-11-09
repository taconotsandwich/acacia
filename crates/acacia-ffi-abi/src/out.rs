use core::mem::MaybeUninit;
use core::ptr;

/// A single-value output parameter, ABI-identical to `*mut T`.
///
/// The caller passes null or an aligned pointer to a writable `T` slot,
/// initialized or not, that nothing else touches for the call. The export can
/// only ask [`is_null`](Self::is_null) and [`write`](Self::write) one whole
/// `T`, so a slot that starts initialized stays initialized.
///
/// ```
/// use acacia_ffi_abi::{Out, out_value};
///
/// extern "C" fn answer(out: Out<'_, u32>) -> bool {
///     out.write(42)
/// }
///
/// assert_eq!(out_value(|out| answer(out)), (true, 42));
/// assert!(!answer(Out::null()));
/// ```
#[repr(transparent)]
pub struct Out<'a, T>(Option<&'a mut MaybeUninit<T>>);

impl<T> Out<'_, T> {
    /// A null output, for a caller that does not want the value.
    pub const fn null() -> Self {
        Self(None)
    }

    /// Whether the caller passed a null pointer.
    pub const fn is_null(&self) -> bool {
        self.0.is_none()
    }

    /// The same output for a shorter borrow, so an export can write a fallback
    /// value first and the final value later.
    pub fn reborrow(&mut self) -> Out<'_, T> {
        Out(self.0.as_deref_mut())
    }

    /// Writes `value` into the slot and returns true, or returns false when the
    /// caller passed a null pointer.
    pub fn write(self, value: T) -> bool {
        match self.0 {
            Some(slot) => {
                slot.write(value);
                true
            }
            None => false,
        }
    }
}

/// An output that writes into a slot the caller may not have initialized, such
/// as one element of an [`out_slice`](crate::out_slice) buffer.
impl<'a, T> From<&'a mut MaybeUninit<T>> for Out<'a, T> {
    fn from(slot: &'a mut MaybeUninit<T>) -> Self {
        Self(Some(slot))
    }
}

/// An output that writes into an initialized `T`, which the caller reads back
/// after the call. `T` is `Copy`, so the value a write replaces needs no drop.
impl<'a, T: Copy> From<&'a mut T> for Out<'a, T> {
    fn from(slot: &'a mut T) -> Self {
        // SAFETY: `MaybeUninit<T>` has the size and alignment of `T`, so the
        // cast pointer is valid, aligned and exclusively borrowed for `'a`.
        // `Out` never hands the slot out and only writes whole `T` values, so
        // it stays initialized and `slot` reads a valid `T` after the borrow.
        Self(Some(unsafe {
            &mut *ptr::from_mut(slot).cast::<MaybeUninit<T>>()
        }))
    }
}

/// Runs `call` with an output that starts at `T::default()`, and returns what
/// `call` returned together with the value the output holds afterwards.
///
/// This is how Rust code reads an export's output without `unsafe`: the slot
/// is initialized before the call, so it holds a valid `T` whether or not the
/// export wrote it.
pub fn out_value<T: Copy + Default, R>(call: impl FnOnce(Out<'_, T>) -> R) -> (R, T) {
    let mut value = T::default();
    let result = call(Out::from(&mut value));
    (result, value)
}

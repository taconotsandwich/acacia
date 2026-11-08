//! One export output slot shared by the FFI test modules.

use std::mem::MaybeUninit;

use acacia_scripting_core::abi::Out;

/// One export output that starts initialized, so a test can read it back
/// whether or not the export wrote it.
pub(crate) struct Slot<T>(MaybeUninit<T>);

impl<T: Copy> Slot<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(MaybeUninit::new(value))
    }

    pub(crate) fn out(&mut self) -> Out<'_, T> {
        Some(&mut self.0)
    }

    pub(crate) fn get(&self) -> T {
        // SAFETY: the slot starts initialized, and the tilemap exports only
        // store whole values into it through `MaybeUninit::write`.
        unsafe { self.0.assume_init() }
    }
}

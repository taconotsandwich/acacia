//! One export output slot shared by the FFI test modules.

use acacia_scripting_core::abi::Out;

/// One export output that starts initialized, so a test can read it back
/// whether or not the export wrote it.
pub(crate) struct Slot<T>(T);

impl<T: Copy> Slot<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(value)
    }

    pub(crate) fn out(&mut self) -> Out<'_, T> {
        Out::from(&mut self.0)
    }

    pub(crate) fn get(&self) -> T {
        self.0
    }
}

use core::ops::{Deref, DerefMut};

use super::fetch::RowMark;

/// Exclusive access to one row's `T` that marks the row changed on its first
/// write. Reading through it leaves the row unchanged for change filters and
/// transform propagation.
pub struct MutRef<'q, T> {
    value: &'q mut T,
    mark: Option<RowMark<'q>>,
}

impl<'q, T> MutRef<'q, T> {
    pub(crate) fn new(value: &'q mut T, mark: RowMark<'q>) -> Self {
        Self {
            value,
            mark: Some(mark),
        }
    }

    /// Mark the row changed without writing to it, for a change that no write
    /// to `T` itself shows.
    pub fn mark_changed(&mut self) {
        if let Some(mark) = self.mark.take() {
            mark.mark();
        }
    }

    /// The row's `T` as a plain reference, for as long as this ref could have
    /// lived. The row is marked changed at this call, whatever the caller
    /// does afterwards. For handing access out of the world where a `MutRef`
    /// cannot be returned, such as behind a trait object.
    pub fn into_inner(mut self) -> &'q mut T {
        self.mark_changed();
        self.value
    }

    /// Store `value` when it differs from the row's, and say whether it did.
    /// An equal value leaves the row unchanged.
    pub fn write_if_changed(&mut self, value: T) -> bool
    where
        T: PartialEq,
    {
        if *self.value == value {
            return false;
        }
        **self = value;
        true
    }
}

impl<T> Deref for MutRef<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for MutRef<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.mark_changed();
        self.value
    }
}

#[cfg(test)]
#[path = "../tests/query/mark_on_write/mod.rs"]
mod tests;

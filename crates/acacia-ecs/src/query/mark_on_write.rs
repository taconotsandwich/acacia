use core::ops::{Deref, DerefMut};

use super::fetch::RowMark;
use crate::resource::ResourceMark;

/// Exclusive access to one row's `T`, or to a resource, that marks it changed
/// on its first write. Reading through it leaves the row unchanged for change
/// filters and transform propagation, and the resource unchanged for the
/// systems that read it.
pub struct MutRef<'q, T> {
    value: &'q mut T,
    mark: Option<ChangeMark<'q>>,
}

/// What the first write through a [`MutRef`] does to say so.
enum ChangeMark<'q> {
    Row(RowMark<'q>),
    Resource(ResourceMark<'q>),
    /// The resource is out of the world, which marks it on its return when
    /// this is set.
    #[cfg(feature = "std")]
    Scoped(&'q mut bool),
}

impl<'q, T> MutRef<'q, T> {
    pub(crate) fn new(value: &'q mut T, mark: RowMark<'q>) -> Self {
        Self {
            value,
            mark: Some(ChangeMark::Row(mark)),
        }
    }

    /// Access to a resource that is in the world.
    pub(crate) fn resource(value: &'q mut T, mark: ResourceMark<'q>) -> Self {
        Self {
            value,
            mark: Some(ChangeMark::Resource(mark)),
        }
    }

    /// Access to a resource that is out of the world. The first write sets
    /// `written`.
    #[cfg(feature = "std")]
    pub(crate) fn scoped(value: &'q mut T, written: &'q mut bool) -> Self {
        Self {
            value,
            mark: Some(ChangeMark::Scoped(written)),
        }
    }

    /// Mark the value changed without writing to it, for a change that no
    /// write to `T` itself shows.
    pub fn mark_changed(&mut self) {
        match self.mark.take() {
            Some(ChangeMark::Row(mark)) => mark.mark(),
            Some(ChangeMark::Resource(mark)) => mark.mark(),
            #[cfg(feature = "std")]
            Some(ChangeMark::Scoped(written)) => *written = true,
            None => {}
        }
    }

    /// The value as a plain reference, for as long as this ref could have
    /// lived. It is marked changed at this call, whatever the caller does
    /// afterwards. For handing access out of the world where a `MutRef`
    /// cannot be returned, such as behind a trait object.
    pub fn into_inner(mut self) -> &'q mut T {
        self.mark_changed();
        self.value
    }

    /// Store `value` when it differs from the one here, and say whether it did.
    /// An equal value marks nothing.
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

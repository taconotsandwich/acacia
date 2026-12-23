use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

/// Revisions handed out so far. Zero is left to [`Revised::default`].
static REVISIONS: AtomicU64 = AtomicU64::new(1);

fn fresh_revision() -> u64 {
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

/// A value with a revision that changes whenever the value may have.
///
/// Every mutable access takes a fresh revision and a clone keeps its
/// source's, so two values with the same revision hold the same contents.
/// Comparing them then needs no walk of the contents, which is what keeps
/// the dirty checks of a large world cheap while it stays saved or is undone
/// back to its saved state. Values with different revisions still compare
/// their contents, so an edit undone by hand compares equal as before.
#[derive(Clone, Default)]
pub(super) struct Revised<T> {
    value: T,
    revision: u64,
}

impl<T> Revised<T> {
    pub(super) fn new(value: T) -> Self {
        Self {
            value,
            revision: fresh_revision(),
        }
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }
}

impl<T> From<T> for Revised<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T> Deref for Revised<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Revised<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.revision = fresh_revision();
        &mut self.value
    }
}

impl<T: PartialEq> PartialEq for Revised<T> {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision || self.value == other.value
    }
}

impl<T: fmt::Debug> fmt::Debug for Revised<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(formatter)
    }
}

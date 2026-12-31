use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Revisions handed out so far. Zero is left to [`Revised::default`].
static REVISIONS: AtomicU64 = AtomicU64::new(1);

fn fresh_revision() -> u64 {
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

/// A shared value with a revision that changes whenever the value may have.
///
/// A clone shares its source's value, so the undo history and every snapshot
/// hold the list of a large world without copying it. A mutable access copies
/// the value first when something else holds it, so no holder sees it change.
/// Assign a new `Revised` to replace the whole value: writing through the old
/// one copies contents that are about to go.
///
/// Every mutable access takes a fresh revision and a clone keeps its
/// source's, so two values with the same revision hold the same contents.
/// Comparing them then needs no walk of the contents, which is what keeps
/// the dirty checks of a large world cheap while it stays saved or is undone
/// back to its saved state. Values with different revisions still compare
/// their contents, so an edit undone by hand compares equal as before.
#[derive(Default)]
pub struct Revised<T> {
    value: Arc<T>,
    revision: u64,
}

impl<T> Revised<T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            value: Arc::new(value),
            revision: fresh_revision(),
        }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The same shared value under a fresh revision, for a holder that
    /// derives its value anew and so says it may have changed.
    pub(crate) fn reissued(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            revision: fresh_revision(),
        }
    }
}

impl<T> Clone for Revised<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            revision: self.revision,
        }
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

impl<T: Clone> DerefMut for Revised<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.revision = fresh_revision();
        Arc::make_mut(&mut self.value)
    }
}

impl<'a, T> IntoIterator for &'a Revised<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        (&*self.value).into_iter()
    }
}

impl<T: PartialEq> PartialEq for Revised<T> {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision || *self.value == *other.value
    }
}

impl<T: fmt::Debug> fmt::Debug for Revised<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(formatter)
    }
}

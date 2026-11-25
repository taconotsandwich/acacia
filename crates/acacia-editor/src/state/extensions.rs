//! What packages add to a snapshot. The editor cannot name a package's view
//! types, so a package projects each view here under its own type and the
//! view's readers ask for that type back.

use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// A view a package projects into the snapshot.
pub trait SnapshotExtension: Any + fmt::Debug + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn eq_extension(&self, other: &dyn SnapshotExtension) -> bool;
}

impl<T: Any + fmt::Debug + PartialEq + Send + Sync> SnapshotExtension for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn eq_extension(&self, other: &dyn SnapshotExtension) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
}

/// The package views of one snapshot, at most one of each type.
#[derive(Clone, Debug, Default)]
pub struct SnapshotExtensions(BTreeMap<TypeId, Arc<dyn SnapshotExtension>>);

impl SnapshotExtensions {
    pub fn get<T: SnapshotExtension>(&self) -> Option<&T> {
        self.0
            .get(&TypeId::of::<T>())
            .and_then(|view| view.as_ref().as_any().downcast_ref())
    }

    /// Put `view` in, in place of any earlier view of its type.
    pub fn insert<T: SnapshotExtension>(&mut self, view: T) {
        self.0.insert(TypeId::of::<T>(), Arc::new(view));
    }

    pub fn remove<T: SnapshotExtension>(&mut self) {
        self.0.remove(&TypeId::of::<T>());
    }
}

impl PartialEq for SnapshotExtensions {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().all(|(id, view)| {
                other
                    .0
                    .get(id)
                    .is_some_and(|theirs| view.as_ref().eq_extension(theirs.as_ref()))
            })
    }
}

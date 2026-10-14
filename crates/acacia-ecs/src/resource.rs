use acacia_core::__private::collections::HashMap;
use alloc::boxed::Box;
use core::any::{Any, TypeId};

use crate::borrow::{Borrow, BorrowCell, BorrowMut};

pub use acacia_core::Resource;

/// Type-erased clone function for a resource entry.
type CloneFn = fn(&(dyn Any + Send + Sync)) -> Box<dyn Any + Send + Sync>;

/// A single resource slot: the value plus an optional clone function.
pub(crate) struct ResourceEntry {
    value: Box<dyn Any + Send + Sync>,
    clone_fn: Option<CloneFn>,
}

impl ResourceEntry {
    #[cfg(feature = "std")]
    pub(crate) fn value_mut<R: Resource>(&mut self) -> &mut R {
        self.value
            .downcast_mut::<R>()
            .expect("resource entry has its registered type")
    }
}

/// Type-erased storage for singleton resources.
///
/// Each value has an independent checked borrow so the parallel scheduler can
/// project different resources simultaneously without requiring
/// `&mut Resources`.
pub struct Resources {
    data: HashMap<TypeId, BorrowCell<ResourceEntry>>,
}

impl Resources {
    pub fn new() -> Self {
        Self {
            data: HashMap::new(),
        }
    }

    /// Insert a resource without a clone function. The resource will be
    /// skipped during `World::snapshot()`.
    pub fn insert<R: Resource>(&mut self, resource: R) {
        self.data.insert(
            TypeId::of::<R>(),
            BorrowCell::new_named(
                ResourceEntry {
                    value: Box::new(resource),
                    clone_fn: None,
                },
                core::any::type_name::<R>(),
            ),
        );
    }

    /// Insert a resource with a type-erased clone function so that
    /// `World::snapshot()` can deep-clone it.
    pub fn insert_cloneable<R: Resource + Clone>(&mut self, resource: R) {
        self.data.insert(
            TypeId::of::<R>(),
            BorrowCell::new_named(
                ResourceEntry {
                    value: Box::new(resource),
                    clone_fn: Some(
                        |any: &(dyn Any + Send + Sync)| -> Box<dyn Any + Send + Sync> {
                            Box::new(any.downcast_ref::<R>().unwrap().clone())
                        },
                    ),
                },
                core::any::type_name::<R>(),
            ),
        );
    }

    pub fn get_mut<R: Resource>(&mut self) -> Option<&mut R> {
        self.data
            .get_mut(&TypeId::of::<R>())
            .map(BorrowCell::get_mut)
            .and_then(|entry| entry.value.downcast_mut::<R>())
    }

    /// Acquire a checked shared resource projection without requiring `&mut self`.
    pub fn borrow<R: Resource>(&self) -> Option<Borrow<'_, R>> {
        self.data
            .get(&TypeId::of::<R>())
            .map(BorrowCell::borrow)
            .map(|entry| {
                Borrow::map(entry, |entry| {
                    entry
                        .value
                        .downcast_ref::<R>()
                        .expect("resource type id resolved to a different type")
                })
            })
    }

    /// Acquire a checked exclusive resource projection without requiring `&mut self`.
    pub fn borrow_mut<R: Resource>(&self) -> Option<BorrowMut<'_, R>> {
        self.data
            .get(&TypeId::of::<R>())
            .map(BorrowCell::borrow_mut)
            .and_then(|entry| {
                BorrowMut::try_map(entry, |entry| entry.value.downcast_mut::<R>()).ok()
            })
    }

    pub fn remove<R: Resource>(&mut self) -> Option<R> {
        self.data
            .remove(&TypeId::of::<R>())
            .map(BorrowCell::into_inner)
            .and_then(|entry| entry.value.downcast::<R>().ok())
            .map(|boxed| *boxed)
    }

    #[cfg(feature = "std")]
    pub(crate) fn take_entry<R: Resource>(&mut self) -> Option<ResourceEntry> {
        self.data
            .remove(&TypeId::of::<R>())
            .map(BorrowCell::into_inner)
    }

    /// Return whether another resource occupied the scoped resource's key.
    #[cfg(feature = "std")]
    pub(crate) fn restore_entry<R: Resource>(&mut self, entry: ResourceEntry) -> bool {
        self.data
            .insert(
                TypeId::of::<R>(),
                BorrowCell::new_named(entry, core::any::type_name::<R>()),
            )
            .is_some()
    }

    pub fn contains<R: Resource>(&self) -> bool {
        self.data.contains_key(&TypeId::of::<R>())
    }

    /// Produce a new `Resources` containing deep clones of every entry that
    /// has a clone function. Entries without a clone function are silently
    /// skipped -- this is intentional for non-cloneable resources such as GPU
    /// handles and script hosts.
    pub fn clone_cloneable(&self) -> Self {
        let mut cloned = HashMap::new();
        for (type_id, cell) in &self.data {
            let entry = cell.borrow();
            if let Some(clone_fn) = entry.clone_fn {
                let cloned_value = clone_fn(&*entry.value);
                cloned.insert(
                    *type_id,
                    BorrowCell::new_named(
                        ResourceEntry {
                            value: cloned_value,
                            clone_fn: entry.clone_fn,
                        },
                        cell.name(),
                    ),
                );
            }
        }
        Self { data: cloned }
    }
}

impl Default for Resources {
    fn default() -> Self {
        Self::new()
    }
}

/// Guards field-based auto-trait inference that a hand-written `Send`/`Sync` impl would suppress.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Resources>();
};

#[cfg(test)]
#[path = "tests/resource/mod.rs"]
mod tests;

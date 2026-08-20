use std::any::{Any, TypeId};
use std::collections::HashMap;

use crate::borrow::{Borrow, BorrowCell, BorrowMut};

pub use acacia_core::Resource;

/// Type-erased clone function for a resource entry.
type CloneFn = fn(&(dyn Any + Send + Sync)) -> Box<dyn Any + Send + Sync>;

/// A single resource slot: the value plus an optional clone function.
struct ResourceEntry {
    value: Box<dyn Any + Send + Sync>,
    clone_fn: Option<CloneFn>,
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
                std::any::type_name::<R>(),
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
                std::any::type_name::<R>(),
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
mod tests {
    use super::*;

    struct Score(u32);
    impl Resource for Score {}

    struct Name(&'static str);
    impl Resource for Name {}

    #[test]
    fn insert_and_get_resource() {
        let mut resources = Resources::new();
        resources.insert(Score(42));
        assert_eq!(resources.borrow::<Score>().unwrap().0, 42);
    }

    #[test]
    fn get_mut_modifies_in_place() {
        let mut resources = Resources::new();
        resources.insert(Score(10));
        resources.get_mut::<Score>().unwrap().0 = 99;
        assert_eq!(resources.borrow::<Score>().unwrap().0, 99);
    }

    #[test]
    #[should_panic(expected = "Score")]
    fn get_refuses_a_live_exclusive_borrow() {
        let mut resources = Resources::new();
        resources.insert(Score(1));
        let _write = resources.borrow_mut::<Score>().unwrap();
        let _ = resources.borrow::<Score>();
    }

    #[test]
    fn get_after_the_exclusive_borrow_is_released() {
        let mut resources = Resources::new();
        resources.insert(Score(1));
        {
            let mut write = resources.borrow_mut::<Score>().unwrap();
            write.0 = 5;
        }
        assert_eq!(resources.borrow::<Score>().unwrap().0, 5);
    }

    #[test]
    fn remove_returns_value() {
        let mut resources = Resources::new();
        resources.insert(Score(7));
        let removed = resources.remove::<Score>().unwrap();
        assert_eq!(removed.0, 7);
        assert!(resources.borrow::<Score>().is_none());
    }

    #[test]
    fn contains_true_and_false() {
        let mut resources = Resources::new();
        assert!(!resources.contains::<Score>());
        resources.insert(Score(1));
        assert!(resources.contains::<Score>());
    }

    #[test]
    fn missing_resource_returns_none() {
        let resources = Resources::new();
        assert!(resources.borrow::<Score>().is_none());
    }

    #[test]
    fn multiple_resource_types_coexist() {
        let mut resources = Resources::new();
        resources.insert(Score(100));
        resources.insert(Name("player"));
        assert_eq!(resources.borrow::<Score>().unwrap().0, 100);
        assert_eq!(resources.borrow::<Name>().unwrap().0, "player");
    }

    #[test]
    #[should_panic(expected = "Score")]
    fn conflicting_resource_borrow_panics_with_type_name() {
        let mut resources = Resources::new();
        resources.insert(Score(1));
        let _read = resources.borrow::<Score>().unwrap();
        let _write = resources.borrow_mut::<Score>();
    }

    #[test]
    #[should_panic(expected = "Score")]
    fn shared_read_guard_blocks_exclusive_borrow_while_live() {
        let mut world = crate::world::World::new();
        world.insert_resource(Score(1));
        let _read = world.get_resource::<Score>().unwrap();
        let _write = world.resources().borrow_mut::<Score>();
    }

    // -- clone_cloneable tests --

    #[derive(Clone)]
    struct Level(u32);
    impl Resource for Level {}

    // Non-Clone resource to verify it is skipped.
    struct GpuHandle {
        _id: u64,
    }
    impl Resource for GpuHandle {}

    #[test]
    fn clone_cloneable_copies_cloneable_resources() {
        let mut resources = Resources::new();
        resources.insert_cloneable(Level(5));
        let cloned = resources.clone_cloneable();
        assert_eq!(cloned.borrow::<Level>().unwrap().0, 5);
    }

    #[test]
    fn clone_cloneable_skips_non_cloneable_resources() {
        let mut resources = Resources::new();
        resources.insert(GpuHandle { _id: 42 });
        resources.insert_cloneable(Level(3));
        let cloned = resources.clone_cloneable();
        // Non-cloneable resource is silently skipped.
        assert!(!cloned.contains::<GpuHandle>());
        // Cloneable resource is present.
        assert_eq!(cloned.borrow::<Level>().unwrap().0, 3);
    }

    #[test]
    fn clone_cloneable_produces_independent_copy() {
        let mut resources = Resources::new();
        resources.insert_cloneable(Level(10));
        let cloned = resources.clone_cloneable();
        // Mutate the original.
        resources.get_mut::<Level>().unwrap().0 = 999;
        // The clone is unaffected.
        assert_eq!(cloned.borrow::<Level>().unwrap().0, 10);
    }

    #[test]
    fn insert_cloneable_get_and_get_mut_work() {
        let mut resources = Resources::new();
        resources.insert_cloneable(Level(1));
        assert_eq!(resources.borrow::<Level>().unwrap().0, 1);
        resources.get_mut::<Level>().unwrap().0 = 42;
        assert_eq!(resources.borrow::<Level>().unwrap().0, 42);
    }

    #[test]
    fn insert_cloneable_remove_works() {
        let mut resources = Resources::new();
        resources.insert_cloneable(Level(7));
        let removed = resources.remove::<Level>().unwrap();
        assert_eq!(removed.0, 7);
        assert!(!resources.contains::<Level>());
    }

    #[test]
    fn clone_cloneable_empty_is_empty() {
        let resources = Resources::new();
        let cloned = resources.clone_cloneable();
        assert!(!cloned.contains::<Level>());
    }
}

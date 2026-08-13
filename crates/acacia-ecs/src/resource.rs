use std::any::{Any, TypeId};
use std::cell::UnsafeCell;
use std::collections::HashMap;

pub use acacia_core::Resource;

/// Type-erased clone function for a resource entry.
type CloneFn = fn(&dyn Any) -> Box<dyn Any>;

/// A single resource slot: the value plus an optional clone function.
struct ResourceEntry {
    value: Box<dyn Any>,
    clone_fn: Option<CloneFn>,
}

/// Type-erased storage for singleton resources.
///
/// Each value is wrapped in `UnsafeCell` so that the parallel scheduler can
/// hand out `&T` and `&mut T` to different resources simultaneously without
/// requiring `&mut Resources`.
pub struct Resources {
    data: HashMap<TypeId, UnsafeCell<ResourceEntry>>,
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
            UnsafeCell::new(ResourceEntry {
                value: Box::new(resource),
                clone_fn: None,
            }),
        );
    }

    /// Insert a resource with a type-erased clone function so that
    /// `World::snapshot()` can deep-clone it.
    pub fn insert_cloneable<R: Resource + Clone>(&mut self, resource: R) {
        self.data.insert(
            TypeId::of::<R>(),
            UnsafeCell::new(ResourceEntry {
                value: Box::new(resource),
                clone_fn: Some(|any: &dyn Any| -> Box<dyn Any> {
                    Box::new(any.downcast_ref::<R>().unwrap().clone())
                }),
            }),
        );
    }

    pub fn get<R: Resource>(&self) -> Option<&R> {
        // SAFETY: we hold &self, so no mutable alias exists.
        unsafe { self.get_unchecked::<R>() }
    }

    pub fn get_mut<R: Resource>(&mut self) -> Option<&mut R> {
        // SAFETY: we hold &mut self, so no other alias exists.
        unsafe { self.get_unchecked_mut::<R>() }
    }

    /// Get a shared reference to a resource without requiring `&mut self`.
    ///
    /// # Safety
    ///
    /// The caller must ensure no mutable reference to the same resource exists.
    pub unsafe fn get_unchecked<R: Resource>(&self) -> Option<&R> {
        self.data
            .get(&TypeId::of::<R>())
            .map(|cell| &(*cell.get()).value)
            .and_then(|boxed| boxed.downcast_ref::<R>())
    }

    /// Get a mutable reference to a resource without requiring `&mut self`.
    ///
    /// # Safety
    ///
    /// The caller must ensure no other reference (shared or mutable) to the
    /// same resource exists.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get_unchecked_mut<R: Resource>(&self) -> Option<&mut R> {
        self.data
            .get(&TypeId::of::<R>())
            .map(|cell| &mut (*cell.get()).value)
            .and_then(|boxed| boxed.downcast_mut::<R>())
    }

    pub fn remove<R: Resource>(&mut self) -> Option<R> {
        self.data
            .remove(&TypeId::of::<R>())
            .map(|cell| cell.into_inner())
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
            // SAFETY: we hold &self so no mutable alias exists.
            let entry = unsafe { &*cell.get() };
            if let Some(clone_fn) = entry.clone_fn {
                let cloned_value = clone_fn(&*entry.value);
                cloned.insert(
                    *type_id,
                    UnsafeCell::new(ResourceEntry {
                        value: cloned_value,
                        clone_fn: entry.clone_fn,
                    }),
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

// SAFETY: `ResourceEntry.value` erases its `Send + Sync` bounds as
// `Box<dyn Any>`, so the compiler cannot infer these traits. Every stored value
// originates from an insertion requiring `Resource: Send + Sync`, and the
// UnsafeCell is accessed only through `&mut self` or unsafe methods whose
// callers guarantee non-aliasing.
unsafe impl Send for Resources {}
unsafe impl Sync for Resources {}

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
        assert_eq!(resources.get::<Score>().unwrap().0, 42);
    }

    #[test]
    fn get_mut_modifies_in_place() {
        let mut resources = Resources::new();
        resources.insert(Score(10));
        resources.get_mut::<Score>().unwrap().0 = 99;
        assert_eq!(resources.get::<Score>().unwrap().0, 99);
    }

    #[test]
    fn remove_returns_value() {
        let mut resources = Resources::new();
        resources.insert(Score(7));
        let removed = resources.remove::<Score>().unwrap();
        assert_eq!(removed.0, 7);
        assert!(resources.get::<Score>().is_none());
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
        assert!(resources.get::<Score>().is_none());
    }

    #[test]
    fn multiple_resource_types_coexist() {
        let mut resources = Resources::new();
        resources.insert(Score(100));
        resources.insert(Name("player"));
        assert_eq!(resources.get::<Score>().unwrap().0, 100);
        assert_eq!(resources.get::<Name>().unwrap().0, "player");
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
        assert_eq!(cloned.get::<Level>().unwrap().0, 5);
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
        assert_eq!(cloned.get::<Level>().unwrap().0, 3);
    }

    #[test]
    fn clone_cloneable_produces_independent_copy() {
        let mut resources = Resources::new();
        resources.insert_cloneable(Level(10));
        let cloned = resources.clone_cloneable();
        // Mutate the original.
        resources.get_mut::<Level>().unwrap().0 = 999;
        // The clone is unaffected.
        assert_eq!(cloned.get::<Level>().unwrap().0, 10);
    }

    #[test]
    fn insert_cloneable_get_and_get_mut_work() {
        let mut resources = Resources::new();
        resources.insert_cloneable(Level(1));
        assert_eq!(resources.get::<Level>().unwrap().0, 1);
        resources.get_mut::<Level>().unwrap().0 = 42;
        assert_eq!(resources.get::<Level>().unwrap().0, 42);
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

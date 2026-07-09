use std::marker::PhantomData;

use acacia_core::Entity;

use crate::archetype::Archetypes;
use crate::event::Events;
use crate::resource::{Resource, Resources};
use crate::world::World;

// ---------------------------------------------------------------------------
// Debug-mode access validation (cfg'd out in release builds)
// ---------------------------------------------------------------------------

#[cfg(debug_assertions)]
use std::any::TypeId;

#[cfg(debug_assertions)]
use crate::query::access::Access;

#[cfg(debug_assertions)]
use std::cell::RefCell;

#[cfg(debug_assertions)]
thread_local! {
    static CURRENT_ACCESS: RefCell<Option<*const Access>> = const { RefCell::new(None) };
}

/// Set the allowed access for the current thread (debug builds only).
/// Called by the executor before running each system.
#[cfg(debug_assertions)]
pub fn set_debug_access(access: &Access) {
    CURRENT_ACCESS.with(|cell| {
        *cell.borrow_mut() = Some(access as *const Access);
    });
}

/// Clear the allowed access for the current thread (debug builds only).
/// Called by the executor after running each system.
#[cfg(debug_assertions)]
pub fn clear_debug_access() {
    CURRENT_ACCESS.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

#[cfg(not(debug_assertions))]
pub fn set_debug_access(_access: &crate::query::access::Access) {}

#[cfg(not(debug_assertions))]
pub fn clear_debug_access() {}

#[cfg(debug_assertions)]
fn assert_resource_read<R: Resource>() {
    CURRENT_ACCESS.with(|cell| {
        if let Some(ptr) = *cell.borrow() {
            let access = unsafe { &*ptr };
            let type_id = TypeId::of::<R>();
            assert!(
                access.resource_reads().contains(&type_id)
                    || access.resource_writes().contains(&type_id),
                "system accessed resource {} for reading but did not declare it in Access",
                std::any::type_name::<R>(),
            );
        }
    });
}

#[cfg(debug_assertions)]
fn assert_resource_write<R: Resource>() {
    CURRENT_ACCESS.with(|cell| {
        if let Some(ptr) = *cell.borrow() {
            let access = unsafe { &*ptr };
            let type_id = TypeId::of::<R>();
            assert!(
                access.resource_writes().contains(&type_id),
                "system accessed resource {} for writing but did not declare it in Access",
                std::any::type_name::<R>(),
            );
        }
    });
}

#[cfg(debug_assertions)]
fn assert_entity_allocator_write() {
    CURRENT_ACCESS.with(|cell| {
        if let Some(ptr) = *cell.borrow() {
            let access = unsafe { &*ptr };
            assert!(
                access.writes_entity_allocator(),
                "system reserved an entity but did not declare entity allocator write access",
            );
        }
    });
}

#[cfg(debug_assertions)]
fn assert_world_structural_allocation_write() {
    CURRENT_ACCESS.with(|cell| {
        if let Some(ptr) = *cell.borrow() {
            let access = unsafe { &*ptr };
            assert!(
                access.writes_world_structural_allocation(),
                "system reserved an entity but did not declare world structural allocation write access",
            );
        }
    });
}

/// A raw-pointer wrapper that provides unchecked access to `World` internals.
///
/// The scheduler guarantees non-aliasing by analyzing the `Access` declared by
/// each system. Systems use this to extract their parameters without holding
/// `&mut World` exclusively.
///
/// In debug builds, resource access is validated against the system's declared
/// `Access` via a thread-local. Undeclared accesses will panic.
///
/// # Safety
///
/// The caller must ensure that no two concurrent accesses alias. The
/// `UnsafeWorldCell` does NOT enforce this; the scheduler must.
#[derive(Copy, Clone)]
pub struct UnsafeWorldCell<'w> {
    world: *mut World,
    _marker: PhantomData<&'w World>,
}

impl<'w> UnsafeWorldCell<'w> {
    /// Create an `UnsafeWorldCell` from a mutable reference.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the returned `UnsafeWorldCell` is not used
    /// to create aliasing mutable references.
    pub unsafe fn new(world: &'w mut World) -> Self {
        Self {
            world: world as *mut World,
            _marker: PhantomData,
        }
    }

    /// Get a shared reference to the underlying `World`.
    ///
    /// # Safety
    ///
    /// The caller must not create aliasing mutable references to the `World`
    /// or any data reachable through it.
    pub unsafe fn world(&self) -> &'w World {
        &*self.world
    }

    /// Get an exclusive reference to the underlying `World`.
    ///
    /// # Safety
    ///
    /// The caller must ensure no other references (shared or mutable) to the
    /// `World` or its contents exist.
    pub unsafe fn world_mut(&self) -> &'w mut World {
        &mut *self.world
    }

    /// Reserve an entity handle without creating `&mut World`.
    ///
    /// # Safety
    ///
    /// The caller must ensure no other reference to the entity allocator
    /// fields (`entities`, `free_list`, `alive_count`) exists concurrently.
    pub unsafe fn reserve_entity(&self) -> Entity {
        #[cfg(debug_assertions)]
        {
            assert_entity_allocator_write();
            assert_world_structural_allocation_write();
        }
        World::reserve_entity_raw(self.world)
    }

    /// Get a shared reference to the archetype storage.
    ///
    /// # Safety
    ///
    /// The caller must not hold a mutable reference to the `Archetypes`.
    pub unsafe fn archetypes(&self) -> &'w Archetypes {
        unsafe { &*World::archetypes_raw(self.world) }
    }

    /// Get a shared reference to a resource, if present.
    ///
    /// # Safety
    ///
    /// The caller must not hold a mutable reference to the same resource.
    pub unsafe fn get_resource<R: Resource>(&self) -> Option<&'w R> {
        #[cfg(debug_assertions)]
        assert_resource_read::<R>();
        unsafe { (&*World::resources_raw(self.world)).get_unchecked::<R>() }
    }

    /// Get an exclusive reference to a resource, if present.
    ///
    /// # Safety
    ///
    /// The caller must not hold any other reference to the same resource.
    pub unsafe fn get_resource_mut<R: Resource>(&self) -> Option<&'w mut R> {
        #[cfg(debug_assertions)]
        assert_resource_write::<R>();
        unsafe { (&*World::resources_raw(self.world)).get_unchecked_mut::<R>() }
    }

    /// Get a shared reference to the resource storage.
    ///
    /// # Safety
    ///
    /// The caller must not hold a mutable reference to `Resources`.
    pub unsafe fn resources(&self) -> &'w Resources {
        unsafe { &*World::resources_raw(self.world) }
    }

    /// Get an exclusive reference to the resource storage.
    ///
    /// # Safety
    ///
    /// The caller must not hold any other reference to `Resources`.
    pub unsafe fn resources_mut(&self) -> &'w mut Resources {
        unsafe { &mut *World::resources_raw_mut(self.world) }
    }

    /// Get a shared reference to the event storage.
    ///
    /// # Safety
    ///
    /// The caller must not hold a mutable reference to `Events`.
    pub unsafe fn events(&self) -> &'w Events {
        unsafe { &*World::events_raw(self.world) }
    }

    /// Get an exclusive reference to the event storage.
    ///
    /// # Safety
    ///
    /// The caller must not hold any other reference to `Events`.
    pub unsafe fn events_mut(&self) -> &'w mut Events {
        unsafe { &mut *World::events_raw_mut(self.world) }
    }

    /// Clear dirty and added bits for one consumer without materializing `&World`.
    ///
    /// # Safety
    ///
    /// The caller must ensure this does not race with structural archetype
    /// mutation. Per-consumer bit clearing only touches atomic change-bit words.
    pub unsafe fn clear_change_bits_for_consumer(
        &self,
        consumer: crate::change_detection::ConsumerId,
    ) {
        unsafe { World::clear_change_bits_for_consumer_raw(self.world, consumer) };
    }
}

// SAFETY: UnsafeWorldCell is Send+Sync because the scheduler guarantees
// non-aliasing. The raw pointer is never shared across threads without
// proper synchronization.
unsafe impl Send for UnsafeWorldCell<'_> {}
unsafe impl Sync for UnsafeWorldCell<'_> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(debug_assertions)]
    struct DebugAccessGuard;

    #[cfg(debug_assertions)]
    impl Drop for DebugAccessGuard {
        fn drop(&mut self) {
            clear_debug_access();
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "did not declare entity allocator write access")]
    fn reserve_entity_requires_declared_allocator_write_access() {
        let mut world = World::new();
        let access = Access::new();
        set_debug_access(&access);
        let _guard = DebugAccessGuard;
        let cell = unsafe { UnsafeWorldCell::new(&mut world) };
        let _ = unsafe { cell.reserve_entity() };
    }

    #[cfg(debug_assertions)]
    #[test]
    fn reserve_entity_allows_declared_allocator_write_access() {
        let mut world = World::new();
        let mut access = Access::new();
        access.add_entity_allocator_write();
        access.add_world_structural_allocation_write();
        set_debug_access(&access);
        let _guard = DebugAccessGuard;
        let cell = unsafe { UnsafeWorldCell::new(&mut world) };
        let entity = unsafe { cell.reserve_entity() };
        assert!(world.is_alive(entity));
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "did not declare world structural allocation write access")]
    fn reserve_entity_requires_declared_structural_allocation_write_access() {
        let mut world = World::new();
        let mut access = Access::new();
        access.add_entity_allocator_write();
        set_debug_access(&access);
        let _guard = DebugAccessGuard;
        let cell = unsafe { UnsafeWorldCell::new(&mut world) };
        let _ = unsafe { cell.reserve_entity() };
    }
}

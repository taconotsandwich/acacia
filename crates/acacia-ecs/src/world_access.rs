use std::marker::PhantomData;

use acacia_core::{ComponentRegistry, ComponentTypeId, Entity};

use crate::archetype::Archetypes;
use crate::event::Events;
use crate::hierarchy::{Children, RecursiveCloneBlocker};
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
fn assert_component_read(type_id: ComponentTypeId) {
    CURRENT_ACCESS.with(|cell| {
        if let Some(ptr) = *cell.borrow() {
            let access = unsafe { &*ptr };
            assert!(
                access.component_reads().contains(&type_id)
                    || access.component_writes().contains(&type_id),
                "system read component id {type_id:?} but did not declare it in Access",
            );
        }
    });
}

#[cfg(debug_assertions)]
fn assert_component_write(type_id: ComponentTypeId) {
    CURRENT_ACCESS.with(|cell| {
        if let Some(ptr) = *cell.borrow() {
            let access = unsafe { &*ptr };
            assert!(
                access.component_writes().contains(&type_id),
                "system wrote component id {type_id:?} but did not declare it in Access",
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

/// A scheduler-scoped capability for projecting declared world access.
///
/// The scheduler guarantees non-aliasing by analyzing the `Access` declared by
/// each system. Systems use this to extract their parameters without holding
/// `&mut World` exclusively.
///
/// In debug builds, resource access is validated against the system's declared
/// `Access` via a thread-local. Undeclared accesses will panic.
///
/// Systems normally receive this from the scheduler through
/// [`System::run_unsafe`](crate::System::run_unsafe). Unsafe constructors exist
/// for exclusive hosts and FFI adapters that uphold the same scoped contract.
#[derive(Copy, Clone)]
pub struct WorldAccess<'w> {
    world: *mut World,
    _marker: PhantomData<&'w World>,
}

impl<'w> WorldAccess<'w> {
    /// Mint a capability from exclusive world access.
    ///
    /// Every projection that can create references remains unsafe and carries
    /// its own non-aliasing contract.
    ///
    /// # Safety
    ///
    /// The returned capability, and every copy of it, must be used only within
    /// a region where no other reference to the same `World` exists. Copies
    /// must not be used concurrently from multiple threads.
    ///
    /// The compiling example keeps the `compile_fail` assertion honest: API
    /// drift must break the pair instead of making the negative case pass.
    ///
    /// ```compile_fail
    /// use acacia_ecs::world::World;
    /// use acacia_ecs::world_access::WorldAccess;
    ///
    /// let mut world = World::new();
    /// WorldAccess::from_world(&mut world);
    /// ```
    ///
    /// ```
    /// use acacia_ecs::world::World;
    /// use acacia_ecs::world_access::WorldAccess;
    ///
    /// let mut world = World::new();
    /// // SAFETY: no other reference to `world` exists, and the capability is not used or copied.
    /// unsafe { WorldAccess::from_world(&mut world) };
    /// ```
    pub unsafe fn from_world(world: &'w mut World) -> Self {
        Self {
            world: world as *mut World,
            _marker: PhantomData,
        }
    }

    /// Run `operation` with a capability scoped to this call.
    ///
    /// # Safety
    ///
    /// `world` must point to a live `World`, and the caller must uphold the
    /// capability's non-aliasing contract for every projection in `operation`.
    pub unsafe fn with_raw<R>(
        world: *mut World,
        operation: impl for<'scope> FnOnce(WorldAccess<'scope>) -> R,
    ) -> R {
        operation(Self {
            world,
            _marker: PhantomData,
        })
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

    /// Read the world's current change-detection cursor.
    ///
    /// # Safety
    ///
    /// The caller must ensure the wrapped `World` is valid and that no
    /// exclusive (`&mut`) reference to it is live for the duration of the call.
    pub unsafe fn change_cursor(&self) -> crate::change_detection::ChangeCursor {
        unsafe { (&*self.world).change_cursor() }
    }

    /// Read the change-detection cursor for the next tick.
    ///
    /// # Safety
    ///
    /// The caller must ensure the wrapped `World` is valid and that no
    /// exclusive (`&mut`) reference to it is live for the duration of the call.
    pub unsafe fn next_change_cursor(&self) -> crate::change_detection::ChangeCursor {
        unsafe { (&*self.world).next_change_cursor() }
    }

    /// The raw `World` pointer this capability wraps.
    ///
    /// Safe to obtain (it dereferences nothing); any use is `unsafe` and bound
    /// by this capability's aliasing contract.
    pub fn world_ptr(&self) -> *mut World {
        self.world
    }

    /// Mint a capability from a raw world pointer.
    ///
    /// # Safety
    ///
    /// `world` must remain valid for `'w`, and every projection made through
    /// the returned capability or its copies must uphold that projection's
    /// aliasing contract.
    pub(crate) unsafe fn from_raw(world: *mut World) -> Self {
        Self {
            world,
            _marker: PhantomData,
        }
    }

    /// Whether `entity` refers to a currently-live entity, reading only the
    /// entity allocator field.
    ///
    /// # Safety
    ///
    /// The caller must not hold a mutable reference to the entity allocator
    /// fields concurrently (declare entity-allocator read access so the
    /// scheduler serializes this against any allocator writer).
    pub unsafe fn is_alive(&self, entity: Entity) -> bool {
        unsafe { World::entity_location_raw(self.world, entity).is_some() }
    }

    /// Whether `entity` carries a component of `type_id`, without forming
    /// `&World`.
    ///
    /// # Safety
    ///
    /// The caller must have declared read access to `type_id` and must not hold
    /// a mutable reference to the entity allocator or that column concurrently.
    pub unsafe fn has_component_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> bool {
        #[cfg(debug_assertions)]
        assert_component_read(type_id);
        let Some((archetype_id, _)) = (unsafe { World::entity_location_raw(self.world, entity) })
        else {
            return false;
        };
        let archetypes = unsafe { &*World::archetypes_raw(self.world) };
        archetypes.get(archetype_id).has_component(type_id)
    }

    /// Shared typed component reference, or `None` if the entity is dead or lacks
    /// the component. The reference is projected directly from typed column storage.
    ///
    /// # Safety
    ///
    /// The caller must have declared read access to `T`, and must not hold a
    /// mutable reference to that column or the entity allocator concurrently. The
    /// returned reference is valid only while no structural mutation runs.
    pub unsafe fn get_component<T: 'static>(&self, entity: Entity) -> Option<&'w T> {
        let type_id = ComponentTypeId::of::<T>();
        #[cfg(debug_assertions)]
        assert_component_read(type_id);
        let (archetype_id, row) = unsafe { World::entity_location_raw(self.world, entity) }?;
        let archetypes = unsafe { &*World::archetypes_raw(self.world) };
        archetypes
            .get(archetype_id)
            .typed_slice_by_id::<T>(type_id)?
            .get(row)
    }

    /// Shared raw pointer to `entity`'s `type_id` component, or `None` if the
    /// entity is dead or lacks the column. No `&World` is formed: the entity is
    /// located through the allocator field and the value through a shared
    /// projection of `Archetypes`.
    ///
    /// # Safety
    ///
    /// The caller must have declared read access to `type_id`, and must not hold
    /// a mutable reference to that column or the entity allocator concurrently.
    /// The returned pointer is valid only while no structural mutation runs.
    pub unsafe fn get_component_ptr_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*const u8> {
        #[cfg(debug_assertions)]
        assert_component_read(type_id);
        let (archetype_id, row) = unsafe { World::entity_location_raw(self.world, entity) }?;
        let archetypes = unsafe { &*World::archetypes_raw(self.world) };
        archetypes.get(archetype_id).column_ptr_at(type_id, row)
    }

    /// Exclusive raw pointer to `entity`'s `type_id` component, or `None` if the
    /// entity is dead or lacks the column. Marks the row changed through the
    /// column's atomic change trackers (the same `&self` mark path a concurrent
    /// `Query<&mut T>` fetch uses), so two disjoint declared writers never race
    /// on the trackers or alias each other's rows.
    ///
    /// # Safety
    ///
    /// The caller must have declared write access to `type_id`, and must be the
    /// unique writer of that column for the current dispatch (the scheduler
    /// guarantees this from the declared `Access`). No `&mut World` is formed;
    /// the returned pointer aliases nothing another non-conflicting system can
    /// reach. Valid only while no structural mutation runs.
    pub unsafe fn get_component_ptr_mut_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*mut u8> {
        #[cfg(debug_assertions)]
        assert_component_write(type_id);
        let (archetype_id, row) = unsafe { World::entity_location_raw(self.world, entity) }?;
        let archetypes = unsafe { &*World::archetypes_raw(self.world) };
        let table = archetypes.get(archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        // Mark changed through the atomic trackers with a freshly-bumped cursor,
        // mirroring the exclusive `World::get_component_ptr_mut_by_id` path but
        // via the shared-`&self` `mark_changed`, which is safe under concurrent
        // disjoint writers.
        let cursor = unsafe { self.next_change_cursor() };
        table.mark_changed(type_id, row, cursor);
        // SAFETY: declared write access grants this dispatch exclusive access
        // to the column, and structural mutation is serialized against it.
        unsafe { table.column_ptr_at_mut_unchecked(type_id, row) }
    }

    /// Shared projection of the host component registry, for resolving component
    /// names to ids without forming `&World`.
    ///
    /// # Safety
    ///
    /// The registry must not be mutated (no component registration) while the
    /// returned reference is held - guaranteed during a parallel dispatch
    /// window, where registration never runs.
    pub unsafe fn component_registry(&self) -> &'w ComponentRegistry {
        unsafe { &*World::component_registry_raw(self.world) }
    }

    /// Resolve an authored UUID to its live entity through the world's
    /// authored-id map, without forming `&World`. `None` when the UUID is not
    /// assigned to any live entity.
    ///
    /// # Safety
    ///
    /// The caller must not hold a mutable reference to the `id_to_entity` field
    /// concurrently. The map is mutated only by structural writers, so a caller
    /// that declares world-structural-allocation read (which the scheduler
    /// serializes against every such writer) reaches it soundly during a parallel
    /// dispatch window.
    pub unsafe fn lookup_by_id(&self, id: uuid::Uuid) -> Option<Entity> {
        let map = unsafe { &*World::id_to_entity_raw(self.world) };
        map.get(&id).copied()
    }

    /// Validate a recursive clone using only shared storage projections.
    ///
    /// # Safety
    ///
    /// The world must remain structurally stable for the call. No mutable
    /// reference to the entity allocator, archetypes, or component registry may
    /// exist concurrently.
    pub unsafe fn recursive_clone_blocker(&self, source: Entity) -> Option<RecursiveCloneBlocker> {
        let archetypes = unsafe { self.archetypes() };
        let registry = unsafe { self.component_registry() };
        let mut visited = std::collections::HashSet::from([source]);
        let mut stack = vec![source];

        while let Some(entity) = stack.pop() {
            let Some((archetype_id, row)) =
                (unsafe { World::entity_location_raw(self.world, entity) })
            else {
                continue;
            };
            let table = archetypes.get(archetype_id);
            for &type_id in table.component_types() {
                if type_id == ComponentTypeId::of::<crate::hierarchy::Parent>()
                    || type_id == ComponentTypeId::of::<Children>()
                    || type_id == ComponentTypeId::of::<crate::disable::DisabledByParent>()
                    || table.get_owned_column(type_id).is_none()
                {
                    continue;
                }
                let info = registry
                    .get(type_id)
                    .expect("archetype component must be registered");
                if info.clone_fn.is_none() {
                    return Some(RecursiveCloneBlocker {
                        entity,
                        component_name: info.name,
                    });
                }
            }

            let children_id = ComponentTypeId::of::<Children>();
            if let Some(ptr) = table.column_ptr_at(children_id, row) {
                let children = unsafe { &*ptr.cast::<Children>() };
                stack.extend(
                    children
                        .0
                        .iter()
                        .rev()
                        .copied()
                        .filter(|child| visited.insert(*child)),
                );
            }
        }

        None
    }

    /// Mark and project a mutable component without debug access validation.
    ///
    /// # Safety
    ///
    /// The caller must exclusively own `type_id`'s column for the projection.
    pub unsafe fn get_component_ptr_mut_by_id_unchecked(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*mut u8> {
        let (archetype_id, row) = unsafe { World::entity_location_raw(self.world, entity) }?;
        let archetypes = unsafe { &*World::archetypes_raw(self.world) };
        let table = archetypes.get(archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        let cursor = unsafe { self.next_change_cursor() };
        table.mark_changed(type_id, row, cursor);
        unsafe { table.column_ptr_at_mut_unchecked(type_id, row) }
    }
}

// SAFETY: `from_world` makes its caller responsible for preventing concurrent
// use of copies across threads and for excluding other world references. The
// other unsafe constructors likewise require caller-provided synchronization.
unsafe impl Send for WorldAccess<'_> {}
unsafe impl Sync for WorldAccess<'_> {}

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
        // SAFETY: this test keeps the capability on this thread and does not
        // access `world` before the capability's final use.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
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
        // SAFETY: this test keeps the capability on this thread and does not
        // access `world` before the capability's final use.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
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
        // SAFETY: this test keeps the capability on this thread and does not
        // access `world` before the capability's final use.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
        let _ = unsafe { cell.reserve_entity() };
    }

    #[test]
    fn get_component_projects_typed_storage() {
        #[derive(Debug, PartialEq)]
        struct Position(i32);
        impl crate::Component for Position {
            fn name() -> &'static str {
                "Position"
            }
        }

        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, Position(7));

        #[cfg(debug_assertions)]
        let mut access = Access::new();
        #[cfg(debug_assertions)]
        access.add_component_read(ComponentTypeId::of::<Position>());
        #[cfg(debug_assertions)]
        set_debug_access(&access);
        #[cfg(debug_assertions)]
        let _guard = DebugAccessGuard;

        // SAFETY: this test keeps the capability on this thread and does not
        // access `world` before the capability's final use.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
        assert_eq!(
            unsafe { cell.get_component::<Position>(entity) },
            Some(&Position(7))
        );
    }

    #[test]
    fn get_component_ptr_mut_projects_mutable_storage() {
        #[derive(Debug, PartialEq)]
        struct Position(i32);
        impl crate::Component for Position {
            fn name() -> &'static str {
                "Position"
            }
        }

        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, Position(7));

        #[cfg(debug_assertions)]
        let mut access = Access::new();
        #[cfg(debug_assertions)]
        access.add_component_write(ComponentTypeId::of::<Position>());
        #[cfg(debug_assertions)]
        set_debug_access(&access);
        #[cfg(debug_assertions)]
        let _guard = DebugAccessGuard;

        // SAFETY: this test keeps the capability on this thread and does not
        // access `world` before the capability's final use.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
        let ptr = unsafe {
            cell.get_component_ptr_mut_by_id(entity, ComponentTypeId::of::<Position>())
                .expect("position must exist")
                .cast::<Position>()
        };
        unsafe { (*ptr).0 = 9 };
        assert_eq!(world.get::<Position>(entity), Some(&Position(9)));
    }
}

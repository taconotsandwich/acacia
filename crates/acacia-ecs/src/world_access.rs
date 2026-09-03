use alloc::vec;
use core::sync::atomic::Ordering;

use acacia_core::__private::collections::HashSet;
#[cfg(all(debug_assertions, not(feature = "std"), not(test)))]
use acacia_core::__private::sync::Mutex;

use acacia_core::{ComponentRegistry, ComponentTypeId, Entity};

use crate::archetype::Archetypes;
use crate::borrow::{Borrow, BorrowMut};
use crate::column::ComponentSlotMut;
use crate::event::Events;
use crate::hierarchy::{Children, RecursiveCloneBlocker};
use crate::resource::{Resource, Resources};
use crate::world::World;

// ---------------------------------------------------------------------------
// Debug-mode access validation (cfg'd out in release builds)
// ---------------------------------------------------------------------------

#[cfg(debug_assertions)]
use core::any::TypeId;

use crate::query::access::Access;

#[cfg(all(debug_assertions, any(feature = "std", test)))]
use core::cell::RefCell;

#[cfg(all(debug_assertions, any(feature = "std", test)))]
std::thread_local! {
    static CURRENT_ACCESS: RefCell<Option<Access>> = const { RefCell::new(None) };
}

/// A scope that keeps debug access validation tied to its declared access.
#[cfg(debug_assertions)]
pub struct DebugAccessScope {
    previous: Option<Access>,
}

/// A scope placeholder for release builds, where access validation is disabled.
#[cfg(not(debug_assertions))]
pub struct DebugAccessScope {}

/// Enable debug access validation until the returned scope is dropped.
#[cfg(all(debug_assertions, any(feature = "std", test)))]
#[must_use = "debug access validation ends when the returned scope is dropped"]
pub fn debug_access_scope(access: &Access) -> DebugAccessScope {
    let previous = CURRENT_ACCESS.with(|cell| cell.borrow_mut().replace(access.clone()));
    DebugAccessScope { previous }
}

#[cfg(all(debug_assertions, any(feature = "std", test)))]
impl Drop for DebugAccessScope {
    fn drop(&mut self) {
        CURRENT_ACCESS.with(|cell| {
            *cell.borrow_mut() = self.previous.take();
        });
    }
}

#[cfg(all(debug_assertions, not(feature = "std"), not(test)))]
static CURRENT_ACCESS: Mutex<Option<Access>> = Mutex::new(None);

/// Enable single-context debug access validation without `std`.
#[cfg(all(debug_assertions, not(feature = "std"), not(test)))]
#[must_use = "debug access validation ends when the returned scope is dropped"]
pub fn debug_access_scope(access: &Access) -> DebugAccessScope {
    let previous = CURRENT_ACCESS.lock().replace(access.clone());
    DebugAccessScope { previous }
}

#[cfg(all(debug_assertions, not(feature = "std"), not(test)))]
impl Drop for DebugAccessScope {
    fn drop(&mut self) {
        *CURRENT_ACCESS.lock() = self.previous.take();
    }
}

/// Preserve the debug-build scope API without enabling validation in release builds.
#[cfg(not(debug_assertions))]
#[must_use = "debug access validation ends when the returned scope is dropped"]
pub fn debug_access_scope(_access: &Access) -> DebugAccessScope {
    DebugAccessScope {}
}

#[cfg(all(debug_assertions, any(feature = "std", test)))]
fn with_current_access(check: impl FnOnce(&Access)) {
    CURRENT_ACCESS.with(|cell| {
        if let Some(access) = cell.borrow().as_ref() {
            check(access);
        }
    });
}

#[cfg(all(debug_assertions, not(feature = "std"), not(test)))]
fn with_current_access(check: impl FnOnce(&Access)) {
    if let Some(access) = CURRENT_ACCESS.lock().as_ref() {
        check(access);
    }
}

#[cfg(debug_assertions)]
fn assert_resource_read<R: Resource>() {
    with_current_access(|access| {
        let type_id = TypeId::of::<R>();
        assert!(
            access.resource_reads().contains(&type_id)
                || access.resource_writes().contains(&type_id),
            "system accessed resource {} for reading but did not declare it in Access",
            core::any::type_name::<R>(),
        );
    });
}

#[cfg(debug_assertions)]
fn assert_resource_write<R: Resource>() {
    with_current_access(|access| {
        let type_id = TypeId::of::<R>();
        assert!(
            access.resource_writes().contains(&type_id),
            "system accessed resource {} for writing but did not declare it in Access",
            core::any::type_name::<R>(),
        );
    });
}

#[cfg(debug_assertions)]
fn assert_component_read(type_id: ComponentTypeId) {
    with_current_access(|access| {
        assert!(
            access.component_reads().contains(&type_id)
                || access.component_writes().contains(&type_id),
            "system read component id {type_id:?} but did not declare it in Access",
        );
    });
}

#[cfg(debug_assertions)]
fn assert_component_write(type_id: ComponentTypeId) {
    with_current_access(|access| {
        assert!(
            access.component_writes().contains(&type_id),
            "system wrote component id {type_id:?} but did not declare it in Access",
        );
    });
}

#[cfg(debug_assertions)]
fn assert_entity_allocator_write() {
    with_current_access(|access| {
        assert!(
            access.writes_entity_allocator(),
            "system wrote the entity allocator but did not declare entity allocator write access",
        );
    });
}

#[cfg(debug_assertions)]
fn assert_world_structural_allocation_write() {
    with_current_access(|access| {
        assert!(
            access.writes_world_structural_allocation(),
            "system wrote the entity allocator but did not declare world structural allocation write access",
        );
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
/// [`System::run_shared`](crate::System::run_shared). Exclusive hosts mint one
/// from `&mut World`, while FFI adapters form a shared reference at their
/// boundary and use [`WorldAccess::from_shared`].
#[derive(Copy, Clone)]
pub struct WorldAccess<'w> {
    world: &'w World,
}

impl<'w> WorldAccess<'w> {
    /// Mint a capability from exclusive world access.
    ///
    /// ```
    /// use acacia_ecs::world::World;
    /// use acacia_ecs::world_access::WorldAccess;
    ///
    /// let mut world = World::new();
    /// WorldAccess::from_world(&mut world);
    /// ```
    pub fn from_world(world: &'w mut World) -> Self {
        Self { world }
    }

    /// Mint a capability from a shared world reference.
    ///
    /// Safe because every `&self` storage read this capability projects is either
    /// checked through the storage cells or a raw pointer *value* whose
    /// dereference is the boundary caller's own contract.
    pub fn from_shared(world: &'w World) -> Self {
        Self { world }
    }

    /// Reserve a fresh entity handle through the world's atomic index cursor.
    pub fn reserve_entity(&self) -> Entity {
        #[cfg(debug_assertions)]
        {
            assert_entity_allocator_write();
            assert_world_structural_allocation_write();
        }
        let index = self
            .world
            .reservation_cursor()
            .fetch_add(1, Ordering::Relaxed);
        Entity::new(index, 1)
    }

    /// Roll back a reservation without exclusive world access.
    ///
    /// Returns `true` only when `entity` is, at the time of this call, a live
    /// reservation that has not been inserted into an archetype and is not
    /// already queued for release. A flushed entity, a dead entity, a stale
    /// generation and a second release all return `false`.
    ///
    /// The release is recorded immediately and applied at the next exclusive
    /// allocator entry point -- [`World::spawn`], [`World::reserve_entity`],
    /// [`World::release_reserved_entity`], [`World::flush_reserved_entity`],
    /// [`World::despawn`], or a `CommandQueue::apply` flush -- each of which
    /// drains queued releases before doing anything else. Until one of those
    /// runs the entity still reads as alive through
    /// [`is_alive`](Self::is_alive). Once applied, `is_alive` is false, the
    /// generation is bumped, the index returns to the free list, and the next
    /// `World::reserve_entity` or `World::spawn` reuses it.
    pub fn release_reserved_entity(&self, entity: Entity) -> bool {
        #[cfg(debug_assertions)]
        {
            assert_entity_allocator_write();
            assert_world_structural_allocation_write();
        }
        self.world.release_reserved_entity_shared(entity)
    }

    /// Get a shared reference to the archetype storage.
    pub fn archetypes(&self) -> &'w Archetypes {
        self.world.archetypes()
    }

    /// Get a shared reference to a resource, if present.
    pub fn get_resource<R: Resource>(&self) -> Option<Borrow<'w, R>> {
        #[cfg(debug_assertions)]
        assert_resource_read::<R>();
        self.world.resources().borrow::<R>()
    }

    /// Get an exclusive reference to a resource, if present.
    pub fn get_resource_mut<R: Resource>(&self) -> Option<BorrowMut<'w, R>> {
        #[cfg(debug_assertions)]
        assert_resource_write::<R>();
        self.world.resources().borrow_mut::<R>()
    }

    /// Get a shared reference to the resource storage.
    pub fn resources(&self) -> &'w Resources {
        self.world.resources()
    }

    /// Get a shared reference to the event storage.
    pub fn events(&self) -> &'w Events {
        self.world.events()
    }

    /// Read the world's current change-detection cursor.
    pub fn change_cursor(&self) -> crate::change_detection::ChangeCursor {
        self.world.change_cursor()
    }

    /// Read the change-detection cursor for the next tick.
    pub fn next_change_cursor(&self) -> crate::change_detection::ChangeCursor {
        self.world.next_change_cursor()
    }

    /// The shared `World` this capability wraps, at the capability's own
    /// lifetime.
    ///
    /// The reference the capability was minted from, handed back unchanged, so
    /// a boundary that has to call a `&World` entry point - an asset seam, a
    /// clone preflight - can do so without re-forming one from an address.
    /// Every projection reachable through it is reachable through
    /// [`archetypes`](Self::archetypes), [`resources`](Self::resources) and
    /// [`events`](Self::events) already, so this widens nothing.
    pub fn world(&self) -> &'w World {
        self.world
    }

    /// The shared `World` pointer this capability wraps.
    ///
    /// Safe to obtain because it dereferences nothing. A caller that forms a
    /// reference from it must keep that reference within the capability's
    /// lifetime and storage-specific aliasing contract.
    pub fn world_ptr(&self) -> *const World {
        self.world as *const World
    }

    /// Whether `entity` refers to a currently-live entity, reading only the
    /// entity allocator field.
    pub fn is_alive(&self, entity: Entity) -> bool {
        self.world.entity_location(entity).is_some()
    }

    /// Whether `entity` carries a component of `type_id`.
    pub fn has_component_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> bool {
        #[cfg(debug_assertions)]
        assert_component_read(type_id);
        let Some((archetype_id, _)) = self.world.entity_location(entity) else {
            return false;
        };
        self.world
            .archetypes()
            .get(archetype_id)
            .has_component(type_id)
    }

    /// Shared typed component reference, or `None` if the entity is dead or lacks
    /// the component. The reference is projected directly from typed column storage.
    /// returned reference is valid only while no structural mutation runs.
    pub fn get_component<T: 'static>(&self, entity: Entity) -> Option<Borrow<'w, T>> {
        #[cfg(debug_assertions)]
        assert_component_read(ComponentTypeId::of::<T>());
        self.world.get_component::<T>(entity)
    }

    /// Shared raw pointer to `entity`'s `type_id` component, or `None` if the
    /// entity is dead or lacks the column. The entity is located through the
    /// shared world view and the value through `Archetypes` storage.
    ///
    /// The caller must have declared read access to `type_id`. The returned
    /// pointer is valid only while no structural mutation runs; dereferencing
    /// it is the boundary caller's contract.
    pub fn get_component_ptr_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*const u8> {
        #[cfg(debug_assertions)]
        assert_component_read(type_id);
        let (archetype_id, row) = self.world.entity_location(entity)?;
        self.world
            .archetypes()
            .get(archetype_id)
            .column_ptr_at(type_id, row)
    }

    /// Exclusive raw pointer to `entity`'s `type_id` component, or `None` if the
    /// entity is dead or lacks the column. Marks the row changed through the
    /// column's atomic change trackers (the same `&self` mark path a concurrent
    /// `Query<&mut T>` fetch uses), so two disjoint declared writers never race
    /// on the trackers or alias each other's rows.
    ///
    /// The caller must have declared write access to `type_id`. The returned
    /// pointer is valid only while no structural mutation runs; dereferencing
    /// it is the boundary caller's contract.
    pub fn component_ptr_mut_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*mut u8> {
        #[cfg(debug_assertions)]
        assert_component_write(type_id);
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let table = self.world.archetypes().get(archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        // Mark changed through the atomic trackers with a freshly-bumped cursor,
        // mirroring the exclusive `World::component_ptr_mut_by_id` path but
        // via the shared-`&self` `mark_changed`, which is safe under concurrent
        // disjoint writers.
        let cursor = self.next_change_cursor();
        table.mark_changed(type_id, row, cursor);
        table.column_ptr_at_mut_shared(type_id, row)
    }

    /// Run `f` on `entity`'s `type_id` component while that component's column
    /// is exclusively borrowed. The entity is resolved and the row marked
    /// changed with a fresh cursor under the same debug access assertion as
    /// `component_ptr_mut_by_id`; the column guard is then held across the
    /// whole of `f`, so a nested borrow of the same column from inside `f`
    /// panics naming the cell instead of aliasing the row. `None` when the
    /// entity is dead or lacks the column; `f` does not run in that case.
    ///
    /// The caller must have declared write access to `type_id`.
    pub fn with_component_mut_by_id<R>(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        f: impl FnOnce(ComponentSlotMut<'_>) -> R,
    ) -> Option<R> {
        #[cfg(debug_assertions)]
        assert_component_write(type_id);
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let table = self.world.archetypes().get(archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        let cursor = self.next_change_cursor();
        table.mark_changed(type_id, row, cursor);
        table.with_column_slot_mut(type_id, row, f)
    }

    /// Shared projection of the host component registry for resolving component
    /// names to ids.
    pub fn component_registry(&self) -> &'w ComponentRegistry {
        self.world.component_registry()
    }

    /// Resolve an authored UUID to its live entity through the world's
    /// authored-id map. `None` when the UUID is not assigned to any live entity.
    pub fn lookup_by_id(&self, id: uuid::Uuid) -> Option<Entity> {
        self.world.lookup_by_id(id)
    }

    /// Validate a recursive clone using only shared storage projections.
    pub fn recursive_clone_blocker(&self, source: Entity) -> Option<RecursiveCloneBlocker> {
        let archetypes = self.world.archetypes();
        let registry = self.world.component_registry();
        let mut visited = HashSet::new();
        visited.insert(source);
        let mut stack = vec![source];

        while let Some(entity) = stack.pop() {
            let Some((archetype_id, row)) = self.world.entity_location(entity) else {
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
                if !info.clone_supported {
                    return Some(RecursiveCloneBlocker {
                        entity,
                        component_name: info.name,
                    });
                }
            }

            if let Some(children) = table.borrow_typed_slice::<Children>() {
                let children = &children[row];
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
    /// The returned pointer is valid only while no structural mutation runs;
    /// dereferencing it is the boundary caller's contract.
    pub fn component_ptr_mut_by_id_unasserted(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*mut u8> {
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let table = self.world.archetypes().get(archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        let cursor = self.next_change_cursor();
        table.mark_changed(type_id, row, cursor);
        table.column_ptr_at_mut_shared(type_id, row)
    }
}

/// Guards field-based auto-trait inference that a hand-written `Send`/`Sync` impl would suppress.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<WorldAccess<'static>>();
};

mod row;
mod split;

pub use row::{ComponentRow, ComponentRowMut};

#[cfg(test)]
#[path = "tests/world_access/mod.rs"]
mod tests;

// Declared here rather than inside `tests` so the overlap characterization is
// reachable as `world_access::scoped::...`, which is what the plan's
// `access::scoped` test filter selects.
#[cfg(test)]
#[path = "tests/world_access/scoped.rs"]
mod scoped;

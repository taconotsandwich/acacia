//! Warn-once tracking for active [`NavMeshSurface3D`] components that settle
//! with no navigation source geometry.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{
    Active, Added, ChangeRead, ChangeReader, Component, Deactivated, IncludeInactive, Parent, Resource, With, World,
};

use crate::components::NavMeshSurface3D;
use crate::engine::owning_nav_surface_3d;
use crate::source::NavMeshSource3D;

pub(crate) const CHECK_EMPTY_NAV_SURFACES_3D_SET: &str = "CheckEmptyNavMeshSurfaces3D";

#[derive(Default)]
struct PendingNavSources3D {
    revision: u64,
    providers: BTreeMap<&'static str, BTreeSet<Entity>>,
}

impl Resource for PendingNavSources3D {}

#[derive(Default)]
struct SurfaceWarningRemovals3D {
    dirty: bool,
}

impl Resource for SurfaceWarningRemovals3D {}

#[derive(Default)]
struct EmptyNavSurfaceWarnings3D {
    initialized: bool,
    hooks_installed: bool,
    reader: ChangeReader,
    last_pending_revision: u64,
    warned: BTreeSet<Entity>,
}

impl Resource for EmptyNavSurfaceWarnings3D {}

pub(crate) fn set_pending_nav_surfaces_3d(world: &mut World, provider: &'static str, pending: BTreeSet<Entity>) {
    let unchanged = world.get_resource::<PendingNavSources3D>().map_or_else(
        || pending.is_empty(),
        |state| {
            state
                .providers
                .get(provider)
                .map_or(pending.is_empty(), |existing| existing == &pending)
        },
    );
    if unchanged {
        return;
    }
    if world.get_resource::<PendingNavSources3D>().is_none() {
        world.insert_resource(PendingNavSources3D::default());
    }
    let mut state = world.resource_mut::<PendingNavSources3D>();
    if pending.is_empty() {
        state.providers.remove(provider);
    } else {
        state.providers.insert(provider, pending);
    }
    state.revision = state.revision.wrapping_add(1);
}

pub(crate) fn warn_empty_nav_mesh_surfaces_3d_system(world: &mut World) {
    let surface_id = ComponentTypeId::of::<NavMeshSurface3D>();
    let has_surface_table = world
        .archetypes()
        .tables()
        .any(|table| !table.is_empty() && table.component_types().binary_search(&surface_id).is_ok());

    let mut active_surfaces = BTreeSet::new();
    if has_surface_table {
        world.query_each::<Entity, Active, With<NavMeshSurface3D>>(|entity| {
            active_surfaces.insert(entity);
        });
    }

    if active_surfaces.is_empty() {
        if let Some(mut state) = world.get_resource_mut::<EmptyNavSurfaceWarnings3D>() {
            state.warned.clear();
            state.initialized = false;
        }
        return;
    }

    ensure_warning_state_installed(world);
    let pending_revision = world
        .get_resource::<PendingNavSources3D>()
        .map_or(0, |state| state.revision);
    let removed = world
        .get_resource_mut::<SurfaceWarningRemovals3D>()
        .is_some_and(|mut removals| std::mem::replace(&mut removals.dirty, false));
    let (initialized, reader, last_pending_revision) = {
        let state = world.resource::<EmptyNavSurfaceWarnings3D>();
        (state.initialized, state.reader, state.last_pending_revision)
    };
    let read = world.change_read(&reader);
    if initialized
        && !removed
        && pending_revision == last_pending_revision
        && !warning_inputs_changed(world, reader, read)
    {
        world
            .resource_mut::<EmptyNavSurfaceWarnings3D>()
            .reader
            .advance_to(read.through());
        return;
    }

    let mut covered = BTreeSet::new();
    world.query_each::<(Entity, &NavMeshSource3D), Active, ()>(|(entity, source)| {
        let has_triangles = source
            .surfaces
            .iter()
            .any(|part| !part.vertices.is_empty() && part.indices.len() >= 3);
        if has_triangles && let Some(owner) = owning_nav_surface_3d(world, entity) {
            covered.insert(owner);
        }
    });

    let mut next_warned = world.resource::<EmptyNavSurfaceWarnings3D>().warned.clone();
    next_warned.retain(|entity| active_surfaces.contains(entity) && !covered.contains(entity));

    let pending = world.get_resource::<PendingNavSources3D>();
    let mut to_warn = Vec::new();
    for surface in &active_surfaces {
        if covered.contains(surface) {
            continue;
        }
        let is_pending = pending
            .as_deref()
            .is_some_and(|state| state.providers.values().any(|entities| entities.contains(surface)));
        if is_pending {
            continue;
        }
        if next_warned.insert(*surface) {
            to_warn.push(*surface);
        }
    }
    drop(pending);

    for surface in to_warn {
        tracing::warn!(
            "active NavMeshSurface3D on entity {:?} has no navigation source geometry; \
             node meshes require the 3D render domain (`acacia-rendering3d`) or another NavMeshSource3D provider",
            surface
        );
    }

    let mut state = world.resource_mut::<EmptyNavSurfaceWarnings3D>();
    state.initialized = true;
    state.last_pending_revision = pending_revision;
    state.reader.advance_to(read.through());
    state.warned = next_warned;
}

fn ensure_warning_state_installed(world: &mut World) {
    if world.get_resource::<SurfaceWarningRemovals3D>().is_none() {
        world.insert_resource(SurfaceWarningRemovals3D::default());
    }
    if world.get_resource::<EmptyNavSurfaceWarnings3D>().is_none() {
        world.insert_resource(EmptyNavSurfaceWarnings3D::default());
    }
    if world.resource::<EmptyNavSurfaceWarnings3D>().hooks_installed {
        return;
    }
    for type_id in [
        ComponentTypeId::of::<NavMeshSurface3D>(),
        ComponentTypeId::of::<NavMeshSource3D>(),
        ComponentTypeId::of::<Parent>(),
    ] {
        world.on_remove(
            type_id,
            ComponentHook {
                label: "nav3d_empty_surface_warning_removal",
                callback: Arc::new(|world, _| {
                    if let Some(mut removals) = world.get_resource_mut::<SurfaceWarningRemovals3D>() {
                        removals.dirty = true;
                    }
                }),
            },
        );
    }
    world.resource_mut::<EmptyNavSurfaceWarnings3D>().hooks_installed = true;
}

fn warning_inputs_changed(world: &World, reader: ChangeReader, read: ChangeRead) -> bool {
    if read.after() == read.through() {
        return false;
    }
    for type_id in [
        ComponentTypeId::of::<NavMeshSurface3D>(),
        ComponentTypeId::of::<NavMeshSource3D>(),
        ComponentTypeId::of::<Parent>(),
    ] {
        if world.iter_component_changes_by_id(type_id, read).next().is_some() {
            return true;
        }
    }
    has_component_flip::<NavMeshSurface3D>(world, reader) || has_component_flip::<NavMeshSource3D>(world, reader)
}

fn has_component_flip<C: Component + 'static>(world: &World, reader: ChangeReader) -> bool {
    let mut flipped = false;
    let mut probe = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Deactivated<C>>(&mut probe, |_| flipped = true);
    if flipped {
        return true;
    }
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, Added<C>>(&mut probe, |_| flipped = true);
    flipped
}

#[cfg(test)]
#[path = "../tests/systems/surface_warning.rs"]
mod tests;

//! Node mesh geometry collection for 3D navigation: maintains a
//! [`NavMeshSource3D`] component on eligible active [`MeshFilter`] entities
//! under an active [`NavMeshSurface3D`].

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, AssetState, ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{
    Active, Added, ChangeRead, ChangeReader, Component, Deactivated, IncludeInactive, Parent, Resource, With, World,
};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_mesh::Mesh;
use acacia_navigation3d::{NavMeshAgent3D, NavMeshObstacle3D, NavMeshSource3D, NavMeshSurface3D, SourceSurface3D};
use glam::Vec3;

use crate::components::MeshFilter;
use crate::gpu_mesh::stale_asset;
use crate::runtime_mesh::RuntimeMeshRegistry;

/// The `PreRender` set that updates [`NavMeshSource3D`] on active 3D mesh
/// filters, after `SyncMeshAssets`.
pub const GENERATE_RENDER3D_NAVIGATION_SET: &str = "GenerateRender3DNavigation";

const RENDER3D_PENDING_PROVIDER: &str = "render3d";
const TILEMAP3D_COMPONENT_NAME: &str = "Tilemap3D";
const TILEMAP3D_NAV_STATE_COMPONENT_NAME: &str = "Tilemap3DNavigationSourceState";

/// Cached mesh pointer last written into [`NavMeshSource3D`] by
/// `acacia-render3d`. Copied with [`NavMeshSource3D`] on clone so the copy
/// keeps the same writer ownership and updates or clears its source cleanly.
#[derive(Clone, Debug, Component)]
pub(crate) struct MeshNavigationSourceState3D {
    mesh: Arc<Mesh>,
}

#[derive(Default)]
struct MeshNavRemovals3D {
    entities: Vec<Entity>,
    subtrees: Vec<Entity>,
}

impl Resource for MeshNavRemovals3D {}

#[derive(Default)]
struct MeshNavSyncState3D {
    initialized: bool,
    hooks_installed: bool,
    hooked_tilemap: Option<ComponentTypeId>,
    reader: ChangeReader,
    runtime_mesh_revision: u64,
    pending_entities: BTreeMap<Entity, Entity>,
}

impl Resource for MeshNavSyncState3D {}

#[cfg(test)]
#[derive(Default)]
struct MeshNavigationSourceMetrics3D {
    extractions: u64,
    evaluated_entities: u64,
}

#[cfg(test)]
impl Resource for MeshNavigationSourceMetrics3D {}

pub(crate) fn register_components(world: &mut World) {
    world.register_component::<NavMeshSource3D>("NavMeshSource3D");
    world.register_component::<MeshNavigationSourceState3D>("MeshNavigationSourceState3D");
}

pub fn mesh_filter_navigation_sources_system(world: &mut World) {
    if !has_any_active_surface(world) && !has_any_owned_source(world) {
        reset_sync_when_idle(world);
        return;
    }

    let tilemap_id = component_id_by_name(world, TILEMAP3D_COMPONENT_NAME);
    let tilemap_state_id = component_id_by_name(world, TILEMAP3D_NAV_STATE_COMPONENT_NAME);
    ensure_sync_installed(world, tilemap_id);

    let entities = collect_candidates(world, tilemap_id);
    let mut pending_entities = std::mem::take(&mut world.resource_mut::<MeshNavSyncState3D>().pending_entities);
    pending_entities.retain(|&entity, _| world.is_alive(entity));

    for entity in entities {
        pending_entities.remove(&entity);
        #[cfg(test)]
        record_mesh_evaluation(world);
        if let Some(surface) = update_entity_source(world, entity, tilemap_id, tilemap_state_id) {
            pending_entities.insert(entity, surface);
        }
    }

    let pending_surfaces = pending_entities.values().copied().collect();
    acacia_navigation3d::engine::set_pending_nav_surfaces_3d(world, RENDER3D_PENDING_PROVIDER, pending_surfaces);

    if let Some(mut removals) = world.get_resource_mut::<MeshNavRemovals3D>() {
        removals.entities.clear();
        removals.subtrees.clear();
    }
    let cursor = world.change_cursor();
    let runtime_rev = world
        .get_resource::<RuntimeMeshRegistry>()
        .map_or(0, |registry| registry.change_revision());
    let mut state = world.resource_mut::<MeshNavSyncState3D>();
    state.initialized = true;
    state.pending_entities = pending_entities;
    state.runtime_mesh_revision = runtime_rev;
    state.reader.advance_to(cursor);
}

fn has_any_active_surface(world: &World) -> bool {
    let surface_id = ComponentTypeId::of::<NavMeshSurface3D>();
    let has_table = world
        .archetypes()
        .tables()
        .any(|table| !table.is_empty() && table.component_types().binary_search(&surface_id).is_ok());
    if !has_table {
        return false;
    }
    let mut found = false;
    world.query_each::<Entity, Active, With<NavMeshSurface3D>>(|_| found = true);
    found
}

fn has_any_owned_source(world: &World) -> bool {
    let state_id = ComponentTypeId::of::<MeshNavigationSourceState3D>();
    world
        .archetypes()
        .tables()
        .any(|table| !table.is_empty() && table.component_types().binary_search(&state_id).is_ok())
}

fn reset_sync_when_idle(world: &mut World) {
    if let Some(mut removals) = world.get_resource_mut::<MeshNavRemovals3D>() {
        removals.entities.clear();
        removals.subtrees.clear();
    }
    let was_initialized = world
        .get_resource::<MeshNavSyncState3D>()
        .is_some_and(|state| state.initialized || !state.pending_entities.is_empty());
    if !was_initialized {
        return;
    }
    if let Some(mut state) = world.get_resource_mut::<MeshNavSyncState3D>() {
        state.initialized = false;
        state.pending_entities.clear();
    }
    acacia_navigation3d::engine::set_pending_nav_surfaces_3d(world, RENDER3D_PENDING_PROVIDER, BTreeSet::new());
}

fn ensure_sync_installed(world: &mut World, tilemap_id: Option<ComponentTypeId>) {
    if world.get_resource::<MeshNavRemovals3D>().is_none() {
        world.insert_resource(MeshNavRemovals3D::default());
    }
    if world.get_resource::<MeshNavSyncState3D>().is_none() {
        world.insert_resource(MeshNavSyncState3D::default());
    }
    let (install_base, install_tilemap) = {
        let state = world.resource::<MeshNavSyncState3D>();
        (
            !state.hooks_installed,
            tilemap_id.filter(|&id| state.hooked_tilemap != Some(id)),
        )
    };
    if install_base {
        for type_id in [
            ComponentTypeId::of::<MeshFilter>(),
            ComponentTypeId::of::<MeshNavigationSourceState3D>(),
            ComponentTypeId::of::<NavMeshSource3D>(),
        ] {
            install_entity_removal_hook(world, type_id);
        }
        for type_id in [
            ComponentTypeId::of::<Parent>(),
            ComponentTypeId::of::<NavMeshSurface3D>(),
            ComponentTypeId::of::<NavMeshAgent3D>(),
            ComponentTypeId::of::<NavMeshObstacle3D>(),
        ] {
            install_subtree_removal_hook(world, type_id);
        }
        world.resource_mut::<MeshNavSyncState3D>().hooks_installed = true;
    }
    if let Some(id) = install_tilemap {
        install_entity_removal_hook(world, id);
        world.resource_mut::<MeshNavSyncState3D>().hooked_tilemap = Some(id);
    }
}

fn install_entity_removal_hook(world: &mut World, type_id: ComponentTypeId) {
    world.on_remove(
        type_id,
        ComponentHook {
            label: "render3d_nav_entity_removal",
            callback: Arc::new(|world, entity| {
                if let Some(mut removals) = world.get_resource_mut::<MeshNavRemovals3D>() {
                    removals.entities.push(entity);
                }
            }),
        },
    );
}

fn install_subtree_removal_hook(world: &mut World, type_id: ComponentTypeId) {
    world.on_remove(
        type_id,
        ComponentHook {
            label: "render3d_nav_subtree_removal",
            callback: Arc::new(|world, entity| {
                if let Some(mut removals) = world.get_resource_mut::<MeshNavRemovals3D>() {
                    removals.subtrees.push(entity);
                }
            }),
        },
    );
}

fn collect_candidates(world: &mut World, tilemap_id: Option<ComponentTypeId>) -> Vec<Entity> {
    let (initialized, reader, pending_keys) = {
        let state = world.resource::<MeshNavSyncState3D>();
        (
            state.initialized,
            state.reader,
            state.pending_entities.keys().copied().collect::<Vec<_>>(),
        )
    };
    if !initialized {
        let mut all = Vec::new();
        world.query_each::<Entity, IncludeInactive, With<MeshFilter>>(|(_, entity)| all.push(entity));
        world.query_each::<Entity, IncludeInactive, With<MeshNavigationSourceState3D>>(|(_, entity)| all.push(entity));
        all.sort_unstable();
        all.dedup();
        return all;
    }

    let (mut dirty, mut subtrees) = {
        let mut removals = world.resource_mut::<MeshNavRemovals3D>();
        (
            std::mem::take(&mut removals.entities),
            std::mem::take(&mut removals.subtrees),
        )
    };
    dirty.extend(pending_keys);

    let read = world.change_read(&reader);
    collect_single_changes(world, reader, read, tilemap_id, &mut dirty);
    collect_subtree_changes(world, reader, read, &mut dirty, &mut subtrees);
    expand_subtrees(world, subtrees, &mut dirty);

    dirty.retain(|&entity| world.is_alive(entity));
    dirty.sort_unstable();
    dirty.dedup();
    dirty
}

fn collect_single_changes(
    world: &World,
    reader: ChangeReader,
    read: ChangeRead,
    tilemap_id: Option<ComponentTypeId>,
    dirty: &mut Vec<Entity>,
) {
    component_flips::<MeshFilter>(world, reader, dirty);
    for type_id in [
        ComponentTypeId::of::<MeshFilter>(),
        ComponentTypeId::of::<MeshNavigationSourceState3D>(),
        ComponentTypeId::of::<NavMeshSource3D>(),
    ] {
        dirty.extend(
            world
                .iter_component_changes_by_id(type_id, read)
                .map(|change| change.entity),
        );
    }
    if let Some(id) = tilemap_id {
        dirty.extend(
            world
                .iter_component_changes_by_id(id, read)
                .filter(|change| change.added)
                .map(|change| change.entity),
        );
    }
    stale_mesh_readers(world, dirty);
}

fn collect_subtree_changes(
    world: &World,
    reader: ChangeReader,
    read: ChangeRead,
    dirty: &mut Vec<Entity>,
    subtrees: &mut Vec<Entity>,
) {
    component_flips::<NavMeshSurface3D>(world, reader, subtrees);
    for type_id in [
        ComponentTypeId::of::<Parent>(),
        ComponentTypeId::of::<NavMeshSurface3D>(),
    ] {
        subtrees.extend(
            world
                .iter_component_changes_by_id(type_id, read)
                .map(|change| change.entity),
        );
    }
    for type_id in [
        ComponentTypeId::of::<NavMeshAgent3D>(),
        ComponentTypeId::of::<NavMeshObstacle3D>(),
    ] {
        subtrees.extend(
            world
                .iter_component_changes_by_id(type_id, read)
                .filter(|change| change.added)
                .map(|change| change.entity),
        );
    }
    for change in world.iter_activity_changes(read) {
        if change.despawned {
            continue;
        }
        if has_candidate_component(world, change.entity) {
            dirty.push(change.entity);
        }
        if world.get_component::<NavMeshSurface3D>(change.entity).is_some() {
            subtrees.push(change.entity);
        }
    }
}

fn expand_subtrees(world: &World, mut subtrees: Vec<Entity>, dirty: &mut Vec<Entity>) {
    if subtrees.is_empty() {
        return;
    }
    subtrees.sort_unstable();
    subtrees.dedup();
    for root in subtrees {
        if !world.is_alive(root) {
            continue;
        }
        if has_candidate_component(world, root) {
            dirty.push(root);
        }
        for node in world.collect_descendants(root) {
            if has_candidate_component(world, node) {
                dirty.push(node);
            }
        }
    }
}

fn has_candidate_component(world: &World, entity: Entity) -> bool {
    world.get_component::<MeshFilter>(entity).is_some()
        || world.get_component::<MeshNavigationSourceState3D>(entity).is_some()
}

fn component_flips<C: Component + 'static>(world: &World, reader: ChangeReader, out: &mut Vec<Entity>) {
    let mut probe = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Deactivated<C>>(&mut probe, |(_, entity)| out.push(entity));
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, Added<C>>(&mut probe, |entity| out.push(entity));
}

fn stale_mesh_readers(world: &World, dirty: &mut Vec<Entity>) {
    let stale: HashSet<AssetId> = world
        .read_events::<AssetEvent>()
        .map(|events| events.iter().filter_map(stale_asset).collect())
        .unwrap_or_default();
    let runtime_rev = world
        .get_resource::<RuntimeMeshRegistry>()
        .map_or(0, |registry| registry.change_revision());
    let runtime_changed = world
        .get_resource::<MeshNavSyncState3D>()
        .is_some_and(|state| state.runtime_mesh_revision != runtime_rev);
    if stale.is_empty() && !runtime_changed {
        return;
    }
    world.query_each::<(Entity, &MeshFilter), IncludeInactive, ()>(|(_, (entity, filter))| {
        if filter.runtime_mesh.is_some() {
            if runtime_changed {
                dirty.push(entity);
            }
            return;
        }
        if stale.contains(&filter.mesh.id()) {
            dirty.push(entity);
        }
    });
}

fn update_entity_source(
    world: &mut World,
    entity: Entity,
    tilemap_id: Option<ComponentTypeId>,
    tilemap_state_id: Option<ComponentTypeId>,
) -> Option<Entity> {
    let has_our_state = world.get_component::<MeshNavigationSourceState3D>(entity).is_some();
    let has_tilemap = tilemap_id.is_some_and(|id| world.has_component_by_id(entity, id));
    if has_tilemap {
        if has_our_state {
            let has_tilemap_state = tilemap_state_id.is_some_and(|id| world.has_component_by_id(entity, id));
            world.remove_component::<MeshNavigationSourceState3D>(entity);
            if !has_tilemap_state {
                world.remove_component::<NavMeshSource3D>(entity);
            }
        }
        return None;
    }

    let has_nav_source = world.get_component::<NavMeshSource3D>(entity).is_some();
    if has_nav_source && !has_our_state {
        // Another writer (such as a script or another domain) owns NavMeshSource3D on this entity.
        return None;
    }

    match evaluate_entity(world, entity, has_nav_source) {
        EntityDecision::Clear => {
            clear_owned_source(world, entity, has_our_state);
            None
        }
        EntityDecision::Pending(surface) => Some(surface),
        EntityDecision::NoChange => None,
        EntityDecision::Write(mesh) => {
            let surfaces = extract_mesh_source_surface(&mesh).into_iter().collect();
            #[cfg(test)]
            record_mesh_extraction(world);
            world.add_component(entity, NavMeshSource3D { surfaces });
            world.add_component(entity, MeshNavigationSourceState3D { mesh });
            None
        }
    }
}

enum EntityDecision {
    Clear,
    Pending(Entity),
    NoChange,
    Write(Arc<Mesh>),
}

fn evaluate_entity(world: &World, entity: Entity, has_nav_source: bool) -> EntityDecision {
    let Some(filter_query) = world.query_one::<&MeshFilter, Active, ()>(entity) else {
        return EntityDecision::Clear;
    };
    if is_agent_or_obstacle_hierarchy(world, entity) {
        return EntityDecision::Clear;
    }
    let Some(surface) = acacia_navigation3d::engine::owning_nav_surface_3d(world, entity) else {
        return EntityDecision::Clear;
    };

    let server = world.get_resource::<AssetServer>();
    let runtime_meshes = world.get_resource::<RuntimeMeshRegistry>();
    match resolve_mesh(server.as_deref(), runtime_meshes.as_deref(), filter_query.get()) {
        ResolvedMesh::Cleared => EntityDecision::Clear,
        ResolvedMesh::Pending => EntityDecision::Pending(surface),
        ResolvedMesh::Loaded(mesh) => {
            let unchanged = has_nav_source
                && world
                    .get_component::<MeshNavigationSourceState3D>(entity)
                    .is_some_and(|state| Arc::ptr_eq(&state.mesh, &mesh));
            if unchanged {
                EntityDecision::NoChange
            } else {
                EntityDecision::Write(mesh)
            }
        }
    }
}

fn clear_owned_source(world: &mut World, entity: Entity, has_our_state: bool) {
    if has_our_state {
        world.remove_component::<NavMeshSource3D>(entity);
        world.remove_component::<MeshNavigationSourceState3D>(entity);
    }
}

fn component_id_by_name(world: &World, name: &str) -> Option<ComponentTypeId> {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == name)
        .map(|info| info.type_id)
}

fn is_agent_or_obstacle_hierarchy(world: &World, mut entity: Entity) -> bool {
    loop {
        if world.get_component::<NavMeshAgent3D>(entity).is_some()
            || world.get_component::<NavMeshObstacle3D>(entity).is_some()
        {
            return true;
        }
        let Some(parent) = world.get_component::<Parent>(entity) else {
            return false;
        };
        entity = parent.0;
    }
}

enum ResolvedMesh {
    Cleared,
    Pending,
    Loaded(Arc<Mesh>),
}

fn resolve_mesh(
    server: Option<&AssetServer>,
    runtime_meshes: Option<&RuntimeMeshRegistry>,
    filter: &MeshFilter,
) -> ResolvedMesh {
    if let Some(runtime_handle) = filter.runtime_mesh {
        return match runtime_meshes.and_then(|registry| registry.get(runtime_handle)) {
            Some(entry) => ResolvedMesh::Loaded(Arc::clone(entry.mesh())),
            None => ResolvedMesh::Cleared,
        };
    }
    let handle = &filter.mesh;
    if handle.id() == AssetId::NIL || matches!(handle.state(), AssetState::Failed | AssetState::Missing) {
        return ResolvedMesh::Cleared;
    }
    if let Some(mesh) = handle.get() {
        return ResolvedMesh::Loaded(mesh);
    }
    if let Some(server_handle) = server.and_then(|s| s.get_handle::<Mesh>(handle.id())) {
        if let Some(mesh) = server_handle.get() {
            return ResolvedMesh::Loaded(mesh);
        }
        if matches!(server_handle.state(), AssetState::Failed | AssetState::Missing) {
            return ResolvedMesh::Cleared;
        }
    }
    ResolvedMesh::Pending
}

/// Extract entity-local triangles from `mesh` into a [`SourceSurface3D`],
/// supporting both indexed and non-indexed triangle lists and skipping
/// out-of-bounds, non-finite, and zero-area degenerate triangles.
fn extract_mesh_source_surface(mesh: &Mesh) -> Option<SourceSurface3D> {
    let positions = acacia_mesh::engine::positions(mesh);
    if positions.len() < 3 {
        return None;
    }
    let raw_indices = acacia_mesh::engine::indices(mesh);
    let count = if raw_indices.is_empty() {
        positions.len()
    } else {
        raw_indices.len()
    };
    let tri_end = count - (count % 3);
    if tri_end == 0 {
        return None;
    }

    let mut remap = vec![u32::MAX; positions.len()];
    let mut vertices = Vec::new();
    let mut indices = Vec::with_capacity(tri_end);

    for first in (0..tri_end).step_by(3) {
        let i0 = raw_indices.get(first).copied().unwrap_or(first as u32) as usize;
        let i1 = raw_indices.get(first + 1).copied().unwrap_or((first + 1) as u32) as usize;
        let i2 = raw_indices.get(first + 2).copied().unwrap_or((first + 2) as u32) as usize;
        let (Some(&p0), Some(&p1), Some(&p2)) = (positions.get(i0), positions.get(i1), positions.get(i2)) else {
            continue;
        };
        let a = Vec3::from_array(p0);
        let b = Vec3::from_array(p1);
        let c = Vec3::from_array(p2);
        if !a.is_finite() || !b.is_finite() || !c.is_finite() {
            continue;
        }
        let cross_len_sq = (b - a).cross(c - a).length_squared();
        if !cross_len_sq.is_finite() || cross_len_sq <= 0.0 {
            continue;
        }
        for (orig, point) in [(i0, a), (i1, b), (i2, c)] {
            let slot = &mut remap[orig];
            if *slot == u32::MAX {
                *slot = vertices.len() as u32;
                vertices.push(point);
            }
            indices.push(*slot);
        }
    }

    if indices.is_empty() {
        return None;
    }
    Some(SourceSurface3D {
        vertices,
        indices,
        area: None,
    })
}

#[cfg(test)]
fn record_mesh_extraction(world: &mut World) {
    if world.get_resource::<MeshNavigationSourceMetrics3D>().is_none() {
        world.insert_resource(MeshNavigationSourceMetrics3D::default());
    }
    let mut metrics = world.resource_mut::<MeshNavigationSourceMetrics3D>();
    metrics.extractions = metrics.extractions.saturating_add(1);
}

#[cfg(test)]
fn record_mesh_evaluation(world: &mut World) {
    if world.get_resource::<MeshNavigationSourceMetrics3D>().is_none() {
        world.insert_resource(MeshNavigationSourceMetrics3D::default());
    }
    let mut metrics = world.resource_mut::<MeshNavigationSourceMetrics3D>();
    metrics.evaluated_entities = metrics.evaluated_entities.saturating_add(1);
}

#[cfg(test)]
pub(crate) fn mesh_evaluated_entity_count(world: &World) -> u64 {
    world
        .get_resource::<MeshNavigationSourceMetrics3D>()
        .map_or(0, |metrics| metrics.evaluated_entities)
}

#[cfg(test)]
pub(crate) fn mesh_extraction_count(world: &World) -> u64 {
    world
        .get_resource::<MeshNavigationSourceMetrics3D>()
        .map_or(0, |metrics| metrics.extractions)
}

#[cfg(test)]
pub(crate) fn mesh_pending_removal_counts(world: &World) -> (usize, usize) {
    world
        .get_resource::<MeshNavRemovals3D>()
        .map_or((0, 0), |removals| (removals.entities.len(), removals.subtrees.len()))
}

#[cfg(test)]
#[path = "tests/navigation/mod.rs"]
mod tests;

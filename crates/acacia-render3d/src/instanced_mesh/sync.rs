//! PreRender synchronization from [`InstancedMeshRenderer`] components into
//! [`StaticInstanceBatches`].

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{
    Active, Added, ChangeReader, ComponentTypeId, Deactivated, IncludeInactive, Resource, World, WorldTransform3D,
};
use acacia_loader::AssetEvent;
use glam::{Mat4, Vec3};

use super::{InstanceSpace, InstancedMeshRenderer};
use crate::gpu_mesh::stale_asset;
use crate::instance_buffer::{INSTANCE_FLAG_NO_RECEIVE_SHADOWS, InstanceData, hash_material_id};
use crate::runtime_mesh::{RuntimeMeshHandle, RuntimeMeshRegistry};
use crate::static_instances::{
    InstanceRange, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner, world_bounds_for_matrix,
};

/// Owner key distinguishing [`InstancedMeshRenderer`] entries from other
/// [`StaticInstanceBatches`] owners (such as 3D tilemap chunks) on the same
/// entity.
pub(crate) const INSTANCED_MESH_OWNER_KEY: u64 = 0x494E_5354_4D45_5348;

#[derive(Default)]
struct InstancedMeshRemovals {
    entities: Vec<Entity>,
}

impl Resource for InstancedMeshRemovals {}

struct SyncedInstancedMesh {
    last_world_matrices: Vec<[[f32; 4]; 4]>,
    moving: bool,
    awaits_mesh: bool,
    mesh_id: AssetId,
    runtime_mesh: Option<RuntimeMeshHandle>,
    runtime_revision: u64,
    space: InstanceSpace,
}

/// Tracks which [`InstancedMeshRenderer`] entities are currently mirrored into
/// [`StaticInstanceBatches`] so unchanged frames perform zero work and moving
/// instances settle their `previous_model_matrix` after one frame.
#[derive(Default)]
pub(crate) struct InstancedMeshSyncState {
    reader: ChangeReader,
    runtime_mesh_revision: u64,
    synced: BTreeMap<Entity, SyncedInstancedMesh>,
}

impl Resource for InstancedMeshSyncState {}

/// Install the sync state and component removal hooks needed by
/// [`sync_instanced_mesh_renderers_system`].
pub(crate) fn install_instanced_mesh_sync(world: &mut World) {
    if world.get_resource::<InstancedMeshSyncState>().is_some() {
        return;
    }
    world.insert_resource(InstancedMeshSyncState::default());
    world.insert_resource(InstancedMeshRemovals::default());
    for type_id in [
        ComponentTypeId::of::<InstancedMeshRenderer>(),
        ComponentTypeId::of::<WorldTransform3D>(),
    ] {
        world.on_remove(
            type_id,
            ComponentHook {
                label: "instanced_mesh_removal",
                callback: Arc::new(|world, entity| {
                    if let Some(mut removals) = world.get_resource_mut::<InstancedMeshRemovals>() {
                        removals.entities.push(entity);
                    }
                }),
            },
        );
    }
}

/// PreRender system (after `SyncMeshAssets`, `PropagateTransforms` and
/// `SyncInstanceTable`, before `UploadStaticInstances`): mirrors changed
/// active [`InstancedMeshRenderer`] components into [`StaticInstanceBatches`]
/// and removes batches for cleared, disabled, or removed renderers.
pub(crate) fn sync_instanced_mesh_renderers_system(world: &mut World) {
    let Some(mut state) = world.remove_resource::<InstancedMeshSyncState>() else {
        return;
    };
    let Some(mut batches) = world.remove_resource::<StaticInstanceBatches>() else {
        world.insert_resource(state);
        return;
    };

    let read = world.change_read(&state.reader);
    let mut dirty_renderers: HashSet<Entity> = world
        .get_resource_mut::<InstancedMeshRemovals>()
        .map(|mut removals| std::mem::take(&mut removals.entities))
        .unwrap_or_default()
        .into_iter()
        .collect();

    {
        let mut probe = state.reader;
        world.query_each_tracked::<Entity, IncludeInactive, Deactivated<InstancedMeshRenderer>>(
            &mut probe,
            |(_, entity)| {
                dirty_renderers.insert(entity);
            },
        );
        let mut probe = state.reader;
        world.query_each_tracked::<Entity, Active, Added<InstancedMeshRenderer>>(&mut probe, |entity| {
            dirty_renderers.insert(entity);
        });
    }

    for change in world.iter_component_changes_by_id(ComponentTypeId::of::<InstancedMeshRenderer>(), read) {
        dirty_renderers.insert(change.entity);
    }

    let mut dirty_transforms: HashSet<Entity> = HashSet::new();
    for change in world.iter_component_changes_by_id(ComponentTypeId::of::<WorldTransform3D>(), read) {
        dirty_transforms.insert(change.entity);
    }

    let stale_assets: HashSet<AssetId> = world
        .read_events::<AssetEvent>()
        .map(|events| events.iter().filter_map(stale_asset).collect())
        .unwrap_or_default();
    let runtime_rev = world
        .get_resource::<RuntimeMeshRegistry>()
        .map_or(0, |registry| registry.change_revision());
    let runtime_changed = runtime_rev != state.runtime_mesh_revision;
    if runtime_changed {
        state.runtime_mesh_revision = runtime_rev;
    }

    let mut candidates: Vec<Entity> = dirty_renderers.iter().copied().collect();
    for (&entity, synced) in &state.synced {
        let transform_affects = synced.space == InstanceSpace::Local && dirty_transforms.contains(&entity);
        let asset_stale = synced.runtime_mesh.is_none() && stale_assets.contains(&synced.mesh_id);
        let runtime_stale = synced.runtime_mesh.is_some() && runtime_changed;
        if synced.moving || synced.awaits_mesh || transform_affects || asset_stale || runtime_stale {
            candidates.push(entity);
        }
    }
    for &entity in &dirty_transforms {
        if !state.synced.contains_key(&entity)
            && world
                .query_one::<&InstancedMeshRenderer, Active, ()>(entity)
                .is_some_and(|row| row.get().space == InstanceSpace::Local)
        {
            candidates.push(entity);
        }
    }

    candidates.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    candidates.dedup();

    let runtime_meshes = world.get_resource::<RuntimeMeshRegistry>();
    for entity in candidates {
        sync_one(
            world,
            entity,
            runtime_meshes.as_deref(),
            &mut state,
            &mut batches,
            dirty_renderers.contains(&entity) || dirty_transforms.contains(&entity),
            runtime_changed,
            &stale_assets,
        );
    }
    drop(runtime_meshes);

    state.reader.advance_to(read.through());
    world.insert_resource(batches);
    world.insert_resource(state);
}

#[allow(clippy::too_many_arguments)]
fn sync_one(
    world: &World,
    entity: Entity,
    runtime_meshes: Option<&RuntimeMeshRegistry>,
    state: &mut InstancedMeshSyncState,
    batches: &mut StaticInstanceBatches,
    component_or_transform_dirty: bool,
    runtime_changed: bool,
    stale_assets: &HashSet<AssetId>,
) {
    let owner = StaticInstanceOwner {
        entity,
        key: INSTANCED_MESH_OWNER_KEY,
    };

    let Some(row) = world.query_one::<&InstancedMeshRenderer, Active, ()>(entity) else {
        state.synced.remove(&entity);
        batches.remove(owner);
        return;
    };
    let renderer = row.get();

    let instance_count = renderer.transforms.len();
    if instance_count == 0 || renderer.material.0 == AssetId::NIL {
        state.synced.remove(&entity);
        batches.remove(owner);
        return;
    }

    let (resolved_mesh, runtime_revision, awaits_mesh) = if let Some(handle) = renderer.runtime_mesh {
        let Some(entry) = runtime_meshes.and_then(|registry| registry.get(handle)) else {
            state.synced.remove(&entity);
            batches.remove(owner);
            return;
        };
        (Some(Arc::clone(entry.mesh())), entry.revision(), false)
    } else if renderer.mesh.id() == AssetId::NIL {
        state.synced.remove(&entity);
        batches.remove(owner);
        return;
    } else {
        let loaded = renderer.mesh.get();
        let awaits = loaded.is_none();
        (loaded, 0, awaits)
    };

    // Check whether an already-synced entry actually needs a rebuild when it
    // was woken only by a global runtime_mesh revision bump or waiting for a
    // mesh that is still unloaded.
    if let Some(existing) = state.synced.get(&entity)
        && !component_or_transform_dirty
        && !existing.moving
    {
        let asset_reloaded = existing.runtime_mesh.is_none() && stale_assets.contains(&existing.mesh_id);
        let runtime_entry_changed = runtime_changed && existing.runtime_revision != runtime_revision;
        let mesh_became_ready = existing.awaits_mesh && !awaits_mesh;
        if !asset_reloaded && !runtime_entry_changed && !mesh_became_ready {
            return;
        }
    }

    let visible_count = renderer.visible_count.min(instance_count);
    let reserved_capacity = u32::try_from(instance_count).expect("instanced mesh count fits in u32");

    if visible_count == 0 {
        // Keep the InstanceTable range reserved while visible_count == 0 so
        // pooling down to 0 and back up does not reallocate table slots.
        let mut entry = state.synced.remove(&entity).unwrap_or(SyncedInstancedMesh {
            last_world_matrices: Vec::new(),
            moving: false,
            awaits_mesh,
            mesh_id: renderer.mesh.id(),
            runtime_mesh: renderer.runtime_mesh,
            runtime_revision,
            space: renderer.space,
        });
        entry.last_world_matrices.clear();
        entry.moving = false;
        entry.awaits_mesh = awaits_mesh;
        entry.mesh_id = renderer.mesh.id();
        entry.runtime_mesh = renderer.runtime_mesh;
        entry.runtime_revision = runtime_revision;
        entry.space = renderer.space;
        state.synced.insert(entity, entry);
        batches.insert_reserved(owner, reserved_capacity, Vec::new(), Vec::new());
        return;
    }

    let Some(mesh) = resolved_mesh else {
        // Mesh asset is still loading: remember that we await its payload and
        // leave any previously uploaded batch cleared until geometry exists.
        batches.remove(owner);
        state.synced.insert(
            entity,
            SyncedInstancedMesh {
                last_world_matrices: Vec::new(),
                moving: false,
                awaits_mesh: true,
                mesh_id: renderer.mesh.id(),
                runtime_mesh: None,
                runtime_revision: 0,
                space: renderer.space,
            },
        );
        return;
    };

    let owner_world = match renderer.space {
        InstanceSpace::Local => world
            .get_component::<WorldTransform3D>(entity)
            .map(|transform| {
                Mat4::from_scale_rotation_translation(
                    transform.scale().to_glam(),
                    transform.rotation().to_glam(),
                    transform.position().to_glam(),
                )
            })
            .unwrap_or(Mat4::IDENTITY),
        InstanceSpace::World => Mat4::IDENTITY,
    };

    let previous_entry = state.synced.get(&entity);
    let can_reuse_history = previous_entry.is_some_and(|prev| {
        prev.runtime_mesh == renderer.runtime_mesh
            && (prev.runtime_mesh.is_some() || prev.mesh_id == renderer.mesh.id())
    });
    let previous_matrices: &[[[f32; 4]; 4]] = if can_reuse_history {
        previous_entry.map_or(&[], |prev| prev.last_world_matrices.as_slice())
    } else {
        &[]
    };

    let mesh_bounds = mesh.bounds();
    let material_hash = hash_material_id(&renderer.material);
    let entity_index = entity.index();
    let instance_flags = if renderer.receive_shadows {
        0
    } else {
        INSTANCE_FLAG_NO_RECEIVE_SHADOWS
    };

    let mut instances = Vec::with_capacity(visible_count);
    let mut current_matrices = Vec::with_capacity(visible_count);
    let mut batch_min = Vec3::splat(f32::INFINITY);
    let mut batch_max = Vec3::splat(f32::NEG_INFINITY);
    let mut any_moved = false;

    for (index, &local_mat) in renderer.transforms[..visible_count].iter().enumerate() {
        let world_mat = match renderer.space {
            InstanceSpace::Local => owner_world * local_mat.to_glam(),
            InstanceSpace::World => local_mat.to_glam(),
        };
        let model_cols = world_mat.to_cols_array_2d();
        let prev_cols = match previous_matrices.get(index) {
            Some(&prev) if prev != model_cols => {
                any_moved = true;
                prev
            }
            _ => model_cols,
        };
        current_matrices.push(model_cols);

        let (bounds_center, bounds_radius, inst_min, inst_max) = world_bounds_for_matrix(world_mat, &mesh_bounds);
        batch_min = batch_min.min(inst_min);
        batch_max = batch_max.max(inst_max);

        instances.push(InstanceData {
            model_matrix: model_cols,
            bounds_center: bounds_center.to_array(),
            bounds_radius,
            mesh_id: 0,
            material_id: material_hash,
            entity_index,
            lod_level: 0,
            crossfade_factor: 0.0,
            gi_index: 0,
            layer_mask: 0,
            flags: instance_flags,
            previous_model_matrix: prev_cols,
        });
    }

    let batch_bounds = if batch_min.is_finite() && batch_max.is_finite() {
        acacia_core::engine::aabb3d(batch_min, batch_max)
    } else {
        acacia_core::engine::aabb3d(Vec3::ZERO, Vec3::ZERO)
    };

    let batch = StaticInstanceBatch {
        mesh: renderer.mesh.clone(),
        runtime_mesh: renderer.runtime_mesh,
        material: renderer.material,
        range: InstanceRange {
            first: 0,
            count: visible_count as u32,
        },
        bounds: batch_bounds,
        shadow_casting_mode: renderer.shadow_casting_mode,
        sort_layer: renderer.sort_layer,
        sort_order: renderer.sort_order,
        moving: any_moved,
    };

    batches.insert_reserved(owner, reserved_capacity, instances, vec![batch]);
    state.synced.insert(
        entity,
        SyncedInstancedMesh {
            last_world_matrices: current_matrices,
            moving: any_moved,
            awaits_mesh: false,
            mesh_id: renderer.mesh.id(),
            runtime_mesh: renderer.runtime_mesh,
            runtime_revision,
            space: renderer.space,
        },
    );
}

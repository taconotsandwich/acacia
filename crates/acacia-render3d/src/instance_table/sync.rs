//! Keeping the instance table in step with the world: each frame rewrites the
//! records of the entities whose components changed, removed or added, whose
//! mesh loaded, reloaded or went, or whose vertex override appeared or went.

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{
    Active, Added, ChangeRead, ChangeReader, Component, ComponentTypeId, Deactivated, IncludeInactive, RenderLayers,
    Resource, TransformMotionResets, World, WorldTransform3D,
};
use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, GpuDevice};
use acacia_loader::AssetEvent;
use glam::{Mat4, Vec2, Vec3};

use super::InstanceTable;
use crate::components::{BillboardRenderer, MeshFilter, MeshRenderer};
use crate::gpu_mesh::{MeshVertexOverrideStore, stale_asset};
use crate::instance_buffer::{
    INSTANCE_FLAG_BILLBOARD, INSTANCE_FLAG_NO_RECEIVE_SHADOWS, billboard_bounding_radius, billboard_extents,
    billboard_instance_matrix, hash_material_id, pack_instance_flags,
};
use crate::lod::{LodCrossfade, LodIndex};
use crate::object_uniforms::ObjectUniformTable;
use crate::runtime_mesh::RuntimeMeshRegistry;
use crate::skinned_mesh::SkinnedMeshRenderer;
use crate::static_instances::StaticInstanceBatches;
use crate::visibility::{bounding_sphere, render_bounding_sphere};

/// Entities that lost a component their record reads, gathered by removal
/// hooks for the next sync.
#[derive(Default)]
pub struct InstanceTableRemovals {
    entities: Vec<Entity>,
}

impl Resource for InstanceTableRemovals {}

/// The components a record is built from.
fn tracked_components() -> [ComponentTypeId; 8] {
    [
        ComponentTypeId::of::<WorldTransform3D>(),
        ComponentTypeId::of::<MeshFilter>(),
        ComponentTypeId::of::<MeshRenderer>(),
        ComponentTypeId::of::<SkinnedMeshRenderer>(),
        ComponentTypeId::of::<BillboardRenderer>(),
        ComponentTypeId::of::<RenderLayers>(),
        ComponentTypeId::of::<LodIndex>(),
        ComponentTypeId::of::<LodCrossfade>(),
    ]
}

/// Insert the instance table and the hooks that report removals to it.
pub fn install_instance_table(world: &mut World) {
    if world.get_resource::<ObjectUniformTable>().is_none() {
        world.insert_resource(ObjectUniformTable::new());
    }
    if world.get_resource::<InstanceTable>().is_some() {
        return;
    }
    world.insert_resource(InstanceTable::new());
    world.insert_resource(InstanceTableRemovals::default());
    for type_id in tracked_components() {
        world.on_remove(
            type_id,
            ComponentHook {
                label: "instance_table_removal",
                callback: Arc::new(|world, entity| {
                    if let Some(mut removals) = world.get_resource_mut::<InstanceTableRemovals>() {
                        removals.entities.push(entity);
                    }
                }),
            },
        );
    }
}

/// PreRender system, after LOD selection: rewrite the records of every
/// entity whose transform, renderer, layers, LOD, activity, mesh payload or
/// vertex override changed since the last sync, settle the entities that
/// stopped moving, and reset the motion of the entities teleported this
/// frame.
pub fn sync_instance_table(world: &mut World) {
    let Some(mut table) = world.remove_resource::<InstanceTable>() else {
        return;
    };
    table.begin_frame();

    let read = world.change_read(&table.reader);
    let changed = entities_to_rebuild(&mut table, world, read);
    let batches = world.get_resource::<StaticInstanceBatches>();
    for &entity in &changed {
        refresh(&mut table, world, entity);
        if let Some(batches) = batches.as_deref()
            && world.is_alive(entity)
        {
            batches.stamp_layers(entity, layer_mask(world, entity), &mut table);
        }
    }
    drop(batches);
    table.reader.advance_to(read.through());

    // Rendering seals the frame's teleports; a world without a GPU keeps
    // them open, as it draws nothing.
    if world.get_resource::<GpuDevice>().is_some() {
        world.begin_transform_motion_frame();
        if let Some(resets) = world.get_resource::<TransformMotionResets>() {
            table.apply_teleports(resets.iter());
        }
    }
    world.insert_resource(table);
}

/// The entities whose record this sync builds again, each once: those the
/// removal hooks gathered, those `read` reports a tracked component of, and
/// those an input no component stamp covers changed for.
pub(super) fn entities_to_rebuild(table: &mut InstanceTable, world: &mut World, read: ChangeRead) -> Vec<Entity> {
    let mut changed = world
        .get_resource_mut::<InstanceTableRemovals>()
        .map(|mut removals| std::mem::take(&mut removals.entities))
        .unwrap_or_default();
    renderer_flips::<MeshRenderer>(world, table.reader, &mut changed);
    renderer_flips::<BillboardRenderer>(world, table.reader, &mut changed);
    renderer_flips::<SkinnedMeshRenderer>(world, table.reader, &mut changed);
    for type_id in tracked_components() {
        changed.extend(
            world
                .iter_component_changes_by_id(type_id, read)
                .map(|change| change.entity),
        );
    }
    changed.append(&mut table.unloaded);
    stale_mesh_readers(world, table, &mut changed);
    override_flips(world, &mut table.overridden, &mut changed);
    changed.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    changed.dedup();
    changed
}

pub(super) fn can_upload_instance_table(gpu: bool, buffers: bool, uploads: bool, bind_groups: bool) -> bool {
    gpu && buffers && uploads && bind_groups
}

/// Queue the table's changed records, once its GPU buffer exists.
pub fn upload_instance_table(world: &mut World) {
    if !can_upload_instance_table(
        world.get_resource::<GpuDevice>().is_some(),
        world.get_resource::<BufferStore>().is_some(),
        world.get_resource::<FrameUploadBatch>().is_some(),
        world.get_resource::<BindGroupStore>().is_some(),
    ) {
        return;
    }
    let Some(mut table) = world.remove_resource::<InstanceTable>() else {
        return;
    };
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let needs_uniform_upload = world
        .get_resource::<ObjectUniformTable>()
        .is_some_and(|table| table.has_pending_uploads());
    let mut uniform_table = if needs_uniform_upload {
        world.remove_resource::<ObjectUniformTable>()
    } else {
        let existing = world
            .get_resource::<ObjectUniformTable>()
            .and_then(|table| table.gpu_buffer());
        table.set_override_buffer(existing);
        None
    };
    {
        let gpu = world.resource::<GpuDevice>();
        if let Some(uniforms) = uniform_table.as_mut() {
            let override_buf = uniforms
                .upload(&gpu, &mut buffers, &mut uploads)
                .expect("failed to upload the object material uniform table");
            table.set_override_buffer(override_buf);
        }
        table
            .upload(&gpu, &mut buffers, &mut uploads, &mut bind_groups)
            .expect("failed to upload the instance table");
    }
    if let Some(uniforms) = uniform_table {
        world.insert_resource(uniforms);
    }
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(table);
}

/// Entities whose renderer `R` stopped or started drawing since `reader`:
/// disabled or enabled, or its entity left or rejoined the active hierarchy.
/// The change trackers report neither.
fn renderer_flips<R: Component + 'static>(world: &World, reader: ChangeReader, changed: &mut Vec<Entity>) {
    let mut probe = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Deactivated<R>>(&mut probe, |(_, entity)| changed.push(entity));
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, Added<R>>(&mut probe, |entity| changed.push(entity));
}

/// Entities whose record reads a mesh that an asset event of this frame
/// reloaded, unloaded or removed, or a runtime mesh that was updated or
/// destroyed since the last sync.
fn stale_mesh_readers(world: &World, table: &mut InstanceTable, changed: &mut Vec<Entity>) {
    let stale: HashSet<AssetId> = world
        .read_events::<AssetEvent>()
        .map(|events| events.iter().filter_map(stale_asset).collect())
        .unwrap_or_default();
    let runtime_rev = world
        .get_resource::<RuntimeMeshRegistry>()
        .map_or(0, |registry| registry.change_revision());
    let runtime_changed = runtime_rev != table.runtime_mesh_revision;
    if runtime_changed {
        table.runtime_mesh_revision = runtime_rev;
    }
    if stale.is_empty() && !runtime_changed {
        return;
    }
    world.query_each::<(Entity, &MeshFilter), Active, ()>(|(entity, filter)| {
        if filter.runtime_mesh.is_some() {
            if runtime_changed {
                changed.push(entity);
            }
            return;
        }
        if stale.contains(&filter.mesh.id()) || filter.lod_meshes.iter().any(|level| stale.contains(&level.id())) {
            changed.push(entity);
        }
    });
}

/// Entities whose vertex override appeared or went since the last sync,
/// which left `overridden` holding the entities that had one then.
fn override_flips(world: &World, overridden: &mut HashSet<Entity>, changed: &mut Vec<Entity>) {
    let overrides = world.get_resource::<MeshVertexOverrideStore>();
    let overrides = overrides.as_deref();
    overridden.retain(|&entity| {
        let kept = overrides.is_some_and(|overrides| overrides.get(entity).is_some());
        if !kept {
            changed.push(entity);
        }
        kept
    });
    for entity in overrides.into_iter().flat_map(MeshVertexOverrideStore::entities) {
        if overridden.insert(entity) {
            changed.push(entity);
        }
    }
}

/// The render layers a record carries: the entity's, or the default layer.
pub(crate) fn layer_mask(world: &World, entity: Entity) -> u32 {
    world
        .get_component::<RenderLayers>(entity)
        .map_or(RenderLayers::DEFAULT, |layers| *layers)
        .0
}

/// The sphere a record bounds its entity with.
struct RecordBounds {
    center: Vec3,
    radius: f32,
    /// The mesh the record selects has no payload. A load writes no
    /// component, so the sync builds the record again until it has one.
    awaits_mesh: bool,
}

impl RecordBounds {
    /// Bounds that depend on no mesh still to load.
    fn settled(center: Vec3, radius: f32) -> Self {
        Self {
            center,
            radius,
            awaits_mesh: false,
        }
    }
}

fn entity_bounds(
    world: &World,
    entity: Entity,
    transform: &WorldTransform3D,
    lod_level: u8,
    billboard_size: Option<Vec2>,
) -> RecordBounds {
    if let Some(size) = billboard_size {
        return RecordBounds::settled(
            transform.position().to_glam(),
            billboard_bounding_radius(size, transform.scale().to_glam()),
        );
    }
    let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
        return RecordBounds::settled(transform.position().to_glam(), 0.0);
    };
    let skinned = world
        .query_one::<&SkinnedMeshRenderer, Active, ()>(entity)
        .map(|row| row.get().clone());
    if mesh_filter.runtime_mesh.is_some() {
        let runtime_meshes = world.get_resource::<RuntimeMeshRegistry>();
        let mesh = mesh_filter.resolve_mesh(runtime_meshes.as_deref());
        let (center, radius) = mesh
            .as_ref()
            .map(|mesh| render_bounding_sphere(&mesh.bounds(), transform, skinned.as_ref()))
            .unwrap_or((transform.position().to_glam(), 0.0));
        return RecordBounds::settled(center, radius);
    }
    if let Some(skinned) = skinned.as_ref() {
        let mesh = mesh_filter.mesh.get();
        let (center, radius) = mesh
            .as_ref()
            .map(|mesh| render_bounding_sphere(&mesh.bounds(), transform, Some(skinned)))
            .unwrap_or((transform.position().to_glam(), 0.0));
        return RecordBounds {
            center,
            radius,
            awaits_mesh: mesh.is_none(),
        };
    }
    // A vertex override deforms the primary mesh's vertices, which the
    // entity then draws at every level.
    let overridden = world
        .get_resource::<MeshVertexOverrideStore>()
        .is_some_and(|overrides| overrides.get(entity).is_some());
    let selected = if overridden {
        &mesh_filter.mesh
    } else {
        mesh_filter.lod_mesh_handle(lod_level)
    };
    let selected = selected.get();
    let awaits_mesh = selected.is_none();
    let (center, radius) = selected
        .or_else(|| mesh_filter.mesh.get())
        .map(|mesh| bounding_sphere(&mesh.bounds(), transform))
        .unwrap_or((transform.position().to_glam(), 0.0));
    RecordBounds {
        center,
        radius,
        awaits_mesh,
    }
}

/// Rewrite `entity`'s record from its components, or free its slot when it
/// no longer renders. An inactive entity or a disabled renderer draws
/// nothing, so it holds no slot.
fn refresh(table: &mut InstanceTable, world: &World, entity: Entity) {
    let transform = world
        .query_one::<&WorldTransform3D, Active, ()>(entity)
        .map(|row| *row.get());
    let billboard = world.query_one::<&BillboardRenderer, Active, ()>(entity).map(|row| {
        let renderer = row.get();
        (renderer.material, renderer.size)
    });
    let mesh_renderer = billboard.is_none().then(|| {
        world.query_one::<&MeshRenderer, Active, ()>(entity).map(|row| {
            let renderer = row.get();
            (renderer.material, renderer.receive_shadows)
        })
    });
    let mesh_renderer = mesh_renderer.flatten();
    let material = billboard
        .map(|(material, _)| material)
        .or_else(|| mesh_renderer.map(|(material, _)| material));
    let (Some(transform), Some(material)) = (transform, material) else {
        table.release(entity);
        return;
    };

    let (slot, fresh) = table.assign(entity, billboard.map(|(_, size)| size).to_glam());
    let mut record = *table.record(slot);
    record.entity_index = entity.index();
    record.material_id = hash_material_id(&material);
    record.layer_mask = layer_mask(world, entity);
    let lod_level = world.get_component::<LodIndex>(entity).map_or(0, |lod| lod.0);
    record.lod_level = u32::from(lod_level);
    let bounds = entity_bounds(
        world,
        entity,
        &transform,
        lod_level,
        billboard.map(|(_, size)| size).to_glam(),
    );
    record.bounds_center = bounds.center.to_array();
    record.bounds_radius = bounds.radius;
    if bounds.awaits_mesh {
        table.unloaded.push(entity);
    }
    let override_slot = table.override_slot_of(entity);
    let model = if let Some((_, size)) = billboard {
        record.flags = pack_instance_flags(INSTANCE_FLAG_BILLBOARD, override_slot);
        billboard_instance_matrix(
            transform.position().to_glam(),
            billboard_extents(size.to_glam(), transform.scale().to_glam()),
        )
        .to_cols_array_2d()
    } else {
        let low_flags = if mesh_renderer.is_none_or(|(_, receive_shadows)| receive_shadows) {
            0
        } else {
            INSTANCE_FLAG_NO_RECEIVE_SHADOWS
        };
        record.flags = pack_instance_flags(low_flags, override_slot);
        Mat4::from_scale_rotation_translation(
            transform.scale().to_glam(),
            transform.rotation().to_glam(),
            transform.position().to_glam(),
        )
        .to_cols_array_2d()
    };
    record.previous_model_matrix = if fresh { model } else { record.model_matrix };
    record.model_matrix = model;
    table.store(slot, record);
    table.track_motion(slot);
    if billboard.is_some()
        || world
            .get_component::<LodCrossfade>(entity)
            .is_none_or(|fade| fade.0 == 0.0)
    {
        table.clear_crossfade(entity);
    } else if let Some(crossfade_slot) = table.crossfade_slot_of(entity) {
        let mut secondary = *table.record(crossfade_slot);
        secondary.flags = record.flags;
        table.store(crossfade_slot, secondary);
    }
}

impl InstanceTable {
    /// Reset the motion of every teleported entity to its destination.
    pub(crate) fn apply_teleports(&mut self, resets: impl Iterator<Item = (Entity, Mat4)>) {
        for (entity, destination) in resets {
            self.teleport(entity, destination);
        }
    }
}

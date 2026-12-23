//! Keeping the instance table in step with the world: each frame rewrites the
//! records of the entities whose components changed, removed or added.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{
    Active, Added, ChangeReader, Component, ComponentTypeId, Deactivated, IncludeInactive, RenderLayers, Resource,
    TransformMotionResets, World, WorldTransform3D,
};
use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, GpuDevice};
use glam::{Mat4, Vec2, Vec3};

use super::InstanceTable;
use crate::components::{BillboardRenderer, MeshFilter, MeshRenderer};
use crate::gpu_mesh::MeshVertexOverrideStore;
use crate::instance_buffer::{
    INSTANCE_FLAG_BILLBOARD, billboard_bounding_radius, billboard_extents, billboard_instance_matrix, hash_material_id,
};
use crate::lod::{LodCrossfade, LodIndex};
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
                    if let Some(removals) = world.get_resource_mut::<InstanceTableRemovals>() {
                        removals.entities.push(entity);
                    }
                }),
            },
        );
    }
}

/// PreRender system, after LOD selection: rewrite the records of every
/// entity whose transform, renderer, layers, LOD or activity changed since
/// the last sync, settle the entities that stopped moving, and reset the
/// motion of the entities teleported this frame.
pub fn sync_instance_table(world: &mut World) {
    let Some(mut table) = world.remove_resource::<InstanceTable>() else {
        return;
    };
    table.begin_frame();

    let mut changed = world
        .get_resource_mut::<InstanceTableRemovals>()
        .map(|removals| std::mem::take(&mut removals.entities))
        .unwrap_or_default();
    let read = world.change_read(&table.reader);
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
    changed.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    changed.dedup();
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
    table
        .upload(
            &world.resource::<GpuDevice>(),
            &mut buffers,
            &mut uploads,
            &mut bind_groups,
        )
        .expect("failed to upload the instance table");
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

/// The render layers a record carries: the entity's, or the default layer.
pub(crate) fn layer_mask(world: &World, entity: Entity) -> u32 {
    world
        .get_component::<RenderLayers>(entity)
        .map_or(RenderLayers::DEFAULT, |layers| *layers)
        .0
}

fn entity_bounding_sphere(
    world: &World,
    entity: Entity,
    transform: &WorldTransform3D,
    lod_level: u8,
    billboard_size: Option<Vec2>,
) -> (Vec3, f32) {
    if let Some(size) = billboard_size {
        return (transform.position(), billboard_bounding_radius(size, transform.scale()));
    }
    let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
        return (transform.position(), 0.0);
    };
    let skinned = world
        .query_one::<&SkinnedMeshRenderer, Active, ()>(entity)
        .map(|row| row.get().clone());
    if let Some(skinned) = skinned.as_ref() {
        return mesh_filter
            .mesh
            .get()
            .map(|mesh| render_bounding_sphere(&mesh.bounds(), transform, Some(skinned)))
            .unwrap_or((transform.position(), 0.0));
    }
    // A vertex override deforms the primary mesh's vertices, which the
    // entity then draws at every level.
    let overridden = world
        .get_resource::<MeshVertexOverrideStore>()
        .is_some_and(|overrides| overrides.get(entity).is_some());
    let selected = if overridden {
        &mesh_filter.mesh
    } else {
        mesh_filter.lod_mesh(lod_level)
    };
    selected
        .get()
        .or_else(|| mesh_filter.mesh.get())
        .map(|mesh| bounding_sphere(&mesh.bounds(), transform))
        .unwrap_or((transform.position(), 0.0))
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
    let material = billboard.map(|(material, _)| material).or_else(|| {
        world
            .query_one::<&MeshRenderer, Active, ()>(entity)
            .map(|row| row.get().material)
    });
    let (Some(transform), Some(material)) = (transform, material) else {
        table.release(entity);
        return;
    };

    let (slot, fresh) = table.assign(entity, billboard.map(|(_, size)| size));
    let mut record = *table.record(slot);
    record.entity_index = entity.index();
    record.material_id = hash_material_id(&material);
    record.layer_mask = layer_mask(world, entity);
    let lod_level = world.get_component::<LodIndex>(entity).map_or(0, |lod| lod.0);
    record.lod_level = u32::from(lod_level);
    let (bounds_center, bounds_radius) =
        entity_bounding_sphere(world, entity, &transform, lod_level, billboard.map(|(_, size)| size));
    record.bounds_center = bounds_center.to_array();
    record.bounds_radius = bounds_radius;
    let model = if let Some((_, size)) = billboard {
        record.flags = INSTANCE_FLAG_BILLBOARD;
        billboard_instance_matrix(transform.position(), billboard_extents(size, transform.scale())).to_cols_array_2d()
    } else {
        record.flags = 0;
        Mat4::from_scale_rotation_translation(transform.scale(), transform.rotation(), transform.position())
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
